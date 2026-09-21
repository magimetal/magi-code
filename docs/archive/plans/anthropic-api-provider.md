# Anthropic API Provider Implementation Plan

## Objective

Add first-class Anthropic API-key provider support for `magi-code` while reusing existing provider transport, request normalization, tool schema, stream retry/cancellation, auth/config, model catalog, docs, and tests where the Anthropic Messages API shape actually differs from OpenAI-compatible Chat Completions/Responses.

## Evidence Snapshot

- **Observed:** `src/providers/openai_stream.rs` is mostly provider-neutral retry/cancellation/no-semantic-progress transport logic over `HttpTransport` plus parser callbacks.
- **Observed:** `src/providers/transport.rs` already centralizes blocking `reqwest`, idle/header timeout, UTF-8 chunk dispatch, bounded redacted provider error bodies, and URL sanitization.
- **Observed:** `src/providers/request.rs::ProviderRequest` already provides provider-neutral ordered conversation items, tool results, thinking level, prompt cache key, semantic timeout, and tool toggles.
- **Observed:** `src/providers/openai.rs` currently owns both provider structs and reusable transforms: system-instruction extraction, Chat Completions tool schema conversion, Responses input replay, function-call/tool-result dedupe, headers, and model catalog parsing.
- **Observed:** `src/agent/tool_continuation.rs::function_call_item` persists tool calls as canonical `{"type":"function_call","call_id",...}` response items; Anthropic should consume/emit this normalized shape instead of persisting provider-specific `tool_use` blocks.
- **Observed:** `src/config/auth.rs` only treats OAuth as supported for `openai-codex`; custom providers accept API key/no-auth through `custom_providers`.
- **Observed:** `src/agent/runner.rs::provider_from_selection` is the runtime provider construction seam for Codex and custom providers.
- **Observed:** `src/model_catalog.rs` aggregates Codex and custom provider catalogs and already has sanitized cache entries keyed by provider id.
- **Observed:** Existing `AGENTS_CUSTOM.MD` says Claude Code subscription access is not Anthropic API-key billing and native Anthropic Messages support needs a first-class provider or bridge.
- **Observed via Anthropic docs:** Anthropic API-key Messages uses `POST https://api.anthropic.com/v1/messages`, required `x-api-key`, `anthropic-version`, `content-type`, required `max_tokens`, streaming SSE events including `message_start`, `content_block_start`, `content_block_delta`, `content_block_stop`, `message_delta`, `message_stop`, `ping`, `error`; model list uses `GET /v1/models` and returns `data[].id`, display metadata, and token limits.

## Scope Boundaries

### In scope

- First-class provider id `anthropic` using Anthropic API keys only.
- `ANTHROPIC_API_KEY` resolution plus existing provider-keyed API-key auth path where compatible.
- Anthropic Messages request construction from `ProviderRequest`.
- Anthropic tool schema and tool continuation using canonical normalized `function_call` items.
- Anthropic streaming parser that emits existing `ProviderEvent` contract.
- Anthropic model catalog loading/cache/enrichment enough for `/model anthropic/<model>`.
- README/config/docs/tests updates needed for user-visible provider support.

### Out of scope

- Claude Code subscription bridge, `claude auth login`, `CLAUDE_CODE_OAUTH_TOKEN`, credential scraping, or subscription billing reuse.
- Anthropic OAuth/WIF auth.
- Anthropic beta-only features, file/PDF/image input, server tools, computer use, prompt caching headers, extended thinking, token counting API.
- Rewriting provider architecture beyond extraction needed to avoid duplication.
- Treating Anthropic as OpenAI-compatible custom provider or routing through OpenAI-compatible endpoint mode.

## Design Summary

Add `AnthropicProvider<T>` as a first-class provider. Keep `ProviderRequest` as source-of-truth. Convert request items into Anthropic Messages format at the boundary, and convert Anthropic stream events back into existing `ProviderEvent` values. Extract provider-neutral helpers from `openai.rs`/`openai_stream.rs` only where both OpenAI-compatible and Anthropic need them.

Preferred shared pieces:

- `src/providers/stream_transport.rs` (rename/extract from `openai_stream.rs`): retry loop, semantic-progress timeout, cancellation, `stream_with_transport*`.
- `src/providers/sse.rs` or parser-local shared helpers: SSE frame buffering, `data:` extraction, redacted snippets, size limits.
- `src/providers/conversation.rs`: `response_instructions`, canonical function-call item decoding, tool-result dedupe helpers, argument stringify/parse helpers.
- `src/providers/tools.rs`: transforms from `mvp_tool_definitions_json_with_parallel_subagents` into provider-specific tool schemas:
  - OpenAI Chat Completions: `{type:"function", function:{name, description, parameters}}`
  - OpenAI Responses/Codex: existing raw MCP-style definitions
  - Anthropic: `{name, description, input_schema}`

