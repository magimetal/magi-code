# Issue 57 Reasoning Summaries Implementation Plan

## Objective

Fix GitHub issue #57 and satisfy PRD-0056 by exposing provider-authored Codex reasoning summaries and reported reasoning-token usage without rendering hidden reasoning or encrypted continuation blobs.

## Context and Constraints

- Working directory: `/Users/magimetal/.supacode/repos/magi-code/issue-57`
- PRD: `docs/prd/0056-expose-codex-reasoning-summaries-and-thinking-usage-by-default.md`
- Issue: https://github.com/magimetal/magi-code/issues/57
- Runtime stays synchronous/blocking.
- Provider, tool, TUI internals stay crate-private unless existing public compatibility exports require updates.
- Do not add user config or flags; default-on Codex summaries are required.
- Do not render `encrypted_content`, raw reasoning traces, or hidden chain-of-thought.
- Preserve existing assistant streaming, provider response item ordering, tool continuation, duplicate tool-call suppression, cancellation, and session replay semantics.
- ADR decision: no new ADR unless implementation changes provider/session architecture beyond typed event, persistence, and rendering plumbing. Current plan stays inside existing ADR-0006/0007/0023 boundaries.

## Current Evidence

- `src/thinking.rs` gates Codex reasoning-capable models with `supports_explicit_reasoning(openai-codex, model)` for `gpt-5*` and `o*`.
- `src/providers/openai.rs::codex_responses_body` always includes `include: ["reasoning.encrypted_content"]`, and currently inserts `reasoning.effort` only for explicit thinking levels.
- `src/providers/openai.rs::openai_compatible_*_body` handles custom providers separately; custom responses currently include encrypted-content include but only add `reasoning` when `ProviderRequest::explicit_reasoning_supported()` is true.
- `src/providers/stream.rs::ProviderEvent` has `TextDelta`, `ToolCall`, `ResponseItem`, `Usage`, `Done`; no reasoning summary event yet.
- `src/providers/stream.rs::parse_usage` reads `/usage` or `/response/usage`, but `Usage` lacks `reasoning_tokens`.
- `src/agent/provider_stream.rs` persists `ProviderResponseItem` and emits assistant/usage/tool events to output sinks.
- `src/output.rs::OutputEvent` and classic renderers have no thinking/reasoning summary event.
- `src/tui/events/delivery.rs` makes `AssistantDelta` best-effort and final/non-delta output critical.
- `src/tui/state/mod.rs::apply_output_event` appends user/assistant/tool/diagnostic transcript lines; no reasoning summary transcript path.
- `src/tui/sessions/history.rs` hydrates session history from user, assistant, tool, and hook events; no reasoning summary replay path.
- OpenAI reasoning docs: request summaries with `reasoning.summary = "auto"`; summary output appears in reasoning items as `summary: [{"type":"summary_text","text":"..."}]`; streamed deltas may arrive as `response.reasoning_summary_text.delta`.

## Implementation Tasks

### 1. Add Codex-only reasoning summary request shape

**What**
- Update `src/providers/openai.rs::insert_reasoning` so reasoning-capable Codex models always serialize `reasoning.summary = "auto"`.
- Preserve existing explicit effort by producing `{"effort":"high","summary":"auto"}` when selected.
- Keep unsupported Codex models without `reasoning` summary fields.
- Keep custom provider request builders free of Codex-specific `summary` unless they already explicitly support reasoning effort through `ProviderRequest::explicit_reasoning_supported()`; do not introduce default summaries into custom chat-completions or custom responses endpoint bodies.

**References**
- `src/providers/openai.rs::codex_responses_body`
- `src/providers/openai.rs::insert_reasoning`
- `src/providers/openai.rs::openai_compatible_chat_completions_body`
- `src/providers/openai.rs::openai_compatible_responses_body`
- `src/thinking.rs::supports_explicit_reasoning`

