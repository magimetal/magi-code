# Session-Logged Hook Activity Plan

## Objective

Implement session-persisted, sanitized hook lifecycle history and document subagent hook behavior.

Chosen subagent semantics: **parent-only by default**. Parent hooks can match the parent `parallel_subagents` tool call. Child subagent tool calls continue to run with `hooks: None`, so they do not inherit or execute parent hooks. ADR-0026 still governs the schema/filtering rule for any future child hook runtime: if child hooks are explicitly enabled later, their records must be written only to isolated child session JSONL under `sessions/subagents/` and excluded from parent provider-visible output.

## Source Decisions To Preserve

- PRD-0044 requires hook start/success/failure session records, provider isolation, replay display without rerun, and explicit subagent behavior.
- ADR-0026 chooses distinct sanitized local-only lifecycle records, for example `hook_lifecycle`, separate from existing failure diagnostics.
- ADR-0021 hook safety remains unchanged: no raw hook payloads, stdout/stderr, command text, tool args/results, credentials, account ids, bearer headers, or auth codes in provider-visible output or session lifecycle records.
- ADR-0025 is superseded only for persistence. Live TUI hook visibility remains local-only and config-controlled; session persistence must not serialize TUI display state.

## Task 1: Add typed local-only hook lifecycle session event

### What

Add a distinct `SessionEventKind::HookLifecycle` using event type `hook_lifecycle`. Mark it local-only. Add typed payload helpers so lifecycle records are allowlisted before persistence.

Recommended payload shape:

```json
{
  "phase": "before_tool",
  "label": "audit-before",
  "target_tool": "bash",
  "status": "started",
  "policy": "warn",
  "category": null,
  "target_ran": false,
  "tool_call_id": "call_abc123",
  "activity_id": "iteration-1/tool-0",
  "hook_index": 0,
  "elapsed_ms": null,
  "message": null
}
```

Terminal statuses may be `success`, `failed`, `blocked`, or `ignored` as implementation details require. Keep one `started` record and one terminal record per matched hook invocation. Use `failed` plus `policy` for warn/fail/block paths if simpler than separate `blocked` status.

### References

- `src/sessions/mod.rs`
- `src/context/mod.rs`
- `src/hooks.rs`
- `docs/prd/0044-session-logged-hook-activity.md`
- `docs/adr/0026-session-persisted-hook-activity.md`

### Acceptance criteria

- `hook_lifecycle` serializes/deserializes through existing JSONL event path.
- `SessionEventKind::HookLifecycle::is_local_only()` returns true.
- Unknown older session event behavior remains unchanged.
- Payload helper only emits allowlisted fields above; no command, stdin payload, stdout, stderr, raw args, raw results, provider messages, env vars, tokens, auth codes, bearer headers, or account ids.

### Guardrails

- Do not reuse `hook_diagnostic` for success lifecycle. Keep diagnostics for warning/failure messages.
- Do not add dependencies or async runtime.
- Do not change session append durability, locking, redaction, or path validation.
- Do not make unknown event types local-only by default; preserve existing future/legacy handling.

### Verification

- Add unit tests in `src/sessions/mod.rs` for `hook_lifecycle` event string and local-only classification.
- Add redaction/allowlist test proving poison strings in label/message/tool name are redacted and forbidden keys are absent.

## Task 2: Emit sanitized lifecycle records from hook execution path

### What

Extend hook runtime/orchestration so each matching hook invocation produces sanitized lifecycle records independent of `hooks.show_in_tui`.

Recommended structure:

