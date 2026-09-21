# Custom Provider Reasoning Protocol Plan

## Objective

Add per-provider `reasoning_protocol` selection for configured OpenAI-compatible custom providers. Supported values: `gpt-like` and `anthropic-like`. Omitted setting defaults to `gpt-like`, preserving every current custom-provider request and stream behavior.

## Evidence

- **Observed:** `src/config/custom_provider_config.rs::CustomProviderConfig` owns provider-local non-secret metadata. It currently carries endpoint mode but no reasoning protocol.
- **Observed:** `src/agent/runner.rs::custom_provider_from_config` is single custom-provider construction seam; it currently forwards base URL and `use_responses_endpoint` only.
- **Observed:** `src/providers/openai/bodies.rs` sends GPT-like parameters: Chat Completions sends `reasoning_effort`; Responses sends `reasoning: {summary:"auto", effort?}`.
- **Observed:** `src/thinking.rs` resolves model capability and selected level before request construction. Unknown custom models expose only `default` unless catalog metadata declares reasoning support.
- **Observed:** `src/providers/openai/compatible.rs` uses OpenAI-family `StreamParser` for both custom endpoint modes. `src/providers/anthropic.rs::AnthropicStreamParser` parses a different Messages/SSE envelope.

## Locked Protocol Contract

`custom_providers.<id>.reasoning_protocol` is optional non-secret string enum:

- `"gpt-like"` — default. Preserve current custom behavior exactly:
  - Chat Completions: when reasoning capability is available and selected level is explicit, send `reasoning_effort: <level>`.
  - Responses: when reasoning capability is available, send `reasoning: {"summary":"auto","effort":<level?>}`.
- `"anthropic-like"` — request-field dialect only, not full Anthropic Messages API:
  - Both custom endpoint modes retain their existing URL, headers, conversation/tool shapes, OpenAI-compatible response parsing, auth, and catalog requests.
  - Apply capability resolution first, then retain only `default|high|max`; `high` and `max` are available only when existing resolver supplies them from exact catalog metadata, generic boolean metadata, or an established built-in profile. When an enabled effective level is selected, add `thinking: {"type":"enabled","budget_tokens":<budget>}`. Reuse first-party Anthropic budgets: `high=16384`, `max=32768`; clamp to one less than effective output ceiling.
  - Effective output ceiling is cached selected-model `max_output_tokens` when value is greater than one, otherwise existing `DEFAULT_MAX_TOKENS` when metadata is absent. Explicit cached values zero or one disable Anthropic-like thinking for that request because no valid positive budget exists below the ceiling. Add `max_tokens` only when emitting `thinking`, matching effective ceiling.
  - Do not emit GPT-like `reasoning_effort` or Responses `reasoning` fields under this mode. `default`, `low`, `medium`, and `xhigh` omit `thinking`; protocol-aware level selection must prevent those unsupported non-default selections.

This deliberately does **not** make a custom provider an Anthropic Messages provider. A provider that emits Anthropic `content_block_*` SSE needs a separate first-class transport/body/parser feature, not this setting.

## Scope

### In

- Typed, backward-compatible provider-local protocol setting and generated JSON Schema support.
- Protocol-aware thinking-level availability, request serialization, runtime construction, docs, examples, and regression tests.
- Existing OpenAI-compatible Chat Completions and Responses stream parser remains selected.

### Out

- Endpoint auto-detection, hostname/model inference, or additional reasoning protocols.
- Anthropic Messages URLs, `x-api-key` headers, tool/replay schema, or `AnthropicStreamParser` routing for custom providers.
- New credentials, auth changes, catalog enrichment/cache identity changes, raw chain-of-thought exposure, or `/login custom-provider` prompt changes.

## Tasks

### 1. Add typed provider-local setting and preserve legacy defaults

