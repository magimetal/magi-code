# Plan: Route view_image openai-codex Through Codex Backend

## Objective
Fix `view_image` when `tools.view_image.vision_model.provider = "openai-codex"` by sending OAuth requests to `https://chatgpt.com/backend-api/codex/responses` with Codex headers/body and parsing the Codex SSE stream, instead of sending ChatGPT OAuth tokens to `https://api.openai.com/v1/responses`.

## Documentation Decision
- **PRD:** skipped. Observed bugfix restoring intended `openai-codex` provider behavior inside existing `view_image` tool surface; no new user-facing setting, command, or workflow.
- **ADR:** skipped. Inferred implementation stays inside existing provider/tool auth and SSE architecture already documented by current Codex provider path.
- **RFC:** skipped. Research has selected one path: reuse existing Codex backend URL/header/account/SSE infrastructure.

## Current Evidence
- **Observed:** `src/tools/view_image.rs:32` defines `OPENAI_RESPONSES_URL = "https://api.openai.com/v1/responses"` and the `openai-codex` branch currently routes through `VisionProvider::OpenAiResponses` with that URL.
- **Observed:** `src/tools/view_image.rs` drops `ProviderCredential::OAuth { account_id, .. }` in `resolve_vision_config`, so `chatgpt-account-id` cannot be sent.
- **Observed:** `src/providers/mod.rs:33` defines `CODEX_RESPONSES_URL = "https://chatgpt.com/backend-api/codex/responses"`.
- **Observed:** `src/providers/openai/headers.rs::codex_sse_headers` already builds `authorization`, `chatgpt-account-id`, `originator: pi`, `openai-beta: responses=experimental`, `accept: text/event-stream`, `content-type: application/json`, and package user-agent.
- **Observed:** `src/providers/openai/bodies.rs::codex_responses_body` shows required Codex Responses envelope: `store:false`, `stream:true`, `text:{verbosity:"low"}`, `include:["reasoning.encrypted_content"]`.
- **Observed:** `src/providers/openai/codex.rs::codex_account_id_for` resolves account id from stored credential or JWT fallback via `extract_chatgpt_account_id`, but it is private to `OpenAiCodexProvider`.
- **Observed:** `src/providers/stream.rs::StreamParser` already parses SSE `data:` frames, emits `ProviderEvent::TextDelta` for `response.output_text.delta` via `/delta`, and requires terminal completion before EOF through `finish()`.
- **Observed:** `src/tools/view_image.rs` tests already cover current non-Codex paths and include `openai_codex_uses_responses_api_with_provider_keyed_oauth`, which must be rewritten to assert Codex backend routing.

## Target Behavior
1. `provider = "openai-codex"` uses `CODEX_RESPONSES_URL`, never `OPENAI_RESPONSES_URL`.
2. Codex requests include existing `codex_sse_headers(access_token, account_id)` headers.
3. Account id resolves from stored `ProviderCredential::OAuth.account_id`, with JWT fallback matching `OpenAiCodexProvider` behavior.
4. Codex body keeps current view-image multimodal input shape and adds Codex-required envelope fields.
5. Codex response parsing consumes SSE `response.output_text.delta` events and returns final concatenated text.
6. Existing `openai`, custom OpenAI-compatible, Anthropic, and Claude Code `view_image` paths retain their current URLs, headers, non-streaming response parsing, tests, and redaction behavior.

## SSE Parsing Approach
Use existing provider SSE parser, not a new parser.

- **Where:** `src/tools/view_image.rs`, importing `crate::providers::stream::{ProviderEvent, StreamParser}` or a small crate-private wrapper exposed from `src/providers` if module visibility requires it.
- **How:** read bounded successful Codex response body as UTF-8 text, feed it into `StreamParser` in chunks or one string, collect only `ProviderEvent::TextDelta(delta)`, call `finish()`, trim joined text, reject empty text.
- **Why:** `StreamParser` already supports Codex Responses SSE event boundaries, `[DONE]`, `response.completed`, malformed JSON diagnostics, terminal-completion validation, and `response.output_text.delta`. Reuse avoids duplicate SSE edge cases and keeps `view_image` aligned with main Codex provider stream semantics.
- **Non-goal:** true live incremental display for `view_image`; tool returns one final string, so buffering bounded SSE body is sufficient for this fix.

