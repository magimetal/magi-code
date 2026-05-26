# Subagent Hook Inheritance Implementation Plan

## Objective

Implement automatic inheritance of parent tool-call hooks into `parallel_subagents` child agent runs while preserving child cwd/session isolation, parent `parallel_subagents` hook behavior, provider replay filtering, bounded synchronous runtime, and existing tool safety boundaries.

## Source Decisions To Preserve

- PRD-0045 requires child subagent tool calls to run inherited parent hooks and persist child hook lifecycle/diagnostic records only in child session JSONL.
- ADR-0027 chooses inherited parent hook settings/runtime rebound to child cwd/session context, not independent child hook rediscovery and not parent-visible child hook aggregation.
- ADR-0026 keeps `hook_lifecycle` and `hook_diagnostic` local-only and excluded from provider replay, recent context, and context cache material.
- Current parent behavior stays: `parallel_subagents` remains a normal parent tool call, so parent hooks may still wrap it separately from inherited child hooks.
- Inherited child hook activity may be visible in Mission Control when `hooks.show_in_tui=true`, but that visibility is local UI activity only; child hook internals must never enter parent `ToolResult.content`, parent provider continuation, parent session replay, or context/cache material.
- Runtime stays blocking/synchronous. No async runtime, dependencies, permission widening, subagent limit changes, or hook schema changes.

## Current Observed Implementation

- `src/agent_runner.rs` builds parent `HookRuntime` from effective hook settings and passes `hooks: Some(&hooks)` to the parent `AgentRunRequest`.
- `src/agent_runner.rs` constructs `SubagentRunConfig` before dispatching `parallel_subagents`, but that config currently carries no hook runtime/settings.
- `rg "SubagentRunConfig \\{" src tests` currently finds literals in `src/agent_runner.rs`, `src/subagents/mod.rs`, and `src/agent/tests.rs`; every literal must be updated when the config gains `inherited_hooks`.
- `src/subagents/mod.rs` creates child tools with `ToolRuntime::clone_for_cwd_with_subagent_depth(&cwd, ...)`, then starts child `AgentRunRequest` with `hooks: None`.
- `src/agent/tool_lifecycle.rs` already persists hook lifecycle and diagnostics through the active `AgentRunRequest.session`; passing child hooks to child runs should naturally write hook records to child JSONL.
- `src/sessions/mod.rs` and `src/context/mod.rs` already classify `hook_lifecycle` and `hook_diagnostic` as local-only for replay/context/cache filtering.
- `docs/features/tool-call-hooks.md` and `docs/features/parallel-subagents.md` currently document parent-only default child behavior; those docs must be updated when implementation changes.

## Task 1: Add child-cwd cloning API to `HookRuntime`

### What

Add a small crate-private API that rebuilds an existing hook runtime for a new cwd while preserving the parent effective hook settings and bash absolute-path policy.

Recommended shape:

```rust
impl HookRuntime {
    pub(crate) fn clone_for_cwd(&self, cwd: impl Into<PathBuf>) -> anyhow::Result<Self> {
        Self::new(cwd, self.settings.clone(), self.bash_absolute_paths)
    }
}
```

Keep canonicalization in `HookRuntime::new` as the single path. The clone must not share parent cwd, activity ids, session state, output sink, or any mutable execution state. It should only reuse immutable hook configuration and bash absolute-path policy.

### References

- `src/hooks.rs`
- `src/config/hooks.rs`
- `src/tools/mod.rs` (`ToolRuntime::clone_for_cwd_with_subagent_depth` as nearby pattern)
- `docs/adr/0021-configurable-tool-call-bash-hooks.md`
- `docs/adr/0027-inherited-hooks-for-subagent-runs.md`

### Acceptance criteria

- `HookRuntime::clone_for_cwd` returns runtime with same hook settings and `tools.bash.absolute_paths` behavior as parent.
- Cloned runtime executes hook commands with payload `cwd` set to child cwd, not parent cwd.
- Disabled/inert parent hook settings remain inert after clone.
- `HookRuntime::is_inert()` remains available so callers can prefer `None` instead of carrying inert inherited runtimes into subagent configs.
- Invalid child cwd returns an error before child run starts.

### Guardrails

- Do not expose hook settings publicly outside crate-private runtime seams.
- Do not add new hook settings, schema fields, or per-subagent toggles.
- Do not bypass `HookRuntime::new` canonicalization.
- Do not change hook matching, payload redaction/full mode, timeout/output bounds, preflight, or failure policy semantics.