**Acceptance criteria covered**
- Codex Responses requests include `reasoning.summary = "auto"` by default for reasoning-capable models.
- Explicit thinking levels include both correct `effort` and `summary`.
- Non-reasoning-capable Codex models omit unsupported summary fields.
- Custom providers omit Codex-specific summary fields.

**Guardrails**
- Do not change thinking-level selection, labels, Alt-T cycling, or settings semantics.
- Do not remove `include: ["reasoning.encrypted_content"]`.
- Do not route global API keys into `openai-codex`.

**Verification**
- Add/update unit tests in `src/providers/openai.rs`:
  - default `gpt-5` body includes `reasoning.summary == "auto"` and no `effort`.
  - explicit `High` includes both `effort == "high"` and `summary == "auto"`.
  - `gpt-4.1` omits `reasoning`.
  - custom chat-completions and custom responses omit `summary`.

### 2. Extend usage model with optional reasoning tokens

**What**
- Add `reasoning_tokens: Option<u64>` to `src/providers/stream.rs::Usage`.
- Parse `output_tokens_details.reasoning_tokens` from both `/usage` and `/response/usage`.
- Keep `input`, `output`, `cache_read`, `cache_write`, and `total` behavior unchanged.
- Thread the optional field through `AgentRunOutput.usage` automatically via existing `Usage` assignment.

**References**
- `src/providers/stream.rs::Usage`
- `src/providers/stream.rs::parse_usage`
- `src/agent/provider_stream.rs` usage branch
- `src/context/mod.rs::usage_input_tokens`
- `tests/foundation.rs` if public `Usage` construction needs field update

**Acceptance criteria covered**
- Usage parsing reads reasoning tokens from both paths.
- Reasoning token counts flow through `AgentRunOutput.usage`.
- Existing token accounting remains unchanged except optional reasoning-token field.

**Guardrails**
- Use `Option<u64>` so absent provider data means unknown, not zero.
- Do not change context-budget calculations to count reasoning tokens as input tokens.
- Update all `Usage { ..Default::default() }` call sites only as needed.

**Verification**
- Add/update `src/providers/stream.rs` parser tests for `/usage/output_tokens_details/reasoning_tokens` and `/response/usage/output_tokens_details/reasoning_tokens`.
- Add/confirm agent test that `ProviderEvent::Usage(Usage { reasoning_tokens: Some(n), ... })` lands in `AgentRunOutput.usage`.
- Run targeted tests: `cargo test providers::stream::tests::prompt_cache_usage_parser_reads_response_and_chat_cached_tokens` plus new usage tests.

### 3. Parse provider reasoning-summary stream events as typed events

**What**
- Add `ProviderEvent::ReasoningSummaryDelta(String)` and `ProviderEvent::ReasoningSummaryComplete(String)` or one typed summary event with enough dedupe state to avoid double printing.
- Prefer delta + final shape if parser can receive live `response.reasoning_summary_text.delta`; use final/completed reasoning items for reconciliation.
- Extend `StreamParser` to extract:
  - live deltas from `type == "response.reasoning_summary_text.delta"` and `/delta`.
  - completed summaries from reasoning response items with `type == "reasoning"` and `summary[]` entries where `type == "summary_text"` and `text` is a string.
  - terminal `response.completed.response.output[]` reasoning items.
- Track emitted summary text/item keys to avoid duplicate CLI/TUI output when deltas and final response items both arrive.
- Continue emitting `ProviderEvent::ResponseItem(item)` for reasoning items so provider continuation still receives encrypted reasoning content.

**References**
- `src/providers/stream.rs::ProviderEvent`
- `src/providers/stream.rs::StreamParser`
- `src/providers/stream.rs::parse_response_items`
- `src/providers/stream.rs` tests around response items, terminal completion, and dedupe
- `src/providers/mod.rs` re-export of `ProviderEvent`

