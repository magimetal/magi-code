# Plan: PRD-0059 / ADR-0033 Tokenizer-Backed Live TUI Context Projection

## Objective

Implement live, tokenizer-backed Mission Control context usage projection for OpenAI/Codex models, with estimator fallback, streaming updates, provider-exact reconciliation, and zero-flicker prevention.

## Source Documents

- PRD: `docs/prd/0059-live-tokenizer-backed-tui-context-usage-projection.md`
- ADR: `docs/adr/0033-tokenizer-backed-live-tui-context-projection.md`
- Current surfaces: `Cargo.toml`, `src/context/mod.rs`, `src/agent/mod.rs`, `src/agent/util.rs`, `src/agent/provider_stream.rs`, `src/providers/stream.rs`, `src/output.rs`, `src/tui/state/mod.rs`, `src/tui/state/transcript_state.rs`, `src/tui/render/transcript.rs`, `README.md`

## Assumptions

- Use `tiktoken-rs` as ADR-0033 chosen dependency unless license/build review finds a blocking issue.
- Keep runtime synchronous. Tokenization happens in agent/context helpers, never in Ratatui render functions.
- Keep `Usage` public struct stable if practical; carry provider usage completeness through an internal parsed-usage/event wrapper instead of making missing fields authoritative zero.
- Do not add UI title provenance labels in v1 unless tests or manual UX show current title is misleading. README still changes because behavior is user-visible.

## Ordered Implementation Tasks

### 1. Add explicit context usage provenance to output/state events

**What**
- Add `ContextUsageSource` in `src/output.rs` with variants:
  - `FallbackEstimate`
  - `TokenizerEstimate`
  - `FallbackProjection`
  - `TokenizerProjection`
  - `ProviderExact`
  - `ProviderPartial`
- Extend `OutputEvent::ContextUsage` with:
  - `source: ContextUsageSource`
  - `request_sequence: u64`
- Extend `src/tui/state/transcript_state.rs::ContextUsageState` with same display-only metadata.
- Update all existing `OutputEvent::ContextUsage` matches/constructors in agent tests, output renderers, TUI reducer, and profile harness.

**References**
- `src/output.rs`
- `src/tui/state/transcript_state.rs`
- `src/tui/state/mod.rs`
- `src/profile_harness.rs`
- `src/agent/tests.rs`

**Acceptance criteria**
- TUI state can distinguish fallback estimate, tokenizer estimate/projection, provider exact, and provider partial.
- Context usage provenance is display/runtime metadata only; no JSONL/session/provider payload shape gains these fields.

**Guardrails**
- Do not serialize `ContextUsageState`.
- Do not add public crate exports for provenance unless a test proves external need.
- Do not change plain/print output behavior; classic renderers may continue ignoring `ContextUsage`.

**Verification**
- `cargo test context_usage`
- `cargo check`

### 2. Add tokenizer-backed context projection helper

**What**
- Add `src/context/tokenizer.rs` or focused section in `src/context/mod.rs`.
- Add small projection types:
  - `ContextTokenCount { tokens: usize, source: ContextUsageSource }`
  - helper converts estimate source into projection source for streamed assistant output.
- Add APIs:
  - `project_provider_request_input_tokens(provider_id: &str, request: &ProviderRequest) -> ContextTokenCount`
  - `project_text_tokens(provider_id: &str, model: &str, text: &str) -> ContextTokenCount`
  - keep existing `estimate_provider_request_input_tokens(request)` as fallback wrapper for callers that only need conservative budget behavior.
- Gate tokenizer use to `openai-codex` first and OpenAI-family model mappings supported by `tiktoken-rs`; custom/unknown providers fall back to current `chars/4` estimator.
- Count each `ProviderConversationItem` with same material boundaries as current estimator:
  - `Message`: role/content with small per-message overhead matching existing `+4`
  - `ResponseItem`: JSON string plus overhead
  - `ToolResult`: call id, tool name, output plus overhead
  - `LegacyReplayNote`: event type/content plus overhead

**References**
- `Cargo.toml`
- `src/context/mod.rs`
- `src/agent/util.rs`
- `src/providers/request.rs`
- `src/providers/mod.rs`