## Implementation Tasks

### 1. Split Codex view-image provider kind from standard OpenAI Responses
- **What:** Add a Codex-specific provider variant and keep standard API-key OpenAI Responses separate.
- **Where:** `src/tools/view_image.rs`, `VisionProvider` enum, `resolve_vision_config`, response parser dispatch in `view_image_with_http`.
- **Why:** Current shared `OpenAiResponses` variant causes ChatGPT OAuth tokens to use public OpenAI API URL and non-stream JSON parsing.
- **Acceptance criteria:**
  - `provider == OPENAI_CODEX_PROVIDER` produces a Codex-specific config carrying `access_token` and resolved `account_id`.
  - `provider == "openai"` still produces standard `OpenAiResponses { responses_url: OPENAI_RESPONSES_URL, api_key }`.
  - Parser dispatch can choose SSE parsing only for Codex.
- **Guardrails:**
  - Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
  - Do not alter custom provider, Anthropic, or Claude Code variant behavior.
- **Verification:**
  - `cargo test openai_codex_uses_codex_backend_with_provider_keyed_oauth`
  - `cargo test unsupported_providers_reject_without_consuming_global_api_keys_or_selected_model`

### 2. Reuse Codex account-id resolution
- **What:** Make existing Codex account-id logic reusable by `view_image`.
- **Where:** Prefer `src/providers/openai/codex.rs` by changing `codex_account_id_for` visibility to `pub(crate)` or adding `pub(crate) fn resolve_codex_account_id(access_token, account_id)`; alternatively move shared helper to `src/providers/openai/catalog.rs` near `extract_chatgpt_account_id`.
- **Why:** `view_image` must use stored `account_id` and JWT fallback exactly like `OpenAiCodexProvider`; duplicating the logic risks future auth divergence.
- **Acceptance criteria:**
  - Stored `account_id: Some("acct_123")` is used without requiring JWT parsing.
  - `account_id: None` with fake JWT resolves via `extract_chatgpt_account_id`.
  - Non-JWT token with no stored account id fails before HTTP with existing missing-account diagnostic.
- **Guardrails:**
  - Do not expose account ids or bearer tokens in debug strings, errors beyond existing generic missing-account text, metadata, or test output.
  - Do not change `AuthProviderRecord` or `ProviderCredential` schema.
- **Verification:**
  - Add/adjust unit tests in `src/tools/view_image.rs` for stored account id, JWT fallback, and missing account id preflight.

### 3. Build Codex request with shared URL and headers
- **What:** Update Codex request construction to use existing constants/header helper.
- **Where:** `src/tools/view_image.rs::build_vision_request`; import `CODEX_RESPONSES_URL` and `crate::providers::openai::headers::codex_sse_headers` if module visibility permits, otherwise expose a crate-private wrapper from provider layer.
- **Why:** Correct endpoint and headers prevent the `api.responses.write` scope failure and match main OpenAI Codex provider transport.
- **Acceptance criteria:**
  - Codex request URL equals `CODEX_RESPONSES_URL`.
  - Headers include `authorization`, `chatgpt-account-id`, `originator`, `openai-beta`, `accept: text/event-stream`, `content-type: application/json`, and package `user-agent`.
  - Standard `openai` request still has `accept: application/json`, standard public URL, and no `chatgpt-account-id`/`originator`/`openai-beta` headers.
- **Guardrails:**
  - Do not duplicate hard-coded `https://chatgpt.com/backend-api/codex/responses` in `view_image`.
  - Do not change non-Codex `json_headers()` behavior.
- **Verification:**
  - Rewrite current Codex characterization test to assert Codex URL and headers.
  - Keep `responses_request_body_contains_required_fields` passing for provider `openai`.