**Acceptance criteria covered**
- Provider parser emits typed reasoning-summary events distinct from assistant text.
- CLI/TUI can stream summaries live before turn completion.
- No duplicate summaries when final items arrive after deltas.
- Continuation still receives provider response items including encrypted content.

**Guardrails**
- Do not classify reasoning summary as `TextDelta`.
- Do not suppress `ProviderEvent::ResponseItem` for reasoning items.
- Do not include `encrypted_content` in summary extraction, diagnostics, or parser error text beyond existing redacted diagnostics.
- Preserve parser semantic-progress timeout behavior by counting summary events/progress as semantic progress.

**Verification**
- Add parser tests in `src/providers/stream.rs`:
  - `response.reasoning_summary_text.delta` emits summary delta, not text delta.
  - `response.output_item.done` with reasoning item summary emits summary complete/event.
  - `response.completed.response.output[]` reasoning item emits summary.
  - delta then final item does not emit visible duplicate.
  - reasoning item with only `encrypted_content` emits no visible summary but still emits `ResponseItem`.

### 4. Emit output events, persist readable summaries, and preserve provider continuation

**What**
- Add `OutputEvent::ThinkingSummary { text: String }` or `OutputEvent::ReasoningSummary { text: String }`; prefer `ThinkingSummary` label if matching issue text, but docs must call it provider-authored reasoning summary.
- Add `SessionEventKind::ReasoningSummary` serialized as `reasoning_summary` with payload `{ "text": text }`.
- In `src/agent/provider_stream.rs`, handle provider reasoning summary events by:
  - flushing pending assistant chunks first to preserve ordering.
  - emitting `OutputEvent::ThinkingSummary` to output sink.
  - persisting `reasoning_summary` local-readable session event.
  - not appending summary labels/text to `AgentRunOutput.text`.
  - not appending rendered labels to `AgentTurnState` provider-visible conversation items.
- Keep `ProviderResponseItem` persistence unchanged for reasoning items.

**References**
- `src/output.rs::OutputEvent`
- `src/agent/provider_stream.rs::collect_provider_events`
- `src/agent/session_persistence.rs`
- `src/sessions/mod.rs::SessionEventKind`
- `src/agent/tests.rs` scripted provider/output sink tests

**Acceptance criteria covered**
- CLI/TUI receive live summary output events.
- Session JSONL records visible summaries as first-class readable payloads.
- Provider continuation uses reasoning response items, not rendered labels.
- Encrypted blobs are not rendered through output/session preview paths.

**Guardrails**
- Do not include `reasoning_summary` in `SessionEventKind::is_local_only`; it is user-visible history, but `context` replay should decide provider visibility explicitly.
- Do not mix reasoning summaries into final assistant answer or `AgentRunOutput.text`.
- Do not abort provider run on best-effort summary persistence failure; use same warning pattern as assistant chunks/response items.

**Verification**
- Add `src/agent/tests.rs` coverage:
  - scripted `ProviderEvent::ReasoningSummary...` emits output event in order.
  - summary event is persisted to session JSONL.
  - `AgentRunOutput.text` contains only assistant answer text.
  - persisted provider response item with `encrypted_content` remains present for replay/continuation.

### 5. Render classic CLI summaries distinctly

**What**
- Update `PlainOutputRenderer` and `RichTranscriptRenderer` to render summary events with stable label, e.g. `Thinking summary:`.
- Ensure summary blocks flush any active assistant stream before printing and leave terminal line state clean.
- Redact sensitive text before rendering as defense in depth.
- Keep plain `--print` output script-safe by using deterministic text block formatting and not adding unrelated chatter.

**References**
- `src/output.rs::PlainOutputRenderer`
- `src/output.rs::RichTranscriptRenderer`
- `src/cli/print.rs` output sink path
- Existing output renderer tests in `src/output.rs`

**Acceptance criteria covered**
- Classic CLI renders summaries live before turn completion with stable label.
- Classic CLI does not duplicate final summaries after deltas.
- Encrypted content never renders.