### Verification

- Add `src/hooks.rs` unit test with parent cwd and child cwd temp dirs; cloned runtime writes marker/payload in child cwd and not parent cwd.
- Add test proving `bash_absolute_paths: false` still rejects disallowed absolute/expansion command after clone.
- Add inert-clone test proving disabled hooks produce no diagnostics/lifecycle records.

## Task 2: Carry inherited hooks through every subagent run config literal

### What

Thread optional inherited hook runtime through `SubagentRunConfig` without changing provider-visible tool schema or subagent limits. Prefer `None` when hooks are absent or inert so child runs without configured hooks stay on the existing `hooks: None` path.

Implementation shape:

1. Add field to `src/subagents/mod.rs`:

```rust
pub inherited_hooks: Option<crate::hooks::HookRuntime>,
```

2. In `src/agent_runner.rs`, build parent `HookRuntime` before creating `SubagentRunConfig`. Parent direct execution still uses `hooks: Some(&hooks)` so existing parent hook behavior remains unchanged.
3. Set top-level inherited hooks with inert filtering:

```rust
let inherited_hooks = if hooks.is_inert() {
    None
} else {
    Some(hooks.clone())
};
```

Use that value in `SubagentRunConfig`. This keeps disabled/no-definition configurations out of child configs while preserving parent `AgentRunRequest { hooks: Some(&hooks), ... }`.
4. In nested child config construction inside `run_one_subagent`, propagate `inherited_hooks: config.inherited_hooks.clone()` for consistency even though current nesting limit prevents second-level execution.
5. Run `rg "SubagentRunConfig \\{" src tests` after adding the field and update every literal, including:
   - `src/agent_runner.rs` top-level runtime config
   - `src/subagents/mod.rs` nested child config
   - `src/subagents/mod.rs` test helper constructors and direct test literals
   - `src/agent/tests.rs` `parallel_subagents_final_result_is_sent_to_parent_continuation` literal
6. Set `inherited_hooks: None` in existing tests/helpers unless the test explicitly validates hook inheritance.

### References

- `src/agent_runner.rs`
- `src/subagents/mod.rs`
- `src/agent/tests.rs`
- `src/tools/mod.rs`
- `src/agent/tool_lifecycle.rs`

### Acceptance criteria

- Parent `AgentRunRequest` still receives `hooks: Some(&hooks)`.
- `SubagentRunConfig` created for `parallel_subagents` carries `Some(cloned_hooks)` only when parent hooks are enabled and non-empty; absent/disabled/empty hooks use `inherited_hooks: None`.
- Every `SubagentRunConfig { ... }` literal found by `rg "SubagentRunConfig \\{" src tests` is updated, with no missing-field compile errors.
- Existing tests that do not configure hooks keep current behavior with `inherited_hooks: None`.
- `parallel_subagents` tool schema and arguments remain unchanged.

### Guardrails

- Do not pass borrowed parent hook references into worker threads; use owned clone in config.
- Do not rediscover hooks from settings inside subagents.
- Do not carry inert hook runtimes into child configs if `HookRuntime::is_inert()` can identify them.
- Do not route hooks through provider-visible `bash` tool.
- Do not increase `MAX_SUBAGENT_TASKS`, `MAX_SUBAGENT_CONCURRENCY`, or `MAX_SUBAGENT_DEPTH`.

### Verification

- Run `rg "SubagentRunConfig \\{" src tests` and confirm all literals include `inherited_hooks`.
- Add construction-focused unit test proving `SubagentRunConfig` can carry cloned non-inert hook runtime, uses `None` for inert hooks at the top-level construction seam, and remains `Clone`.
- Run existing subagent and agent tests after updating config helper initializers.
- Targeted commands after implementation:

```bash
rg "SubagentRunConfig \\{" src tests
cargo test subagents::tests::child_prompt_reuses_parent_agents_filtered_skills_and_tools
cargo test agent::tests::parallel_subagents_final_result_is_sent_to_parent_continuation
```

## Task 3: Build child hook runtime after child cwd resolution and pass it to child `AgentRunRequest`

### What

In `run_one_subagent`, build the child hook runtime from inherited parent hooks after `PreparedSubagentTask.cwd` is resolved/canonicalized and before `child_agent.run_print_with_tools_streaming_output_cancellable(...)` is called.

Implementation shape:

