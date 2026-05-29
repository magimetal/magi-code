# Custom Provider Endpoint Mode Implementation Plan

## Objective

Implement configurable custom-provider endpoint mode from PRD-0051 and ADR-0031: absent/`false` `custom_providers.<id>.use_responses_endpoint` keeps `{base_url}/chat/completions`; `true` uses `{base_url}/responses`. Scope stays custom providers only. `openai-codex` transport, auth, endpoint, request body, streaming contract, and model catalog behavior stay unchanged.

## Evidence Snapshot

- **Observed:** Product scope source: `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`.
- **Observed:** Architecture decision source: `docs/adr/0031-custom-provider-endpoint-selection-config.md`.
- **Observed:** PRD related-link text references `../adr/0031-custom-provider-endpoint-mode-selection.md`, but available ADR path is `docs/adr/0031-custom-provider-endpoint-selection-config.md`; implementation docs pass should reconcile this if governance docs are in scope.
- **Observed:** `src/config/custom_provider_config.rs::CustomProviderConfig` is the custom-provider settings schema and base URL validation rejects endpoint URLs.
- **Observed:** `src/config/mod.rs::EffectiveConfig` carries `custom_providers` into runtime selection.
- **Observed:** `src/agent_runner.rs::custom_provider_from_config` is the assistant-runtime construction seam for custom providers.
- **Observed:** `src/compaction.rs` and `src/session_titles.rs` can build provider requests through effective config / runner paths; confirm endpoint-mode propagation for these call sites, not only normal assistant turns.
- **Observed:** `src/model_catalog.rs` builds custom-provider catalog clients; catalog requests must remain `{base_url}/models` regardless of endpoint mode.
- **Observed:** `src/providers/openai.rs::OpenAiCompatibleProvider` owns custom-provider request URL/body construction and `OpenAiCodexProvider` owns Codex backend Responses construction.
- **Observed:** `src/providers/stream.rs` is shared SSE parser surface for Chat Completions and Responses event shapes.
- **Observed:** Current working tree may already contain target symbols/tests (`use_responses_endpoint`, `openai_compatible_responses_body`, endpoint-selection tests). Executor should first audit current branch, then fill gaps only.

## Scope Boundaries

### In Scope

- Typed custom-provider setting `use_responses_endpoint: bool`, serde default `false`.
- Provider-local endpoint selection in custom-provider request construction.
- Responses request body for custom providers using existing `ProviderRequest` conversation history/tool continuation data.
- Streaming parser coverage for Responses text, usage, completion, and tool-call events through existing `ProviderEvent` output.
- Runtime propagation from loaded settings through assistant, compaction, and session-title custom-provider construction paths when they use selected custom providers.
- Model catalog stability: custom providers still use `{base_url}/models`.
- User docs and example settings.
- Focused tests for default false, explicit false, explicit true, mixed providers, docs/examples, model catalog, streaming parser, and unchanged Codex behavior.

### Out of Scope

- Global endpoint-mode setting.
- Endpoint auto-detection.
- Accepting endpoint URLs in `base_url`.
- Changing `openai-codex` auth, endpoint, headers, body, streaming, or catalog behavior.
- Changing custom-provider model discovery path.
- Mission Control setup prompt for this option.
- Legacy text completions `/completions` support.

## Implementation Tasks

### 1. Audit current implementation against PRD-0051 and ADR-0031

- **What:** Before editing code, inspect current target paths and classify each PRD acceptance criterion as implemented, partial, or missing. Current branch may already contain endpoint-mode pieces; duplicate implementation would create dead code and test drift.
- **References:**
  - `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`
  - `docs/adr/0031-custom-provider-endpoint-selection-config.md`
  - `src/config/custom_provider_config.rs`
  - `src/config/mod.rs`
  - `src/agent_runner.rs`
  - `src/compaction.rs`
  - `src/session_titles.rs`
  - `src/model_catalog.rs`
  - `src/providers/openai.rs`
  - `src/providers/mod.rs`
  - `src/providers/stream.rs`
  - `README.md`
  - `docs/features/configuration.md`
  - `docs/features/provider-authentication.md`
  - `config/example.settings.json`