**Guardrails**
- Do not change assistant delta rendering format beyond necessary section separation.
- Do not render summary text as assistant answer.
- Do not snapshot or fixture real provider encrypted blobs or credentials.

**Verification**
- Add output renderer tests:
  - plain renderer prints labeled summary block between assistant/tool events in input order.
  - rich renderer uses distinct `Thinking summary`/`Thinking` section.
  - encrypted-content-looking payload passed via provider item is not rendered unless it appears as explicit summary text test data should avoid real ciphertext.

### 6. Add Mission Control live display and critical delivery

**What**
- Treat summary output events as critical in `src/tui/events/delivery.rs`.
- Update `MissionControlState::apply_output_event` to add a distinct transcript line/block such as `thinking: <summary>`.
- If using delta + complete events, maintain enough display state to stream live and reconcile final state without duplicate transcript entries when final summary arrives.
- Keep TUI display state local; do not serialize layout/focus/modal/scroll/render state.

**References**
- `src/tui/events/delivery.rs`
- `src/tui/state/mod.rs::apply_output_event`
- `src/tui/state/transcript_state.rs`
- `src/tui/render/transcript.rs`
- Existing TUI state/render tests in `src/tui/state/mod.rs` and `src/tui/render/*`

**Acceptance criteria covered**
- Mission Control displays summaries live during a running turn.
- Summary events are critical and can reconcile if deltas are dropped.
- Mission Control visually separates summaries from assistant text, prompts, tool rows, diagnostics, and hooks.

**Guardrails**
- Do not increase TUI channel capacity or make summary delivery best-effort.
- Do not serialize TUI display-only fields to sessions or provider payloads.
- Preserve final `AssistantComplete` reconciliation behavior.

**Verification**
- Add/update tests:
  - `output_event_delivery(&ThinkingSummary) == Critical`.
  - applying summary event appends `thinking:` transcript entry before `AssistantComplete`.
  - summary entry renders separately from `assistant:` and tool rows.
  - final reconciliation does not duplicate summary text.

### 7. Replay persisted summaries in context and TUI history without provider pollution

**What**
- Update `src/tui/sessions/history.rs::hydrate_session_history` to hydrate `reasoning_summary` as the same output event/transcript line used live.
- Update `src/context/mod.rs::ConversationReplayBuilder` to handle `reasoning_summary` without converting rendered labels into provider-visible assistant/user messages. Preferred behavior: ignore for provider replay because provider continuation already receives `ProviderResponseItem` reasoning items.
- Ensure `recent_events_context` and session preview paths either show readable summaries or intentionally omit provider-internal encrypted blobs.
- Keep older sessions compatible: sessions without `reasoning_summary` but with reasoning `ProviderResponseItem.summary[]` can replay provider continuation; optional UX reconstruction from provider items may be added only if needed by tests, without rendering encrypted content.

**References**
- `src/sessions/mod.rs::SessionEventKind`
- `src/context/mod.rs::ConversationReplayBuilder`
- `src/context/mod.rs::recent_events_context`
- `src/context/mod.rs::conversation_cache_material`
- `src/tui/sessions/history.rs::hydrate_session_history`
- Session modal preview types in `src/tui/state/modal.rs` if preview uses recent events

**Acceptance criteria covered**
- Session replay restores readable summaries in order.
- Provider continuation still receives reasoning response items including encrypted content.
- Rendered labels are not used as provider input.
- Encrypted content never appears in previews/diagnostics.

**Guardrails**
- Do not make `reasoning_summary` a `LegacyReplayNote` provider-visible item.
- Do not strip or mutate reasoning `ProviderResponseItem` values needed for continuation.
- Do not expose raw `encrypted_content` in session previews or context snippets.

