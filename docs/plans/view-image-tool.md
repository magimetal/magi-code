# View Image Tool Implementation Plan

## Objective

Add built-in `view_image` tool: absolute local image path + prompt -> settings-configured vision model -> system markdown prompt + image + user prompt -> model text response returned as tool result.

## Evidence

- Observed: `src/config/AGENTS.md` does not exist; `src/AGENTS.md` and `src/tools/AGENTS.md` read.
- Observed: PRD exists at `docs/prd/0063-built-in-view-image-tool.md`; status Draft; scope requires `view_image`, absolute path, prompt, configured vision model, bounded/sanitized diagnostics (`docs/prd/0063-built-in-view-image-tool.md:1-61`).
- Observed: ADR exists at `docs/adr/0042-view-image-tool-uses-tool-internal-vision-http-requests.md`; status Accepted; decision requires `tools.view_image.vision_model`, tool-internal blocking HTTP, OpenAI-compatible Chat Completions + Anthropic Messages first, no fallback to `selected_model` (`docs/adr/0042-view-image-tool-uses-tool-internal-vision-http-requests.md:48-83`).
- Observed: `base64 = "0.22"` already present; no new crate needed (`Cargo.toml:24-25`).
- Observed: existing provider conversation `ChatMessage.content` is string-only (`src/providers/request.rs:49-84` from research); use tool-internal request per ADR, not active provider stream.

## Decisions

### Settings shape

Use nested tool settings, not top-level `vision_model`, because this is tool-specific behavior and matches ADR-0042.

```json
{
  "tools": {
    "view_image": {
      "vision_model": {
        "provider": "openai-compatible-custom-provider-id",
        "model": "gpt-4.1-mini"
      },
      "absolute_paths": true,
      "max_image_bytes": 5242880
    }
  }
}
```

Exact Rust shape:

```rust
pub struct ViewImageToolSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision_model: Option<ViewImageVisionModelSettings>,
    #[serde(default = "default_true")]
    pub absolute_paths: bool,
    #[serde(default = "default_view_image_max_image_bytes")]
    pub max_image_bytes: u64,
}

pub struct ViewImageVisionModelSettings {
    pub provider: String,
    pub model: String,
}
```

Default `max_image_bytes`: `5 * 1024 * 1024` (`5_242_880`). Hard cap: `20 * 1024 * 1024` (`20_971_520`); reject configured `max_image_bytes == 0` or greater than hard cap. Missing `vision_model` = tool error. Do not fallback to `selected_model`, `MC_PROVIDER`, `MC_MODEL`, or active provider. Trim provider/model settings; reject empty, ASCII whitespace/control characters, and secret-looking values.

Response text cap: define `VIEW_IMAGE_RESPONSE_MAX_BYTES = 64 * 1024`. If provider text exceeds cap, truncate at UTF-8 boundary, append `\n\n[view_image response truncated at 65536 bytes]`, set metadata `truncated: true`, and persist/display only bounded text.

### Tool args schema

Canonical provider-visible tool name: `view_image`.

```json
{
  "path": "/absolute/path/to/image.png",
  "prompt": "Describe visible error text and likely UI state."
}
```

Use `path`, not `image_path`, to match existing tool arg conventions and user request wording. Runtime requires absolute path for v1 even though path resolver can handle relative paths elsewhere. PRD UX notes must be reconciled to use `path` before implementation handoff.

### Provider request shapes

OpenAI-compatible Chat Completions only:

```json
{
  "model": "gpt-4.1-mini",
  "stream": false,
  "messages": [
    { "role": "system", "content": "<prompts/view_image_system.md>" },
    {
      "role": "user",
      "content": [
        { "type": "text", "text": "<tool prompt>" },
        {
          "type": "image_url",
          "image_url": {
            "url": "data:image/png;base64,<base64>"
          }
        }
      ]
    }
  ]
}
```