- **Acceptance criteria:**
  - Implementation notes list exact missing work, if any, before code changes.
  - `src/compaction.rs` and `src/session_titles.rs` are confirmed as covered by existing provider-construction seams or listed for targeted wiring.
  - No duplicate helper/field/test is added where branch already has equivalent coverage.
  - Any existing partial implementation is completed or simplified; no dead props, unused imports, unused exports, or unreachable endpoint-mode paths remain.
- **Guardrails:**
  - Do not implement broad provider refactors during audit.
  - Do not run build/lint during planning; run verification only after implementation.
  - Do not treat `docs/plans` as source of truth over PRD/ADR/source/tests.
- **Verification:**
  - `rg -n 'use_responses_endpoint|OpenAiCompatibleProvider::custom|chat/completions|/responses|openai_compatible_responses_body|StreamParser|custom_provider_from_config' src README.md docs config`
  - Read `src/compaction.rs` and `src/session_titles.rs` call paths enough to prove they inherit endpoint mode or require explicit wiring.

### 2. Add/confirm config schema and default behavior

- **What:** Ensure `CustomProviderConfig` accepts optional `use_responses_endpoint` from `settings.json`, defaults missing to `false`, serializes false as omitted, and all constructors/tests set the field explicitly when building structs.
- **References:**
  - `src/config/custom_provider_config.rs::CustomProviderConfig`
  - `src/config/custom_provider_config.rs::make_custom_provider_config`
  - `src/config/custom_provider_config.rs::validate_custom_provider_settings`
  - `src/config/settings.rs::{read_settings, write_settings, update_settings_preserving_unknown_top_level_fields}`
  - `src/config/mod.rs::EffectiveConfig`
- **Acceptance criteria:**
  - Missing `use_responses_endpoint` deserializes to `false`.
  - Explicit `false` deserializes to `false` and can be serialized without storing redundant false when using managed writers.
  - Explicit `true` deserializes to `true` and survives effective config loading.
  - Invalid non-boolean `use_responses_endpoint` values fail settings parsing with serde/config error text clear enough to locate the field, if existing validation pattern supports field-level assertions.
  - Field is non-secret boolean only; no auth source, env fallback, endpoint string, or credential-shaped config is introduced.
  - Base URL validation continues rejecting `/responses`, `/models`, `/completions`, and `/chat/completions` endpoint URLs.
- **Guardrails:**
  - Do not add global config or infer endpoint mode from model/provider/base URL.
  - Do not alter custom-provider auth rules or allow fallback to `OPENAI_API_KEY`, `MC_API_KEY`, or CLI API key.
  - Do not relax base URL validation.
- **Verification:**
  - Add/update config tests in `src/config/mod.rs` near `custom_provider_optional_auth_serde_compatibility` for absent/default false, explicit false, explicit true, serialization omission for false, invalid non-boolean value if useful, and base URL rejection.
  - `cargo test custom_provider`
  - `cargo test custom_provider_from_config_uses_selected_endpoint_mode`

### 3. Implement/confirm custom-provider endpoint/body selection

- **What:** Ensure custom-provider runtime construction carries endpoint mode into `OpenAiCompatibleProvider`, and `build_http_request` selects URL/body by flag: Chat Completions for false, Responses for true.
- **References:**
  - `src/providers/openai.rs::OpenAiCompatibleProvider`
  - `src/providers/openai.rs::OpenAiCompatibleProvider::custom`
  - `src/providers/openai.rs::OpenAiCompatibleProvider::build_http_request`
  - `src/providers/openai.rs::openai_compatible_chat_completions_body`
  - `src/providers/openai.rs::openai_compatible_responses_body`
  - `src/providers/request.rs::ProviderRequest`
  - `src/providers/request.rs::ProviderConversationItem`
