# Plan: GitHub Issue #21 OpenAI-Compatible Provider Regressions

## Objective
Fix issue #21: OpenAI-compatible/custom providers must preserve streamed tool-call ordering, avoid premature assistant/subagent completion around tool-call turns, and use `models.dev` metadata safely for context and reasoning capability without conflating output-token limits with context windows.

## Issue Summary
- **Issue:** #21, "Regressions with OpenAI-compatible models: subagent tool-call ordering and models.dev metadata handling"
- **URL:** https://github.com/magimetal/magi-code/issues/21
- **State / labels:** Open, `bug`
- **Problem A:** Chat-completions-style streamed tool calls can be emitted in the wrong order because pending calls are stored in `BTreeMap` key order; mixed assistant text/tool-call turns can also make assistant/subagent output appear complete before related tools finish.
- **Problem B:** Custom/OpenAI-compatible model catalogs do not get reliable `models.dev` context/reasoning metadata; current enrichment writes `limit.output` into `max_context_window`, so output-token limits can become context-budget fallbacks.

## Current Branch / Repo Status
- **Observed command:** `pwd && git branch --show-current && git status --short --branch`
- **Observed result:** working directory is `/Users/magimetal/Dev/magi-code`; branch is `main`; working tree has untracked plan file `docs/plans/issue-21-openai-compatible-provider-regressions.md`.
- **Constraint:** Stay on `main`. Do not create/switch branches. Do not commit, push, or open PR unless later dispatch explicitly requests it.

## Scope
- Bugfix only; no PRD/ADR required unless implementation adds broader product scope beyond documented custom-provider config.
- Runtime stays blocking/synchronous.
- No provider credential fallback changes, no secret logging, no cwd/root/tool/subagent safety widening.
- Keep changes focused to streamed provider parsing/order, agent/subagent output sequencing, model catalog metadata, custom-provider metadata mapping, and reasoning serialization.

## Revision Decisions From Review
1. **Assistant/subagent sequencing:** implement a completion-only sequencing fix. Keep live `AssistantDelta` streaming for text visibility, including mixed text/tool turns, but delay `OutputEvent::AssistantComplete` and subagent assistant `ActivityEvent::Finished` until after tool lifecycle completes. Do **not** suppress or buffer assistant deltas in this issue. Tests must assert actual `ActivityEvent` order: assistant `Started`/`Delta` may occur before tools because `SubagentActivitySink` starts on first `AssistantDelta`; assistant `Finished` must occur after child tool final preview/finish and after child run completion.
2. **`models.dev` custom-provider mapping:** add explicit optional non-secret `models_dev_provider` to `CustomProviderConfig`. Enrich custom entries only when this exact namespace exists in `models.dev` and contains the model id. Absent/unknown mapping remains conservative: no enrichment, no guessed reasoning, no context fallback from output limits.
3. **Stream ordering tie-break:** sort pending streamed tool calls by provider `index` when present, then first-seen sequence. If duplicate provider indexes appear, preserve deterministic first-seen order for that duplicate-index group and keep existing duplicate id/name conflict checks.
4. **Final verification:** run `cargo clippy -- -D warnings` unconditionally in implementation verification, not only when Rust surface “seems large enough”.

## Observed Evidence
- `src/providers/stream.rs` uses `BTreeMap<String, PendingToolCall>` and `complete_pending_chat_tool_calls()` iterates `values_mut()`, so emitted pending calls follow key sort order, not provider index or first-seen order.
- `src/providers/stream.rs` can key early chunks by `chat_index:<n>` and later chunks by `call_id`/`id`; current code maps index to key but does not clearly merge an existing index-keyed pending call into the later canonical id key.
- `src/agent/provider_stream.rs` emits `OutputEvent::AssistantDelta` immediately for text deltas and flushes assistant chunks before tool handling.
- `src/agent.rs` emits `AssistantComplete` for non-empty assistant segment before `run_tool_lifecycle()` when the same provider turn includes tool calls.
- `src/subagents/mod.rs::SubagentActivitySink` starts assistant activity on first child `AssistantDelta`, ignores `AssistantComplete`, and finishes assistant activity only when the child run returns.
- `src/model_catalog.rs` enriches OpenAI Codex entries with `models.dev` only through `enrich_with_models_dev()` and maps `limit.output` to `max_context_window`.
- `src/model_catalog.rs::cached_model_context_window()` uses `context_window.or(max_context_window)`, so `limit.output` can affect active `ContextBudget`.
- `src/providers/openai.rs::parse_openai_compatible_model_catalog_response()` creates minimal `ModelCatalogEntry` values for custom providers.
- `src/config/custom_provider_config.rs::CustomProviderConfig` currently has `label`, `base_url`, and optional `api_key_env_var`; no metadata namespace field exists.
- `src/thinking.rs` hard-codes explicit reasoning support to `openai-codex` model name patterns; `src/providers/openai.rs::openai_compatible_chat_completions_body()` omits reasoning fields for all custom providers.

