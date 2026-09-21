# Session Replay Poisoned Turn Recovery Plan

## Objective

Prevent one failed or oversized historical turn from poisoning every future message in the same session. The focused fix should make session `899a` sendable again by replaying only safe, committed history and by excluding failed provider spans containing huge tool outputs, without rewriting the original session JSONL. The fix must not accidentally preserve a failed turn merely because its tool call/result pairs are balanced.

## Evidence and Current Behavior

- `src/context/mod.rs::build_conversation_replay` reads all tolerant session events and appends provider-visible events directly through `ConversationReplayBuilder`.
- `ConversationReplayBuilder::push_event` currently persists replay state event-by-event and has no concept of a committed turn boundary, provider failure span, or replay size cap.
- `src/agent/provider_stream.rs::collect_provider_events` records `ProviderResponseItem` events as they stream, before knowing whether the provider response completes successfully.
- `src/providers/stream.rs::StreamParser::parse_data_event` turns `response.failed` / incomplete responses into errors, so partial response items and preceding tool results can already be persisted before the run returns an error.
- Provided session evidence: session `899a` JSONL is valid and tool calls/results are balanced, but records 138/142 contain huge `read` tool results (~292k/~456k chars). Context estimate jumped from ~61k to ~251k tokens, provider failed at record 143, and every later input failed, including `Just respond HI`. New sessions work.

## Required Replay Semantics

These semantics are mandatory and should drive implementation and tests:

1. **Committed turn definition:** a turn is committed only when it reaches completed assistant output/chunks or equivalent successful provider completion evidence for that user turn.
2. **Balanced tools are not completion evidence:** balanced tool call/result pairs alone do not commit a turn. A turn that has user input, tool call/result pairs, provider failure diagnostics, and no completed assistant answer must be skipped even if every tool result has a matching call.
3. **Diagnostics are turn metadata first:** local-only diagnostic events must be inspected and attached as metadata/evidence for the active turn before being excluded from provider-visible replay. They must never be replayed to the provider.
4. **EOF pending request handling:** at end-of-file, retain only the final active user input as the pending request when that input has no failure evidence and no assistant completion. Prior retry turns that have provider failure diagnostics and no assistant completion must be skipped.
5. **Content safety:** skipped turn diagnostics may record labels/counts only. They must not include prompt text, tool output, or provider-visible raw content.

## Implementation Tasks

### Task 1 — Add turn-aware replay staging in `src/context/mod.rs`

**What**

Refactor `ConversationReplayBuilder` so provider-visible events and local-only turn diagnostics are staged per user turn. Only committed/safe turns are appended to `items`. A turn begins at `SessionEventKind::UserInput`. The next `UserInput` finalizes the previous turn. End-of-file finalizes the current turn after all staged metadata has been considered.

Recommended minimal shape:

- Add a small internal struct, e.g. `ReplayTurn { items: Vec<ProviderConversationItem>, user_text: Option<String>, saw_completed_assistant: bool, saw_provider_success_completion: bool, saw_provider_failure_diagnostic: bool, huge_provider_visible_bytes: usize, diagnostics: Vec<ReplayDiagnosticLabel> }`.
- Keep previously committed history in `ConversationReplayBuilder::items`.
- Route `push_message`, `push_tool_call`, `push_tool_result`, `push_legacy_note`, and `flush_assistant_chunks` into the current turn when a turn is active.
- Route local-only diagnostic events into the current turn as metadata before excluding them from provider-visible replay.
- On a new `UserInput`, finalize the previous turn before staging the new user message.
- On `build_conversation_replay` EOF, finalize the active turn after `flush_assistant_chunks`, using the EOF pending-request rules in Task 2.

**References**

- `src/context/mod.rs::build_conversation_replay`
- `src/context/mod.rs::ConversationReplayBuilder`
- `src/context/mod.rs::ConversationReplayBuilder::push_event`
- `src/context/mod.rs::ConversationReplayBuilder::flush_assistant_chunks`
- `src/context/mod.rs::is_local_only_session_event`
- `src/sessions/*` definitions for `SessionEventKind::Diagnostic`

