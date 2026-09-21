# ADR-0033: Tokenizer-Backed Live TUI Context Projection

- **Status:** Accepted
- **Date:** 2026-06-01
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0059](../prd/0059-live-tokenizer-backed-tui-context-usage-projection.md); [ADR-0004](0004-use-token-aware-context-and-local-caching.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0032](0032-display-only-derived-transcript-cards.md); [`Cargo.toml`](../../Cargo.toml); [`src/context/mod.rs`](../../src/context/mod.rs); [`src/agent/mod.rs`](../../src/agent/mod.rs); [`src/agent/provider_stream.rs`](../../src/agent/provider_stream.rs); [`src/providers/stream.rs`](../../src/providers/stream.rs); [`src/tui/state/mod.rs`](../../src/tui/state/mod.rs); [`src/tui/render/transcript.rs`](../../src/tui/render/transcript.rs)
- **Supersedes:** None

## Context

Mission Control renders context usage in the transcript title from `OutputEvent::ContextUsage`. The current pipeline has two different sources:

- `src/agent/mod.rs` emits a pre-request estimate from `estimate_provider_request_input_tokens()` before each provider call.
- `src/agent/provider_stream.rs` emits provider usage when `ProviderEvent::Usage` arrives.
- `src/tui/state/mod.rs` stores one `context_usage` value and contains a narrow guard for a zero-count event after tool results.
- `src/tui/render/transcript.rs` only renders the title percentage, but it should not compute tokens.
- `src/providers/stream.rs::parse_usage()` currently defaults missing provider usage fields to `0`, which can make partial usage payloads appear exact and can incorrectly zero the TUI count.

The result is a context indicator that is useful but rough: it starts as a character-count estimate, may update only when provider usage arrives, does not clearly identify whether a value is estimated or exact, and can regress to zero if usage parsing treats absent fields as real zero values.

This change crosses the ADR threshold because it adds or chooses an external tokenizer dependency and changes the runtime contract for context usage events shown in the live TUI. It refines ADR-0004's deferred tokenizer choice and must preserve ADR-0007/ADR-0032 boundaries: Mission Control displays projected state; provider/session semantics remain source-of-truth and no tokenization belongs in Ratatui rendering.

## Decision Drivers

- Increase context-count accuracy for OpenAI/Codex requests before provider response completion.
- Keep Mission Control context usage live during streaming and tool loops, not only after final provider usage.
- Prevent missing provider usage fields from overwriting a known non-zero projection with `0`.
- Preserve provider exact usage as authoritative when available.
- Keep tokenization out of `src/tui/render/**`; rendering consumes display state only.
- Keep dependency footprint appropriate for a Rust 2024 synchronous CLI/TUI with no async runtime added for token counting.
- Support fallback estimates for unknown providers/models or tokenizer failures.
- Make usage provenance explicit enough for state tests and future UI labels.

## Options Considered

### Option A: Keep character-count estimator only

- Pros: No new dependency; no tokenizer load/caching behavior; current implementation path already exists in `src/context/mod.rs` and `src/agent/util`.
- Cons: Accuracy remains weak for code, Unicode, tool JSON, and provider response items; TUI still cannot distinguish rough estimates from exact provider usage; zero-regression risk remains in usage parsing/state merging.

### Option B: Use `tiktoken-rs` / tiktoken-compatible OpenAI BPE for OpenAI and Codex, with estimator fallback

- Pros: OpenAI-focused Rust crate; supports `o200k_base`, `cl100k_base`, and `codex-*` model mapping; provides singleton/cached tokenizer APIs for repeated calls; fits current OpenAI/Codex provider boundary; avoids pulling broader HuggingFace machinery into the default binary; can keep sync/blocking runtime unchanged.
- Cons: Still OpenAI-family specific; message/response-item accounting must be wrapped locally because provider request shapes are not plain text; model alias drift must fall back cleanly until mapped.

### Option C: Use lower-level `tiktoken` primitives directly