## Implementation Tasks

### 1. Establish provider constants and module layout

- **What:** Add first-class Anthropic constants and module exports without changing existing Codex/custom behavior.
- **Where:** `src/providers/mod.rs`, new `src/providers/anthropic.rs`, optional extracted `src/providers/stream_transport.rs`, `src/providers/conversation.rs`, `src/providers/tools.rs`, `src/providers/sse.rs`.
- **Why:** Creates stable provider identity and prevents Anthropic-specific request/auth semantics from leaking into OpenAI-compatible custom provider code.
- **Acceptance criteria:**
  - `ANTHROPIC_PROVIDER == "anthropic"` exported beside `OPENAI_CODEX_PROVIDER`.
  - `DEFAULT_ANTHROPIC_MODEL` set to current stable Claude model used by docs/tests.
  - `ANTHROPIC_MESSAGES_URL == "https://api.anthropic.com/v1/messages"` and `ANTHROPIC_MODELS_URL == "https://api.anthropic.com/v1/models"` stay provider-local constants.
  - `AnthropicProvider<T>` implements `Provider` with `HttpTransport + Send + Sync`.
  - Existing OpenAI-compatible tests still reference updated helper/module paths after extraction.
- **Guardrails:**
  - Do not add Cargo dependencies.
  - Do not rename public exports except adding Anthropic.
  - Do not move Codex OAuth logic into Anthropic or custom providers.
- **Verification:**
  - `cargo test provider_headers_use_package_user_agent`
  - `cargo test request_construction_targets_custom_chat_completions_streaming`
  - `cargo test codex_compatible_request_construction_targets_chatgpt_backend`

### 2. Extract shared transport and transform helpers narrowly

- **What:** Move generic provider stream and transform code out of `openai.rs`/`openai_stream.rs` where Anthropic can reuse it directly.
- **Where:**
  - From `src/providers/openai_stream.rs`: `stream_with_transport`, `stream_with_transport_attempt_result`, retry backoff, `sleep_cancellable` into provider-neutral stream module.
  - From `src/providers/openai.rs`: `response_instructions`, `provider_tool_result_item`-adjacent logic, argument stringify/parse helpers, tool schema base access.
  - From `src/providers/stream.rs`: consider shared SSE boundary/data extraction only if Anthropic parser would otherwise duplicate it.
- **Why:** User explicitly wants shared code. Shared transport avoids duplicate retry/cancellation/no-progress bugs; shared canonical transforms keep tool continuation consistent across providers.
- **Acceptance criteria:**
  - OpenAI-compatible and Codex providers compile against extracted helpers with no behavior change.
  - Anthropic uses same `HttpTransport`, `ReqwestHttpTransport`, retry, cancellation, timeout, and error redaction path.
  - Tool schema transforms read from one canonical tool definition source.
  - No unused helpers, imports, exports, or dead modules remain.
- **Guardrails:**
  - Do not make helper APIs public unless tests prove external need.
  - Do not introduce a broad trait hierarchy for future providers.
  - Do not change `Provider`, `ProviderEvent`, or `HttpTransport` signatures unless implementation proves unavoidable.
- **Verification:**
  - `cargo test stream_parser`
  - `cargo test provider_retry`
  - `cargo test provider_cancellation`

### 3. Implement Anthropic request construction