**Acceptance Criteria**

- Existing successful replay tests still pass.
- Successful turns with paired tool calls/results still replay exactly and in order when they also contain completed assistant output/chunks or equivalent successful completion evidence.
- Balanced tool call/result pairs without assistant completion do not by themselves mark a turn committed.
- Local-only diagnostic events are captured as turn metadata/evidence and remain excluded from provider-visible replay.
- Legacy text-only sessions still replay best-effort.

**Guardrails**

- Do not change session file format.
- Do not rewrite, truncate, or mutate session JSONL.
- Do not change provider transport behavior in this task.
- Do not drop valid committed turns merely because they contain normal tool calls/results.
- Do not treat tool balance as a substitute for assistant/provider completion.

**Verification**

- `cargo test --lib context::tests::full_conversation_replay_reads_all_provider_visible_events_in_order`
- `cargo test --lib context::tests::legacy_text_only_session_replays_best_effort`
- `cargo test --lib context::tests::optimization_harness_replays_large_synthetic_session_without_dropping_tool_pairs`

### Task 2 — Detect and skip poisoned failed spans after a user turn

**What**

Teach replay finalization to skip provider-visible items after a `UserInput` when the turn did not reach a committed assistant/provider completion and has failure evidence. The decision must be based on staged turn metadata, including local-only diagnostics, before those diagnostics are omitted from provider-visible replay.

Recommended rule:

1. A historical turn is committed only when it contains completed assistant output/chunks or equivalent successful provider completion evidence for that user turn.
2. Balanced function/tool call and tool result pairs are protocol validity evidence only; they are not completion evidence and must not cause a failed turn to be retained.
3. A turn is considered failed/poisoned and omitted from replay when all are true:
   - it started with a user input,
   - it contains provider/tool replay items after that input,
   - it has no completed assistant answer or equivalent successful provider completion evidence,
   - and it contains either:
     - a provider failure diagnostic event with a message containing `failed or incomplete response`, `response.failed`, `response.incomplete`, or equivalent provider failure text; or
     - provider-visible material over a narrow replay safety threshold before any completed assistant answer.
4. At EOF, distinguish pending input from failed retry history:
   - keep only the final active user input as the pending request when it has no failure evidence, no assistant completion, and no provider/tool activity beyond the user message;
   - skip prior retry turns that have provider failure diagnostics and no assistant completion;
   - do not preserve multiple uncommitted user retry turns in replay.
5. For skipped turns, do not put raw contents into provider-visible replay. Add only content-free local diagnostic labels/counts such as `skipped_failed_turn`, `provider_failure_diagnostic_seen`, or `oversized_uncommitted_turn`.

For session `899a`, this should omit the failed turn containing the huge `read` outputs and already-failed retry turns from provider input, while preserving prior successful history and retaining only the current/latest user input being sent.

**References**

- `src/context/mod.rs::ConversationReplayBuilder::push_event`
- `src/context/mod.rs::ConversationReplayBuilder::push_tool_result`
- `src/context/mod.rs::is_local_only_session_event`
- `src/sessions/*` definitions for `SessionEventKind::Diagnostic`

**Acceptance Criteria**

- A synthetic session with a successful prior turn, a balanced tool call/result pair, a provider failure diagnostic, and no assistant answer skips that entire failed turn even though the tool pair is balanced.
- A synthetic session with local-only provider failure diagnostics uses those diagnostics as skip evidence but does not include them in provider-visible replay or request bodies.
- A synthetic history with multiple failed retry turns preserves only the latest pending user input when it has no failure evidence; prior retry inputs with provider failure diagnostics and no assistant completion are skipped.
- A synthetic session with a successful prior turn, a huge tool result turn, a provider failure diagnostic, and a later `Just respond HI` user input replays the prior successful turn plus the latest user input, but excludes the huge failed span.
- Replay material for synthetic poisoned histories does not contain the huge output marker or diagnostic failure text.
- No private real session contents are used in tests.