Endpoint: custom provider `base_url + "/chat/completions"` only. Do not use Responses endpoint for v1, even if `use_responses_endpoint=true`.

Headers: `accept: application/json`, `content-type: application/json`, `user-agent: magi-code/<version>`, plus `authorization: Bearer <key>` when credential is API key. No auth header for custom no-auth.

Parse response: `choices[0].message.content` as string; empty/missing = error.

Anthropic Messages:

```json
{
  "model": "claude-3-5-sonnet-latest",
  "max_tokens": 4096,
  "stream": false,
  "system": "<prompts/view_image_system.md>",
  "messages": [
    {
      "role": "user",
      "content": [
        {
          "type": "image",
          "source": {
            "type": "base64",
            "media_type": "image/png",
            "data": "<base64>"
          }
        },
        { "type": "text", "text": "<tool prompt>" }
      ]
    }
  ]
}
```

Endpoint: `https://api.anthropic.com/v1/messages`. Headers: existing Anthropic API key style: `x-api-key`, `anthropic-version`, `content-type`, `user-agent`, `accept: application/json`.

Parse response: concatenate text from `content[]` blocks where `type == "text"`; empty = error.

### Media type detection

Infer from file extension after canonicalization. Supported v1 extensions:

- `.png` -> `image/png`
- `.jpg`, `.jpeg` -> `image/jpeg`
- `.gif` -> `image/gif`
- `.webp` -> `image/webp`

No MIME crate. Reject extensionless and unsupported formats before reading file.

## Prompt drafts

### `prompts/view_image_system.md`

```markdown
You analyze one local image for a coding agent.

Rules:
- Answer the user's prompt using only visible image evidence.
- Be specific about text, UI state, layout, diagrams, errors, colors, and coordinates when relevant.
- If evidence is unclear, say what is unclear and why.
- Do not claim access to files, metadata, EXIF, hidden layers, or surrounding context unless visible in the image.
- Do not reveal or transform sensitive text beyond what is needed to answer the prompt.
- Return concise plain text. No markdown table unless the user asks for one.
```

### `prompts/tools/view_image.md`

```markdown
Inspect one local image with the configured vision model and return a text answer.

Use this when screenshot, diagram, UI capture, chart, or other image content matters. Provide an absolute image path and a prompt describing exactly what details to inspect.

Arguments:
- `path`: absolute path to a supported image file (`png`, `jpg`, `jpeg`, `gif`, `webp`).
- `prompt`: specific question or inspection instructions for the image.

Notes:
- Requires `tools.view_image.vision_model` in settings.
- Reads and sends image bytes to the configured vision provider.
- Returns only the model's text response.
```

## File-by-file implementation tasks

### 1. Settings model

**What:** Add `ViewImageToolSettings` and `ViewImageVisionModelSettings`; add `ToolSettings.view_image`; export setting type.

**Where:**
- `src/config/settings.rs:108-126` add `pub view_image: ViewImageToolSettings` to `ToolSettings`.
- `src/config/settings.rs:134-160` either extend absolute path macro with `ViewImageToolSettings` only if no extra fields; preferred: dedicated struct near `BashToolSettings` because it has extra `vision_model` and `max_image_bytes`.
- `src/config/settings.rs:55-72` include default via `ToolSettings::default()` automatically.
- `src/config/mod.rs:27-35` export `ViewImageToolSettings` and `ViewImageVisionModelSettings` if public settings schema exposes peer types.
- `src/tools/runtime.rs:14-33`, `src/tools/runtime.rs:76-103`, `src/tools/runtime.rs:125-150` store/copy `view_image_absolute_paths`, `view_image_max_image_bytes`, `view_image_vision_model`.

**Why:** Vision model config must be durable, explicit, non-secret, and available to tool runtime without active provider fallback.

