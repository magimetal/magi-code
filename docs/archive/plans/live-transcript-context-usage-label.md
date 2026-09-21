# Live Transcript Context Usage Label Plan

## Objective
Add a live-updating `current / max ctx` label on the right side of the Mission Control TUI Transcript pane border, without persisting TUI-only state or widening the synchronous runtime architecture.

## Required Semantics
- Label format is exactly `"{current} / {max} ctx"` using raw base-10 integer token counts. No `k` suffixes, commas, decimals, percentages, or extra words.
- Numerator (`current`) means the current assembled provider request input context tokens: the session contents as included in the active `ProviderRequest` input context for the request about to be sent, not generated assistant output tokens.
- Denominator (`max`) is `ContextBudget::max_tokens`, the effective configured context ceiling already loaded for the run.
- Local estimates must update before every provider call, including tool-continuation provider requests after tool results are appended.
- If the existing estimator can account for the full `ProviderRequest` shape, use that for the pre-call estimate. If it cannot, explicitly emit the best available local estimate from `messages` and any supported request fields, then replace the label with provider `Usage.input` when `ProviderEvent::Usage` is present.
- Provider output/completion tokens must not be added to the numerator.

## Evidence / Current Shape
- `src/tui/render.rs::draw_transcript` currently builds the Transcript pane with `themed_block("Transcript", state.focus_input)` and renders only a left-aligned title.
- `src/tui/state.rs::MissionControlState` owns display-only TUI state and applies `OutputEvent`s in `apply_output_event`; `reset_for_new_session` clears transcript/activity state.
- `src/tui/events.rs::TuiOutputSink` bridges `AgentOutputSink` events into `TuiEvent::Output`; low-volume critical events use `send_critical`, high-volume deltas use `send_best_effort`.
- `src/cli/mod.rs::CliOutputSink::output_event` forwards every `OutputEvent` to `CliRenderer`, so CLI renderers must explicitly ignore the new display-only event.
- `src/output.rs::OutputEvent` is matched by `AgentOutputSink::output_event`, `PlainOutputRenderer::render`, and `RichTranscriptRenderer::render`.
- `src/agent.rs::AgentSession::run_print_with_tools_streaming_output` builds `ProviderRequest` inside the loop with `messages`, `conversation_items`, and `continuation_results`; the loop repeats for tool-continuation requests.
- `src/context/mod.rs::estimate_messages_tokens(&[ChatMessage])` estimates message tokens; `usage_input_tokens(&Usage)` extracts provider input token count.
- `src/providers/request.rs::ProviderRequest` includes `messages`, `response_items`, `tool_results`, and `stream`.

## Key Assumptions
- **Observed:** `ContextBudget::max_tokens` is available on `AgentSession` and is already the effective configured context ceiling.
- **Observed:** The only current local estimator is message-based, so full request-shape estimation may require adding a small helper that includes supported request fields or documenting a best-available fallback.
- **Inferred:** Provider usage may arrive once per streamed response or not at all; pre-call estimate is required for live display before the provider responds.
- **Guardrail:** TUI render state and usage display events remain display-only and must not be written to JSONL session events or provider payloads.

## Task 1 — Add a display-only context usage event

### What
Add a low-volume `OutputEvent` variant carrying current input-context token count and max context, then thread it through existing sinks/renderers without changing provider payloads or session persistence.

### References
- `src/output.rs`
  - `enum OutputEvent`
  - `PlainOutputRenderer::render`
  - `RichTranscriptRenderer::render`
  - `CliRenderer` dispatch path
- `src/agent.rs`
  - `AgentOutputSink::output_event`
  - test sinks with exhaustive matches
- `src/cli/mod.rs`
  - `CliOutputSink::output_event`
- `src/tui/events.rs`
  - `TuiOutputSink::output_event`
  - `namespace_output_event`

### Acceptance criteria
- Add variant: `OutputEvent::ContextUsage { current_tokens: usize, max_tokens: usize }`.
- `AgentOutputSink::output_event` ignores the event by default, like other display-only/lifecycle events that classic sinks do not need.
- `PlainOutputRenderer::render` and `RichTranscriptRenderer::render` ignore the event so plain/rich CLI output does not change when `src/cli/mod.rs::CliOutputSink::output_event` forwards it.
- `TuiOutputSink` sends this event via `send_critical` because it is low volume and the final usage state should not be silently dropped.
- `namespace_output_event` leaves this event unchanged.
- No JSONL/session persistence code records this event.