## Implementation Tasks

### 1. Add failing regression tests for streamed tool-call order
- **What:** Prove OpenAI-compatible streamed tool calls preserve provider index/stream order, not lexical id/key order.
- **References:**
  - `src/providers/stream.rs`
  - `src/providers/openai.rs` tests if body/replay assertions need chat-completions payload coverage
- **Acceptance criteria:**
  - Test with two pending streamed tool calls where provider indexes are `0`, `1` but ids sort opposite; emitted `ProviderEvent::ToolCall` order is index order.
  - Test response item created by `chat_tool_call_response_item()` uses same order as emitted tool calls.
  - Test index-only early chunks merge with later id/name chunks for same index and keep accumulated arguments.
  - Test duplicate provider indexes use first-seen sequence as deterministic tie-break without hiding duplicate id/name conflicts.
- **Guardrails:**
  - No live provider/network.
  - Do not weaken malformed JSON or incomplete tool argument errors.
  - Do not change complete non-streamed `message.tool_calls` array order.
- **Verification:**
  - `cargo test chat_completion_streamed_tool_calls_preserve_provider_index_order`
  - `cargo test chat_completion_streamed_tool_call_chunks_merge_index_to_call_id`
  - `cargo test chat_completion_streamed_tool_calls_tie_break_duplicate_indexes_by_first_seen`

### 2. Fix pending tool-call ordering and key migration
- **What:** Replace accidental map-key ordering with explicit pending-call order metadata.
- **References:**
  - `src/providers/stream.rs` (`StreamParser`, `PendingToolCall`, `collect_tool_call`, `complete_pending_chat_tool_calls`)
- **Acceptance criteria:**
  - `PendingToolCall` records first-seen sequence and optional provider `index`.
  - Completion emits pending calls sorted by provider `index` when present, then first-seen sequence for calls without index or with duplicate indexes.
  - If a call starts as `chat_index:<n>` and later gets real `id`/`call_id`, parser merges pending state into canonical key instead of splitting/loss.
  - Existing duplicate id/name conflict checks remain intact.
- **Guardrails:**
  - Do not use `HashMap` nondeterminism for output order.
  - Do not duplicate tool calls if same provider item appears through multiple event shapes.
- **Verification:**
  - Tests from Task 1.
  - `cargo test stream_parser_reports_incomplete_tool_call_arguments` if present, otherwise nearest `StreamParser` test group.

### 3. Add failing regression tests for assistant/subagent completion sequencing
- **What:** Prove tool-call turns do not mark assistant/subagent completion before pending tool calls finish, while assistant deltas may still stream live.
- **References:**
  - `src/agent.rs`
  - `src/agent/provider_stream.rs`
  - `src/agent/tool_lifecycle.rs`
  - `src/subagents/mod.rs` (`SubagentActivitySink`)
  - `src/output.rs` (`OutputEvent`, `ActivityEvent`)
- **Acceptance criteria:**
  - Scripted provider emits assistant text and tool calls in one chat-completions-style turn.
  - Captured `OutputEvent` order shows tool `Started`/`ToolResult` lifecycle events occur before `AssistantComplete` for that tool-call iteration.
  - Captured `ActivityEvent` order for subagents targets actual sink behavior: assistant `Started`/`Delta` may precede tool activity, but child tool `FinalPreview` and tool `Finished` occur before assistant `Finished`.
  - Final assistant output after provider continuation still appears once, with no duplicate deltas or duplicate `assistant_output` session record.