**Acceptance criteria:**
- `Settings` deserializes when `tools.view_image` omitted.
- `tools.view_image.vision_model.provider/model` deserialize.
- Empty/blank provider or model rejected at tool resolution time or settings validation with clear error.
- Provider/model values containing ASCII whitespace/control chars or secret-looking values are rejected.
- Default `absolute_paths = true`, `max_image_bytes = 5242880`.
- Configured `max_image_bytes` must be `1..=20971520`; zero/over-cap rejected before file read.

**Guardrails:**
- Do not store API keys in `settings.json`.
- Do not use top-level `vision_model`.
- Do not fallback to `selected_model`.

**Verification:**
- Update `src/tools/tests/settings.rs:3-70` for defaults, false values, runtime copy.
- Add config test for valid/invalid `tools.view_image.vision_model` and `max_image_bytes`.
- Add tests for blank provider/model, whitespace/control chars, secret-looking values, zero `max_image_bytes`, and over-hard-cap `max_image_bytes`.

### 1A. Runtime vision config wiring

**What:** Give `ToolRuntime` enough non-secret context to resolve `tools.view_image.vision_model` and provider auth without using active provider fallback.

**Where:**
- `src/agent/runner.rs:244-248` already has loaded `settings`; use that single loaded value.
- `src/agent/runner.rs:267-275` and `src/agent/runner.rs:499-508` currently call `ToolRuntime::new_with_settings(options.cwd, tool_settings.clone())`; replace with a constructor/builder that also passes `config.paths.clone()` and the full loaded `settings` or focused `ViewImageRuntimeConfig`.
- `src/tools/runtime.rs:14-33` add non-secret/copyable fields for `view_image_vision_model`, `view_image_absolute_paths`, `view_image_max_image_bytes`, `custom_providers`, and `paths` or enough auth-resolution context.
- `src/tools/runtime.rs:76-103` initialize those fields in production constructor.
- `src/tools/runtime.rs:125-150` preserve fields in `clone_for_cwd_with_subagent_depth` so child/subagent runtimes retain same `view_image` config.
- Keep `ToolRuntime::new_with_settings(cwd, ToolSettings)` as test convenience if feasible, but it should create runtime with no `view_image` provider config so missing-config tests stay simple.
- Update direct test call sites found by `rg "ToolRuntime::new_with_settings" src`: `src/agent/tests/tools_continuation.rs:844`, `src/subagents/tests.rs:1292`, `src/subagents/tests.rs:2374`, `src/tools/tests/settings.rs:56`, plus other tool tests using the convenience constructor.

**Why:** Current runtime receives only `ToolSettings`; it cannot read `settings.custom_providers`, `McPaths`, or auth state. `view_image` would be unable to resolve custom provider base URLs/env auth or Anthropic auth.

**Acceptance criteria:**
- Production runtime can resolve configured custom provider base URL and auth from loaded settings/auth.
- Subagent child runtimes retain same `view_image` config after cwd/depth clone.
- Missing/blank provider/model fails before HTTP.
- Active provider/model/env overrides do not affect `view_image` selection.

**Guardrails:**
- Do not read settings repeatedly per tool call if runtime already has loaded settings context.
- Do not store credentials in `ToolRuntime`; resolve credential immediately before request or store only non-secret config plus `McPaths`.
- Do not let `MC_PROVIDER`, `MC_MODEL`, or active `EffectiveConfig.provider/model` influence `view_image`.

**Verification:**
- Unit test runtime built from settings resolves a custom provider and no-auth/custom env-backed auth.
- Unit test subagent clone preserves view_image config.
- Unit test active provider/env selected model does not alter `view_image` request target.

### 2. Tool contract, args, schema

**What:** Register `view_image` as built-in provider-visible capability with strict args.