### Exhaustive match/update checklist
Update every exhaustive `OutputEvent` match found by search, including at minimum:
- `src/agent.rs::AgentOutputSink::output_event`
- `src/output.rs::PlainOutputRenderer::render`
- `src/output.rs::RichTranscriptRenderer::render`
- `src/tui/events.rs::TuiOutputSink::output_event`
- `src/tui/events.rs::namespace_output_event` if it becomes exhaustive for this variant
- `src/tui/state.rs::MissionControlState::apply_output_event`
- Any tests/fake sinks in `src/agent.rs`, `src/cli/mod.rs`, `src/tui/events.rs`, `src/tui/state.rs`, or `src/tui/render.rs` that match `OutputEvent`

### Guardrails
- Do not add dependencies.
- Do not use `serde_json::Value` for this internal display event.
- Do not alter `ProviderRequest`, `ChatMessage`, session records, provider transports, or session JSON schemas for the event.
- Remove or update all now-dead exhaustive match arms/imports.

### Verification
- `cargo check` must show no non-exhaustive match or unused-code errors.

## Task 2 — Estimate the active provider request input context before every provider call

### What
Emit a local `ContextUsage` estimate from the actual `ProviderRequest` that is about to be streamed, on every loop iteration, before `provider.stream(...)` is called.

### References
- `src/agent.rs::AgentSession::run_print_with_tools_streaming_output`
- `src/context/mod.rs::{estimate_messages_tokens, estimate_text_tokens, usage_input_tokens}`
- `src/providers/request.rs::ProviderRequest`

### Acceptance criteria
- In `run_print_with_tools_streaming_output`, keep `build_messages`, `ensure_context_fits`, `record_context_cache`, and `user_input` persistence behavior intact.
- Move/use the estimate at the point where the loop has assembled the actual `ProviderRequest`:
  - base request fields: `messages`
  - continuation fields: `response_items` / `conversation_items`
  - tool-continuation fields: `tool_results` / `continuation_results`
- Before each `provider.stream(request, ...)`, emit `OutputEvent::ContextUsage { current_tokens: request_input_estimate, max_tokens: self.context_budget.max_tokens }` through `output_sink` when present.
- For the first request, the event must occur before or adjacent to `OutputEvent::UserPrompt` and before the provider call so the TUI updates while tokens are being calculated/request assembly completes.
- For each tool-continuation request, emit a fresh estimate after tool results are added and before the next provider call, so the label reflects the subsequent active request.
- If a helper for full request-shape estimation is added, keep it small and local to existing context/request concepts, and include supported fields deterministically. If only `messages` can be estimated safely, name the helper/result as best-available and document that provider usage replaces it when available.
- Do not include generated output tokens in the local estimate except insofar as provider continuation `response_items` are part of the next active provider request input and the helper explicitly supports estimating them.

### Guardrails
- Preserve existing ordering guarantees around assistant chunks, tool calls, `AssistantComplete`, and tool result display.
- Do not estimate on every assistant delta.
- Do not persist these usage updates via `try_record_session_event`.
- Keep runtime synchronous; no new threads/channels beyond the existing TUI event path.
- Do not mutate the `ProviderRequest` only to calculate usage.

### Verification
- Add/adjust unit coverage in `src/agent.rs` using existing fake provider/sink patterns to assert:
  - an estimate event is emitted before the first provider response is processed;
  - a tool-continuation run emits another estimate before the subsequent provider request;
  - estimate events carry `self.context_budget.max_tokens`.

## Task 3 — Refresh the label from provider usage input tokens

### What
When providers report usage, update the same label with authoritative provider input tokens.

### References
- `src/agent.rs::AgentSession::run_print_with_tools_streaming_output`
- `src/context/mod.rs::usage_input_tokens`
- `src/providers/stream.rs::{ProviderEvent, Usage}`

### Acceptance criteria
- In the provider stream callback, handling `ProviderEvent::Usage(usage)` must continue setting `output.usage = Some(usage.clone_or_moved_as_needed)`.
- The same branch emits `OutputEvent::ContextUsage { current_tokens: usage_input_tokens(&usage), max_tokens: self.context_budget.max_tokens }` when an output sink is present.
- If sink delivery fails in the stream callback, follow the existing `sink_error` path used by assistant deltas: flush as needed, store the error, stop processing further events, and return the error after the stream call.
- Usage refreshes must work for every provider stream in the loop, including responses that lead to tool calls and later continuation requests.
- If a provider never emits `Usage`, the latest local pre-call estimate remains displayed.

### Guardrails
- Do not use `Usage.output` or total tokens for the Transcript label numerator.
- Do not change provider stream parsing or transport behavior.
- Do not persist provider usage-display events separately; existing `assistant_output` persistence with usage remains unchanged.