**Verification**
- Add tests:
  - `hydrate_session_history` replays `reasoning_summary` into transcript in order between user/assistant/tool events.
  - `build_conversation_replay` ignores `reasoning_summary` as provider-visible input while preserving adjacent provider response item reasoning data.
  - context/recent-event preview does not contain `encrypted_content` values.

### 8. Surface reasoning token usage in user-visible usage surfaces

**What**
- Extend usage display state and output events so optional reasoning-token count can be shown when provider reports it.
- Minimal path: extend `OutputEvent::ContextUsage` and `ContextUsageState` with `reasoning_tokens: Option<usize>`; render in TUI status/footer or usage detail only when present.
- For classic CLI, use existing usage surface if any; if no final usage block is currently printed, do not add noisy per-turn chatter. Ensure `AgentRunOutput.usage.reasoning_tokens` is exposed to callers.

**References**
- `src/output.rs::OutputEvent::ContextUsage`
- `src/agent/provider_stream.rs` usage branch
- `src/tui/state/transcript_state.rs::ContextUsageState`
- `src/tui/state/mod.rs::update_context_usage_from_event`
- `src/tui/render/header.rs` or existing context usage render location
- `src/context/mod.rs::usage_input_tokens`

**Acceptance criteria covered**
- Reasoning token counts flow through runtime and user-visible usage surfaces when present.
- Existing token accounting remains unchanged.

**Guardrails**
- Show reasoning tokens only when `Some`; do not imply zero when unknown.
- Do not change context budget max/current calculations.
- Do not break tests constructing `OutputEvent::ContextUsage`.

**Verification**
- Add tests:
  - usage output event carries `reasoning_tokens: Some(n)` from provider usage.
  - TUI state stores optional reasoning count.
  - renderer/status includes reasoning tokens only when present.

### 9. Update documentation

**What**
- Update README feature overview or relevant feature docs to document:
  - Codex reasoning summaries are requested by default for supported Codex models.
  - CLI and Mission Control show provider-authored reasoning summaries live.
  - Session replay shows readable summaries.
  - Reasoning token usage is parsed/shown when provider reports it.
  - Hidden chain-of-thought and `encrypted_content` are not displayed.

**References**
- `README.md`
- `docs/features/provider-authentication.md`
- `docs/features/mission-control-tui.md`
- `docs/features/sessions-context-cache.md`
- `docs/features/commands-and-interfaces.md` if CLI output behavior is documented there

**Acceptance criteria covered**
- README documents default summaries, live CLI/TUI behavior, replay behavior, usage, and privacy boundary.

**Guardrails**
- Do not mention an `mc` binary target.
- Do not document new flags/settings unless implemented.
- Keep provider-specific behavior scoped to `openai-codex`.

**Verification**
- Manual readback of README/docs to ensure no unsupported config claims and no raw encrypted blob examples.

### 10. Run focused and broad verification

**What**
- Run targeted tests first, then broader repository checks.
- Re-read modified files and remove dead imports/exports.

**References**
- Test modules listed above
- Repository commands from `AGENTS.md`

**Acceptance criteria covered**
- Automated coverage exists for request body, unsupported provider omission, parser summary events, usage parsing, CLI rendering, TUI state/delivery/reconciliation, session persistence/replay, encrypted-content non-rendering.
- Existing core behavior does not regress.
- Manual real-TTY TUI verification completed.

**Guardrails**
- Do not add public exports unless `tests/foundation.rs` or external import evidence covers them.
- Do not add async runtime or widen tool/provider/session boundaries.
- Do not commit or open PR until verification passes in execution mode.

