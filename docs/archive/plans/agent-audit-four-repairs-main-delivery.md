# Agent Audit Repairs, Changelog, and Main Delivery Plan

## Objective

Repair four verified `src/agent` findings, record user-impacting fixes in `CHANGELOG.md`, run focused plus full Rust verification, commit one scoped `fix:` change, and normally push `main` to `origin/main`.

## Evidence and Decisions

- **Observed:** `src/agent/provider_stream.rs` persists each complete `ProviderEvent::ResponseItem` verbatim; test fixtures prove `encrypted_content` reaches JSONL and replay.
- **Observed:** `src/agent/tool_lifecycle.rs::run_tool_lifecycle` uses best-effort `try_record(ToolCall)` before `emit_tool_started` and dispatch. Required tool results already use `record_required`.
- **Observed:** `AgentSteering::drain_collapsed` removes queued messages before `inject_steering_update_at_continuation_boundary` performs required user-input persistence. A persistence error loses the batch.
- **Observed:** `AgentSession::run_print_with_tools_streaming_output_inner` has no cumulative provider-tool continuation bound. `agent_continues_past_former_provider_tool_budget` proves 40 sequential continuations must remain valid.
- **Observed:** Runtime is Rust 2024, blocking/synchronous; `CHANGELOG.md` has `[Unreleased]` with no category yet; current branch is clean `main` tracking `origin/main`; recent commit subjects use `fix:`.
- **Inferred:** No PRD, RFC, or ADR. Work repairs existing internal durability, replay, and liveness/safety contracts; no public CLI/API/config or architectural change is needed.

## Scope and Guardrails

- Preserve raw response items only in live in-memory continuation state when provider protocol requires them. Never persist or replay `encrypted_content`.
- Preserve required ordering: user input before provider run; tool call before tool result; assistant/function-call before function-result before continuation.
- Required tool-call and steering records must fail closed before tool dispatch or provider continuation, respectively.
- Do not add dependency, public API/export, CLI flag, settings key, async runtime, or broad abstraction.
- Set private continuation cap to **64 completed provider-driven tool continuations per turn**. This bounds adversarial loops while retaining documented 40-turn behavior; steering and one-shot recovery continuations must not consume this budget.
- Preserve duplicate-call detection, context-budget failure, cancellation, hooks, tool safety, and existing live provider continuation semantics.
- Remove dead imports/helpers/tests made obsolete by edits. Do not edit generated `AGENTS.md` files.

## Tasks

### 1. Persist sanitized response items while retaining live protocol continuation

- **What:** Add one private sanitizer for durable `ProviderResponseItem` payloads that recursively removes every `encrypted_content` field from the JSON clone. In `collect_provider_events`, keep the original item in `AgentTurnState` for same-run provider continuation, but persist only sanitized payload after assistant-chunk flush.
- **Where:** `src/agent/provider_stream.rs`; `src/agent/tests/session_replay.rs`; `src/context/tests/replay.rs`.
- **Why:** JSONL must not retain hidden/encrypted reasoning. Same-turn Codex/Responses continuation still needs provider-returned opaque reasoning material in memory.
- **Acceptance criteria:**
  - Persisted `provider_response_item` has no `encrypted_content` key or opaque value at any nesting depth.
  - Session replay and cache material cannot contain encrypted-content value.
  - Live continuation request retains original response item, including encrypted content, when generated during current run.
  - Reasoning summary remains separately persisted through `reasoning_summary` and visible output remains unchanged.
- **Guardrails:** Do not redact response-item fields other than `encrypted_content`; do not mutate provider event, turn state, or request body; do not serialize a diagnostic containing removed content.
- **Verification:** Replace current assertions that expect persisted/replayed `opaque` content. Add/extend a scripted provider test asserting session JSONL and replay omit sentinel, while captured second request retains it. Run `cargo test --quiet reasoning_summary_event_reaches_sink_and_session_without_answer_pollution` and `cargo test --quiet conversation_replay_ignores_reasoning_summary_but_keeps_reasoning_item` after renaming assertions/tests to match new behavior.

### 2. Make tool-call durability mandatory before tool dispatch