- **What:** Build Anthropic Messages HTTP requests from `ProviderRequest`.
- **Where:** `src/providers/anthropic.rs`, shared helpers from Task 2, `src/providers/request.rs` only if a provider-neutral accessor is missing.
- **Why:** Anthropic Messages wire format differs from OpenAI-compatible formats but should consume the same normalized runtime conversation.
- **Acceptance criteria:**
  - Request targets `POST https://api.anthropic.com/v1/messages`.
  - Headers include `x-api-key: <key>`, `anthropic-version: 2023-06-01`, `content-type: application/json`, `accept: text/event-stream`, and package user-agent.
  - Body includes `model`, `max_tokens`, `stream: true`, `messages`, optional `system`, and `tools` only when `request.tools_enabled()`.
  - `system` is built from system messages via shared `response_instructions`; system messages are not placed in `messages`.
  - `messages` contains only Anthropic-supported roles `user` and `assistant`; adjacent same-role messages are coalesced into content blocks where needed.
  - Plain user/assistant text becomes text content blocks or strings consistent with Anthropic API.
  - Canonical `ResponseItem` function calls become assistant `tool_use` content blocks: `{type:"tool_use", id: call_id, name, input}`.
  - `ProviderToolResult` becomes user `tool_result` content blocks: `{type:"tool_result", tool_use_id: call_id, content, is_error: !success}`.
  - Anthropic tools transform canonical definitions into `{name, description, input_schema}` and preserve tool order including/excluding `parallel_subagents` per request flag.
  - `prompt_cache_key`, OpenAI `reasoning_effort`, OpenAI Responses `include`, Codex `store`, Codex `parallel_tool_calls`, and Codex headers are omitted.
- **Guardrails:**
  - Do not send `OPENAI_API_KEY` to Anthropic.
  - Do not store or log Anthropic API keys.
  - Do not use Anthropic custom-provider endpoint mode; first-class Anthropic endpoint is fixed.
  - Do not implement unsupported multimodal/beta/thinking fields in this pass.
- **Verification:**
  - Add tests:
    - `anthropic_request_construction_targets_messages_endpoint`
    - `anthropic_request_uses_x_api_key_and_anthropic_version_headers`
    - `anthropic_request_moves_system_to_top_level_system`
    - `anthropic_request_converts_tools_to_input_schema`
    - `anthropic_request_converts_canonical_function_call_and_tool_result`
    - `anthropic_request_omits_tools_when_disabled`
  - Run: `cargo test anthropic_request`

### 4. Implement Anthropic streaming parser

- **What:** Parse Anthropic SSE into existing `ProviderEvent` values.
- **Where:** `src/providers/anthropic.rs` or `src/providers/anthropic_stream.rs`; shared SSE helpers if extracted.
- **Why:** Agent runtime already consumes provider-neutral events; Anthropic-specific stream shape should stay inside provider layer.
- **Acceptance criteria:**
  - `content_block_delta` with `delta.type == "text_delta"` emits `ProviderEvent::TextDelta`.
  - `content_block_start` with `content_block.type == "tool_use"` starts a pending tool call keyed by block index and tool id.
  - `content_block_delta` with `delta.type == "input_json_delta"` appends `partial_json` to the pending tool buffer.
  - `content_block_stop` for a pending tool parses accumulated JSON, emits canonical `ProviderEvent::ResponseItem({"type":"function_call",...})`, then `ProviderEvent::ToolCall`.
  - `message_start` and `message_delta` usage fields are accumulated and emitted as `Usage`/`UsagePartial` without losing input tokens when final event only reports output tokens.
  - `message_stop` is the terminal completion and emits one `ProviderEvent::Done`.
  - `ping` produces no semantic event.
  - `error` events return redacted provider errors.
  - EOF before `message_stop` fails closed with missing provider stream completion.
  - Oversized SSE frame/tool arguments remain bounded like existing stream parser behavior.
- **Guardrails:**
  - Do not force Anthropic events into existing OpenAI `StreamParser` if that causes hidden special cases.
  - Do not emit `Done` on `content_block_stop` or `message_delta`.
  - Do not parse partial tool JSON before block stop.
  - Do not include raw long provider payloads/secrets in errors.
- **Verification:**
  - Add tests:
    - `anthropic_stream_parser_emits_text_usage_and_done`
    - `anthropic_stream_parser_emits_tool_call_after_input_json_complete`
    - `anthropic_stream_parser_ignores_ping`
    - `anthropic_stream_parser_errors_on_error_event`
    - `anthropic_stream_parser_errors_on_clean_eof_before_message_stop`
    - `anthropic_stream_parser_rejects_oversized_tool_arguments`
  - Run: `cargo test anthropic_stream_parser`

### 5. Wire auth/config/provider selection