### 4. Build Codex body using existing envelope semantics and current multimodal input
- **What:** Add Codex-only body shape for `view_image` that preserves image input and adds required Codex Responses fields.
- **Where:** `src/tools/view_image.rs::build_vision_request`; consider a small helper `codex_view_image_body(model, system_prompt, prompt, media_type, base64)` in `src/tools/view_image.rs` or provider body module if visibility/ownership stays clean.
- **Why:** `codex_responses_body` cannot be used directly because `ProviderRequest` stores text chat messages, while `view_image` needs `input.content` array containing `input_text` and `input_image`; the envelope still must match Codex provider semantics.
- **Acceptance criteria:**
  - Codex body contains `model`, `store:false`, `stream:true`, `instructions`, `input`, `text:{verbosity:"low"}`, and `include:["reasoning.encrypted_content"]`.
  - `input[0].content` remains `[ {type:"input_text", text: prompt}, {type:"input_image", image_url:"data:<media>;base64,<base64>"} ]`.
  - No tool definitions, `tool_choice`, or `parallel_tool_calls` are added for `view_image`, because this one-shot vision request does not expose tool calling.
  - Standard OpenAI Responses body remains `stream:false` and non-Codex shape.
- **Guardrails:**
  - Do not change image size, media-type, path, response truncation, or redaction behavior.
  - Do not add prompt-cache or reasoning fields unless existing `view_image` settings already require them.
- **Verification:**
  - Codex body characterization test checks every required field and image data URL shape.
  - Existing redaction tests still prove image bytes/data URLs do not leak into result surfaces.

### 5. Return raw response text for Codex and JSON values for non-Codex paths
- **What:** Adapt the view-image HTTP boundary so Codex can parse SSE text while existing providers keep JSON parsing.
- **Where:** `src/tools/view_image.rs`, `VisionHttpClient` trait, `FakeVisionHttpClient`, `ReqwestVisionHttpClient`, and `post_json`/new helper names.
- **Why:** Current `post_json` always calls `serde_json::from_str`, which cannot handle SSE `data:` frames.
- **Acceptance criteria:**
  - HTTP layer can return successful response body as text/bytes before provider-specific parsing, or an enum such as `VisionHttpResponse::{Json(Value), Text(String)}`.
  - Non-success responses still read bounded body, redact secrets/data URLs, sanitize URL, and include status.
  - Cancellation during header wait and body read remains covered.
  - Existing tests using `FakeVisionHttpClient` require minimal, explicit updates.
- **Guardrails:**
  - Do not remove current body size bounds (`VISION_SUCCESS_BODY_MAX_BYTES`, `VISION_ERROR_BODY_MAX_BYTES`) or cancellation polling.
  - Do not log raw SSE content, bearer tokens, account ids, or image data URLs.
  - Do not change public tool result schema.
- **Verification:**
  - Existing `provider_error_echoing_base64_is_bounded_and_redacted` still passes.
  - Existing cancellation tests still pass.

### 6. Parse Codex SSE output text through `StreamParser`
- **What:** Add `parse_codex_sse_response(text: &str) -> anyhow::Result<String>` and use it for Codex.
- **Where:** `src/tools/view_image.rs`; existing parser source `src/providers/stream.rs`.
- **Why:** Codex backend returns SSE, and `view_image` needs final text from `response.output_text.delta` events.
- **Acceptance criteria:**
  - Parses fixture:
    - `data: {"type":"response.output_text.delta","delta":"hello"}\n\n`
    - `data: {"type":"response.output_text.delta","delta":" world"}\n\n`
    - `data: {"type":"response.completed","response":{}}\n\n`
    into `hello world`.
  - Accepts `[DONE]` when parser supports it.
  - Rejects malformed SSE JSON with parser diagnostic.
  - Rejects stream ending without terminal completion.
  - Rejects terminal stream with no text delta using a `codex vision SSE response contained no output text`-style error.
- **Guardrails:**
  - Do not duplicate `next_sse_event_boundary`, `[DONE]`, or JSON event parsing logic from provider stream code.
  - Do not emit reasoning summaries, usage, response items, or tool calls into `view_image` result content.
- **Verification:**
  - Add unit tests for happy path, malformed data, missing terminal completion, and empty text.
  - Existing `parsers_reject_empty_and_extract_text` can be extended or split to include Codex SSE parser.