**Guardrails**

- Do not expose raw skipped tool output, prompts, or diagnostic text in diagnostics, logs, or test names.
- Do not classify normal successful large-but-completed turns as failed solely because they are large.
- Do not break tool protocol ordering for retained turns: function calls must remain before matching tool results.
- Do not include local-only diagnostics in provider-visible replay.

**Verification**

- Add and run `cargo test --lib context::tests::conversation_replay_skips_balanced_tool_turn_with_provider_failure_and_no_assistant_answer`.
- Add and run `cargo test --lib context::tests::conversation_replay_uses_local_diagnostic_as_skip_evidence_without_replaying_it`.
- Add and run `cargo test --lib context::tests::conversation_replay_keeps_only_latest_pending_user_input_after_failed_retries`.
- Add and run `cargo test --lib context::tests::conversation_replay_skips_failed_oversized_turn_and_keeps_later_user_input`.
- Add and run `cargo test --lib context::tests::conversation_replay_preserves_successful_large_completed_tool_turn`.

### Task 3 — Cap/compact oversized tool output only on replay for retained history

**What**

Add a replay-only size guard for `ProviderToolResult.output` created from historical session JSONL. This prevents older successful history from exceeding provider limits even when the turn is otherwise valid.

Recommended behavior:

- Define a private constant in `src/context/mod.rs`, e.g. `const REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT: usize = 24_000;`.
- In `ConversationReplayBuilder::push_tool_result`, when historical output exceeds the cap, replace it with a compact marker:
  - include tool name, success flag, original character count, and a short prefix/suffix;
  - do not include the full content;
  - make clear it is a historical replay compaction.
- Use char-boundary-safe truncation. No byte slicing through UTF-8.
- Keep live current-turn tool results unchanged; this is only for replay from session history.

**References**

- `src/context/mod.rs::ConversationReplayBuilder::push_tool_result`
- `src/context/mod.rs::conversation_cache_material`
- `src/providers/openai.rs::provider_tool_result_item`
- `src/providers/openai.rs::chat_tool_result_message`

**Acceptance Criteria**

- Oversized historical tool output is compacted before it reaches `ProviderConversationItem::ToolResult` for retained committed turns.
- Small tool outputs remain byte-for-byte unchanged.
- Provider request builders continue to receive balanced function_call / function_call_output pairs for retained committed turns.
- The context cache key is based on compacted replay material, not the huge original historical output.
- Compaction is not used to rescue uncommitted failed turns; those are skipped by Task 2.

**Guardrails**

- Do not modify stored session JSONL.
- Do not compact live tool outputs during the currently executing turn.
- Do not introduce `unsafe`, async runtime changes, or cwd/tool safety changes.

**Verification**

- Add and run `cargo test --lib context::tests::conversation_replay_compacts_oversized_historical_tool_result_output`.
- Add and run `cargo test --lib providers::openai::tests::codex_responses_body_keeps_replayed_compacted_tool_result_paired` if provider-side coverage is needed.

### Task 4 — Improve replay diagnostics without leaking content

**What**

Expose enough non-sensitive replay diagnostics for the UI/log path to explain the 899a behavior: a historical failed turn was skipped and/or oversized historical tool output was compacted. Keep diagnostics content-free and local-only.

Recommended minimal implementation:

- Extend `ConversationReplay` with a new field such as `pub replay_diagnostics: Vec<String>` if call sites can tolerate it.
- Populate labels/counts only, e.g. `skipped failed historical turn after provider failure` and `compacted historical tool result output: chars=456000 limit=24000`.
- Thread these diagnostics to existing diagnostic output only if there is an existing path nearby; otherwise keep them available for tests and future UI wiring.

**References**

- `src/context/mod.rs::ConversationReplay`
- Call sites of `build_conversation_replay` found by `grep -R "build_conversation_replay" -n src tests`
- Existing diagnostic event use in `src/agent_runner.rs`, `src/tui/mod.rs`, or `src/shell.rs` only if already wired nearby

