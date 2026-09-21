# Restore Unbounded Tool Continuations and Durable Failed-Turn Replay

## Objective
Restore PRD-0020 behavior: no fixed provider tool-continuation count. Preserve completed, paired tool history when a later runtime/provider failure ends a turn; retain current safe handling for incomplete/unpaired tool activity.

## Evidence
- **Observed:** `src/agent/mod.rs` defines `MAX_PROVIDER_TOOL_CONTINUATIONS = 64` and returns directly before request 65. Commit `20f4a3dae` introduced both branch and rejection test.
- **Observed:** That direct return records no `turn_status`; replay sees EOF/uncommitted provider activity.
- **Observed:** `src/context/replay.rs::ConversationReplayBuilder::finalize_active_turn` drops failed/cancelled turns over `UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT`, and otherwise retains only user/assistant items for normal terminal failures. Durable paired calls/results are omitted.
- **Observed:** PRD-0020 explicitly forbids replacement numeric continuation caps. Existing `docs/plans/remove-fixed-provider-tool-continuation-cap.md` is historical; do not edit it. `docs/plans/github-actions-billing-recovery.md` is unrelated untracked work; do not edit it.

## Scope / Guardrails
- No new continuation count, setting, timeout, retry policy, dependency, public API, async runtime, or tool-safety change.
- Keep cancellation, provider/context limits, malformed/duplicate tool-call rejection, tool dispatch/persistence order, response-item ordering, and existing bounded replay recovery for unpaired/unsafe progress.
- A context-budget failure may still stop a run with its explicit no-omission error; this work prevents replay silently discarding already durable completed lifecycle pairs.

## Tasks

### 1. Remove only fixed continuation cutoff
**What:** Delete `MAX_PROVIDER_TOOL_CONTINUATIONS`, `completed_provider_tool_continuations`, pre-request rejection, and increment from `AgentSession::run_print_with_tools_streaming_output_inner`.

**Where:** `src/agent/mod.rs` loop currently at lines 814-954; obsolete boundary test in `src/agent/tests/prompt_context.rs`.

**Why:** Valid provider/tool sequences must continue until normal completion, cancellation, context protection, or a real runtime/provider/tool error—not arbitrary iteration count.

**Acceptance criteria:**
- No production symbol/diagnostic enforces a fixed provider tool-continuation count.
- Existing loop exits and correctness checks retain present behavior.
- No replacement numeric continuation guard appears.

**Guardrails:** Retain `AgentTurnState::iteration()` because tool activity IDs use it. Do not alter `AgentTurnState` duplicate detection or continuation item construction.

**Verification:** `rg -n "MAX_PROVIDER_TOOL_CONTINUATIONS|provider tool continuation limit" src` returns no production/test cap assertion after implementation.

### 2. Centralize terminal-state persistence after durable turn start
**What:** Restructure `run_print_with_tools_streaming_output_inner` so, once initial user input is durable and `PrintTurnState` exists, every terminal error passes one status-once path. It must write `turn_status {status: failed|cancelled, assistant_text: state.output.text}` before returning, classify via existing `is_run_canceled`, preserve original runtime error, and not duplicate status already recorded by provider-stream/cancellation branches.

**Where:** `src/agent/mod.rs`; state-once bookkeeping belongs in existing `PrintTurnState` or `SessionPersistence`, whichever minimizes call-site changes. Keep `record_provider_stream_failure` trace/recovery ordering intact.

**Why:** Cap failure bypassed terminal status; similar local errors after durable tool results must not leave replay treating whole turn as uncommitted EOF activity.

**Acceptance criteria:**
- Runtime failure after a completed tool lifecycle persists exactly one `failed` terminal status.
- Cancellation persists exactly one `cancelled` status.
- Provider stream trace and abort-recovery events remain local-only and maintain existing tested ordering.
- Best-effort terminal persistence/sink diagnostics never replace original runtime error.

**Guardrails:** Do not claim a terminal status when initial required user-input persistence itself failed. Do not convert required tool-call/tool-result persistence into best-effort writes.

**Verification:** focused session replay tests in Task 4, including existing cancellation and provider-stream trace cases.

### 3. Replay all durable completed pairs from failed/cancelled turns
**What:** In `ConversationReplayBuilder::finalize_active_turn`, replay durable user/assistant items plus every completed function-call/tool-result pair for terminal `failed`/`cancelled` turns even when original provider-visible history exceeds `UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT`. Reuse/refine `safe_durable_pre_failure_items` into an explicitly paired-lifecycle selector; remove now-unused `pending_user_and_assistant_items` if replaced.

Keep unpaired calls excluded/downgraded and retain redacted bounded recovery summary only for omitted unsafe/incomplete/unpaired material. Update recovery wording so it never claims all structured lifecycle history was omitted when completed pairs were replayed.

**Where:** `src/context/replay.rs`: `finalize_active_turn`, `safe_durable_pre_failure_items`, `failed_turn_recovery_summary`, associated diagnostics/tests.

**Why:** Tool call and result JSONL records are durable execution truth. Omitting valid pairs after a later error loses provider context and can cause duplicate/repeated work on resume.

**Acceptance criteria:**
- Failed/cancelled oversized turn retains completed pairs in chronological provider order, with normal per-tool replay output compaction still applied.
- Replay does not emit orphan structured results or unpaired function calls.
- Unsafe partial tool-call progress/raw arguments remain excluded; existing recovery/redaction constraints hold.
- `UNCOMMITTED_TURN_PROVIDER_VISIBLE_CHAR_LIMIT` remains only for uncertain/uncommitted recovery behavior, not as a reason to omit completed paired lifecycles from terminal turns.