### 7. Update Codex characterization test and preserve non-Codex regressions
- **What:** Replace the outdated test proving Codex uses public Responses with tests proving Codex uses backend SSE, then run targeted non-Codex tests.
- **Where:** `src/tools/view_image.rs` test module.
- **Why:** The existing test currently encodes the bug by asserting `OPENAI_RESPONSES_URL`; it must become the regression guard against recurrence.
- **Acceptance criteria:**
  - Rename `openai_codex_uses_responses_api_with_provider_keyed_oauth` to `openai_codex_uses_codex_backend_with_provider_keyed_oauth`.
  - Test seeds provider-keyed OAuth with access and account id, invokes `view_image_with_http`, returns Codex SSE fixture, and asserts result content.
  - Test asserts request URL is `CODEX_RESPONSES_URL`, `accept` is `text/event-stream`, `chatgpt-account-id` is present, and body has `stream:true`/`store:false`/`text.verbosity:"low"`/`include`.
  - Existing tests for `openai`, `local-vision`, Anthropic, Claude Code, redaction, truncation, cancellation, and validation remain passing.
- **Guardrails:**
  - Do not use live credentials or network in default tests.
  - Use fake tokens/account ids only; do not fixture real OAuth payloads.
- **Verification:**
  - `cargo test openai_codex_uses_codex_backend_with_provider_keyed_oauth`
  - `cargo test responses_request_body_contains_required_fields`
  - `cargo test anthropic_request_body_contains_required_fields`
  - `cargo test claude_code_request_body_and_oauth_headers_match_anthropic_messages_api`

### 8. Clean up dead code and run full verification
- **What:** Remove obsolete imports/constants/helpers created by the split and run repo verification.
- **Where:** `src/tools/view_image.rs`, any provider module visibility changes, tests.
- **Why:** Current rules require dead imports/unused exports removed before completion, and this change touches auth/transport code where regressions are high-impact.
- **Acceptance criteria:**
  - No unused imports, constants, variants, helpers, or test fixtures remain.
  - No raw secrets, bearer tokens, account ids, or data URLs are introduced into user-visible errors/results.
  - Full verification succeeds.
- **Guardrails:**
  - Do not broaden provider module public API beyond crate-private helpers needed by `view_image`.
  - Do not add async HTTP, new dependencies, new binary targets, or live tests.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

## Implementation Order
1. Add/adjust failing Codex tests first: routing, headers, body, SSE parser.
2. Expose/reuse account-id helper.
3. Split Codex provider kind from standard OpenAI Responses.
4. Switch Codex request construction to `CODEX_RESPONSES_URL` and `codex_sse_headers`.
5. Add Codex body envelope fields while preserving view-image input content.
6. Adapt HTTP return type for SSE text and JSON parsing separation.
7. Parse Codex SSE through `StreamParser` and reject missing text/completion.
8. Run targeted tests, remove dead code, run full verification.

## Risks / Unknowns
- **Risk:** `StreamParser` visibility may require a small crate-private re-export or helper. Keep it crate-private and avoid public API expansion.
- **Risk:** `codex_responses_body` cannot directly represent image content; implementation should reuse constants/header/account/parser and mirror the body envelope without forcing `ProviderRequest` to support multimodal content.
- **Risk:** Changing `VisionHttpClient` test seam can cause broad test churn. Keep seam small: one request in, bounded text/JSON response out.
- **Unknown:** Live backend may emit final text only in a `response.output_text.done` or completed `response.output` event for some models. Existing `StreamParser` handles multiple text locations; tests should include at least delta path from researched backend behavior.

## Final Acceptance Criteria
- `view_image` with `provider = "openai-codex"` no longer sends ChatGPT OAuth credentials to `api.openai.com/v1/responses`.
- Codex request uses backend URL, required headers, account id, streaming body, and current multimodal image input.
- Codex SSE response text is parsed from `response.output_text.delta` and returned as the tool result.
- Standard `openai`, custom OpenAI-compatible, Anthropic, and Claude Code view-image paths remain unchanged in behavior.
- New characterization tests fail on current code and pass after implementation.
- Full verification passes: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`.