**Acceptance Criteria**

- Diagnostics explain recovery in counts/labels without including tool output, prompt text, or raw provider diagnostic text.
- Existing consumers compile after the `ConversationReplay` shape change.
- If no user-facing diagnostic wiring is added, tests can still assert diagnostics exist.
- Diagnostics remain local-only and are not part of provider request construction.

**Guardrails**

- Do not add broad UI refactors.
- Do not print private session contents.
- Do not make diagnostics provider-visible.

**Verification**

- `cargo test --lib context::tests::conversation_replay_skips_balanced_tool_turn_with_provider_failure_and_no_assistant_answer`
- `cargo test --lib context::tests::conversation_replay_uses_local_diagnostic_as_skip_evidence_without_replaying_it`
- `cargo test --lib context::tests::conversation_replay_compacts_oversized_historical_tool_result_output`

### Task 5 — Verify recovered request construction for OpenAI Codex and chat-compatible providers

**What**

Add provider request construction assertions using synthetic replay items so both provider body formats remain valid after skipping/compaction.

**References**

- `src/providers/openai.rs::codex_responses_body`
- `src/providers/openai.rs::append_conversation_item_as_response_input`
- `src/providers/openai.rs::openai_compatible_chat_completions_body`
- `src/providers/request.rs::ProviderRequest::from_conversation`

**Acceptance Criteria**

- Codex Responses body does not include the skipped huge marker, skipped retry text, or local diagnostic failure text, and does include only the latest pending user input.
- Chat completions body has no orphan `tool` message for retained turns.
- Duplicate call/result de-dupe behavior remains unchanged.
- Balanced failed tool pairs with provider failure and no assistant answer are absent from provider body construction.

**Guardrails**

- Do not change endpoint URLs, auth headers, retry policy, or stream parsing in this task.
- Do not weaken provider error redaction.

**Verification**

- Existing provider tests: `cargo test --lib providers::openai`
- New provider body tests only if context-level tests do not cover body construction sufficiently.

## Suggested Regression Test Fixtures

All fixtures must be synthetic and small except generated repeated text markers.

1. `conversation_replay_skips_balanced_tool_turn_with_provider_failure_and_no_assistant_answer`
   - Events:
     - successful `user_input` + completed `assistant_output`,
     - next `user_input`,
     - balanced `tool_call` + `tool_result`,
     - local `diagnostic` containing provider failure text,
     - no completed assistant output for that turn,
     - later pending `user_input`.
   - Assert replay contains the successful first turn and the latest pending input.
   - Assert replay excludes the balanced failed tool call/result pair.

2. `conversation_replay_uses_local_diagnostic_as_skip_evidence_without_replaying_it`
   - Events:
     - `user_input`,
     - provider-visible partial/tool activity,
     - local-only diagnostic with `response.failed` or `failed or incomplete response`,
     - later pending `user_input`.
   - Assert the diagnostic causes the failed turn to be skipped.
   - Assert provider-visible replay/cache/request material does not contain the diagnostic text.

3. `conversation_replay_keeps_only_latest_pending_user_input_after_failed_retries`
   - Events:
     - committed successful history,
     - failed retry `user_input` + diagnostic + no assistant completion,
     - second failed retry `user_input` + diagnostic + no assistant completion,
     - final pending `user_input` with no failure evidence and no provider/tool activity beyond the user message.
   - Assert replay contains committed history and only the final pending input.
   - Assert prior failed retry prompts are not provider-visible.

4. `conversation_replay_skips_failed_oversized_turn_and_keeps_later_user_input`
   - Events:
     - successful `user_input` + completed `assistant_output`,
     - next `user_input`,
     - `tool_call`,
     - `tool_result` with generated `"POISON".repeat(100_000)`,
     - local `diagnostic` containing provider failure text,
     - later `user_input` with `Just respond HI`.
   - Assert replay contains first turn and latest user input.
   - Assert replay/cache material does not contain `POISON`.