- Pros: More direct control over BPE loading and encoding; thinner abstraction if only raw text tokenization is needed.
- Cons: More local code needed for model-to-encoding mapping, singleton caching, and chat/request helpers; higher chance of getting OpenAI/Codex message accounting wrong; less ergonomic than `tiktoken-rs` for this repo's request-level projection.

### Option D: Use HuggingFace `tokenizers`

- Pros: Broad model-family support; useful if custom providers need arbitrary `tokenizer.json` assets later.
- Cons: Heavier dependency and asset-management story; not OpenAI/Codex-first; does not solve provider-specific message framing without local policy; unnecessary for current Mission Control target.

### Option E: Trust only provider-reported usage

- Pros: Exact when providers send complete usage; no local tokenizer dependency.
- Cons: Not live before usage arrives; many stream events omit usage; partial payloads can still be misread; TUI remains blank/stale during the part of the turn where context pressure matters most.

## Decision

Chosen: **Use `tiktoken-rs` / tiktoken-compatible OpenAI BPE for OpenAI and Codex live projections, with a conservative estimator fallback and provenance-aware context usage state**.

The implementation should add a context-token projection boundary outside the renderer, likely under `src/context/`, that can count `ProviderRequest` input material with model-aware tokenizers for OpenAI/Codex models. It should use `tiktoken-rs` APIs or equivalent tiktoken-compatible encodings as the first implementation choice because current provider traffic is OpenAI/Codex shaped and `tiktoken-rs` documents `o200k_base` for `codex-*`, GPT-4.1/4o/o-series families and cached singleton usage for repeated tokenization.

The projection must produce provenance, not just numbers. At minimum the state machine needs to distinguish:

- tokenizer-backed estimate for current request input;
- conservative fallback estimate when tokenizer/model support is unavailable;
- provider-reported exact usage when complete usage arrives;
- partial or absent provider usage that must not overwrite stronger prior data with zero.

Provider exact usage wins over local projection when present and semantically complete. Missing fields in provider usage are unknown, not `0`, unless the provider explicitly sends zero. `src/providers/stream.rs::parse_usage()` or the event layer must preserve that distinction so Mission Control does not zero out context usage during tool loops or incomplete usage events.

Mission Control may update context usage during streaming as request material grows across tool continuations, assistant deltas, and provider response items. Those updates should be emitted from agent/context state (`src/agent/mod.rs`, `src/agent/provider_stream.rs`, or a small context projection helper), then reduced in `src/tui/state/mod.rs`. `src/tui/render/transcript.rs` remains presentation-only: it formats the already-computed value and optional provenance label, but it never tokenizes or inspects provider requests.

For non-OpenAI custom providers, unknown model aliases, tokenizer load failure, or unsupported request items, the system must keep the current conservative estimator as fallback. Fallback values should be marked as estimated so exact provider usage can replace them later without ambiguity.

## Consequences

- **Positive:** Mission Control context usage becomes closer to provider accounting before the request completes, especially for code, JSON tool traffic, Unicode, and large replay material.
- **Positive:** The TUI can stay live during streaming/tool continuation because the agent can emit projection updates each time a provider request is assembled.
- **Positive:** Exact provider usage remains authoritative while partial/missing provider fields no longer erase known non-zero projections.
- **Positive:** Tokenization logic stays testable in `src/context/` or agent helpers instead of being mixed into Ratatui drawing code.
- **Positive:** The decision resolves ADR-0004's deferred tokenizer-library choice for the OpenAI/Codex path without blocking future HuggingFace support for non-OpenAI providers.
- **Negative:** Adds an external tokenizer dependency and its transitive dependency/build footprint.
- **Negative:** Local projection can still differ from final provider usage because provider message framing, hidden system/tool overhead, caching, and server-side accounting may change.
- **Negative:** Usage state becomes more complex because source/provenance ordering matters.
- **Follow-on constraints:** Do not run tokenization in `src/tui/render/**` or Ratatui draw functions.
- **Follow-on constraints:** Do not let fallback estimates or partial provider usage overwrite exact provider usage.
- **Follow-on constraints:** Do not treat missing provider usage fields as zero. Preserve unknown/missing separately from explicit zero.
- **Follow-on constraints:** Do not add broad HuggingFace tokenizer support unless a concrete non-OpenAI provider path requires it.