- **What:** Change `run_tool_lifecycle` ToolCall persistence from `try_record` to `record_required`, retaining duplicate registration before durability and preserving existing function-call/activity/dispatch order after persistence succeeds. Return contextual failure before `emit_tool_started`, hook execution, or tool runtime dispatch when append fails.
- **Where:** `src/agent/tool_lifecycle.rs`; `src/agent/tests/misc.rs` with existing session failure fixture patterns.
- **Why:** A tool can mutate workspace state. JSONL call record must be durable before side effect, not merely warn after append failure.
- **Acceptance criteria:**
  - Failed ToolCall append returns an actionable error and sends no second provider request.
  - No tool-start event, hook execution, or target tool dispatch happens after ToolCall persistence failure.
  - A write-call regression proves target file remains absent; session contains only records successfully written before induced failure.
  - Successful tool-call/result order and duplicate/conflicting-ID rejection remain unchanged.
- **Guardrails:** Do not weaken `AgentTurnState::register_tool_call`; do not make ToolResult best-effort; do not dispatch then compensate/rollback; restore permissions in Unix fixture cleanup.
- **Verification:** Add deterministic Unix-gated regression modelled on `required_user_input_append_failure_blocks_provider_run`, using a mutating `write` call and read-only sessions root. Run new test plus `cargo test --quiet sink_error_during_activity_started_stops_before_dispatch`, `cargo test --quiet duplicate_tool_call_is_blocked_before_second_dispatch`, and `cargo test --quiet conflicting_duplicate_tool_call_id_stops_before_second_dispatch`.

### 3. Acknowledge steering only after required persistence

- **What:** Replace destructive `AgentSteering::drain_collapsed` use at continuation boundary with a two-phase private/crate-visible queue operation: observe a collapsed batch plus count without removal, persist it as required `UserInput`, then acknowledge/remove exactly that leading count. Preserve concurrent later enqueues. Update direct steering consumers/tests to use explicit consume semantics where they intentionally discard a batch.
- **Where:** `src/agent/steering.rs`; `src/agent/mod.rs::inject_steering_update_at_continuation_boundary`; `src/agent/tests/tools_continuation.rs`; `src/tui/tests.rs` only if compiler/test references require API rename.
- **Why:** Current `mem::take` removes user steering before its required record succeeds, causing permanent message loss on session write failure.
- **Acceptance criteria:**
  - Required persistence failure leaves all queued steering messages available in original order and prevents continuation request.
  - Successful persistence removes only persisted leading messages before local sink/provider-state updates; messages enqueued concurrently after observation remain pending.
  - Existing injected steering ordering remains tool result → durable user input → displayed user prompt → provider continuation.
  - Sink failure after durability cannot make queued steering replay twice on later run.
- **Guardrails:** Do not hold queue mutex across filesystem write, sink output, tool dispatch, or provider request. Do not reintroduce `mem::take` before durable append. Do not silently clear user input on any error path.
- **Verification:** Add queue-level prefix-ack/concurrent-append coverage and an integration regression that changes session-root write permission after successful tool-result persistence but before steering required append; assert error, zero continuation request, and `pending_count`/next collapsed text unchanged. Run `cargo test --quiet steering_update_injects_after_tool_result_and_persists_as_user_input`, new steering failure test, `cargo test --quiet agent::steering::tests`, and affected TUI tests if API references change.

### 4. Bound provider-driven tool continuations without regressing 40 turns

- **What:** Introduce private `MAX_PROVIDER_TOOL_CONTINUATIONS: usize = 64` adjacent to agent turn-loop policy. Track only completed provider tool turns; before issuing next provider request, fail with stable actionable error when count reached 64. Increment only after successful tool lifecycle completion, so steering/text continuations and one-shot automatic recovery do not consume budget.
- **Where:** `src/agent/mod.rs::run_print_with_tools_streaming_output_inner`; `src/agent/tests/prompt_context.rs`; `src/agent/tests/tools_continuation.rs`.
- **Why:** Provider controls follow-up actions. A private hard limit constrains unbounded request/tool side effects while preserving current long legitimate 40-step workflow.
- **Acceptance criteria:**
  - Existing 40-tool continuation test passes unchanged in behavior: 41 requests, ordered call IDs, valid post-32 response/result state, no diagnostic/error.
  - A 65-step scripted provider sequence stops before request 65 / execution of call 65, returns cap error naming 64, and retains exactly 64 completed durable tool lifecycles.
  - Cap counter does not change for text-only steering continuation, reasoning-only auto-continue, incomplete-stream auto-continue, or multiple tool calls within one provider response.
  - Cancellation, context-window, and duplicate-call failures still win when encountered before a bounded continuation request.