### Verification
- Add/adjust unit coverage in `src/agent.rs` to assert a later provider usage event updates `current_tokens` to `usage_input_tokens(&usage)`.
- Include a tool-continuation test where usage from a later provider request refreshes the label after the continuation request.

## Task 4 — Store context usage in TUI display state

### What
Add display-only TUI state and reducer handling for the new event.

### References
- `src/tui/state.rs::MissionControlState`
- `src/tui/state.rs::MissionControlState::apply_output_event`
- `src/tui/state.rs::MissionControlState::reset_for_new_session`
- Existing state tests near output-event handling

### Acceptance criteria
- Add display-only state, suggested:
  - `pub(crate) context_usage: Option<ContextUsageState>`
  - `ContextUsageState { current_tokens: usize, max_tokens: usize }`
- `apply_output_event` updates this field for `OutputEvent::ContextUsage` and leaves transcript text unchanged.
- `reset_for_new_session` clears stale usage along with transcript/activity state.
- Add unit test confirming a context usage event updates state without appending transcript lines.
- Add unit test confirming reset clears `context_usage`.

### Guardrails
- Do not serialize `MissionControlState` or add persistence hooks.
- Keep types `pub(crate)` and local to TUI state if possible.
- Do not store focus/layout/render-only geometry in sessions.

### Verification
- Targeted test: `cargo test tui::state::` or the narrowest existing test filter that covers `MissionControlState` output-event behavior.

## Task 5 — Render the right-aligned Transcript border label

### What
Render the usage label on the right side of the same Transcript pane border.

### References
- `src/tui/render.rs::draw_transcript`
- `src/tui/render.rs::themed_block`
- Existing render tests around Transcript title (`render.rs` tests mentioning `Transcript`)
- `ratatui::widgets::Block` title alignment pattern already used by `draw_prompt` with `.title_bottom(...alignment(Alignment::Right))`

### Acceptance criteria
- `draw_transcript` uses a Transcript-specific block with both:
  - left title: `Transcript`
  - right-aligned title: `"{current} / {max} ctx"`
- The formatter uses raw integers only; example: `12345 / 128000 ctx`.
- Label updates whenever `MissionControlState.context_usage` changes and `render` is called by the existing event loop.
- If usage is unavailable, omit the right title rather than showing zeroes.
- If pane width is very narrow, ratatui clipping/truncation is acceptable; no custom layout expansion.

### Guardrails
- Keep existing `themed_block` behavior for other panes.
- Do not change pane layout proportions.
- Do not put usage in header/status line instead of Transcript border.
- Avoid expensive formatting during high-volume assistant deltas; a small formatter over two `usize`s is fine.

### Verification
- Add/adjust render unit test to assert a rendered buffer contains both `Transcript` and an exact raw-integer usage label such as `12345 / 128000 ctx` after applying `OutputEvent::ContextUsage`.
- Confirm existing Transcript/title tests are updated only as needed for right-side title behavior.

## Task 6 — Run scoped verification

### What
Run formatting, typechecking, and targeted tests relevant to the event/state/render/request-flow changes.

### References
- Rust crate root / existing Cargo workspace
- Files changed in Tasks 1–5

### Acceptance criteria
- `cargo fmt --check` passes.
- `cargo check` passes.
- Targeted tests for agent event emission, CLI renderer ignoring, and TUI state/render behavior pass.

### Guardrails
- Do not run destructive commands.
- Do not add unrelated tests or refactors.
- If a command fails for unrelated pre-existing reasons, capture exact output and stop for triage rather than hiding it.

### Verification commands
```bash
cargo fmt --check
cargo check
cargo test tui::state::
cargo test tui::render::
cargo test agent::
cargo test cli::
```
Use narrower filters if exact test names are added and full module filters are unnecessarily slow.

## Open Risks / Unknowns
- **Observed:** `ContextBudget::max_tokens` is configurable and may not equal an actual provider/model hard limit.
- **Observed:** `estimate_messages_tokens` does not currently cover the entire `ProviderRequest` shape by itself.
- **Inferred:** Provider usage events may arrive late or only once per response; the estimate event is needed for immediate display.
- **Unknown:** Whether all provider streams emit usage. The display should still work from the local estimate when they do not.
- **Risk:** Estimating serialized `response_items`/`tool_results` may not match provider tokenization; provider `Usage.input` is authoritative when available.
- **Risk:** Adding an `OutputEvent` variant touches exhaustive matches across tests/renderers; implementation must update all matches deliberately.