## Implementation Impact

- **Dependency (`Cargo.toml`):** Add `tiktoken-rs` or the selected tiktoken-compatible crate with default features reviewed for binary/runtime impact. Avoid introducing async-only dependencies or network work in the token-count hot path.
- **Context projection (`src/context/mod.rs` or new `src/context/tokenizer.rs`):** Add a model-aware tokenizer projection API for `ProviderRequest` / `ProviderConversationItem` input. Cache tokenizer instances through crate APIs or local `OnceLock` wrappers. Preserve the existing `estimate_text_tokens()` fallback.
- **Usage provenance (`src/output.rs`, `src/tui/state/transcript_state.rs`, `src/tui/state/mod.rs`):** Extend context usage state/events enough to record source/provenance and exact-vs-estimated ordering. Keep this display/runtime metadata out of session JSONL unless a later implementation proves it is needed for semantic replay.
- **Agent emission (`src/agent/mod.rs`):** Emit tokenizer-backed live projection after each provider request is assembled and before streaming starts. Re-emit on tool continuations when request material changes.
- **Provider usage (`src/agent/provider_stream.rs`, `src/providers/stream.rs`):** Parse provider usage without defaulting missing fields to zero, and only promote provider values to exact context usage when input tokens are actually present. Keep reasoning token display sourced from provider usage when available.
- **TUI reducer (`src/tui/state/mod.rs`):** Merge context usage by provenance strength: exact provider usage > tokenizer estimate > fallback estimate, with newer estimates allowed to replace older estimates for new requests. Remove ad hoc zero-preservation once usage parsing/source ordering makes it unnecessary.
- **TUI renderer (`src/tui/render/transcript.rs`):** Continue rendering title text from state only. Optional source labels such as `est` or `exact` are allowed, but no tokenization or request inspection is allowed in render code.
- **Tests:** Add focused tests around tokenizer selection, fallback behavior, provider usage parsing, provenance ordering, live update emission, and render-path isolation.
- **Docs:** If user-visible title labels or settings change, update README/config docs in the implementation change. This ADR alone changes only governance documentation.

## Verification

- **Automated:** Add context tokenizer tests proving OpenAI/Codex model aliases choose `o200k_base`/expected tiktoken encodings and unknown models fall back to `estimate_text_tokens()` without panicking.
- **Automated:** Add provider usage parser tests proving missing `input_tokens`/`prompt_tokens` is unknown and does not emit an exact zero; explicit `0` remains representable if sent by the provider.
- **Automated:** Add TUI state tests proving exact provider usage replaces tokenizer/fallback estimates, fallback estimates do not replace exact usage, and partial provider usage does not zero a non-zero value.
- **Automated:** Add agent tests proving `OutputEvent::ContextUsage` is emitted before streaming and again for tool continuations with tokenizer/fallback provenance.
- **Automated:** Add render tests or code-level assertions proving `src/tui/render/transcript.rs` formats state only and does not depend on tokenizer APIs.
- **Manual:** Run Mission Control with a large prompt, streaming assistant output, successful tool continuation, and provider usage completion. Confirm context title starts non-zero, updates during the turn, and does not drop to zero after tool results or partial usage events.
- **Manual:** Run a custom provider/unknown model path and confirm fallback estimate displays until provider exact usage arrives.

## Notes

`tiktoken-rs` is the initial recommended dependency because the current high-value path is OpenAI/Codex request accounting. HuggingFace `tokenizers`, `miktik`, `riptoken`, `tiktokenx`, or other high-performance tokenizer crates can be reconsidered later if custom provider support needs arbitrary tokenizer assets or benchmarks show a concrete issue in this CLI workload.

Practical invariant: tokenizers project flight fuel; provider usage is the fuel gauge after burn; renderer is only the dashboard. Dashboards that refine fuel by painting faster are how missions become debris fields.

## Status History

- 2026-06-01: Related PRD-0059 cross-link recorded during PRD completion closeout.
- 2026-06-01: Accepted