```rust
let child_hooks = match config.inherited_hooks.as_ref() {
    Some(hooks) => match hooks.clone_for_cwd(&cwd) {
        Ok(hooks) => Some(hooks),
        Err(error) => return finish_failed_subagent(...),
    },
    None => None,
};

// later
AgentRunRequest {
    hooks: child_hooks.as_ref(),
    session: session.as_ref(),
    cwd: &cwd,
    ...
}
```

Place this after child session creation if possible so a hook-clone failure can still return child `session_id`/`session_path` in the failed task result. Keep the child runtime local to the function so references cannot outlive the child run.

### References

- `src/subagents/mod.rs` (`run_one_subagent`, `PreparedSubagentTask`, `resolve_child_cwd`)
- `src/agent.rs` (`AgentRunRequest`)
- `src/agent/tool_lifecycle.rs`
- `src/hooks.rs`

### Acceptance criteria

- Child tool calls run inherited hooks when `hooks.enabled` is true and hook filters match the child tool name/phase.
- Inherited hook payload `cwd` equals child cwd.
- Child hook lifecycle and diagnostics persist to child session JSONL through existing `AgentRunRequest.session` path.
- No child hook lifecycle/diagnostic records are written to parent session JSONL except parent hooks around parent `parallel_subagents` itself.
- Child runs without inherited hooks, including disabled/empty parent hook configs filtered to `inherited_hooks: None`, still pass `hooks: None` and keep existing behavior.

### Guardrails

- Do not reuse parent hook runtime directly with parent cwd.
- Do not create child sessions outside existing `sessions/subagents/` path.
- Do not make sessionless subagent runs create session files just for hooks.
- Do not alter child tool cwd/root containment or absolute-path policy.

### Verification

- Add subagent test with harmless inherited before hook matching `write`; provider asks child to run `write`; assert child session JSONL contains `hook_lifecycle` for `write` and parent session/output does not.
- Add cwd test where hook writes marker in child cwd; assert marker exists under child cwd and not parent cwd.
- Add no-hooks regression test proving `inherited_hooks: None` keeps child JSONL free of hook records.

## Task 4: Preserve parent provider/output isolation while allowing local Mission Control child hook activity

### What

Prevent inherited child hook labels, diagnostics, command details, stdout/stderr, payloads, and lifecycle metadata from leaking through the parent `parallel_subagents` tool result content, parent provider continuation, parent session provider-visible replay, parent display summaries, or context/cache material.

Explicit visibility semantics: when `hooks.show_in_tui=true`, inherited child hook activity may appear in Mission Control via the existing child `SubagentActivitySink`/activity sender, nested under the child task/tool activity. That is local-only UI visibility for the user watching the run. It must remain sanitized activity metadata and must not be serialized into parent `ToolResult.content`, parent provider replay, parent session replay, recent context, or context cache material. When `hooks.show_in_tui=false`, child hook activity events must not be emitted.

Existing local-only filtering protects session replay, but `parallel_subagents` returns serialized `SubagentTaskResult` to the parent provider. Child hook failure errors can otherwise become aggregate `error` strings. Add a narrow sanitization boundary for hook-policy failures leaving `run_one_subagent`.

Recommended implementation options:

1. Prefer structured local error marker: add crate-private `HookPolicyError` type in `src/hooks.rs` built from `HookDiagnostic`, with `Display` matching current sanitized direct-run message for CLI usability and a method like `parent_safe_summary()` that omits hook label/message. Use it where `execute_tool_call` currently bails on before/after `fail` policy.
2. In `src/subagents/mod.rs`, when `run_result` is `Err(error)`, downcast to `HookPolicyError` and set `SubagentTaskResult.error` to generic parent-safe text, for example `child subagent stopped by local hook policy; inspect child session JSONL for local hook details`.
3. Keep before-hook `block` provider result sanitized as today (`hook=<redacted>`, category only). Add regression to ensure no label leaks through blocked-result child assistant output.

If a lower-risk implementation can prove no hook internals enter aggregate output without a new error type, use it, but keep tests explicit.

### References

- `src/hooks.rs`
- `src/agent/tool_lifecycle.rs`
- `src/subagents/mod.rs`
- `src/tool_display.rs`
- `src/context/mod.rs`
- `docs/prd/0045-subagent-hook-inheritance.md`
- `docs/adr/0027-inherited-hooks-for-subagent-runs.md`

### Acceptance criteria