**Acceptance criteria**
- OpenAI/Codex-supported models use tokenizer-backed counting.
- Unsupported providers/models use old estimator without panicking or blocking requests.
- Existing context budget checks still work for all providers.

**Guardrails**
- Add only one tokenizer dependency.
- No network calls, async runtime, tokenizer downloads, or durable tokenizer cache.
- Preserve current fallback estimator exactly for unsupported paths.

**Verification**
- Add tests named like:
  - `context_tokenizer_openai_codex_model_uses_tiktoken`
  - `context_tokenizer_unknown_provider_uses_fallback_estimate`
  - `context_tokenizer_counts_request_item_variants_without_panic`
- Run: `cargo test context_tokenizer`

### 3. Route pre-request estimates through tokenizer projection

**What**
- Replace `estimate_provider_request_input_tokens(&request)` calls in `src/agent/mod.rs` pre-request `ContextUsage` emission with `project_provider_request_input_tokens(&self.provider_id, &request)`.
- Update `ensure_request_context_fits()` and `record_context_cache()` to use tokenizer projection when provider/model supported, fallback otherwise.
- Update `src/compaction.rs` context-budget check to pass selected provider id/model into same projection helper, or keep fallback only if provider id is not safely available.

**References**
- `src/agent/mod.rs` lines around request assembly/context emission/context fit/cache write
- `src/compaction.rs`
- `src/agent/util.rs`
- `src/context/mod.rs`

**Acceptance criteria**
- Pre-request Mission Control count uses tokenizer where supported.
- Context-budget enforcement uses same selected count path as display where safe.
- Context cache `token_estimate` records tokenizer count for supported provider/model and fallback count otherwise.

**Guardrails**
- Do not change provider request payloads or replay content.
- Do not change `/compact` semantics beyond count accuracy.
- Keep old helper available where migration risk is higher than value.

**Verification**
- Update/add tests named like:
  - `context_usage_estimate_emits_before_first_provider_response_with_source_and_budget_max`
  - `context_budget_check_uses_tokenizer_projection_for_codex_model`
- Run: `cargo test context_usage_estimate`
- Run: `cargo test context_budget`

### 4. Preserve provider usage completeness instead of defaulting missing input to exact zero

**What**
- In `src/providers/stream.rs`, change `parse_usage()` to return internal parsed usage metadata, e.g. `ParsedUsage { usage: Usage, input_tokens: Option<u64>, reasoning_tokens: Option<u64> }`.
- Keep `Usage` fields populated for existing accounting compatibility, but mark missing `input_tokens`/`prompt_tokens` as `None` in parsed metadata.
- Treat explicit JSON `0` as `Some(0)`, not missing.
- Change `ProviderEvent::Usage(...)` to carry parsed usage metadata internally.
- In `src/agent/provider_stream.rs`, emit `OutputEvent::ContextUsage` with `ProviderExact` only when `input_tokens` is `Some(_)`; emit `ProviderPartial` only when useful metadata such as `reasoning_tokens` is present and input is missing.

**References**
- `src/providers/stream.rs::parse_usage`
- `src/providers/stream.rs` tests around prompt cache/reasoning usage
- `src/agent/provider_stream.rs`
- `src/context/mod.rs::usage_input_tokens`

**Acceptance criteria**
- Missing provider input fields are unknown, not exact zero.
- Explicit zero remains representable.
- Valid provider usage replaces projected values and remains authoritative.
- Reasoning tokens remain optional and appear only when provider reports them.

**Guardrails**
- Do not drop `output.usage`; preserve `AgentRunOutput.usage` behavior for valid provider usage payloads.
- Do not infer reasoning tokens as zero when missing.
- Do not broaden provider parser beyond current Responses/Chat Completions shapes.

**Verification**
- Add/update tests named like:
  - `parse_usage_missing_input_tokens_is_partial_not_exact`
  - `parse_usage_explicit_zero_input_tokens_is_known`
  - `prompt_cache_usage_parser_reads_response_and_chat_cached_tokens`
  - `provider_reasoning_tokens_reach_output_usage_event`
- Run: `cargo test parse_usage`
- Run: `cargo test provider_reasoning_tokens_reach_output_usage_event`