1. Add `HookLifecycleStatus` and `HookLifecycleRecord` in `src/hooks.rs` or a small adjacent module.
2. Extend the per-phase `HookOutcome` returned by `HookRuntime::run_before_with_activity` / `run_after_with_activity` with `lifecycle_records: Vec<HookLifecycleRecord>`. These records are phase-local ordering data, not a final caller-level persistence batch.
3. In `HookRuntime::run_phase`, push `started` before payload serialization/preflight/command execution for each matched hook.
4. Push terminal record after success, ignored failure, warn failure, block, or fail decision. Preserve vector order as actual hook invocation order.
5. Include elapsed duration only if measured with existing `Instant` around command execution; do not add timing complexity for preflight/serialization failures beyond optional `elapsed_ms`.
6. Keep existing activity events gated by `hooks.show_in_tui`; persistence must not be gated by that setting.
7. Keep existing `HookDiagnostic` emission for warn/block/fail behavior.
8. Do not add lifecycle records to `ToolExecutionOutcome` for persistence by `run_tool_lifecycle` after `execute_tool_call()` returns unless tool-result persistence is also moved out of `execute_tool_call()`. Current `execute_tool_call()` persists `tool_result` internally, so caller-level batch emission would place before-hook lifecycle records after the target result and corrupt JSONL order.

### References

- `src/hooks.rs`
- `src/agent/tool_lifecycle.rs`
- `src/agent/session_persistence.rs`
- `src/output.rs`

### Acceptance criteria

- Matching before hook records `started` before target tool dispatch.
- Successful matching before/after hooks record terminal `success` with sanitized metadata.
- Failed hooks record terminal failure metadata with phase, label, target tool, policy, category, target-ran flag, and sanitized bounded message.
- `ignore`, `warn`, `block`, and `fail` policies preserve existing tool execution and provider-result behavior.
- Lifecycle records are emitted even when `hooks.show_in_tui` is false.

### Guardrails

- Do not persist command strings, hook stdin JSON, stdout/stderr bodies, full tool args/results, cwd-sensitive payload bodies, or hook full-payload data.
- Do not send lifecycle records through `ProviderToolResult.output`.
- Do not make hook persistence failures alter provider continuation or target tool result.
- Do not change hook matching, payload mode, preflight, timeouts, output caps, or process cleanup.

### Verification

- Add hook runtime tests for started/success records with `show_in_tui: false`.
- Add failure-policy tests for `ignore`, `warn`, `block`, and `fail` proving terminal lifecycle status and existing action semantics.
- Add test with secret-like command/label/message data proving lifecycle record contains redacted metadata only.

## Task 3: Persist lifecycle records around tool dispatch

### What

Record hook lifecycle events at the phase boundary where JSONL ordering is still known. `execute_tool_call()` currently persists `tool_result` internally through `try_record_session_event()`, so lifecycle persistence must happen inside `execute_tool_call()` before and after those internal tool-result append points, or the implementation must first move `tool_result` persistence out to `run_tool_lifecycle()`. Prefer the smaller change: keep tool-result persistence in `execute_tool_call()` and emit phase-local lifecycle records there.

Implementation shape:

- Add `emit_hook_lifecycle_records(session_persistence, output_sink, records)` near `emit_hook_diagnostics`; it writes `SessionEventKind::HookLifecycle` with best-effort semantics.
- Change `execute_tool_call()` to use the shared `SessionPersistence` warning path for lifecycle persistence. It may keep returning `persistence_error` for existing `tool_result` writes, or those writes may be converted to `SessionPersistence::try_record` if warning behavior remains equivalent.
- Immediately after `hooks.run_before_with_activity(&call, &context)` returns, persist that before-phase `lifecycle_records` before any blocked/normal `tool_result` write or provider result construction. This covers continue, block, and fail before-hook outcomes.
- Keep existing `tool_result` persistence at the current target dispatch/block point unless deliberately refactored out of `execute_tool_call()`.
- Immediately after `hooks.run_after_with_activity(&call, &result, &context)` returns, persist after-phase `lifecycle_records`; this is necessarily after the target `tool_result` append because target already ran.
- Emit hook diagnostics after lifecycle records for the same phase, preserving existing diagnostic content and warning behavior.
- Warn once through `SessionPersistence::warn_once` on lifecycle persistence errors, same as other best-effort agent-internal events. Lifecycle persistence failures must not change provider continuation, tool result content, or hook policy decisions; if warning output itself fails, follow existing output-sink error semantics.
- Required JSONL success order: `tool_call` → `hook_lifecycle before_tool started` → `hook_lifecycle before_tool terminal` → `tool_result` → `hook_lifecycle after_tool started` → `hook_lifecycle after_tool terminal`.