**Where:**
- `src/tools/contract.rs:1-30` add `arg_key::PROMPT`.
- `src/tools/contract.rs:32-68` add display labels: `PROMPT`, `PROVIDER`, `MODEL`, `MEDIA_TYPE`, `IMAGE_BYTES`.
- `src/tools/contract.rs:70-125` add metadata keys: `prompt_chars`, `provider`, `model`, `media_type`, `image_bytes` if not reused.
- `src/tools/contract.rs:145-157` add `tool_name::VIEW_IMAGE = "view_image"`.
- `src/tools/args.rs:29-36` add `ViewImageArgs { path: String, prompt: String }` near read args.
- `src/tools/args.rs` add `impl ViewImageArgs { validate(mut self) -> anyhow::Result<Self> }` trimming both fields; reject empty; require `PathBuf::from(&path).is_absolute()`.
- `src/tools/capability.rs:17-30` add `ToolCapability::ViewImage`.
- `src/tools/capability.rs:32-44` update array to `[ToolCapability; 12]`; place after `Read` so image inspection sits near file-read capabilities.
- `src/tools/capability.rs:47-60` add canonical mapping.
- `src/tools/capability.rs:81-245` add top-level object schema: `path` string minLength 1, `prompt` string minLength 1; required both; `additionalProperties:false`; include `x-maxImageBytes` default.
- `src/tools/capability.rs:303-318` add prompt markdown include in expected description test.
- `src/tools/capability.rs:372-394` add `view_image_dispatch_name_and_schema_are_registered` test.

**Why:** Provider must know exact callable tool schema; dispatcher must reject malformed/unknown args before local/provider work.

**Acceptance criteria:**
- Tool definitions include `view_image` exactly once.
- Schema requires `path` and `prompt`.
- Unknown arg fields fail via `deny_unknown_fields`.
- Empty/relative path/prompt rejected before provider request.

**Guardrails:**
- No aliases for `view_image` in v1.
- Do not expose base64/image bytes in schema, metadata, or result.

**Verification:**
- Update `src/tools/tests/bash.rs:90-104` expected tool names/count from 11 to 12.
- Update `src/providers/mod.rs:783-790` tool schema count/order.
- Add dispatch tests in `src/tools/tests/settings.rs` or new focused `src/tools/tests/view_image.rs`.

### 3. Prompt assets

**What:** Add tool description prompt and tool-internal system prompt.

**Where:**
- New `prompts/tools/view_image.md` with draft above.
- New `prompts/view_image_system.md` with draft above.
- `src/tools/descriptions.rs:3-13` add `const VIEW_IMAGE: &str = include_str!("../../prompts/tools/view_image.md");`.
- `src/tools/descriptions.rs:15-29` add match arm.
- `src/tools/view_image.rs` include system prompt with `include_str!("../../prompts/view_image_system.md")`.

**Why:** Tool descriptions are provider-visible instructions; system prompt controls vision response behavior.

**Acceptance criteria:**
- `descriptions_match_bundled_markdown_sources` passes.
- Provider definition description equals `prompts/tools/view_image.md`.
- Vision request system field/message equals trimmed `prompts/view_image_system.md`.

**Guardrails:**
- Do not load user override via generic prompt registry for v1; system prompt is tool-internal.
- Keep tool description concise; no examples containing real local paths/secrets.

**Verification:**
- Existing `src/tools/capability.rs:321-326` description test expanded.
- Request-body tests assert system prompt content included.

### 4. Runtime module and dispatch

**What:** Add `src/tools/view_image.rs`; wire dispatch.

**Where:**
- `src/tools/mod.rs:8-22` add `mod view_image;`.
- `src/tools/dispatch.rs:3-6` import `ViewImageArgs`.
- `src/tools/dispatch.rs:46-83` add `ToolCapability::ViewImage => self.view_image(serde_json::from_value::<ViewImageArgs>(arguments)?.validate()?, &context.cancellation)`.
- New `src/tools/view_image.rs` implementing `impl ToolRuntime { pub(super) fn view_image(...) -> anyhow::Result<ToolResult> }`.

**Why:** Tool call must execute through same built-in dispatch/context/cancellation path as other tools.