- **Guardrails:**
  - Do not test with sleeps or live subagents/providers.
  - Do not serialize TUI display state into sessions or provider payloads.
  - Do not remove CLI streaming for no-tool assistant-only turns.
  - Do not require suppressing/buffering assistant deltas for mixed text/tool turns in this issue.
- **Verification:**
  - `cargo test mixed_text_tool_turn_defers_assistant_complete_until_tools_finish`
  - `cargo test subagent_activity_finishes_tools_before_assistant_finished`

### 4. Fix assistant completion sequencing for tool-call turns
- **What:** Adjust provider-turn handling so assistant completion/session chunk finalization does not happen before tool lifecycle in turns that contain tool calls.
- **References:**
  - `src/agent/provider_stream.rs` (`collect_provider_events`)
  - `src/agent.rs` (`run_print_with_tools_streaming_output_inner`)
  - `src/agent/turn_state.rs`
  - `src/subagents/mod.rs` (`SubagentActivitySink`)
- **Acceptance criteria:**
  - Assistant-only turns keep current live streaming and completion behavior.
  - Turns with tool calls keep live `AssistantDelta` streaming but do not emit `AssistantComplete` until after `run_tool_lifecycle()` finishes.
  - Session replay order remains provider-valid: assistant text/response items precede matching tool results in `AgentTurnState` even if local display completion is delayed.
  - Subagent assistant activity is finished only after child tool activity final preview/finish events and child run completion.
  - State needed to defer completion is scoped to the current provider iteration/turn and cleared before continuation or final response handling.
- **Guardrails:**
  - Do not drop assistant text from `output.text` or provider continuation state.
  - Do not duplicate final assistant text through both deltas and completion reconciliation.
  - Preserve hook lifecycle/tool result ordering.
  - Do not add cross-turn global buffering of assistant deltas.
- **Verification:**
  - Tests from Task 3.
  - `cargo test thinking_level_is_attached_to_initial_and_continuation_requests` as a continuation sanity check.

### 5. Add failing model-catalog metadata tests
- **What:** Prove custom/OpenAI-compatible catalogs get safe `models.dev` metadata through explicit namespace mapping and context budgets never use output limits as context.
- **References:**
  - `src/model_catalog.rs`
  - `src/providers/openai.rs`
  - `src/config/custom_provider_config.rs`
  - `src/agent_runner.rs` (`apply_cached_context_window_if_eligible`)
- **Acceptance criteria:**
  - `CustomProviderConfig` accepts optional non-secret `models_dev_provider` namespace, validates it as a provider namespace/id, and rejects credential-shaped values.
  - Custom provider catalog entry is enriched from injected `models.dev` fixture only when `models_dev_provider` exactly matches a namespace and model id in that fixture.
  - Unknown/absent `models_dev_provider` leaves custom entries unenriched and conservative.
  - `limit.context` or `limit.input` populates context fields used by `cached_model_context_window()`.
  - `limit.output` is stored separately or ignored for context; it never becomes `ContextBudget.max_tokens`.
  - Cache schema bump rejects stale entries from old output-as-context behavior.
- **Guardrails:**
  - No live `models.dev` network in unit tests; inject fixture value/helper.
  - Do not cache secrets or raw provider responses.
  - Do not guess namespace from custom provider id, label, base URL, or model prefix.
  - Do not break existing `openai-codex` catalog cache safety tests.
- **Verification:**
  - `cargo test custom_provider_catalog_enriches_from_explicit_models_dev_namespace`
  - `cargo test custom_provider_catalog_skips_unknown_models_dev_namespace`
  - `cargo test models_dev_output_limit_does_not_become_context_window`
  - `cargo test cached_model_context_window_ignores_output_token_limit`
  - `cargo test model_catalog_cache_rejects_bad_provider_path_corrupt_json_and_old_schema`