- Parent `parallel_subagents` `ToolResult.content` never contains child hook label, command text, stdin payload JSON, stdout/stderr, lifecycle event JSON, or diagnostic internals.
- Parent provider continuation receives only sanitized aggregate child result text.
- Parent display path still uses existing `parallel_subagents_safe_output` summary behavior.
- Mission Control may show inherited child hook activity only when `hooks.show_in_tui=true`; activity is local-only, sanitized, scoped under the child task/tool, and not provider/session replay material.
- Child session JSONL remains authoritative durable location for child hook lifecycle/diagnostic details.
- Direct non-subagent hook failure behavior remains useful and sanitized for local user output.

### Guardrails

- Do not remove useful non-hook child error reporting broadly.
- Do not serialize child hook lifecycle into parent session or parent result metadata.
- Do not leak child hook internals through `changed_files`, `output`, `error`, display metadata, parent session events, or context/cache material.
- Do not treat local Mission Control activity events as provider-visible output.
- Do not weaken existing redaction; add allowlist/generic summary where uncertain.

### Verification

- Add subagent test with child inherited hook label `CHILD_HOOK_LABEL_LEAK_MARKER` and failing `failure_policy: fail`; assert parent `ToolResult.content`, parent provider request/tool result material, and aggregate result `error` omit marker while child JSONL contains sanitized local hook records.
- Add test with hook command/stdout/stderr poison markers; assert parent aggregate omits all markers.
- Add Mission Control activity test with `hooks.show_in_tui=true`: assert child hook activity events are emitted under the child task/tool activity with sanitized metadata, and the same hook marker is absent from parent `ToolResult.content` and parent provider continuation.
- Add `hooks.show_in_tui=false` regression proving inherited child hooks still execute/persist locally but emit no hook activity events.
- Add context replay/cache material test if parent session fixture includes child aggregate result.

## Task 5: Cover failure policies and cancellation boundaries

### What

Add focused tests proving inherited hooks preserve existing `ignore`, `warn`, `block`, and `fail` policy semantics for child tools and respect existing cancellation boundaries.

Policy expectations:

- `ignore`: child target tool runs; lifecycle records show failed hook policy `ignore`; no diagnostic needed.
- `warn`: child target tool runs; child session gets `hook_diagnostic`; child provider receives normal target tool result.
- `block`: child target tool does not run; child provider receives sanitized blocked tool result; child session gets lifecycle/diagnostic and blocked `tool_result`.
- `fail`: child turn fails before/after target as existing main-agent hook behavior dictates; parent aggregate gets generic hook-policy failure summary only.

Cancellation expectations:

- Existing `AgentCancellation` checks still prevent new child tool/hook work after cancellation is observed.
- Already-started hook processes remain bounded by existing hook timeout/process cleanup. Do not add new async cancellation machinery in this plan.
- Parent cancellation still cancels child agent/provider work and prevents post-cancel tool calls from running hooks.

### References

- `src/hooks.rs`
- `src/agent/tool_lifecycle.rs`
- `src/subagents/mod.rs`
- `src/cancellation.rs`
- `docs/prd/0045-subagent-hook-inheritance.md`

### Acceptance criteria

- Inherited child hook policy behavior matches main-agent hook policy behavior.
- Child session JSONL ordering remains `tool_call` → before hook lifecycle/diagnostic → target/blocked `tool_result` → after hook lifecycle/diagnostic where applicable.
- Parent aggregate output remains sanitized for all policies.
- Cancellation test proves no new inherited hook runs for provider events emitted after cancellation.

### Guardrails

- Do not introduce global hook serialization or async cancellation.
- Do not change hook timeout limits or process-tree cleanup behavior.
- Do not make hook persistence failures change target-tool execution.
- Do not make child hook diagnostics provider-visible.

### Verification

- Add table-style subagent tests for `ignore`, `warn`, `block`, `fail` with small local hook scripts/commands.
- Extend or add test near `parallel_subagents_stalled_child_returns_failed_result_and_preserves_child_tool_result` to assert post-cancel child tool call does not run inherited hook marker.
- Targeted commands after implementation:

```bash
cargo test hooks::tests
cargo test agent::tool_lifecycle::tests
cargo test subagents::tests::parallel_subagents_stalled_child_returns_failed_result_and_preserves_child_tool_result
```

## Task 6: Prove session, replay, cwd, and concurrency isolation

### What

Add tests at the boundaries most likely to regress: child session ownership, local-only replay filtering, per-child cwd, correlation IDs/activity IDs, and concurrent session writes.

Implementation notes:

- Child sessions already use `SessionManager::new(root.join("subagents")).create()`; inherited hook records should land there via child `AgentRunRequest.session`.
- Session append locks are path-scoped; concurrent child hook records should not corrupt separate child JSONL files.
- `ToolDispatchContext` activity parent id comes from each child `SubagentActivitySink`; inherited hooks should emit hook activity rows under child tool activity when `hooks.show_in_tui=true`, not under the parent batch/tool.

