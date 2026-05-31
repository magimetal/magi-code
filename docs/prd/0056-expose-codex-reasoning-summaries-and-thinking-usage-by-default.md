# PRD-0056: Expose Codex Reasoning Summaries and Thinking Usage by Default

- **Status:** Completed
- **Date:** 2026-05-31
- **Author:** Magi Metal
- **Related:** [Issue #57](https://github.com/magimetal/magi-code/issues/57), [PRD-0002](0002-immediate-assistant-token-streaming.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [PRD-0040](0040-model-thinking-level-control.md), [PRD-0041](0041-full-structured-conversation-history-replay.md), [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0023](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md)
- **Supersedes:** N/A

## Problem Statement

Codex reasoning-capable models can emit provider-authored reasoning summaries and usage details, but magi-code currently requests only encrypted reasoning content for continuation and does not expose readable summaries or reasoning token usage by default. Users running long or tool-heavy turns therefore see assistant text and tool activity but not the model's intermediate reasoning summary, making the turn feel opaque until final text arrives.

The existing thinking-level feature controls reasoning effort, but it does not show what the provider chooses to summarize or how many output tokens were spent on reasoning. Users need safe, readable reasoning observability in CLI and Mission Control without rendering hidden chain-of-thought or encrypted blobs.

## User Stories

- As a CLI user running Codex reasoning-capable models, I want provider reasoning summaries to appear live so that I can understand progress before final assistant text completes.
- As a Mission Control user, I want reasoning summaries to stream into the transcript or activity surface with clear labeling so that long reasoning/tool turns do not look stalled.
- As a resumed-session user, I want prior visible reasoning summaries to replay as readable transcript entries so that the session history matches what I saw originally.
- As a user watching cost/latency, I want reasoning token usage parsed and surfaced with normal usage data so that thinking cost is visible when the provider reports it.
- As a maintainer, I want encrypted reasoning content preserved only for provider continuation and never rendered as user-visible text so that continuation correctness does not leak opaque provider internals.

## Scope

### In Scope

- Request Codex reasoning summaries by default for reasoning-capable Codex models by sending `reasoning.summary = "auto"` alongside existing reasoning request fields.
- Preserve existing encrypted reasoning continuation behavior, including `include: ["reasoning.encrypted_content"]` where needed.
- Parse streamed provider events that carry reasoning summary text or deltas and convert them into a typed internal event distinct from normal assistant answer text.
- Display reasoning summaries live in classic CLI output before turn completion with clear labeling and without duplicating final assistant text.
- Display reasoning summaries live in Mission Control TUI with deterministic transcript/state updates, bounded delivery behavior, and clear separation from assistant answer text and tool output.
- Persist visible reasoning summaries in JSONL sessions and replay them after resume as readable transcript/history entries.
- Preserve encrypted reasoning response items in session/provider replay for continuation, but never render `encrypted_content` values or raw encrypted blobs in CLI, TUI, transcript previews, diagnostics, or replay UI.
- Parse `usage.output_tokens_details.reasoning_tokens` from both direct `/usage` objects and nested `/response/usage` objects.
- Carry reasoning token counts through runtime `Usage`/output paths so CLI/TUI/user-visible usage surfaces can show thinking/reasoning tokens when present.
- Keep custom providers and non-reasoning-capable Codex models free of unsupported reasoning summary fields.
- Add focused automated coverage for request body shape, streaming parser events, CLI rendering, TUI state/replay, session persistence, continuation safety, and usage parsing.
- Update README/help text for default Codex reasoning summaries, reasoning token display, and the boundary between summaries, hidden reasoning, and encrypted continuation content.

### Out of Scope

- Rendering hidden chain-of-thought, raw reasoning traces, or provider-encrypted reasoning content.
- Decrypting, interpreting, summarizing, or editing provider encrypted reasoning payloads.
- Adding user configuration to disable summaries in v1; default exposure is the product change for Issue #57.
- Changing thinking-level selection semantics, `Alt-T` cycling, supported effort names, or non-secret thinking-level settings beyond composing summary requests with existing reasoning effort.
- Sending reasoning summary fields to custom providers unless a later explicit provider capability feature defines support.
- Changing tool execution, tool continuation ordering, subagent behavior, or provider authentication boundaries.
- Creating a new ADR unless implementation materially changes provider/session architecture beyond typed event, persistence, and rendering plumbing.

## Acceptance Criteria

- [ ] Codex Responses requests for reasoning-capable models include `reasoning.summary = "auto"` by default.
- [ ] Codex Responses requests preserve existing explicit reasoning effort behavior; when an explicit thinking level is selected, the request includes both the correct effort and summary fields without dropping either.
- [ ] Codex requests for models that are not reasoning-capable omit unsupported reasoning summary fields.
- [ ] Custom provider requests omit Codex-specific reasoning summary fields in both chat-completions and responses-endpoint modes.
- [ ] Provider stream parsing emits typed reasoning-summary events from summary deltas and/or completed summary items without treating them as normal assistant answer text.
- [ ] Classic CLI renders reasoning summaries live before turn completion with a stable label such as `Thinking:` or `Reasoning summary:`.
- [ ] Classic CLI does not print the same reasoning summary twice when final provider response items arrive after streamed deltas.
- [ ] Mission Control displays reasoning summaries live during a running turn and reconciles final state if high-volume deltas are coalesced or dropped.
- [ ] Mission Control visually separates reasoning summaries from assistant answer text, user prompts, tool rows, diagnostics, and hook activity.
- [ ] Session JSONL records visible reasoning summaries as first-class readable events or payloads that can be replayed after resume.
- [ ] Session replay restores prior reasoning summaries in readable order relative to user prompts, assistant text, provider response items, tool calls, and tool results.
- [ ] Provider continuation still receives required reasoning response items, including encrypted content when present, without using rendered summary labels as provider input.
- [ ] No CLI/TUI/session-preview/diagnostic path renders `encrypted_content` values or raw encrypted reasoning blobs.
- [ ] `Usage` parsing reads `output_tokens_details.reasoning_tokens` from both `/usage/output_tokens_details/reasoning_tokens` and `/response/usage/output_tokens_details/reasoning_tokens`.
- [ ] Reasoning token counts flow through `AgentRunOutput.usage` and user-visible usage surfaces when provider data is present.
- [ ] Existing input/output/cache token accounting remains unchanged except for the added optional reasoning-token field.
- [ ] Existing assistant text streaming, tool-call continuation, duplicate tool-call suppression, cancellation, session compaction, and full structured history replay behaviors do not regress.
- [ ] README documents default Codex reasoning summaries, live CLI/TUI behavior, replay behavior, reasoning token usage, and that hidden chain-of-thought/encrypted content is not displayed.
- [ ] Automated tests cover Codex request body serialization, unsupported-provider omission, parser summary events, usage parsing from both paths, CLI rendering, TUI state rendering/reconciliation, session persistence/replay, and encrypted-content non-rendering.
- [ ] Manual real-TTY verification confirms reasoning summaries stream live in `magi-code --tui`, remain readable with tool events, and do not corrupt terminal restoration.

## Completion Verification

- 2026-05-31 implementation delivered and execution review returned PASS for Issue #57.
- Automated verification passed: `cargo fmt --check`; `cargo test --quiet` (1235 passed, 3 ignored); `cargo clippy -- -D warnings`; `cargo run --bin magi-code -- --help`; `git diff --check`.
- Delivered scope: Codex `reasoning.summary = "auto"` defaulting, typed reasoning summary delta/complete streaming with dedupe, CLI/TUI live rendering, session JSONL persistence/replay without provider-visible pollution, encrypted reasoning item preservation without rendering, optional reasoning-token parsing from `/usage` and `/response/usage`, README/CHANGELOG/tests.
- Live Codex/TUI smoke was skipped because credentials and an interactive real TTY were unavailable in the harness.
- No new ADR was created; existing provider, TUI, and structured replay ADRs remained sufficient.

## Technical Surface

- **Provider request shape (`src/providers/openai.rs`, `src/providers/request.rs`, `src/thinking.rs`, provider tests):** Add Codex-only default `reasoning.summary = "auto"` for reasoning-capable models while preserving existing `reasoning.effort` serialization and encrypted-content include behavior.
- **Provider stream parsing (`src/providers/stream.rs`):** Extend `ProviderEvent` and SSE parsing to recognize reasoning summary deltas/completions separately from `TextDelta`, `ToolCall`, `ResponseItem`, `Usage`, and `Done`.
- **Agent collection (`src/agent/provider_stream.rs`, `src/agent/turn_state.rs`, `src/agent/session_persistence.rs`):** Accumulate, order, and persist reasoning summaries without mixing them into final assistant answer text or provider-visible rendered output.
- **Output contracts and CLI rendering (`src/output.rs`, `src/cli/*`, `src/shell/*`):** Add a user-visible reasoning-summary output event and render it live in plain/rich CLI paths with stable labels and duplicate suppression.
- **Mission Control events/state/rendering (`src/tui/events/*`, `src/tui/state/*`, `src/tui/render/*`):** Deliver summary events through the bounded TUI channel, reduce them into display-only state, render them distinctly, and preserve final reconciliation semantics.
- **Sessions and replay (`src/sessions/*`, `src/context/*`):** Persist readable reasoning summary events for user-visible replay while retaining provider response items/encrypted content only for continuation; keep local-only/render-only state out of provider payloads.
- **Usage accounting (`src/providers/stream.rs`, `src/context/*`, `src/output.rs`, TUI usage state):** Add optional reasoning-token usage parsing from both `/usage` and `/response/usage` and expose it without changing existing input/output/cache fields.
- **Documentation/tests (README, focused module tests, `tests/foundation.rs` if public surface changes):** Document behavior and cover request/parser/output/session/TUI boundaries.
- **Related ADRs:** Existing provider/auth/TUI/session replay ADRs appear sufficient: [ADR-0006](../adr/0006-separate-openai-api-key-and-codex-oauth-transports.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), and [ADR-0023](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md). A new ADR is only needed if implementation changes provider architecture, session replay contracts, or encrypted reasoning storage policy beyond this scoped event/rendering feature.

## UX Notes

- Use concise labels. `Thinking:` is shorter and aligns with PRD-0040, but docs should state that displayed text is provider-authored reasoning summary, not hidden chain-of-thought.
- Reasoning summaries should appear before or between assistant/tool transcript entries according to provider event order. No theatrical animation. Provider says something useful, we show it.
- Long summaries may be wrapped/truncated by existing renderer bounds, but final readable replay must preserve the text that was user-visible during the turn.
- Encrypted reasoning content is continuation cargo, not UI content. If a blob starts with ciphertext, user never sees it. Humanity survives this omission.
- Usage display should make reasoning tokens optional: show the field only when provider reports it, and do not imply zero when unknown.

## Open Questions

- Which exact Codex SSE event names carry summary deltas and completed summary items, and do they differ between current ChatGPT/Codex backend versions?
- Should Mission Control render summaries inline in the transcript only, as assistant activity child rows, or both?
- Should resumed sessions replay reasoning summaries as their original labels or as a compact historical block if multiple summaries arrived in one turn?
- Should reasoning-token usage be shown in existing context usage UI, final turn summaries, or both?
- Does adding visible summary session events require a migration/fallback strategy for older sessions that only persisted provider response items with summary arrays?

## Revision History

- 2026-05-31: Draft created.
- 2026-05-31: Status changed to Active after plan review PASS; implementation authorized for Issue #57.
- 2026-05-31: Status changed to Completed after implementation review PASS; automated verification passed; live Codex/TUI smoke skipped due credential and interactive-terminal constraints; no new ADR created.