5. `conversation_replay_preserves_successful_large_completed_tool_turn`
   - Events:
     - `user_input`,
     - `tool_call`,
     - large but capped/compacted `tool_result`,
     - completed `assistant_output` or assistant chunks indicating completion,
     - later `user_input`.
   - Assert function call/result pair remains present and assistant answer remains present.

6. `conversation_replay_compacts_oversized_historical_tool_result_output`
   - Events:
     - one committed tool call/result turn with generated large output and completed assistant output.
   - Assert output is under the configured cap and contains a compaction marker/count, not the full repeated body.

7. Provider body smoke test if needed:
   - Build a `ProviderRequest::from_conversation` from replay output.
   - Assert `codex_responses_body` includes paired `function_call` / `function_call_output` for retained committed turns and excludes skipped huge marker, skipped failed retry text, and diagnostic text.

## Manual 899a Recovery Verification

After implementation, verify against the real session without copying private contents into tests or logs:

1. Locate/open session `899a` through the normal session manager path.
2. Run the CLI/TUI against that existing session and send a harmless prompt such as `Just respond HI`.
3. Confirm the request no longer estimates ~251k tokens and does not fail immediately with `response.failed` due to replayed oversized history.
4. Confirm prior successful history before the poisoned span remains available in the session transcript.
5. Confirm no session JSONL rewrite occurred unless a separate explicit recovery tool is later requested.
6. Confirm provider-visible request material excludes failed retry turns and includes only the latest pending/current user input after the poisoned span.

## Verification Commands

Run the focused checks first:

```sh
cargo test --lib context::tests::conversation_replay_skips_balanced_tool_turn_with_provider_failure_and_no_assistant_answer
cargo test --lib context::tests::conversation_replay_uses_local_diagnostic_as_skip_evidence_without_replaying_it
cargo test --lib context::tests::conversation_replay_keeps_only_latest_pending_user_input_after_failed_retries
cargo test --lib context::tests::conversation_replay_skips_failed_oversized_turn_and_keeps_later_user_input
cargo test --lib context::tests::conversation_replay_preserves_successful_large_completed_tool_turn
cargo test --lib context::tests::conversation_replay_compacts_oversized_historical_tool_result_output
cargo test --lib context::tests::full_conversation_replay_reads_all_provider_visible_events_in_order
cargo test --lib context::tests::optimization_harness_replays_large_synthetic_session_without_dropping_tool_pairs
```

Then run broader relevant suites:

```sh
cargo test --lib context::tests
cargo test --lib providers::openai
cargo test --lib providers::request
cargo test --lib agent::tests
cargo test
cargo clippy --all-targets --all-features -- -D warnings
cargo fmt --check
```

## Risks and Mitigations

- **Risk:** Over-aggressive skipping drops useful successful history.  
  **Mitigation:** Require provider failure evidence or no completed assistant/provider completion before skipping; add preservation tests for completed large tool turns.

- **Risk:** Balanced tool pairs in a failed provider span are accidentally retained.  
  **Mitigation:** Treat tool balance as protocol validity only, never as turn commitment; add a dedicated balanced-call/result failure regression test.

- **Risk:** Local-only diagnostics are skipped too early to inform replay safety.  
  **Mitigation:** Stage diagnostics as turn metadata first, then exclude them from provider-visible replay; add a diagnostic skip-evidence/no-replay regression test.

- **Risk:** Skipping creates orphan tool results or calls.  
  **Mitigation:** Skip whole staged turns/spans, never individual calls/results inside retained turns except through existing duplicate handling.

- **Risk:** Compaction changes model behavior for old successful turns.  
  **Mitigation:** Use a high replay-only cap and include prefix/suffix/count metadata; preserve small outputs exactly.

- **Risk:** Diagnostics leak private data.  
  **Mitigation:** Emit labels, counts, and limits only; never include raw prompt/tool output or raw provider diagnostic text.

- **Risk:** Current failed tail contains multiple later user retries.  
  **Mitigation:** EOF finalization must drop failed retry turns and keep only the most recent pending user input that has no failure evidence.