### References

- `src/subagents/mod.rs`
- `src/sessions/mod.rs`
- `src/context/mod.rs`
- `src/agent/tool_lifecycle.rs`
- `src/output.rs`
- `src/tui/` only if activity rendering tests are adjusted

### Acceptance criteria

- Each concurrent child writes hook lifecycle/diagnostic records only to its own child session JSONL.
- Parent session records only parent `parallel_subagents` hook lifecycle when parent hook matches that tool.
- `build_conversation_replay()` and `recent_events_context()` exclude child and parent hook local-only records from provider-visible material.
- Concurrent inherited hooks do not mix child ids, session ids, cwd payloads, activity ids, or diagnostics across child sessions.
- Child hook activity events, when enabled, are local-only UI events under child task/tool activity and never appear in provider replay or parent aggregate result content.
- Parent summary order remains stable (`g1`, `g2`, ...), independent of hook completion timing.

### Guardrails

- Do not aggregate child hook events into parent session or parent provider-visible result text.
- Do not suppress allowed local Mission Control child hook activity when `hooks.show_in_tui=true`; constrain it to sanitized local UI events.
- Do not add shared mutable hook execution state across children.
- Do not alter subagent scheduler ordering or failure isolation.
- Do not widen cwd/root access to make concurrency tests easier.

### Verification

- Add concurrency test with two child tasks and `concurrency: 2`; each hook writes child-specific marker; assert markers/session records do not cross-contaminate.
- Add replay/context marker test: `HOOK_LIFECYCLE_PROVIDER_LEAK_MARKER` in child hook label/message must not appear in provider replay/cache material.
- Add activity visibility test: with `hooks.show_in_tui=true`, captured activity events include sanitized child hook activity under the child task/tool; with `false`, they do not.
- Run existing session concurrency test: `cargo test sessions::tests::concurrent_session_appends_remain_parseable_jsonl`.

## Task 7: Update documentation for inherited hook behavior

### What

Update user-facing docs to replace parent-only default language with automatic inheritance language and document safety boundaries.

Required changes:

- `docs/features/tool-call-hooks.md`
  - Hook facts: child subagent tool calls inherit parent hooks by default.
  - Lifecycle: child hook lifecycle/diagnostic records persist to child session JSONL, not parent JSONL.
  - Command safety/cwd: inherited hooks run with child task cwd/root constraints.
  - Privacy/sessions: parent provider and parent `parallel_subagents` output exclude child hook internals.
  - Mission Control: when `hooks.show_in_tui=true`, inherited child hook activity may be shown locally under child task/tool activity; this is not provider-visible and not parent replay material.
  - Troubleshooting: hooks may run concurrently across subagents; hook scripts must handle their own external shared resources.
- `docs/features/parallel-subagents.md`
  - Replace parent-only default paragraph with inherited hook behavior.
  - State parent `parallel_subagents` hook still runs separately when matched.
  - State child sessions under `sessions/subagents/` own child hook records.
  - State Mission Control may show local-only inherited child hook activity when `hooks.show_in_tui=true`, while parent provider/tool results remain sanitized.
  - State concurrency caveat and no new config UI.
- `README.md`
  - Adjust concise feature/config summaries only if current wording implies parent-only or misses inherited subagent hooks.
- PRD/ADR docs are already authored for this behavior; do not change statuses in this implementation plan unless implementation workflow explicitly includes governance status updates later.

### References

- `docs/features/tool-call-hooks.md`
- `docs/features/parallel-subagents.md`
- `docs/features/sessions-context-cache.md`
- `README.md`
- `docs/prd/0045-subagent-hook-inheritance.md`
- `docs/adr/0027-inherited-hooks-for-subagent-runs.md`
- `docs/adr/0026-session-persisted-hook-activity.md`

### Acceptance criteria

- Docs say inheritance is automatic and uses existing parent hook configuration.
- Docs say no new hook config UI/schema is added.
- Docs say parent hooks still wrap top-level `parallel_subagents` as a parent tool call.
- Docs say child hook lifecycle/diagnostic records are child-session local-only and provider-excluded.
- Docs mention concurrent subagents may run hook processes concurrently.
- Docs define Mission Control visibility as local-only activity when `hooks.show_in_tui=true`, not provider-visible or parent replay material.
- Docs do not claim hooks run in parent cwd for child tasks.