### References

- `src/agent/tool_lifecycle.rs`
- `src/agent/session_persistence.rs`
- `src/sessions/mod.rs`
- `src/output.rs`

### Acceptance criteria

- Active session JSONL contains lifecycle records for all matched hooks.
- Before-hook lifecycle records append before any target or blocked `tool_result`.
- After-hook lifecycle records append after the target `tool_result`.
- Success path JSONL order is exactly `tool_call` → `hook_lifecycle before_tool started` → `hook_lifecycle before_tool terminal` → `tool_result` → `hook_lifecycle after_tool started` → `hook_lifecycle after_tool terminal`.
- Before-hook block persists sanitized blocked tool result exactly as today plus lifecycle records before that blocked result.
- Before-hook fail persists lifecycle/diagnostic but does not fabricate provider-visible tool result beyond current semantics.
- After-hook fail preserves original tool result locally, persists lifecycle/diagnostic after that result, then fails turn as today.

### Guardrails

- Do not make sessionless runs create session files.
- Do not promote lifecycle persistence to hard failure.
- Do not collect all lifecycle records and emit them only after `execute_tool_call()` returns while `execute_tool_call()` still persists `tool_result` internally.
- Do not duplicate hook diagnostics for successes.
- Do not reorder provider-visible tool call/result replay items.

### Verification

- Add `src/agent/tool_lifecycle.rs` temp-session test proving success JSONL order exactly: `tool_call` → `hook_lifecycle before_tool started` → `hook_lifecycle before_tool terminal` → `tool_result` → `hook_lifecycle after_tool started` → `hook_lifecycle after_tool terminal`.
- Add temp-session ordering tests for before block/fail and after fail, proving before lifecycle records precede any blocked/target result and after lifecycle records follow the target result.
- Add regression proving provider result content unchanged while lifecycle records exist locally.

## Task 4: Exclude lifecycle records from provider replay, recent context, and cache material

### What

Ensure `hook_lifecycle` is excluded everywhere local-only events are excluded.

### References

- `src/context/mod.rs`
- `src/agent.rs`
- `src/sessions/mod.rs`

### Acceptance criteria

- `build_conversation_replay()` ignores `hook_lifecycle` records.
- `recent_events_context()` ignores `hook_lifecycle` records.
- `conversation_cache_material()` for replayed requests contains no lifecycle marker text.
- Context budget calculations do not count lifecycle records.

### Guardrails

- Do not treat unknown future event types as local-only.
- Do not add lifecycle records to `ProviderConversationItem::LegacyReplayNote`.
- Do not leak lifecycle records into prompt/system/user messages.

### Verification

- Extend `full_conversation_replay_excludes_local_only_session_events` to include `hook_lifecycle`.
- Add focused marker test like `provider_session_context_excludes_hook_diagnostics`, using `HOOK_LIFECYCLE_PROVIDER_LEAK_MARKER`.
- Run targeted test: `cargo test context::tests::provider_session_context_excludes_hook` or final exact test name.

## Task 5: Hydrate historical hook lifecycle activity without rerunning hooks

### What

Update session history hydration so persisted lifecycle records become local activity rows in Mission Control/session replay. Hydration must read JSONL only; it must not instantiate or call `HookRuntime`.

Implementation shape:

- In `src/tui/session_history.rs`, track tool calls by call id as today.
- Convert `hook_lifecycle started` to `ActivityEvent::Started { kind: Hook, status: Running }`.
- Convert terminal lifecycle status to `ActivityEvent::Finished` with `ActivityKind::Hook` metadata if node exists; create safe diagnostic/root hook node if correlation is missing.
- Correlate hook rows under tool activity using `activity_id` or `tool_call_id` when available. If correlation missing, attach as root local activity in JSONL order.
- Do not require `hooks.show_in_tui` for historical display. This is persisted local history, not live opt-in display.