**Acceptance criteria:**
- `runtime.dispatch("view_image", json!({...}))` reaches implementation.
- Unknown fields and validation errors return normal failed `ToolResult` with empty metadata.
- Success result has `tool_name == "view_image"`, `success == true`, content = vision text.

**Guardrails:**
- Do not bypass `dispatch_with_context` cancellation check.
- Do not spawn subprocesses.
- Do not mutate filesystem.

**Verification:**
- Unit test with fake HTTP helper: valid dispatch returns text.
- Unit test missing config returns failure before attempting HTTP.

### 5. File/path/image validation

**What:** Validate absolute readable regular file, size, and media type before reading/base64.

**Where:**
- `src/tools/fs.rs:19-53` add `ExistingPathPolicy::view_image(allow_absolute_paths)` with setting name `tools.view_image.absolute_paths`, or add `ToolRuntime::resolve_existing_for_view_image`.
- `src/tools/fs.rs:55-77` reuse `resolve_existing_path` for canonicalization and cwd policy.
- `src/tools/view_image.rs` after path resolution: `fs::metadata`, `metadata.is_file()`, `metadata.len() <= self.view_image_max_image_bytes`, `fs::read`, second length check.

**Why:** Prevent directory reads, unsupported binary exfiltration, and oversized base64 memory blowup.

**Acceptance criteria:**
- Reject relative path even when `absolute_paths=true`.
- If `tools.view_image.absolute_paths=false`, reject every call before canonicalization because v1 requires absolute input and the setting is an explicit safety opt-out.
- Reject missing file, directory, unsupported extension, unreadable file, oversized image.
- Reject files above configured `max_image_bytes` and reject config above hard cap `20971520`.
- Accept small `.png`, `.jpg`, `.jpeg`, `.gif`, `.webp` regular files.

**Guardrails:**
- Do not follow special handling for symlinks beyond existing canonical path policy; canonicalization is acceptable for reads but final target must be regular file.
- Do not inspect image pixels or parse file format; extension inference only.

**Verification:**
- New tests with `tempfile`: relative path, disabled absolute path, dir, missing, unsupported `.txt`, oversized, valid tiny bytes.

### 6. Base64 encoding and media type

**What:** Encode file bytes with existing `base64` crate; infer MIME from extension.

**Where:**
- `src/tools/view_image.rs`: `use base64::{Engine as _, engine::general_purpose::STANDARD};`.
- `src/tools/view_image.rs`: helper `media_type_for_path(path: &Path) -> anyhow::Result<&'static str>`.

**Why:** OpenAI and Anthropic vision APIs both accept base64 image payloads; dependency already exists.

**Acceptance criteria:**
- Encoded payload equals `STANDARD.encode(bytes)`.
- Media type maps exactly to supported extension list.
- Unsupported extension fails before HTTP.

**Guardrails:**
- No new external crate.
- Never place base64 in `ToolResult.content`, metadata, display, errors, sessions, or logs.

**Verification:**
- Unit test `media_type_for_path` all supported extensions including uppercase via `to_ascii_lowercase`.
- Unit test request body contains expected base64 only inside captured fake request.

### 7. Vision HTTP helper

**What:** Implement focused non-stream JSON POST helper for vision requests.

**Where:**
- Preferred: extend `src/providers/transport.rs:29-44` with a `post_json_cancellable` method on `HttpTransport` or add `pub(crate)` shared helper used by both stream and view-image code. Extract private timeout/error-body/redaction pieces rather than duplicating them.
- Production implementation uses existing `reqwest::blocking` client path in `src/providers/transport.rs:49-94` style and the same provider timeout/error-body behavior from `src/providers/transport.rs:15-19`, `src/providers/transport.rs:72-87`.
- For unit tests, either implement a small fake `HttpTransport::post_json_cancellable` or inject a focused `VisionHttpClient` wrapper over that method.
- If editing provider trait causes too much churn, keep trait local to `src/tools/view_image.rs` but copy no private transport logic silently; add a TODO-free explicit helper extraction.