### Guardrails

- Do not document `mc` as an in-repo Cargo binary.
- Do not include real credentials, bearer tokens, account ids, auth codes, or secret-like examples.
- Do not promise serialized hook execution across children.
- Do not imply local Mission Control activity equals parent provider/result visibility.
- Do not update PRD/ADR status as part of code implementation unless explicitly dispatched in document-authoring mode.

### Verification

- Manual docs consistency check against PRD-0045 acceptance criteria.
- Search for stale parent-only wording:

```bash
rg "parent-only|do not inherit|hooks: None|future explicit child-hook|child subagent tool calls run with no|Mission Control.*provider-visible" README.md docs/features docs/prd docs/adr
```

Expected: only historical ADR/PRD context may retain old-state wording where explicitly describing prior behavior; feature docs should not.

## Task 8: Verification sweep

### What

Run focused tests first, then full repository checks. Fix failures before claiming implementation complete.

### References

- `Cargo.toml`
- `tests/foundation.rs`
- All files changed by Tasks 1–7

### Acceptance criteria

- Focused hook/subagent/session/replay tests pass.
- Full formatting, checking, tests, and clippy pass.
- Any remaining failure is reported with exact command, observed output, and blocker.
- No unused imports, unused exports, dead helper functions, or stale docs remain.

### Guardrails

- Do not skip failing tests and claim success.
- Do not silence lints with broad `allow` attributes.
- Do not broaden public crate exports for tests; keep helpers crate-private where possible.
- Do not add broad test topology for one regression.

### Verification commands

Adjust exact test names to final added tests.

```bash
cargo fmt --check
cargo test hooks::tests
cargo test agent::tool_lifecycle::tests
cargo test agent::tests::parallel_subagents_final_result_is_sent_to_parent_continuation
cargo test subagents::tests
cargo test context::tests::full_conversation_replay_excludes_local_only_session_events
cargo test context::tests::provider_session_context_excludes_hook_diagnostics
cargo test sessions::tests::concurrent_session_appends_remain_parseable_jsonl
cargo check
cargo test
cargo clippy -- -D warnings
```

## Implementation Sequence

1. Add `HookRuntime::clone_for_cwd` and hook-runtime tests.
2. Add `inherited_hooks` to `SubagentRunConfig`, build parent hooks before config construction, use `None` for inert inherited hooks, run `rg "SubagentRunConfig \\{" src tests`, and update every config literal including `src/agent/tests.rs`.
3. Build `child_hooks` in `run_one_subagent` after child cwd/session setup and pass `child_hooks.as_ref()` to child `AgentRunRequest`.
4. Add parent-aggregate sanitization for child hook policy failures plus explicit local Mission Control activity visibility tests for `hooks.show_in_tui=true/false`.
5. Add failure-policy, cancellation, cwd, session, and concurrency tests.
6. Update feature docs and README wording, including local-only Mission Control semantics.
7. Run focused verification, then full verification sweep.

## Risks And Mitigations

- **Risk:** Parent aggregate leaks child hook internals through `SubagentTaskResult.error` or child output. **Mitigation:** add explicit hook-policy error sanitization at subagent boundary and poison-marker tests against parent `ToolResult.content` and provider replay material.
- **Risk:** Mission Control activity is misclassified as provider/session-visible output. **Mitigation:** document/test `hooks.show_in_tui=true` as sanitized local-only activity under child task/tool and assert parent provider/result/replay omit hook markers.
- **Risk:** Child hooks accidentally run in parent cwd. **Mitigation:** clone hook runtime only after child cwd resolution and assert payload/marker cwd in tests.
- **Risk:** Hook records land in parent session. **Mitigation:** rely on child `AgentRunRequest.session` and assert parent/child JSONL separation.
- **Risk:** Concurrent subagent hooks contend for user external resources. **Mitigation:** keep bounded existing concurrency/timeouts and document that user hook scripts must handle shared resource locking if needed.
- **Risk:** Cancellation expectations exceed current hook runtime support. **Mitigation:** document existing boundary: cancellation prevents subsequent work; already-started hook commands remain bounded by timeout/process cleanup.

## Open Questions / Unknowns

- **Unknown:** Whether a new structured `HookPolicyError` is preferable to a simpler string-prefix sanitizer. Choose the smallest implementation that gives reliable parent-aggregate leak tests.
- **Unknown:** Exact manual verification shape for real `magi-code` run with credentials. Automated tests should remain credential-free; live provider smoke can be optional maintainer check.