### References

- `src/tui/session_history.rs`
- `src/tui/state.rs`
- `src/tui/state/activity_state.rs`
- `src/output.rs`
- `src/rendering/`

### Acceptance criteria

- Resumed session history shows hook activity rows without executing hooks.
- Ordering follows JSONL order and nests under matching tool when correlation exists.
- Missing/legacy correlation degrades to root hook/diagnostic row, not provider replay.
- Historical records use same sanitized metadata fields as live TUI hook rows.

### Guardrails

- Do not serialize TUI state into sessions.
- Do not run hook commands during hydration.
- Do not make live TUI `hooks.show_in_tui` setting control historical persisted display.
- Do not expose raw control sequences or secret-bearing payloads in activity metadata/detail.

### Verification

- Add `src/tui/session_history.rs` test: lifecycle records hydrate to hook child under tool.
- Add test: malformed/missing correlation still displays safe root local activity.
- Add test with poison marker proving historical hook detail is redacted and no command/stdout/stderr fields appear.

## Task 6: Keep subagent behavior explicit and tested

### What

Document and test parent-only default semantics.

Current observed code path:

- Parent provider run builds `HookRuntime` in `src/agent_runner.rs` and passes `hooks: Some(&hooks)` to parent agent.
- `parallel_subagents` is a normal parent tool, so parent hooks can match it by `include_tools: ["parallel_subagents"]`.
- Child subagent run in `src/subagents/mod.rs` passes `hooks: None`, so child tool calls do not inherit or run parent hooks.
- Child sessions already live under parent session root `subagents/` when available. This plan does not enable child hooks; it only ensures local-only schema/filtering would be safe if future explicit child hook support is added.

### References

- `src/agent_runner.rs`
- `src/subagents/mod.rs`
- `src/tools/mod.rs`
- `docs/features/tool-call-hooks.md`
- `docs/features/parallel-subagents.md`
- `README.md`
- `docs/adr/0026-session-persisted-hook-activity.md`

### Acceptance criteria

- Parent hook matching `parallel_subagents` gets lifecycle records in parent session.
- Child subagent tool calls do not run hooks and do not create hook lifecycle records by default.
- Parent provider-visible `parallel_subagents` result does not inline child hook lifecycle details.
- Docs answer: “parent hooks wrap `parallel_subagents`; child subagent tools do not inherit hooks by default.”
- Docs explain ADR-0026 relation: same local-only event rules apply to future child hook runtimes, and child records must stay in child session JSONL only.

### Guardrails

- Do not pass parent `HookRuntime` into child agents.
- Do not clone hook settings into children in this plan.
- Do not widen child cwd/settings/absolute-path behavior.
- Do not increase subagent task/concurrency/depth limits.
- Do not include child lifecycle rows in parent summaries or provider messages.

### Verification

- Add subagent unit test or integration-style module test proving `AgentRunRequest` child path still uses `hooks: None` or an injected hook runtime is absent.
- Add parent-tool lifecycle test proving `parallel_subagents` as tool name can be lifecycle-recorded by parent hook path without child hook inheritance.
- Add docs assertion test if existing docs tests exist; otherwise include manual verification in final checklist.

## Task 7: Update user-facing docs and examples

### What

Update documentation to describe session-logged hook lifecycle records, privacy boundaries, replay behavior, and subagent semantics.

Required doc changes:

- `docs/features/tool-call-hooks.md`: update Lifecycle, Mission Control visibility, Privacy and sessions, Troubleshooting, and subagent bullet.
- `docs/features/sessions-context-cache.md`: add `hook_lifecycle` as local-only session metadata excluded from provider replay/context/cache.
- `docs/features/parallel-subagents.md`: add hook behavior note.
- `README.md`: adjust Sessions and Extensibility summary if needed.
- `config/example.settings.json`: no schema change required; update comments impossible because JSON has no comments. Leave unchanged unless examples need alignment.