**Why:** Existing `HttpTransport` only streams chunks (`src/providers/transport.rs:29-44`, `src/providers/transport.rs:49-94`); `view_image` needs one JSON response and should not reimplement a second provider timeout/redaction stack.

**Acceptance criteria:**
- Sends blocking POST with JSON body and headers.
- Applies 10s connect timeout, 90s response timeout/read timeout, cancellation polling where feasible.
- Non-2xx returns sanitized bounded error including status and redacted body.
- Parses JSON response; malformed JSON returns clear bounded error.

**Guardrails:**
- Do not use active `Provider` stream.
- Do not print/log raw request/response bodies.
- Do not include credentials in errors.

**Verification:**
- Fake client tests for success, non-2xx, malformed JSON, timeout/cancel path if helper supports cancellation injection.
- Optional local tiny HTTP server only if existing test style supports it; otherwise trait fake is enough.

### 8. Provider-specific request builders

**What:** Build OpenAI-compatible and Anthropic vision request payloads from settings/auth/provider config.

**Where:**
- `src/tools/view_image.rs`: helpers:
  - `resolve_vision_config(&self) -> anyhow::Result<ViewImageVisionConfig>`.
  - `build_openai_compatible_vision_request(...) -> VisionHttpRequest`.
  - `build_anthropic_vision_request(...) -> VisionHttpRequest`.
  - `parse_openai_compatible_vision_response(Value) -> anyhow::Result<String>`.
  - `parse_anthropic_vision_response(Value) -> anyhow::Result<String>`.
- `src/config/mod.rs:169-192` or exported `read_settings` + `resolve_provider_credential` (`src/config/mod.rs:11-14`) for auth resolution.
- `src/config/custom_provider_config.rs:7-30` for custom provider `base_url` and `api_key_env_var`.
- `src/providers/openai/compatible.rs:33-53` shows custom provider endpoint pattern.
- `src/providers/anthropic.rs:20-23`, `src/providers/anthropic.rs:118-129` show endpoint/header constants.
- `src/providers/openai/headers.rs:3-16` has package UA and bearer header pattern.

**Why:** Different provider families require different image block shapes; settings provider id determines request format.

**Acceptance criteria:**
- Custom provider id present in `settings.custom_providers`: use `{base_url}/chat/completions`, auth from env or no-auth per existing config.
- Built-in `anthropic`: use Anthropic endpoint and API key from `ANTHROPIC_API_KEY` or provider-keyed auth.
- Built-in `openai-codex`, `claude-code`, and non-custom `openai`: reject as unsupported for `view_image` v1 with clear error before credential resolution.
- Unknown non-custom provider: reject before calling `resolve_provider_credential`, so `MC_API_KEY`/CLI API key cannot be accidentally routed.
- Provider resolution order: exact allowed match only: first built-in `anthropic`, then custom provider id, else unsupported. To remove collision ambiguity, extend `validate_custom_provider_id` in `src/config/custom_provider_config.rs:75-93` to reserve all built-in/provider-family ids used by settings resolution: `openai-codex`, `anthropic`, `claude-code`, and `openai`. Add tests proving custom providers cannot be registered with those ids.