- **Acceptance criteria:**
  - `false` targets `{base_url}/chat/completions` and keeps existing Chat Completions request body (`model`, `stream`, `messages`, `tools`/`tool_choice` when tools enabled, `reasoning_effort` only when supported).
  - `true` targets `{base_url}/responses` and sends Responses body with `model`, `stream`, `instructions`, ordered `input`, tool definitions/tool choice when tools enabled, and reasoning shape only when explicit reasoning support is available.
  - Tool-call continuation order is preserved: prior function call item before matching function_call_output/tool result.
  - Custom-provider Responses headers remain custom-provider headers only: no Codex `chatgpt-account-id`, `originator`, or `openai-beta`.
  - Failed-body diagnostics show sanitized endpoint/status context and do not leak API keys, bearer tokens, JWTs, or account ids.
- **Guardrails:**
  - Do not route Codex OAuth/access tokens to custom endpoints.
  - Do not reuse Codex-only body fields unless deliberately accepted for custom Responses mode; if `store: false` is included, keep it documented/tested as privacy-compatible behavior.
  - Do not change existing Chat Completions body semantics.
- **Verification:**
  - Add/update provider tests in `src/providers/openai.rs` and/or `src/providers/mod.rs` for default/false Chat Completions URL/body, true Responses URL/body, no-auth and env-backed auth headers, Responses tool continuation body order, diagnostics redaction, and `OpenAiCodexProvider` unchanged.
  - Added tests must have names matching focused filters below, or implementation verification must update the filter list before running it.
  - `cargo test request_construction`
  - `cargo test responses_endpoint_provider_streams`

### 4. Wire runtime provider construction and provider-local mixed modes

- **What:** Ensure selected custom provider's own config controls endpoint mode everywhere assistant-style custom providers are constructed, including normal assistant turns, compaction, and session-title generation when those paths use custom providers.
- **References:**
  - `src/agent_runner.rs::custom_provider_from_config`
  - `src/agent_runner.rs::provider_from_selection`
  - `src/agent_runner.rs::run_provider_once_streaming`
  - `src/compaction.rs::compaction_effective_config`
  - `src/compaction.rs::run_compaction`
  - `src/session_titles.rs`
  - `src/config/mod.rs::load_effective_provider_selection`
  - `src/config/mod.rs::EffectiveConfig::from_loaded_settings`
- **Acceptance criteria:**
  - Active provider `custom_providers.chat-provider.use_responses_endpoint=false` builds Chat Completions provider.
  - Active provider `custom_providers.responses-provider.use_responses_endpoint=true` builds Responses provider.
  - Two custom providers in one settings file can use different endpoint modes in same process based on selected provider.
  - Compaction override/inherited provider paths use the selected custom provider's endpoint mode, or are proven to call the same runner/provider construction seam.
  - Session-title provider paths use the selected custom provider's endpoint mode, or are proven to call the same runner/provider construction seam.
  - `openai-codex` ignores custom-provider settings entirely.
- **Guardrails:**
  - Do not add endpoint mode to `ProviderSelection`; keep selection provider/model only unless direct need appears.
  - Do not widen supported-provider behavior for unknown provider ids.
  - Do not change subagent provider sharing semantics; subagents should inherit already constructed provider behavior.
- **Verification:**
  - Add/update tests in `src/agent_runner.rs` for `custom_provider_from_config_uses_selected_endpoint_mode` or equivalent.
  - Add call-site tests for compaction/session-title only if inspection shows they bypass the already-tested construction seam.
  - Add config/effective-config mixed-provider test if not already covered by provider construction tests.
  - `cargo test custom_provider_from_config_uses_selected_endpoint_mode`
  - `cargo test custom_provider`

### 5. Preserve model catalog behavior