**Verification commands**
```bash
cargo fmt --check
cargo test providers::openai::tests::codex_reasoning_effort_serializes_for_supported_models
cargo test providers::stream::tests::prompt_cache_usage_parser_reads_response_and_chat_cached_tokens
cargo test agent::tests::
cargo test tui::events::delivery::tests::
cargo test tui::state::tests::
cargo test context::tests::
cargo test sessions::tests::
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

**Manual checks**
- With real Codex credentials, run `magi-code --tui`, send a prompt likely to produce reasoning/tool activity, confirm `thinking:`/summary content streams live, remains readable alongside tool rows, and terminal restores after exit.
- With real Codex credentials, run classic CLI/print prompt and confirm summary block appears once, before/around final assistant/tool output according to provider event order.

## PRD Acceptance Mapping

| PRD-0056 acceptance criterion | Plan task(s) | Verification |
| --- | --- | --- |
| Codex reasoning-capable requests include `reasoning.summary = "auto"` by default. | 1 | `src/providers/openai.rs` body tests |
| Explicit thinking effort preserved with summary. | 1 | `High/Medium/Low` body tests |
| Non-reasoning Codex models omit summary fields. | 1 | unsupported model body test |
| Custom providers omit Codex-specific summary fields. | 1 | custom chat/responses body tests |
| Parser emits typed reasoning-summary events distinct from assistant text. | 3 | stream parser event tests |
| Classic CLI renders summaries live with stable label. | 4, 5 | agent output-order tests, renderer tests |
| Classic CLI does not duplicate summaries. | 3, 5 | delta+final dedupe parser/renderer tests |
| Mission Control displays summaries live and reconciles dropped/coalesced state. | 4, 6 | TUI state + delivery tests |
| Mission Control visually separates summaries. | 6 | transcript/render tests |
| Session JSONL records visible summaries. | 4, 7 | session persistence tests |
| Session replay restores summaries in readable order. | 7 | history hydration tests |
| Provider continuation receives reasoning response items/encrypted content, not labels. | 3, 4, 7 | replay/continuation tests |
| No path renders `encrypted_content` blobs. | 3, 5, 7 | non-rendering tests, readback |
| Usage parsing reads both `/usage` and `/response/usage` reasoning tokens. | 2 | usage parser tests |
| Reasoning token counts flow through `AgentRunOutput.usage` and usage surfaces. | 2, 8 | agent + TUI usage tests |
| Existing token accounting unchanged except optional reasoning field. | 2, 8 | existing usage tests updated/passing |
| Existing streaming/tool/cancellation/session replay behaviors do not regress. | 3, 4, 7, 10 | targeted + full cargo test |
| README documents summaries, replay, usage, privacy boundary. | 9 | documentation readback |
| Automated coverage covers all key boundaries. | 1-10 | listed targeted tests |
| Manual real-TTY TUI verification confirms live stream and terminal restoration. | 10 | manual check recorded in execution final/PR |

## Risks and Unknowns

- **Observed:** OpenAI docs and issue mention `response.reasoning_summary_text.delta`; final reasoning summaries are in `reasoning.summary[]`. Exact Codex backend event mix may differ. Parser should support both live delta and final reasoning item shapes.
- **Observed:** Current `Usage` is publicly re-exported. Adding a field can affect direct struct initializers outside the crate; in-repo tests mostly use `..Usage::default()`.
- **Inferred:** Summary dedupe needs careful state because live deltas and final reasoning items can both contain the same text.
- **Inferred:** TUI reconciliation may be easiest with final summary events critical and delta display updated in place; avoid adding broad transcript architecture.
- **Unknown:** Best exact placement for reasoning-token usage in classic CLI if no current final usage display exists. Minimum acceptable path is `AgentRunOutput.usage` plus TUI/user-visible usage surface when present.
- **Unknown:** Whether older sessions with only reasoning `ProviderResponseItem.summary[]` need UI reconstruction. PRD says persist visible summaries going forward; older-session fallback can be limited unless tests reveal a regression.

## Completion Checklist

- [x] Plan read back after write.
- [x] Every PRD acceptance criterion maps to at least one task and verification path.
- [x] No production code changed during planning.
- [x] ADR decision recorded: no ADR unless implementation crosses architecture boundary.