**Guardrails:**
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`, Anthropic, Claude Code, `openai`, unknown providers, or any unsupported provider.
- Do not infer endpoint from model string.
- Do not use custom provider `use_responses_endpoint` for vision v1.

**Verification:**
- OpenAI-compatible body test asserts endpoint, headers, `stream:false`, system prompt, user text block, `image_url.url` data URL.
- Anthropic body test asserts endpoint, headers excluding raw secret in debug, `stream:false`, `system`, image source block, text block.
- Unsupported provider tests for `openai-codex`, `claude-code`, unknown provider.

### 9. Tool result, metadata, display

**What:** Return model text as tool result; add safe local metadata/display labels.

**Where:**
- `src/tools/view_image.rs`: construct `ToolResult`:
  - `content`: parsed response text, trimmed, capped at `VIEW_IMAGE_RESPONSE_MAX_BYTES = 64 * 1024`, UTF-8 safe truncation marker appended when capped.
  - `metadata`: `path`, `provider`, `model`, `media_type`, `image_bytes`, `prompt_chars`, `truncated`; never base64.
  - `display`: default.
- `src/tool_display.rs:227-380` add metadata branch for `ToolCapability::ViewImage`.
- `src/tool_display.rs:583+` add `tool_label` branch: `view_image <path>`.
- `src/tool_display.rs:716+` if summary metadata helpers exist below read window, add concise summary fields.
- `src/tools/contract.rs:32-68`, `src/tools/contract.rs:70-125`, `src/tools/contract.rs:127-143` add labels/keys as needed.

**Why:** Users need concise local display without leaking image bytes or provider secrets; provider sees text tool result only.

**Acceptance criteria:**
- Display block shows sanitized `PATH`, `PROVIDER`, `MODEL`, `MEDIA_TYPE`, `IMAGE_BYTES`, `TRUNCATED` when true.
- Output preview is model text only, capped at 64 KiB plus truncation marker.
- Failure results do not include request body, base64 data URL, auth headers, or raw credentials.
- Session JSONL and hook payloads can contain only bounded tool args/result metadata/text; never image bytes/base64/provider headers.

**Guardrails:**
- Do not include prompt text in activity summary if it may contain secrets; only `prompt_chars`.
- Do not include base64, request JSON, or response headers in metadata.

**Verification:**
- `tool_display` unit test: redacts path-like sensitive text via existing redactor and never shows base64/headers.
- Failure test with provider body containing `Bearer secret` redacts to `[REDACTED]` or equivalent existing behavior.
- Add oversized response test: result content <= cap + marker, metadata `truncated=true`, display/session/hook payloads contain marker but not removed overflow.
- Add session persistence test around `src/agent/session_persistence.rs`/`src/sessions/mod.rs` event payloads proving no base64 data URL appears after a successful `view_image` call.
- Add hook lifecycle test around `src/agent/tool_lifecycle.rs`/`src/hooks` proving before/after hook payloads never include image bytes/base64/provider request body.

### 10. Documentation

**What:** Document settings, behavior, supported providers/formats, limits, and examples.

**Where:**
- `README.md` focused tool/settings section.
- If there is existing tool docs section, add `view_image` there instead of making new docs topology.
- Link or mention PRD/ADR only if README convention already does; do not over-document governance.

**Why:** Users must know how to configure the vision model and that image bytes are sent to the configured provider.

**Acceptance criteria:**
- README shows exact `tools.view_image.vision_model` JSON.
- README says no fallback to active model.
- README lists supported extensions and default max bytes.
- README states image bytes are sent to configured provider.

**Guardrails:**
- No real API keys, account IDs, local private paths, or real screenshots.
- Do not promise providers beyond OpenAI-compatible custom providers and Anthropic.

**Verification:**
- Manual README read-through and `rg "view_image|vision_model" README.md docs/prd docs/adr`.

### 11. Tests and verification

**What:** Add focused tests for schema, args, settings, validation, request bodies, parsing, display, and redaction.

**Where:**
- `src/tools/capability.rs:299-408` for schema/description tests.
- `src/tools/tests/settings.rs:3-70` for settings/runtime default propagation.
- New `src/tools/tests/view_image.rs` or existing `src/tools/tests/*` module registration for dispatch/path/provider tests.
- `src/providers/mod.rs:783-790` and `src/tools/tests/bash.rs:90-104` update hardcoded tool count/order.
- Optional provider-specific tests near `src/providers/openai/tests.rs` only if helper moved into providers.

**Why:** This feature touches provider-visible schema, config, file safety, auth, HTTP, and display; each boundary needs proof.

**Acceptance criteria:**
- Tests prove no HTTP attempted on validation/config failures.
- Tests prove request bodies include system prompt, user prompt, and image only inside fake request.
- Tests prove response parsing returns text and rejects empty.
- Tests prove no base64 appears in tool result/metadata/display/session JSONL/hook payloads.
- Tests prove output text is capped at `VIEW_IMAGE_RESPONSE_MAX_BYTES`, truncates at UTF-8 boundary, and records `truncated=true`.
- Tests prove unsupported/unknown providers are rejected before auth resolution and cannot consume `MC_API_KEY` accidentally.

**Guardrails:**
- No live network tests in default suite.
- Test fixtures synthetic and tiny; no real screenshots.
- No credential literals beyond obvious fake strings, with redaction assertions.

**Verification commands:**

```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

## Risk register

| Risk | Impact | Mitigation | Verification |
|---|---|---|---|
| Base64/image bytes leak to sessions/display/hooks | Secret/data exposure | Keep bytes local to request builder; metadata excludes body; tests search outputs | Redaction/no-base64 tests over result/display/session/hook payloads |
| Wrong provider endpoint for custom providers | Tool fails despite config | Support only Chat Completions v1; reject Responses-only explicitly | Request URL tests |
| Missing vision config causes hidden fallback | Surprise provider billing/data routing | Treat missing `vision_model` as hard error | Missing config test |
| Runtime lacks custom provider/auth context | Tool cannot resolve configured model/auth | Wire `ToolRuntime` with loaded settings/custom providers/McPaths or focused config | Runtime resolution + clone tests |
| Unsupported provider consumes ambient API key | Secret/billing misroute | Match allowed provider ids before credential resolution | Unknown/openai/openai-codex/claude-code tests with `MC_API_KEY` set |
| Provider id collision (`anthropic` custom provider, etc.) | Wrong endpoint/auth routing | Reserve `openai-codex`, `anthropic`, `claude-code`, and `openai` in `validate_custom_provider_id`; resolve built-in Anthropic before custom providers | Custom provider id validation tests + `view_image` provider resolution tests |
| Oversized image causes memory/provider failure | OOM/slow network | Config default cap + hard cap + metadata/read length checks | Config cap + oversize tests |
| Oversized model response persists unbounded text | Huge JSONL/provider continuation/display | 64 KiB result cap + marker + metadata | Response cap/session/display tests |
| `src/config/AGENTS.md` absent | Planning context gap | Follow root + `src/AGENTS.md`, `src/tools/AGENTS.md`; note absence | Plan evidence |
| Tool count/order hardcoded at 11 | Failing provider schema tests | Update count/order tests to 12 | `cargo test` |
| Anthropic/OpenAI response shape variants | Empty or malformed parse | Parse minimal documented non-stream text paths; return clear errors | Parser tests |
| PRD arg-name mismatch (`image_path` vs `path`) | Docs/schema confusion | Update PRD UX note via document-authoring before implementation | PRD readback + README/schema tests |

## Implementation sequence

1. Settings structs, validation, hard caps, and runtime config wiring.
2. Tool args/capability/schema/description registration.
3. Prompt files.
4. `view_image` runtime with validation and fake HTTP trait/helper.
5. Shared non-stream JSON HTTP helper or extracted provider transport helper.
6. OpenAI-compatible request/parse.
7. Anthropic request/parse.
8. Output cap, display metadata, no-base64 session/hook tests.
9. README.
10. PRD arg-name/status already reconciled; confirm no `image_path` remains.
11. Full test pass and dead-code cleanup.

## Definition of done

- PRD-0063 acceptance criteria satisfied or explicitly deferred.
- ADR-0042 constraints followed.
- `view_image` works through normal tool dispatch with configured vision model.
- No dead imports/exports/files left.
- Verification commands pass with evidence.