### 5. Emit bounded live streaming projection updates

**What**
- Add a small `ContextProjectionTracker` in `src/agent/provider_stream.rs` or agent util module.
- Initialize tracker from pre-request projection plus `provider_id`, `model`, `request_sequence`, and `max_tokens`.
- On `ProviderEvent::TextDelta`, append delta to current assistant segment and periodically re-count accumulated assistant text with `project_text_tokens()`.
- Emit `OutputEvent::ContextUsage` with `TokenizerProjection` or `FallbackProjection` when projected count changes meaningfully.
- Use concrete coalescing rule: recount after at least 512 new assistant bytes since last recount; emit only when projected count differs from last emitted by at least 16 tokens, plus force one final projection before `ToolCall`/`Done` if count changed.
- Keep `AssistantDelta` ordering readable: assistant delta event first, projection event second for same provider delta.

**References**
- `src/agent/provider_stream.rs`
- `src/agent/mod.rs` provider collector construction
- `src/agent/turn_state.rs`
- `src/output.rs`

**Acceptance criteria**
- During streaming, Mission Control context usage increases before final provider usage arrives.
- Projection updates are bounded and do not flood TUI channel.
- Tool continuation requests still emit their own pre-request context usage.

**Guardrails**
- Do not tokenize in render path.
- Do not emit usage updates for every tiny delta.
- Do not alter provider event order, tool-call continuation order, duplicate tool-call suppression, or assistant chunk persistence.

**Verification**
- Add/update tests named like:
  - `streaming_context_usage_projection_updates_during_assistant_delta`
  - `streaming_context_usage_projection_is_coalesced_for_small_deltas`
  - `context_usage_emits_again_before_tool_continuation_request_with_next_sequence`
- Run: `cargo test streaming_context_usage_projection`
- Run: `cargo test context_usage_emits_again_before_tool_continuation_request`

### 6. Merge TUI context usage by request sequence, source strength, and zero-safety

**What**
- Replace `pending_tool_result_context_usage` with general merge logic in `MissionControlState::update_context_usage_from_event()`.
- Store `request_sequence` and `source` in `ContextUsageState`.
- Merge policy:
  - Newer `request_sequence` accepts nonzero estimates/projections even if previous sequence was exact.
  - Same sequence: `ProviderExact` > tokenizer projection/estimate > fallback projection/estimate > `ProviderPartial`.
  - `ProviderPartial` may update `reasoning_tokens` but must not replace known nonzero `current_tokens` with zero.
  - Missing/partial/zero non-exact updates never overwrite known nonzero counts.
  - Reasoning tokens carry forward only until a newer exact/partial provider event reports a value; missing remains `None`.
- Remove `pending_tool_result_context_usage` field after tests cover generic zero prevention.

**References**
- `src/tui/state/mod.rs`
- `src/tui/state/transcript_state.rs`
- `src/tui/render/transcript.rs`

**Acceptance criteria**
- Zero flicker is prevented generally, not only after tool results.
- Provider exact usage wins for same request.
- New request/tool continuation can update display after older exact usage.
- Reasoning-token display remains optional.

**Guardrails**
- No session serialization of TUI state.
- No render-side tokenization or request inspection.
- Keep `MissionControlState` display-only.

**Verification**
- Add/update tests named like:
  - `context_usage_exact_provider_replaces_tokenizer_projection`
  - `context_usage_partial_zero_preserves_known_nonzero_count`
  - `context_usage_fallback_same_sequence_does_not_replace_exact`
  - `context_usage_new_sequence_estimate_can_replace_previous_exact`
  - `context_usage_reasoning_tokens_remain_optional`
- Run: `cargo test context_usage_partial_zero`
- Run: `cargo test context_usage_exact_provider`

### 7. Keep transcript title stable; update docs only if label remains unchanged

**What**
- Keep `src/tui/render/transcript.rs::context_usage_title()` format as `🗄️Context <percent>%/<limit>` unless implementation reveals label ambiguity.
- If a provenance label is added, update title tests and README with exact label semantics.
- If no label is added, update README to state:
  - Mission Control context usage is live/projected during streaming.
  - OpenAI/Codex-supported models use tokenizer-backed projection.
  - Unsupported providers/models use estimates.
  - Provider-reported usage wins when available.