- **What:** Resolve and validate Anthropic API-key auth and construct `AnthropicProvider` at runtime.
- **Where:** `src/config/auth.rs`, `src/config/mod.rs`, `src/agent/runner.rs::{supported_custom_provider, provider_from_selection}`, `src/login.rs`, `src/cli/mod.rs` summary output if needed.
- **Why:** Anthropic must be selectable like a first-class provider without weakening Codex OAuth isolation or custom-provider auth rules.
- **Acceptance criteria:**
  - `ProviderCredential::ApiKey` is supported for `anthropic`.
  - Auth resolution checks `ANTHROPIC_API_KEY` for provider `anthropic` and returns `ApiKey` when non-empty.
  - Auth precedence for `anthropic` is explicit and tested: `ANTHROPIC_API_KEY` vs provider-keyed `auth.json` vs `MC_API_KEY`/deprecated `--api-key` follows the chosen documented order, and `OPENAI_API_KEY` is ignored.
  - `MC_API_KEY`/deprecated `--api-key` behavior is either explicitly accepted for `anthropic` per existing non-Codex semantics or rejected with tests; chosen behavior is documented.
  - `OPENAI_API_KEY` is never used for Anthropic.
  - Missing auth diagnostic says set `ANTHROPIC_API_KEY` or configure provider-keyed API key; it must not mention Codex OAuth.
  - `provider_from_selection` constructs `AnthropicProvider::new(selection.model, key, ReqwestHttpTransport)` for `anthropic`.
  - Unsupported OAuth/no-auth for Anthropic returns clear errors.
  - Custom provider behavior remains unchanged.
- **Guardrails:**
  - Do not route Anthropic API keys into `openai-codex` or OpenAI-compatible custom providers.
  - Do not persist API key values into `settings.json`.
  - Do not add interactive secret capture unless explicitly requested; `/login` can list setup guidance only.
- **Verification:**
  - Add tests:
    - `anthropic_env_api_key_resolves_for_anthropic_provider`
    - `anthropic_auth_precedence_is_explicit`
    - `anthropic_does_not_use_openai_api_key`
    - `provider_selection_accepts_anthropic_api_key`
    - `provider_from_selection_constructs_anthropic_provider`
    - `anthropic_rejects_oauth_and_no_auth`
  - Run: `cargo test anthropic`
  - Run: `cargo test provider_selection`

### 6. Add Anthropic model catalog support

- **What:** Load/cache Anthropic model list and expose it through `/model` aggregation and switching.
- **Where:** `src/model_catalog.rs::{load_aggregated_catalog, switch_model, model_usage}`, `src/agent/runner.rs::apply_cached_context_window_if_eligible`, `src/providers/anthropic.rs`, `src/providers/mod.rs` tests.
- **Why:** Users need discoverable `anthropic/<model>` IDs and context-window hints for budget calculation.
- **Acceptance criteria:**
  - Anthropic catalog request uses `GET https://api.anthropic.com/v1/models?limit=1000` or equivalent bounded single request.
  - Headers include `x-api-key`, `anthropic-version`, `accept: application/json`, and package user-agent.
  - Parser reads `data[]` entries with non-empty `id` into `ModelCatalogEntry::new("anthropic", id)`.
  - Parser fills `display_name`, `context_window` from `max_input_tokens`, and `max_output_tokens` from `max_tokens` when present.
  - `load_aggregated_catalog` includes Anthropic when auth ready; missing Anthropic auth adds a notice without blocking Codex/custom provider catalogs.
  - `switch_model` accepts `anthropic/<model>` after catalog validation and persists selected provider/model.
  - `model_usage()` examples include Anthropic once supported.
  - Cached Anthropic `context_window` is applied through `apply_cached_context_window_if_eligible` for runtime context budgeting.
  - Cache path remains safe under `model-catalog/anthropic.json`; no secrets in cache.
- **Guardrails:**
  - Do not call Anthropic model catalog without ready auth.
  - Do not require live network in default tests.
  - Do not paginate indefinitely; keep request bounded.
- **Verification:**
  - Add tests:
    - `anthropic_model_catalog_request_uses_models_endpoint_and_headers`
    - `anthropic_model_catalog_parser_maps_model_info`
    - `aggregated_catalog_includes_anthropic_when_ready`
    - `switch_model_accepts_anthropic_catalog_model`
    - `anthropic_model_catalog_failure_body_is_bounded_and_redacted`
  - Run: `cargo test anthropic_model_catalog`
  - Run: `cargo test model_catalog`

### 7. Preserve agent/tool continuation semantics