**Guardrails:** Do not replay `provider_stream_trace`, `abort_recovery` raw content, local hook diagnostics, or malformed/orphan events to providers. Do not remove tool-output compaction or session JSONL read bounds.

**Verification:** focused replay regressions in Task 4 plus existing orphan/unsafe replay tests.

### 4. Replace cap expectation; add terminal/replay regressions
**What:**
1. Replace `provider_tool_continuation_boundary_rejects_attempt_65_after_64_durable_lifecycles` in `src/agent/tests/prompt_context.rs` with scripted success through at least 65 unique read calls and a final text completion. Assert 66 provider requests, all 65 successful results, and request payload ordering around the old 64 boundary (latest `call_64` result and its function-call/output item).
2. Extend `sink_error_during_tool_result_stops_without_continuation` in `src/agent/tests/tools_continuation.rs`: retain its local sink-failure assertion, then assert exactly one failed terminal status and a replay containing the original user input plus paired function call/result. This covers a local runtime failure after durable lifecycle persistence.
3. Extend `post_tool_continuation_no_progress_error_preserves_tool_result_output` with a session, then assert provider-continuation failure preserves original error, exactly one failed terminal status, and replayed paired lifecycle. Add a focused `src/agent/tests/session_replay.rs` fixture-level replay test only if needed to isolate terminal/oversized reconstruction from runtime setup.
4. Add replay coverage in existing `src/context/replay.rs` tests or `src/agent/tests/session_replay.rs` that constructs a failed/cancelled terminal turn whose aggregate original provider-visible characters exceed 128 KiB and contains multiple completed pairs. Assert each pair remains structured/in order, no `skipped_partial_historical_turn oversized=true` diagnostic is emitted, and an intentionally unpaired call remains excluded/summarized.
5. Retain existing duplicate/conflicting-call and unsafe partial-progress tests; remove dead cap-only fixture/assertions.

**Why:** Covers user-visible no-cap behavior, exact status durability, oversized replay regression, and safety boundary for incomplete work.

**Acceptance criteria:** Tests fail against current code and pass after Tasks 1-3 without network/time-based behavior.

**Guardrails:** Use `ScriptedProvider`, temp sessions, and synthetic events only. Do not weaken existing assertions for duplicate tool calls, orphan results, unsafe partial arguments, or cancellation.

**Verification:**
```sh
cargo test --quiet agent_continues_past_former_provider_tool_budget
cargo test --quiet sink_error_during_tool_result_stops_without_continuation
cargo test --quiet post_tool_continuation_no_progress_error_preserves_tool_result_output
cargo test --quiet unsafe_tool_call_replay_preserves_completed_pre_failure_session_replay_items
cargo test --quiet conversation_replay_downgrades_orphan_tool_results_without_structured_replay
```

### 5. Record current behavior without rewriting historical governance
**What:** Add an `Unreleased` `CHANGELOG.md` fixed entry: accidental 64-count cutoff removed; durable completed tool-call/result pairs survive replay after later terminal failures. Keep released `0.57.1` entry as historical record of when cap was introduced.

**Where:** `CHANGELOG.md` `## [Unreleased]`.

**Why:** Current release notes must not imply 64 is still intended behavior.

**Acceptance criteria:** Changelog states no fixed local continuation cap and replay durability repair; it does not promise infinite completion or removal of provider/context/tool safeguards.

**Guardrails:** Do not change PRD-0020 status, PRD index, ADRs, RFCs, README, or historical plan. PRD-0020 already governs identical scope; no new governance document is warranted.

**Verification:** `rg -n "bounded at 64|continuation limit of 64|MAX_PROVIDER_TOOL_CONTINUATIONS" CHANGELOG.md src docs` reports only intentionally historical/revision evidence, never an active runtime claim.

## Final Verification
```sh
cargo fmt --check
cargo test --quiet agent_continues_past_former_provider_tool_budget
cargo test --quiet sink_error_during_tool_result_stops_without_continuation
cargo test --quiet post_tool_continuation_no_progress_error_preserves_tool_result_output
cargo test --quiet unsafe_tool_call_replay_preserves_completed_pre_failure_session_replay_items
cargo test --quiet conversation_replay_downgrades_orphan_tool_results_without_structured_replay
cargo check
```

## Risks / Unknowns
- **Risk:** Central error normalization can change trace/status ordering or mask original error. Mitigation: status-once helper, preserve current provider-stream ordering, assert original error and exactly one status.
- **Risk:** Replaying unpaired/unsafe function calls could request duplicate destructive work. Mitigation: pair by call ID; retain existing unsafe-progress and orphan protections.
- **Inferred:** Existing per-tool replay compaction plus context preflight keeps provider payload safety independent of removed continuation count.
- **Unknown:** Exact session `dc5915c5-5f0c-4711-8751-e3662dca5b61` payload is not needed for regression because source path and synthetic threshold fixture reproduce omission class.

## Definition of Done
- No fixed provider continuation cap remains.
- All post-durable-turn errors persist one terminal status without masking root error.
- Completed paired tool history survives failed/cancelled replay beyond 128 KiB; incomplete/unpaired activity remains safe.
- PRD-0020 remains governing record; changelog documents restoration.
- Final verification commands pass.