- **What:** Define `CustomReasoningProtocol` adjacent to `CustomProviderConfig`, with serde kebab-case values `gpt-like` and `anthropic-like`, `Default = GptLike`, `JsonSchema`, equality traits, and default-value omission during serialization. Add `reasoning_protocol` to `CustomProviderConfig`; initialize registration helper to default. Re-export only if current config module patterns require callers outside its module.
- **Where:** `src/config/custom_provider_config.rs::{CustomReasoningProtocol, CustomProviderConfig, make_custom_provider_config, validate_custom_provider_settings}`; affected struct literals in `src/config/mod.rs`, `src/config/settings.rs`, `src/agent/runner.rs`, `src/providers/request.rs`, and `src/model_catalog_tests.rs`.
- **Why:** Durable explicit metadata avoids unsafe model/host inference. Default preserves legacy `settings.json` and existing GPT-like payloads.
- **Acceptance criteria:** Missing field reads as `GptLike`; explicit `gpt-like` and `anthropic-like` round-trip; managed writes omit default; unknown/non-string values fail settings deserialization; generated `schemars::schema_for!(Settings)` exposes exactly these protocol enum values; no secret-bearing field or auth source is introduced; all affected literals are updated without dead defaults.
- **Guardrails:** Do not use free-form strings, global setting, aliases, protocol inference, or a migration. Do not change `base_url`, auth, `use_responses_endpoint`, or `/login` behavior.
- **Verification:** Add focused config serde/default/invalid-value/schema tests near existing custom-provider tests. Run `cargo test custom_provider`.

### 2. Centralize protocol-aware selectable thinking levels

- **What:** Add smallest central resolver that runs existing catalog/built-in capability resolution, then intersects the result for custom `anthropic-like` providers with `default|high|max`. Thread selected custom-provider protocol into all UI/runtime/subagent level lookups; retain existing resolver behavior for built-ins and `gpt-like` custom providers.
- **Where:** `src/thinking.rs::{available_thinking_levels, resolve_thinking_level}` and focused tests; `src/agent/runner.rs`; `src/subagents/worker.rs`; `src/tui/controller/app/mod.rs`; `src/tui/controller/app_support.rs`.
- **Why:** A protocol that silently accepts `low`, `medium`, or `xhigh` but sends no thinking is incorrect. One resolver keeps CLI, Mission Control, main agent, and subagents consistent.
- **Acceptance criteria:** Catalog-supported `gpt-like` retains all existing supported efforts. Anthropic-like returns exactly the base resolver result intersected with `default|high|max`: explicit effort metadata, generic boolean metadata, built-in wildcard profiles, and absent metadata each have focused expected tests. Unsupported persisted selections resolve to `default`. Existing built-in Anthropic and Codex behavior is byte-for-byte unchanged.
- **Guardrails:** Do not hard-code new custom provider IDs/models or alter models.dev metadata. Do not make protocol affect model discovery, catalog cache fingerprints, or context-budget selection.
- **Verification:** Add resolver tests for generic and exact catalog metadata, built-in wildcard match, and absent metadata under both protocols plus one main-agent/subagent or TUI support-path test proving protocol propagation. Run `cargo test thinking` and `cargo test custom_provider`.

### 3. Propagate protocol and output ceiling through custom provider construction

- **What:** Preserve `OpenAiCompatibleProvider::custom` as default GPT-like/no-output-limit construction for catalog callers and existing tests. Add narrow builder/state configuration for runtime-only reasoning protocol and output ceiling. Extend `custom_provider_from_config` to obtain cached selected-model output metadata then apply that builder; enumerate every direct constructor call, leaving catalog construction on unchanged defaults.
- **Where:** `src/agent/runner.rs::{custom_provider_from_config, provider_from_selection_with_anthropic_cache_ttl}`; `src/providers/openai/compatible.rs::{OpenAiCompatibleProvider, custom, build_http_request, build_model_catalog_request}`; `src/model_catalog.rs::load_custom_provider_catalog_with_models_dev`; direct constructor tests in `src/providers/{tests.rs,openai/tests.rs}` and `src/model_catalog_tests.rs`; `src/model_catalog.rs::cached_model_max_output_tokens`.
- **Why:** Protocol policy belongs at runtime custom-provider transport boundary, while model catalog stays a protocol-independent `GET /models` client.
- **Acceptance criteria:** Two custom providers in one settings object can produce independent GPT-like and Anthropic-like request bodies. API-key and no-auth construction paths carry same metadata. Omitted protocol produces same endpoint, headers, and GPT-like request as before. Both protocol selections produce identical catalog method, URL, headers, and null body for same configured provider.
- **Guardrails:** Keep protocol off `ProviderSelection`, `ProviderRequest`, session payloads, prompts, and credentials. Do not alter Codex, first-party Anthropic, Claude Code, compaction, or title routing except through already shared `provider_from_selection` construction.
- **Verification:** Extend `custom_provider_from_config_uses_selected_endpoint_mode` or add focused sibling test covering both protocols and endpoint modes. Add catalog construction regression test. Run `cargo test custom_provider_from_config` and `cargo test model_catalog`.