### References

- `docs/features/tool-call-hooks.md`
- `docs/features/sessions-context-cache.md`
- `docs/features/parallel-subagents.md`
- `README.md`
- `config/example.settings.json`

### Acceptance criteria

- Docs state successful lifecycle records are session-persisted local-only, independent of `hooks.show_in_tui`.
- Docs state provider replay excludes lifecycle records.
- Docs state replay displays recorded history without rerunning hooks.
- Docs list persisted fields and forbidden fields.
- Docs clearly answer subagent behavior.

### Guardrails

- Do not document `mc` as shipped binary.
- Do not include real secrets, auth payloads, account ids, or bearer examples.
- Do not promise child hooks unless implementation changes in a separate scoped plan.

### Verification

- Manual docs review against PRD-0044 acceptance criteria.
- `rg "hook_lifecycle|show_in_tui|parallel_subagents" README.md docs/features` to confirm wording consistency.

## Task 8: Verification sweep

### What

Run focused then full repository checks after implementation.

### References

- `Cargo.toml`
- `tests/foundation.rs`
- Changed modules from Tasks 1–7

### Acceptance criteria

All applicable checks pass or failures are reported with exact blocker and next fix.

### Guardrails

- Do not skip failing tests and claim success.
- Do not add broad test topology for one regression.
- Do not silence lints with `allow`, `as any` equivalent, or dead exports.

### Verification commands

```bash
cargo fmt --check
cargo test sessions::tests::session_event_kind_preserves_jsonl_event_type_strings
cargo test context::tests::full_conversation_replay_excludes_local_only_session_events
cargo test context::tests::provider_session_context_excludes_hook_diagnostics
cargo test hooks::tests::visible_successful_hooks_emit_start_and_success_without_diagnostic
cargo test tui::session_history::tests::hydrate_session_history_tool_result_detail_uses_formatted_failure_output
cargo test subagents::tests
cargo test
cargo clippy -- -D warnings
cargo check
```

Adjust exact targeted names to final test names after adding lifecycle tests.

## Implementation Sequence

1. Add `hook_lifecycle` event kind/local-only classification and tests.
2. Add `HookLifecycleRecord` construction/allowlist tests in hook runtime.
3. Wire lifecycle persistence at `execute_tool_call()` phase boundaries, respecting its current internal `tool_result` persistence, with ordering tests.
4. Extend context/replay filtering tests.
5. Hydrate lifecycle records into TUI session history with no-rerun tests.
6. Add subagent parent-only tests and docs.
7. Run full verification sweep.

## Risks And Mitigations

- **Risk:** Lifecycle metadata retains sensitive local automation labels/messages. **Mitigation:** allowlist fields, redact strings, forbid raw payload/output/command fields, and test with poison markers.
- **Risk:** New local event accidentally enters provider replay as legacy note. **Mitigation:** add event kind and local-only tests before any replay work.
- **Risk:** Historical display looks like live hook execution. **Mitigation:** docs and UI metadata should describe recorded history; tests prove no `HookRuntime` call during hydration.
- **Risk:** ADR-0026 subagent language could be read as mandatory child hook inheritance. **Mitigation:** docs state current parent-only default and explain child-session rule applies only if future explicit child hooks are enabled.

## Open Decisions

- Final terminal status vocabulary: `failed` only, or distinct `blocked`/`ignored` statuses. Prefer minimal: `success`/`failed` plus `policy` unless UI needs distinct status text.
- Whether to expose hook lifecycle rows in non-TUI print session inspection if a future command exists. Current plan targets Mission Control/session hydration and JSONL audit.
- Exact correlation field priority: prefer `activity_id`, then `tool_call_id`, then JSONL order root fallback.