- **Guardrails:** No public config/CLI setting; no timeout/sleep; do not reuse `turn_state.iteration` because it also counts steering action boundaries; do not lower supported count below 40.
- **Verification:** Run `cargo test --quiet agent_continues_past_former_provider_tool_budget`, new 65-boundary test, `cargo test --quiet agent_supports_multiple_tool_iterations`, `cargo test --quiet continuation_over_window_fails_before_provider_dispatch`, and `cargo test --quiet text_only_steering_continues_after_assistant_action`.

### 5. Record change and clean changed surfaces

- **What:** Add concise `### Fixed` bullet under `CHANGELOG.md` `[Unreleased]` describing sanitized encrypted reasoning persistence, pre-dispatch durable calls/no-lost steering, and bounded provider-driven continuation. Re-read changed files and remove unused symbols/imports.
- **Where:** `CHANGELOG.md`; all files modified by Tasks 1–4.
- **Why:** User requested changelog; repository records behavioral repairs in Unreleased Fixed section.
- **Acceptance criteria:** No version/date change; changelog does not expose encrypted values or internal implementation noise; changed source compiles without unused code; no stale test expects encrypted content persisted/replayed.
- **Guardrails:** Do not change historical PRD/ADR/RFC or generated docs. Do not claim unlimited continuations.
- **Verification:** `git diff --check`; search `encrypted_content` and old test names; re-read Unreleased section.

### 6. Validate, review diff, commit, and push main

- **What:** Run focused regressions, full project gates, inspect/stage only scoped files, commit with repository-style `fix:` subject, then normal-push `main` to `origin/main`.
- **Where:** repository root; expected staged files: this plan, `CHANGELOG.md`, `src/agent/provider_stream.rs`, `src/agent/tool_lifecycle.rs`, `src/agent/steering.rs`, `src/agent/mod.rs`, relevant existing agent/context test files, and `src/tui/tests.rs` only if Task 3 API caller requires it.
- **Why:** User explicitly authorized commit/push; scope and divergence checks protect main from unrelated local/remote work.
- **Acceptance criteria:** All commands pass; staged diff contains only expected files; one non-empty `fix:` commit exists on `main`; non-force push succeeds; local `main` equals `origin/main`; worktree clean after push.
- **Guardrails:** Before staging and immediately before push run status/diff/divergence checks. If unrelated changes, merge/rebase state, failed validation, or remote divergence appears, stop and report. Never reset, stash, amend another commit, or force-push. Never stage secrets.
- **Verification:**
  1. Focused commands from Tasks 1–4.
  2. `cargo fmt --check`
  3. `cargo check`
  4. `cargo test --quiet`
  5. `cargo clippy -- -D warnings`
  6. `git diff --check && git status --short --branch && git diff --stat && git diff`
  7. `git rev-list --left-right --count main...origin/main`
  8. `git add` exact reviewed paths; `git diff --cached --check && git diff --cached --stat`
  9. `git commit -m "fix: harden agent durability and continuation limits"`
  10. `git push origin main`
  11. `git status --short --branch && git log -1 --oneline && git rev-list --left-right --count main...origin/main`

## Risks and Controls

- **Encrypted-reasoning compatibility:** Sanitizing in-memory item would break live provider continuation. Control: sanitize persistence clone only; assert captured second request keeps original field.
- **Queue race/data loss:** Acknowledging entire queue could remove newly appended messages. Control: observe count under lock, write without lock, remove only leading observed count after success.
- **Durability fixture portability:** Permission failures differ outside Unix. Control: gate filesystem-permission regression under Unix and retain platform-neutral queue unit coverage; production behavior remains platform-independent.
- **Cap semantics:** Counting generic action iterations would wrongly cap user steering. Control: separate counter increments only after completed provider tool lifecycle; test 40 success and 65th boundary.
- **Remote movement:** `main` can advance during validation. Control: re-check divergence immediately before standard push and do not overwrite remote work.

## Documentation Decision

- **PRD:** skipped — bug fixes restoring established behavior.
- **RFC:** skipped — evidence selects one narrow repair per finding; no open public-contract proposal.
- **ADR:** skipped — no architectural boundary, dependency, persistence format, config format, or runtime-model decision changes.

## Definition of Done

- No encrypted reasoning content enters JSONL/replay/cache material, while same-run provider continuation remains protocol-compatible.
- Tool side effects cannot begin before required ToolCall append.
- Required steering append failure preserves queued user messages.
- Provider-driven tool continuations cap at 64 and 40 sequential valid turns still complete.
- Changelog contains one Unreleased Fixed entry.
- Focused and full Rust verification pass; reviewed scoped commit is pushed normally to `origin/main`.