**References**
- `src/tui/render/transcript.rs`
- `README.md`
- optionally `docs/features/mission-control-tui.md` only if existing text becomes stale

**Acceptance criteria**
- Normal, narrow, and scrollback transcript title behavior remains stable.
- README documents user-visible live/projected behavior.

**Guardrails**
- Do not move computation into renderer.
- Do not redesign title layout.
- Do not add docs beyond stale/user-visible behavior.

**Verification**
- Update/add tests named like:
  - `context_usage_title_uses_icon_labels_and_compact_limit`
  - `context_usage_title_does_not_show_thinking_when_unknown`
  - `transcript_title_combines_context_and_scrollback_on_narrow_width`
- Run: `cargo test context_usage_title`
- Run: `cargo test transcript_title`

### 8. Final verification and manual smoke

**What**
- Run focused tests first, then broad checks.
- Perform a real-TTY Mission Control smoke with Codex credentials if available.
- Perform custom/unknown-provider smoke if a harmless local test provider path exists; otherwise document as unverified.

**References**
- `Cargo.toml`
- `src/context/mod.rs`
- `src/agent/mod.rs`
- `src/agent/provider_stream.rs`
- `src/providers/stream.rs`
- `src/tui/state/mod.rs`
- `src/tui/render/transcript.rs`
- `README.md`

**Acceptance criteria**
- All automated acceptance coverage passes.
- Manual TUI confirms context starts nonzero, updates during streaming, and does not drop to `0` after tool-result continuation or partial provider usage.

**Guardrails**
- Do not require live credentials for default CI/test verification.
- Do not commit secrets, raw OAuth tokens, bearer headers, or provider payloads.
- Do not increase TUI channel capacity or change critical/preview event loss semantics.

**Verification commands**

```bash
cargo fmt --check
cargo check
cargo test context_tokenizer
cargo test parse_usage
cargo test context_usage_estimate
cargo test streaming_context_usage_projection
cargo test context_usage_partial_zero
cargo test context_usage_exact_provider
cargo test context_usage_title
cargo test transcript_title
cargo test
```

Manual, when credentials/TTY exist:

```bash
cargo run --bin magi-code -- --tui
```

Prompt scenarios:
- Long assistant response with no tools: title count increases during streaming.
- Tool-using prompt: title does not drop to `0` after tool result or continuation.
- Unknown/custom provider/model: fallback estimate displays; provider exact replaces only when valid usage includes input tokens.

## Acceptance Mapping

- Tokenizer-backed OpenAI/Codex count: Tasks 2, 3.
- Fallback for unsupported providers/models: Tasks 2, 3.
- Pre-request count accuracy: Task 3.
- Live streaming updates: Task 5.
- Bounded update rate: Task 5.
- Provider exact wins: Tasks 4, 6.
- Missing usage fields do not zero display: Tasks 4, 6.
- Replace narrow tool-result zero guard: Task 6.
- Reasoning tokens optional: Tasks 4, 6, 7.
- Stable title rendering: Task 7.
- No display state serialization/provider leakage: Tasks 1, 6.
- README update: Task 7.
- Automated coverage: Tasks 2-7.
- Manual TTY verification: Task 8.

## Risks / Unknowns

- `tiktoken-rs` exact API/version may require minor naming adjustment (`bpe_for_model` preferred over deprecated `get_bpe_from_model`). Verify before coding.
- Provider server accounting may differ from local request material framing; provider exact remains final authority.
- `Usage` is public through `src/lib.rs`; avoid changing public field shape unless implementation proves necessary.
- Coalescing thresholds may need tuning after manual TUI smoke; start with 512 bytes recount / 16 tokens emit to avoid render churn.

## Self-Review Checklist

- Plan stays surgical: one dependency, one context helper, event provenance, parser completeness, bounded projection, TUI merge, README/tests.
- No production code edits included here.
- No render-path tokenization.
- No provider/session/tool payload changes.
- Verification covers provider parser, agent context usage, TUI state, transcript render, and full cargo checks.