### 6. Implement catalog schema and enrichment cleanup
- **What:** Generalize metadata enrichment, add explicit custom-provider namespace mapping, and separate input/context limits from output-token limits.
- **References:**
  - `src/config/custom_provider_config.rs` (`CustomProviderConfig`, validation/deserialization)
  - `src/model_catalog.rs` (`ModelCatalogEntry`, `CACHE_SCHEMA_VERSION`, `enrich_with_models_dev`, `cached_model_context_window`, custom/aggregated catalog loading)
  - `src/providers/openai.rs` (`parse_openai_compatible_model_catalog_response`)
  - `src/agent_runner.rs`
  - `README.md` and configuration docs if field is user-visible
- **Acceptance criteria:**
  - `CustomProviderConfig` has optional `models_dev_provider: Option<String>` with serde default/skip behavior and non-secret validation.
  - `ModelCatalogEntry` has explicit field for output limit, e.g. `max_output_tokens`, instead of overloading `max_context_window`.
  - `cached_model_context_window()` uses only true context/input fields.
  - `load_custom_provider_catalog()` enriches custom entries only through exact `models_dev_provider` namespace mapping.
  - Ambiguous/unknown custom providers safely remain unenriched instead of guessing wrong metadata.
  - Existing cache serialization remains non-secret; cache schema version increments.
- **Guardrails:**
  - Do not add broad provider credential fallbacks.
  - Do not enrich custom providers from labels, URLs, loose aliases, or partial namespace matches.
  - Keep behavior conservative when cache/network/metadata is unavailable.
- **Verification:**
  - Tests from Task 5.
  - `cargo test model_catalog_cache_round_trips_under_mc_cache_without_secrets`
  - `cargo test custom_provider_settings_reject_models_dev_provider_secret_like_values` after validation test is added.

### 7. Add failing reasoning-capability tests
- **What:** Prove thinking/reasoning support becomes catalog/config driven and custom providers serialize reasoning only when supported.
- **References:**
  - `src/thinking.rs`
  - `src/model_catalog.rs`
  - `src/providers/request.rs`
  - `src/providers/openai.rs`
  - `src/agent_runner.rs`
  - `src/tui/state.rs` if TUI thinking level availability reads cached capability
- **Acceptance criteria:**
  - Metadata-supported custom model exposes `default/low/medium/high` thinking levels only when exact mapped `models.dev` metadata says explicit reasoning/effort is supported.
  - Unsupported arbitrary local/custom provider exposes only `default`.
  - OpenAI-compatible chat-completions body serializes `reasoning: { effort: ... }` only when catalog/config capability says explicit reasoning is supported and selected level is non-default.
  - Default thinking level omits reasoning fields.
  - Existing `openai-codex` reasoning behavior remains covered.
- **Guardrails:**
  - Do not infer reasoning support from model name alone for arbitrary custom providers.
  - Do not expose chain-of-thought or hidden reasoning content.
  - Do not serialize reasoning fields into local providers without explicit capability.
- **Verification:**
  - `cargo test custom_metadata_supported_model_exposes_thinking_levels`
  - `cargo test custom_provider_bodies_serialize_reasoning_only_when_supported`
  - `cargo test custom_provider_bodies_omit_reasoning_without_capability`
  - `cargo test codex_reasoning_effort_serializes_only_for_supported_explicit_levels`

### 8. Implement capability-driven thinking/reasoning path
- **What:** Thread model capability metadata from cached/enriched catalog into thinking resolution and provider request serialization.
- **References:**
  - `src/thinking.rs`
  - `src/model_catalog.rs`
  - `src/providers/request.rs`
  - `src/providers/openai.rs`
  - `src/agent_runner.rs`
  - `src/tui/state.rs`, `src/tui/mod.rs`, `src/tui/input.rs` for thinking-level UI if capability display changes
- **Acceptance criteria:**
  - Add small typed capability representation, e.g. explicit reasoning effort support and available thinking levels.
  - `agent_runner` resolves selected/effective thinking level using capability for active provider/model.
  - `OpenAiCompatibleProvider` request body has access to provider/model capability and only inserts supported reasoning parameters.
  - TUI thinking-level cycling reflects cached capability where available; unknown capability stays conservative (`default`).