### 4. Serialize reasoning fields by selected protocol

- **What:** Make custom Chat Completions and custom Responses body builders receive runtime protocol and output-ceiling state from `OpenAiCompatibleProvider`. Preserve current GPT-like branches. Add Anthropic-like branch that sends `max_tokens` and only `thinking: {type:"enabled",budget_tokens:<clamped high/max budget>}` when request reasoning capability gate and effective level permit it.
- **Where:** `src/providers/openai/bodies.rs::{openai_compatible_chat_completions_body, openai_compatible_responses_body}` plus narrow private helper; `src/providers/openai/compatible.rs::build_http_request`; tests in `src/providers/openai/bodies.rs` and `src/providers/openai/tests.rs`.
- **Why:** Custom endpoints need protocol-specific thinking enablement without changing their endpoint/conversation transport contract.
- **Acceptance criteria:**
  - GPT-like Chat and Responses bodies remain current shapes, including default behavior.
  - Anthropic-like Chat and Responses bodies send no `reasoning_effort` and no `reasoning` object.
  - With adequate output ceiling, Anthropic-like `high` emits 16384 budget and `max` emits 32768; otherwise both clamp below `max_tokens`.
  - Absent output metadata uses `DEFAULT_MAX_TOKENS`; cached limits zero and one, default level, and non-supported levels omit `thinking` and do not add `max_tokens` solely for reasoning.
  - Existing tools, tool continuation order, stream option, headers, `store`, `include`, and endpoint selection remain unchanged except protocol-specific fields.
- **Guardrails:** Do not expose thinking text, signatures, encrypted reasoning, or raw upstream payloads. Do not reuse first-party Anthropic body/header/tool/replay builders. Do not send GPT-like and Anthropic-like reasoning fields together.
- **Verification:** Add table-driven body tests across `{chat,responses} × {gpt-like,anthropic-like} × {default,high,max}`, low/medium/xhigh omission, absent metadata default, normal limit, clamp boundary, and zero/one cached-limit cases. Run `cargo test custom_provider_bodies` and `cargo test request_construction`.

### 5. Confirm stream contract and call-site inheritance

- **What:** Characterize that `reasoning_protocol` changes request fields only. Retain `StreamParser::for_provider_model` for custom providers and verify an OpenAI-compatible `reasoning_content` response still normalizes into existing reasoning-summary events under both protocol selections. Trace compaction/session-title/subagent construction to confirm they re-enter selected custom-provider config through existing runner/effective-selection path; add tests only for bypasses found.
- **Where:** `src/providers/openai/compatible.rs::stream_cancellable`; `src/providers/stream/{mod.rs,reasoning.rs}`; `src/compaction.rs`; session-title construction path; `src/subagents/worker.rs`.
- **Why:** Request field selection must not accidentally select an incompatible Anthropic SSE parser or break durable tool/reasoning continuation.
- **Acceptance criteria:** Custom provider streams preserve text, usage, tool calls, one terminal Done event, and normalized reasoning summaries for OpenAI-shaped SSE. Neither protocol routes to `AnthropicStreamParser`. Compaction, session titles, and subagents inherit selected provider metadata or are surgically fixed to do so.
- **Guardrails:** Do not parse Anthropic `content_block_*` frames in generic custom provider code. Do not change output-event ordering, session replay, or chain-of-thought visibility.
- **Verification:** Add provider stream fixture test for `reasoning_content`, text, usage, and `[DONE]` for each protocol if constructor metadata can be exercised; otherwise one parser characterization plus both request-body cases. Run `cargo test stream_parser` and `cargo test custom_provider`.

