# PRD-0059: Live Tokenizer-Backed TUI Context Usage Projection

- **Status:** Completed
- **Date:** 2026-06-01
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [PRD-0041](0041-full-structured-conversation-history-replay.md), [PRD-0056](0056-expose-codex-reasoning-summaries-and-thinking-usage-by-default.md), [ADR-0004](../adr/0004-use-token-aware-context-and-local-caching.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0023](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md), [ADR-0032](../adr/0032-display-only-derived-transcript-cards.md), [ADR-0033](../adr/0033-tokenizer-backed-live-tui-context-projection.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control shows context usage in the transcript title, but the current value is a coarse pre-request estimate until provider usage arrives. During long streaming responses, users cannot see context growth as assistant output arrives, and provider usage events with missing token fields can briefly overwrite a useful nonzero count with `0`, producing bogus context flicker after tool results or partial usage payloads.

Users need the TUI context counter to be more trustworthy while a turn is running: tokenizer-backed where supported, live during assistant streaming, resistant to bogus zero updates, and reconciled to exact provider usage when the provider reports valid usage. The first supported tokenizer target should be OpenAI/Codex because that is the primary provider surface for this app; unsupported providers must keep the existing estimator fallback rather than block requests or invent broad tokenizer support.

## User Stories

- As a Mission Control user running a long Codex turn, I want the context counter to update while text streams so that I can see context pressure before the turn ends.
- As a Mission Control user in tool-heavy sessions, I want context usage to avoid dropping to `0` when provider usage is incomplete so that the title remains stable and credible.
- As a user near the context limit, I want counts based on a real tokenizer for supported OpenAI/Codex models so that warnings and displayed usage are closer to provider reality.
- As a user on a custom or unsupported provider, I want magi-code to keep working with the existing fallback estimate so that tokenizer gaps do not break normal runs.
- As a maintainer, I want exact provider usage to remain authoritative when present so that local projection never fights final usage data.

## Scope

### In Scope

- Add tokenizer-backed input/context counting for OpenAI/Codex-supported models used by Mission Control context display and request-budget projection.
- Keep the current text/heuristic estimator as fallback when a provider/model tokenizer is unavailable, unsupported, or disabled by implementation constraints.
- Project context usage live during provider streaming by combining the request input count with streamed assistant output deltas using the supported tokenizer path where available.
- Update Mission Control `context_usage` during streaming so `src/tui/render/transcript.rs` shows changing context pressure in the transcript title before final provider usage arrives.
- Preserve exact provider-reported usage as source of truth when usage includes valid input token data.
- Ignore or sanitize usage updates that would replace a known nonzero context count with `0` because required usage fields were missing or malformed.
- Fix provider usage parsing behavior so missing usage fields are represented as unknown or ignored for display/projection decisions instead of silently becoming authoritative zero values.
- Preserve reasoning-token display behavior from PRD-0056 when provider reports `reasoning_tokens`; do not imply reasoning tokens are zero when unknown.
- Add focused automated tests for tokenizer selection/fallback, streaming projection updates, provider usage reconciliation, zero-flicker prevention, and TUI title/state behavior.
- Update README/help documentation when implementation ships because this is user-visible Mission Control behavior.

### Out of Scope

- Broad multi-provider tokenizer support beyond OpenAI/Codex first pass.
- Changing provider request payload semantics, tool continuation ordering, session replay records, or provider-visible conversation content.
- Persisting projected context usage, live token deltas, tokenizer internals, or TUI title state into JSONL sessions.
- Replacing exact provider usage with local estimates when valid provider usage is available.
- Adding user-facing tokenizer configuration, tokenizer downloads, or model-specific manual mapping UI in v1.
- Changing `/compact`, hard over-window failure policy, prompt-cache keys, or context-cache serialization unless implementation proves a direct requirement.
- Changing classic shell or `--print` output except where existing shared usage events already render usage.

## Acceptance Criteria

- [x] OpenAI/Codex-supported models use tokenizer-backed counting for Mission Control context usage projection.
- [x] Unsupported providers/models continue using the existing estimator fallback without blocking provider requests.
- [x] Pre-request context usage emitted from `src/agent/mod.rs` is at least as accurate as the selected tokenizer/fallback path can provide.
- [x] During assistant text streaming, Mission Control context usage increases as streamed output accumulates instead of staying static until turn completion.
- [x] Streaming projection updates are bounded and do not flood the TUI channel or cause visible render churn beyond meaningful count changes.
- [x] Valid provider usage events from `src/agent/provider_stream.rs` replace projected values and remain the final source of truth for input/reasoning usage display.
- [x] Provider usage payloads missing input/prompt token fields do not overwrite a known nonzero context count with `0`.
- [x] The existing `pending_tool_result_context_usage` guard is replaced or tightened so zero flicker is prevented generally, not only immediately after tool results.
- [x] Reasoning-token display remains optional and only appears when provider usage reports it.
- [x] Context title rendering in `src/tui/render/transcript.rs` remains stable for normal, narrow, and scrollback transcript states.
- [x] No projected context usage, tokenizer state, or display-only count metadata is serialized into session JSONL or sent to providers/tools/hooks/subagents.
- [x] README documents that Mission Control context usage is live/projected during streaming, exact provider usage wins when present, and unsupported tokenizers fall back to estimates.
- [x] Automated tests cover tokenizer-backed count selection, fallback estimator behavior, streaming projection updates, provider exact-usage reconciliation, missing-usage-field zero prevention, and TUI state/title rendering.
- [ ] Manual real-TTY verification confirms `magi-code --tui` shows stable live context usage through a streaming assistant response and through a tool-result continuation without dropping to `0`.

## Technical Surface

- **Agent usage emission (`src/agent/mod.rs`, `src/agent/util.rs`):** Replace or augment `estimate_provider_request_input_tokens` for supported OpenAI/Codex models with tokenizer-backed counting while preserving fallback estimator behavior and existing context-budget enforcement semantics.
- **Provider stream collection (`src/agent/provider_stream.rs`):** Emit live projected context usage during assistant deltas and reconcile with valid provider `Usage` events. Provider exact usage remains authoritative.
- **Provider usage parsing (`src/providers/stream.rs`):** Stop treating missing token fields as authoritative zeros for display decisions. Preserve valid Responses and Chat Completions usage parsing, including optional reasoning tokens.
- **Context helpers (`src/context/`):** Keep tokenizer/model counting helpers near existing context budget and estimation logic if implementation needs shared access. Do not change structured replay semantics.
- **TUI state reducer (`src/tui/state/mod.rs`, `src/tui/state/transcript_state.rs`):** Store enough display-only metadata to distinguish projected/fallback/exact usage if needed, prevent stale zero overwrites, and keep reasoning-token carry-forward correct.
- **TUI transcript title (`src/tui/render/transcript.rs`):** Continue rendering concise context percent/limit in the transcript title; no layout redesign required.
- **Dependencies (`Cargo.toml`):** Implementation may add one tokenizer dependency only if license, footprint, and offline/runtime behavior fit the CLI. Do not add broad provider-tokenizer dependency stacks for v1.
- **Documentation/tests (`README.md`, focused Rust tests):** Document the user-visible live counter and add reducer/provider/parser/tokenizer tests. README and tests are required when implementation ships.
- **Related ADRs:** [ADR-0004](../adr/0004-use-token-aware-context-and-local-caching.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0023](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md), [ADR-0032](../adr/0032-display-only-derived-transcript-cards.md), and [ADR-0033](../adr/0033-tokenizer-backed-live-tui-context-projection.md).

## UX Notes

- Context display should remain compact: keep the existing `🗄️Context <percent>%/<limit>` shape unless implementation reveals a direct readability issue.
- Local projection is useful telemetry, not final accounting. If provider exact usage arrives, the display should settle on that value without a dramatic jump to impossible zero. Suspense minimized. Oxygen conserved.
- Unknown is not zero. If usage data is missing, preserve the best known nonzero value or current projection rather than communicating false precision.
- Fallback estimates should not be labeled as exact. Documentation can say unsupported models use estimates while OpenAI/Codex-supported models use tokenizer-backed projection.
- Live updates should feel steady, not noisy. Coalesce tiny deltas or only emit when token count changes enough to matter.

## Completion Evidence

- Final implementation review passed for PRD-0059 scope.
- Delivered tokenizer-backed context estimates with `tiktoken-rs` for supported OpenAI/Codex models, with estimator fallback for unsupported providers/models.
- Delivered context usage source/request sequencing, pre-request projection, live assistant streaming projection, and prompt-run reset behavior for Mission Control.
- Preserved provider usage authority: valid provider usage replaces projected values, partial usage remains non-authoritative, missing input/prompt fields do not zero the display, and reasoning usage remains optional.
- Hardened TUI state merge behavior so zero/partial updates do not overwrite stronger nonzero context usage.
- Updated README/Mission Control documentation for live projected usage, exact provider reconciliation, and fallback estimates.
- Verification recorded by implementer/reviewer: `cargo fmt --check`; `cargo check`; focused `context_usage` tests; full `cargo test`; `cargo clippy -- -D warnings`.
- Manual real-TTY verification gap: no new real-terminal smoke was run during this documentation closeout; automated TUI state/render coverage and execution-review PASS are the closure evidence.

## Resolved / Deferred Questions

- `tiktoken-rs` was selected for OpenAI/Codex tokenizer-backed estimates, with fallback estimation retained for unsupported models/providers.
- The TUI title does not need a new projected/exact label in v1; README/Mission Control documentation explains projected usage, exact provider reconciliation, and fallback behavior.
- Live projection updates are constrained by source/request sequencing and meaningful context usage changes rather than persisting tokenizer internals or TUI-only state.

## Revision History

- 2026-06-01: Marked Completed after implementation review PASS; delivered `tiktoken-rs` OpenAI/Codex tokenizer-backed estimates, fallback projection, live streaming context updates, provider-exact reconciliation, partial-usage zero-safety, docs, and focused/full verification.
- 2026-06-01: Activated after approved implementation plan and accepted ADR-0033; scope committed for implementation.
- 2026-06-01: Draft created for live tokenizer-backed Mission Control context usage projection with provider-exact reconciliation, fallback estimation, and zero-flicker prevention.