- **Guardrails:**
  - Do not put runtime-only capability state in session JSONL unless it is already provider-visible request data.
  - Do not make startup require live catalog fetch; stale/fresh cache behavior remains bounded.
  - Keep no-network fallback conservative.
- **Verification:**
  - Tests from Task 7.
  - `cargo test` for affected TUI state/input tests if TUI capability wiring changes.

### 9. Update user-facing docs for the custom metadata mapping
- **What:** Keep README/docs aligned with the new optional `models_dev_provider` field and any documented thinking behavior.
- **References:**
  - `README.md`
  - `docs/features/configuration.md`
  - `docs/features/provider-authentication.md`
  - `docs/features/sessions-context-cache.md`
- **Acceptance criteria:**
  - New non-secret custom-provider metadata setting `models_dev_provider` is documented with safe examples and no credentials.
  - Docs state that custom providers use `models.dev` metadata only for exact configured namespace matches.
  - Thinking documentation says custom providers send reasoning only with explicit supported metadata/capability.
  - Catalog/cache docs mention output limit is not used as context budget.
- **Guardrails:**
  - Do not document `mc` as an in-repo binary.
  - Do not include API keys, bearer headers, account ids, or real provider response bodies.
- **Verification:**
  - Manual re-read of changed docs for safe examples and `magi-code` binary naming.
  - `cargo test` if docs examples are tested by existing suite.

### 10. Run final scoped verification and cleanup
- **What:** Re-read touched files, remove dead imports/helpers/exports, format, and run focused plus broad checks.
- **References:**
  - All touched files.
  - `tests/foundation.rs` only if public/user-visible surface changes require integration coverage.
- **Acceptance criteria:**
  - Each bug area has failing-then-passing regression coverage.
  - No unused imports, dead props/exports, broad allowances, or credential-shaped fixtures.
  - No branch switch or commit occurred; branch remains `main`.
  - Working tree changes are limited to issue #21 implementation, tests, and required docs/config docs.
- **Guardrails:**
  - Do not widen tool/subagent safety limits.
  - Do not add dependencies unless strictly necessary.
  - Keep changes minimal to issue #21.
- **Verification:**
  - `git branch --show-current && git status --short --branch`
  - `cargo fmt --check`
  - Focused tests listed above
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

## Suggested First Shippable Slice
1. Land Problem A tests and fixes: streamed tool-call order/key migration plus assistant/subagent completion sequencing.
2. Land Problem B context cleanup: `models_dev_provider` exact namespace mapping and output limit no longer used as context.
3. Land capability-driven reasoning after metadata shape is settled.

Problem A can ship independently if Problem B metadata questions need more design time.

## Key Assumptions
- **Observed:** Branch is `main`; plan file is currently untracked.
- **Observed:** Issue #21 contains two separable bug clusters sharing OpenAI-compatible/custom provider scope.
- **Observed:** `SubagentActivitySink` ignores `AssistantComplete` and starts assistant activity on first `AssistantDelta`, so tests must assert activity `Finished` order rather than assuming `AssistantComplete` drives subagent state.
- **Inferred:** `limit.output` in `models.dev` is output-token budget, not context-window budget.
- **Inferred:** Conservative default for unknown custom providers should remain no explicit reasoning fields.

## Open Risks / Unknowns
- **Unknown:** Exact `models.dev` namespace names for every custom provider. Implementation should not guess; users can set `models_dev_provider` when they want enrichment.
- **Unknown:** Exact `models.dev` field shape for reasoning support may vary. Implementation should parse only documented/observed capability fields and default to unsupported when absent.
- **Unknown:** Whether future UX should suppress assistant deltas during mixed tool turns. This plan intentionally does not do that; it fixes premature completion only.

## Self-Review Checklist
- Plan stays on `main`; no branch/commit/PR step included.
- Plan writes no production code in planning mode.
- Each task includes What, References, Acceptance criteria, Guardrails, Verification.
- Plan resolves review gaps: actual subagent `ActivityEvent` order, exact `models.dev` custom namespace contract, unconditional clippy, untracked plan status, and duplicate provider-index tie-break.
- Plan covers issue title/body summary, target files, verification commands, blockers/ambiguities.