- **What:** Verify Anthropic tool-call turns round-trip through existing agent loop without provider-specific state leaking into `src/agent`.
- **Where:** `src/agent/provider_stream.rs`, `src/agent/turn_state.rs`, `src/agent/tool_continuation.rs`, Anthropic provider tests using `CapturingTransport`/scripted provider.
- **Why:** Anthropic tool_use/tool_result differs on wire, but agent should keep using existing `ToolCall`, `ProviderToolResult`, and canonical response items.
- **Acceptance criteria:**
  - Anthropic stream tool_use emits canonical response item before tool call, so `AgentTurnState::has_function_call_item` sees it and does not append duplicates.
  - If stream emits only `ToolCall` without response item due fallback, `append_function_call_if_missing` still appends canonical item, and Anthropic request builder converts it to `tool_use` next request.
  - Tool result continuation uses `ProviderToolResult.success` to set Anthropic `is_error`.
  - Existing OpenAI-compatible tool continuation tests still pass.
- **Guardrails:**
  - Do not add Anthropic branches inside agent runtime unless a provider-neutral contract is missing.
  - Do not change session JSONL schema for provider response items.
- **Verification:**
  - Add/extend agent/provider tests:
    - `anthropic_tool_call_round_trips_through_agent_continuation`
    - `anthropic_request_deduplicates_existing_function_call_and_tool_result`
  - Run: `cargo test tool_continuation`
  - Run: `cargo test anthropic_tool_call`

### 8. Update user docs and examples

- **What:** Document first-class Anthropic API-key setup and boundaries.
- **Where:** `README.md`, `docs/features/provider-authentication.md`, `config/example.settings.json`; update help/list text in `src/login.rs` if provider list includes Anthropic setup guidance.
- **Why:** Provider selection/auth are user-facing contracts; users must know API-key path is not Claude Code subscription path.
- **Acceptance criteria:**
  - Docs show `ANTHROPIC_API_KEY=... magi-code --provider anthropic --model <claude-model>`.
  - Docs show `settings.json selected_model.provider = "anthropic"` example without storing secrets.
  - Docs state Anthropic API keys spend Anthropic API credits and do not use Claude Code subscription/OAuth credentials.
  - Docs state `OPENAI_API_KEY` is not used for Anthropic.
  - `config/example.settings.json` includes a commented or representative Anthropic selected_model example only if JSON validity is preserved.
- **Guardrails:**
  - Do not document live secret values.
  - Do not imply Claude Code subscription support.
  - Do not add unsupported beta feature docs.
- **Verification:**
  - `rg -n "anthropic|ANTHROPIC_API_KEY|Claude Code" README.md docs/features/provider-authentication.md config/example.settings.json src/login.rs`
  - `cargo test login_provider_list` or exact updated login/help tests.

### 9. Final cleanup and verification

- **What:** Remove implementation dead code and run focused then broad checks.
- **Where:** Whole changed surface.
- **Why:** Provider changes affect auth, streaming, model selection, docs, and agent loops; dead imports/helpers are explicitly forbidden by repo rules.
- **Acceptance criteria:**
  - No unused imports, unused private helpers, unused exports, duplicate parser functions, or stale constants remain.
  - No `Cargo.toml` dependency change.
  - No credentials in tests, fixtures, snapshots, docs, logs, or diagnostics.
  - Anthropic provider does not affect Codex/custom provider tests.
- **Guardrails:**
  - Use `trash` rather than `rm` for removed files if any.
  - Do not run live Anthropic API tests in default suite.
  - Do not broaden cwd/root/tool safety while touching provider code.
- **Verification:**
  - `cargo fmt --check`
  - `cargo test anthropic`
  - `cargo test provider_selection`
  - `cargo test model_catalog`
  - `cargo test stream_parser`
  - `cargo test tool_continuation`
  - `cargo check`
  - `cargo clippy --all-targets --all-features -- -D warnings`

## Risks / Unknowns

- **Anthropic `max_tokens` required:** choose a safe constant default (for example `4096`) unless cached model `max_output_tokens` is deliberately wired into request construction. Do not block basic provider support on dynamic max-token tuning.
- **Usage shape differs:** Anthropic may report partial usage across start/delta events; parser must accumulate to avoid replacing known input with final output-only usage.
- **Consecutive role constraints:** Anthropic messages are stricter than OpenAI chat. Request builder should coalesce adjacent same-role content blocks and keep tool_result in user role.
- **Tool JSON fragments:** `input_json_delta.partial_json` does not align to JSON boundaries; parse only on `content_block_stop`.
- **Model catalog availability:** Default tests need transport doubles; live Anthropic catalog smoke remains manual/network-only.

## Implementation Readiness

Ready. Plan avoids Claude Code subscription bridge, shares reusable provider machinery, preserves Codex/custom boundaries, and gives focused verification for request transform, streaming, auth, catalog, docs, and dead-code cleanup.