- **What:** Ensure custom-provider model discovery remains `{base_url}/models` and endpoint mode does not change cache identity except where existing cache fingerprint policy explicitly requires it.
- **References:**
  - `src/model_catalog.rs::refresh_model_catalog`
  - `src/model_catalog.rs::load_custom_provider_catalog`
  - `src/model_catalog.rs::read_custom_provider_catalog_cache`
  - `src/model_catalog.rs::custom_provider_catalog_cache_fingerprint`
  - `src/providers/openai.rs::OpenAiCompatibleProvider::build_model_catalog_request`
- **Acceptance criteria:**
  - Both false and true endpoint modes build `GET {base_url}/models` catalog requests.
  - Catalog auth still reads only configured custom provider API key env var or no-auth.
  - Catalog discovery does not hit `/responses` or `/chat/completions`.
  - Existing cache behavior remains stable unless a focused test proves endpoint mode must affect cache entries.
- **Guardrails:**
  - Do not introduce provider endpoint probing or endpoint-mode inference.
  - Do not change models.dev enrichment semantics.
  - Do not store secrets in catalog fixtures or diagnostics.
- **Verification:**
  - Add/update tests around `build_model_catalog_request`, `load_custom_provider_catalog`, and cache fingerprint as needed.
  - Include a true-mode catalog test proving `/models` URL.
  - Added model-catalog tests must match `model_catalog` filter, or the final verification filter must be adjusted.
  - `cargo test model_catalog`

### 6. Confirm streaming parser compatibility for Responses mode

- **What:** Reuse existing `StreamParser` behavior so custom Responses mode emits same `ProviderEvent` contract consumed by agent runtime.
- **References:**
  - `src/providers/stream.rs`
  - `src/providers/mod.rs` stream parser tests
  - `src/providers/openai.rs::stream_with_transport`
  - `src/agent.rs` event consumption paths if needed for context
- **Acceptance criteria:**
  - Responses-mode text deltas emit `ProviderEvent::TextDelta` exactly once for streamed text.
  - Responses-mode function call events emit `ProviderEvent::ToolCall` and matching `ProviderEvent::ResponseItem`/continuation data as currently expected by `AgentSession`.
  - Usage events are emitted when provider sends usable usage data.
  - Terminal `[DONE]`/`response.completed` produces one `ProviderEvent::Done` and clean EOF without duplicate done.
  - Existing Chat Completions stream coverage still passes.
- **Guardrails:**
  - Do not split parsers by endpoint mode unless tests prove shared parser cannot satisfy both protocols.
  - Do not drop Chat Completions streaming coverage.
  - Do not make parser depend on tool execution internals.
- **Verification:**
  - Add/update tests in `src/providers/mod.rs` for Responses text, usage, done, and function call chunks using `use_responses_endpoint=true` provider construction.
  - Added tests must match `responses_endpoint_provider_streams` and/or `stream_parser` filters, or final verification filters must be adjusted.
  - `cargo test responses_endpoint_provider_streams`
  - `cargo test stream_parser`

### 7. Update user-facing docs, examples, and governance cross-links

- **What:** Document `use_responses_endpoint` placement, default, custom-provider-only scope, `/v1` base URL rule, no-secret rule, model catalog `/models` stability, and openai-codex boundary.
- **References:**
  - `README.md`
  - `docs/features/configuration.md`
  - `docs/features/provider-authentication.md`
  - `config/example.settings.json`
  - `docs/prd/0051-configurable-custom-provider-endpoint-mode.md`
  - `docs/adr/0031-custom-provider-endpoint-selection-config.md`
- **Acceptance criteria:**
  - README mentions optional `custom_providers.<id>.use_responses_endpoint`, omitted/false Chat Completions, true Responses, `/v1` root, and `openai-codex` unaffected.
  - `docs/features/configuration.md` includes field in example, notes, and settings/auth classification table.
  - `docs/features/provider-authentication.md` explains default Chat Completions, opt-in Responses, model discovery `/models`, no auto-detection, and `/login custom-provider` v1 behavior.
  - `config/example.settings.json` remains valid JSON and includes only placeholder env var names, no secrets.
  - PRD/ADR cross-links point to existing filenames; PRD status/index changes occur only according to governance workflow if implementation starts/completes.