### 6. Create required governance records, then document exact user contract

- **What:** Before implementation, dispatch documentation authoring to create a focused PRD and ADR for this new user-facing settings/payload contract; synchronize required indexes. After records exist, add field to example settings and explain selection/default, payload intent, level restriction, endpoint independence, OpenAI-compatible stream constraint, and secrets boundary. Add concise README configuration note and release changelog entry.
- **Where:** New `docs/prd/<next>-custom-provider-reasoning-protocol.md` and `docs/prd/README.md`; new `docs/adr/<next>-custom-provider-reasoning-protocol.md` and `docs/adr/README.md`; `config/example.settings.json`; `docs/features/configuration.md`; `README.md`; `CHANGELOG.md` under unreleased section if one exists.
- **Why:** This adds durable user-facing config and provider request-wire semantics. ADR-0031 remains related endpoint-selection precedent but does not decide this reasoning protocol.
- **Acceptance criteria:** PRD is Active before implementation and defines user behavior/scope. ADR is Accepted before implementation and records typed explicit selection, GPT-like default, fixed Anthropic-like payload, no inference, output-ceiling handling, and no full Anthropic transport. Example JSON stays valid and uses placeholder environment variable names only. Docs state omitted `reasoning_protocol` means `gpt-like`; `anthropic-like` sends enabled thinking only for `high|max`; it is not Anthropic API transport support; `use_responses_endpoint`, catalog `/models`, and `openai-codex` boundaries remain unchanged.
- **Guardrails:** Do not include API keys, full chain-of-thought, automatic detection, unsupported protocol values, or Anthropic Messages compatibility. Do not modify ADR-0031 beyond a related link unless documentation author identifies a required correction.
- **Verification:** `python3 -m json.tool config/example.settings.json >/dev/null`; manually read generated records and rendered JSON snippets; search docs for `reasoning_protocol`, `gpt-like`, `anthropic-like`, and `openai-codex`.

### 7. Final verification and hygiene

- **What:** Run targeted regression suite before crate-wide checks; remove unused imports, stale constructor parameters, and obsolete tests introduced by protocol plumbing.
- **Where:** Entire touched surface.
- **Why:** Settings schema, request serialization, parser compatibility, and documentation form one user-facing contract.
- **Acceptance criteria:** Focused tests, formatting, type checking, and full quiet test suite pass. No dead config field, unused export/import, protocol branch, or documentation mismatch remains.
- **Guardrails:** Fix failures at root; do not suppress lints or claim commands not run.
- **Verification:**
  - `cargo fmt --check`
  - `cargo test custom_provider`
  - `cargo test thinking`
  - `cargo test request_construction`
  - `cargo test stream_parser`
  - `cargo test model_catalog`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `cargo test --quiet`

## Documentation Decision

- **PRD:** Required. New user-facing provider setting changes effective reasoning behavior with non-obvious scope. Create via `tars-document-authoring` before implementation; this planning task does not author governance records directly.
- **RFC:** Skipped. User supplied exactly two protocol choices and this plan fixes request-field semantics, output-limit policy, and no-inference constraints. Reconsider only if supporting full Anthropic transport/SSE or another protocol.
- **ADR:** Required. This creates durable configuration and provider request-wire contract. Create a new related ADR via `tars-document-authoring`; ADR-0031 is endpoint-only precedent, not authority for reasoning semantics.

## Risks / Unknowns

- **Observed:** `anthropic-like` is safe only for endpoints that retain existing OpenAI-compatible Chat/Responses response envelopes. Anthropic Messages SSE is out of scope.
- **Inferred:** Some upstream proxies may accept a different Anthropic-style thinking payload. This plan deliberately fixes one testable contract; unsupported upstream variants require a new explicit protocol, not loose JSON overrides.
- **Observed:** `max_tokens` is newly sent only for opted-in Anthropic-like requests. Provider docs must be consulted before enabling it.
- **Observed:** Catalog metadata remains capability source. A provider/model with no reasoning metadata continues to expose only `default`, regardless of protocol selection.

## Implementation Handoff

Complete governance task 6 before source work, then implement 1 → 2 → 3 → 4 → 5 → 7. No production code was changed while authoring this plan.