- **Guardrails:**
  - Do not include real API keys, OAuth tokens, bearer headers, account ids, auth output, or credential bodies.
  - Do not imply `base_url` can include endpoint suffixes.
  - Do not document `mc` as Cargo binary; shipped binary remains `magi-code`.
- **Verification:**
  - `python3 -m json.tool config/example.settings.json >/dev/null`
  - Manual grep/read docs for `use_responses_endpoint`, `/chat/completions`, `/responses`, `/models`, and `openai-codex` boundary.

### 8. Final implementation verification

- **What:** Run focused then broad checks after code/docs edits. Focused filters must match added/updated test names; if not, rename tests or update filters in the implementation summary before running.
- **References:** Whole touched surface.
- **Acceptance criteria:**
  - Formatting passes.
  - Focused custom-provider config and provider-construction tests pass.
  - Focused request-construction tests pass.
  - Responses streaming/parser tests pass.
  - Model-catalog tests pass.
  - Full test and check passes.
  - No dead imports/exports/props remain.
- **Guardrails:**
  - If a focused test fails, fix root cause before broad checks.
  - Do not claim verification without command output.
  - Do not skip failed docs/example JSON validation.
  - Do not leave test names outside intended focused filters unless final verification commands are adjusted.
- **Verification:**
  - `cargo fmt --check`
  - `cargo test custom_provider`
  - `cargo test request_construction`
  - `cargo test responses_endpoint_provider_streams`
  - `cargo test stream_parser`
  - `cargo test model_catalog`
  - `cargo test custom_provider_from_config_uses_selected_endpoint_mode`
  - `cargo test`
  - `cargo check`

## PRD Acceptance Mapping

| PRD-0051 acceptance area | Plan task(s) |
| --- | --- |
| Config field, default false, explicit true/false | Tasks 2, 4 |
| Invalid non-boolean config handling | Task 2 |
| Chat Completions default URL/body | Tasks 3, 4 |
| Responses opt-in URL/body | Tasks 3, 6 |
| Provider-local mixed modes | Task 4 |
| Compaction/session-title call-site propagation | Tasks 1, 4 |
| `openai-codex` unchanged | Tasks 3, 4, 7 |
| Base URL endpoint rejection | Task 2 |
| Tool-call continuation and streaming events | Tasks 3, 6 |
| Auth boundary/no fallback | Tasks 2, 3, 5 |
| Diagnostics redaction | Task 3 |
| Model catalog remains `/models` | Task 5 |
| Docs/examples | Task 7 |
| Automated tests and broad verification | Tasks 2-6, 8 |

## Key Assumptions

- `use_responses_endpoint` remains boolean for this implementation; future endpoint modes would need separate ADR/PRD or enum migration.
- Existing `ProviderEvent` contract can represent Responses-mode custom-provider events without adding agent-runtime event variants.
- Compaction and session-title flows either use `agent_runner` provider construction or can be surgically routed through the same config-derived custom-provider endpoint mode.

## Risks / Unknowns

- **Observed:** Current branch appears to already include target implementation pieces. Risk is plan execution duplicating work instead of auditing gaps first.
- **Observed:** PRD linked ADR filename differs from provided ADR filename. Fix during docs pass if governance docs are edited.
- **Unknown:** Final intended custom Responses body choice for `store: false` is an open question in PRD. Current observed implementation may use `store: false`; keep or change only with explicit decision.
- **Unknown:** Whether Responses-mode custom providers universally tolerate current tool schema and reasoning shape. Tests should verify local serialization contract; live compatibility remains provider-specific.
