# ADR-0044: View Image Tool Uses Tool-Internal Vision HTTP Requests

- **Status:** Accepted; Claude Code scope superseded by [ADR-0057](0057-remove-claude-code-subscription-provider.md)
- **Date:** 2026-06-20
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0063](../prd/0063-built-in-view-image-tool.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0018](0018-codex-oauth-and-custom-chat-completions-provider-boundary.md); [ADR-0020](0020-per-tool-absolute-path-settings-default-to-allowed.md); [ADR-0031](0031-custom-provider-endpoint-selection-config.md); [ADR-0057](0057-remove-claude-code-subscription-provider.md); [`src/config/settings.rs`](../../src/config/settings.rs); [`src/tools/`](../../src/tools/); [`src/providers/`](../../src/providers/)
- **Supersedes:** None


## Context

PRD-0063 adds a built-in `view_image` tool. The tool accepts an absolute local image path plus a prompt, reads and base64-encodes the image, sends a controlled system markdown prompt, the image payload, and the user prompt to a configured vision model, then returns the model text as the tool result.

This crosses existing boundaries in three places:

1. The durable non-secret settings schema needs a tool-specific vision model selector and safety limits under `tools.view_image`.
2. The tool runtime needs a provider subrequest that contains image blocks, while current provider conversation plumbing is optimized for the main agent turn and string-only `ChatMessage` content.
3. The request should reuse existing provider/auth configuration without allowing image bytes, provider secrets, or raw HTTP diagnostics to leak into sessions, hooks, logs, or display metadata.

Existing OpenAI-compatible custom providers are configured in `settings.json` and typically target Chat Completions per ADR-0018. Anthropic is also an existing supported provider family with a Messages API. Both support non-streaming vision requests, but their image payload shapes differ. The main active provider stream should stay focused on the current assistant turn; `view_image` needs a single blocking subrequest whose result becomes one tool result.

## Decision Drivers

- Keep image payload support local to `view_image` instead of widening every provider conversation item to support multimodal content before there is broader need.
- Reuse existing provider id, model id, auth, custom-provider base URL, and no-auth/custom auth resolution rules.
- Keep vision model selection explicit and durable; do not silently use the main selected chat model.
- Preserve ADR-0008: settings contain non-secret runtime configuration only, never API keys or image bytes.
- Preserve ADR-0020 path safety style with a per-tool absolute-path setting.
- Bound binary reads before base64 encoding to avoid turning a vision tool into arbitrary large-file exfiltration.
- Avoid streaming complexity because the tool only needs the final model text as its result.

## Options Considered

### Option A: Extend the active provider stream and conversation model for image blocks

- Pros: One provider abstraction handles both normal chat and vision tool calls; future multimodal main-chat support could reuse the same content blocks.
- Cons: Requires widening `ChatMessage`/provider conversation content beyond strings, changing provider serialization for main turns, replay, tests, and streaming semantics even though v1 needs only one tool-internal request.

### Option B: Implement a tool-internal one-off blocking vision HTTP request

- Pros: Smallest boundary change; image payloads stay inside the tool; no main provider stream or session replay schema expansion; request/response redaction can be tailored to binary vision handling; OpenAI-compatible and Anthropic non-stream shapes can be implemented directly.
- Cons: Duplicates some request construction and response parsing logic near provider code; future broad multimodal chat support may need a separate provider abstraction later.

### Option C: Shell out to an external image/vision command

- Pros: Avoids adding provider-specific HTTP payload code in the Rust runtime.
- Cons: Adds user setup burden, weaker auth reuse, less predictable errors, harder redaction, and no first-class settings/tool lifecycle integration.

## Decision

Chosen: **Implement `view_image` with a tool-internal one-off blocking vision HTTP request.**

Add typed non-secret settings under `tools.view_image`:

```json
{
  "tools": {
    "view_image": {
      "vision_model": {
        "provider": "openai",
        "model": "gpt-4.1-mini"
      },
      "absolute_paths": true,
      "max_image_bytes": 5242880
    }
  }
}
```

`vision_model.provider` names an existing configured provider family or custom provider id. `vision_model.model` is the vision-capable model id to send. Missing `vision_model` is a configuration error; the tool must not fall back to `selected_model`, the active conversation provider, or an implicit default.

`tools.view_image.absolute_paths` defaults to `true`, matching ADR-0020's per-tool default-allowed pattern. PRD-0063 requires absolute image paths in v1. Setting this field to `false` keeps those paths bounded to runtime cwd, while `true` also permits paths outside cwd.

`tools.view_image.max_image_bytes` is a non-secret local read limit. The tool checks file metadata/read size before base64 encoding and fails with a bounded diagnostic when the image exceeds the configured limit. The setting controls only the maximum local image bytes read; it does not store image bytes or provider payloads.

The tool-internal request supports these provider paths first:

- **OpenAI Responses (`openai-codex` and `openai`):** `POST https://api.openai.com/v1/responses`, `stream: false`, controlled system markdown prompt in `instructions`, and user content containing an `input_text` prompt plus an `input_image` data URL built from detected MIME type and base64 bytes. `openai-codex` uses the same provider-keyed OAuth credential path as the main Codex provider. `openai` uses direct OpenAI API-key credentials.
- **Claude Code:** `POST https://api.anthropic.com/v1/messages`, `stream: false`, Claude Code system prefix plus controlled system markdown prompt in `system`, user content containing an Anthropic image source block plus text block, and Claude Code auth headers. OAuth credentials come from macOS Keychain service `Claude Code-credentials` or `~/.claude/.credentials.json`; provider-keyed API-key auth in `auth.json` remains fallback and bills Anthropic API credits.
- **OpenAI-compatible custom providers:** `POST {base_url}/chat/completions`, `stream: false`, existing custom-provider auth/no-auth rules, system markdown prompt as a system message, and user content containing text plus an `image_url` data URL built from detected MIME type and base64 bytes.
- **Anthropic:** `POST https://api.anthropic.com/v1/messages`, `stream: false`, existing Anthropic API-key resolution, system markdown prompt in `system`, and user content containing an `image` source block with base64 bytes plus a text block.

OpenAI Responses vision is part of this decision because Responses supports `input_image` content blocks. Other provider-specific multimodal formats are not part of this decision. If later needed, add support explicitly rather than inferring endpoint shape from host, model id, or provider name.

The HTTP subrequest must use existing blocking runtime conventions and package user-agent behavior where practical. It may share small auth/header/base-url helpers with provider modules, but it must not call the active streaming provider path or append image blocks to normal conversation replay. The final text response becomes the normal tool result; image bytes, base64 data URLs, request bodies, raw response headers, and credentials must not be persisted or displayed.

## Consequences

- **Positive:** `view_image` can ship without broad multimodal provider-stream refactoring.
- **Positive:** Main conversation replay remains string/tool-result oriented and does not gain binary payload persistence risk.
- **Positive:** Users get explicit settings for provider/model, absolute path policy, and byte cap.
- **Positive:** OpenAI Responses users can use `view_image` through first-class `input_image` blocks without routing image payloads through main conversation replay.
- **Negative:** Some provider request/response logic is specialized for `view_image` instead of centralized in the provider trait.
- **Negative:** If the project later supports multimodal main-chat messages, this tool-internal path may need extraction into a shared multimodal request builder.
- **Follow-on constraints:** Do not log or persist image bytes/base64 payloads. Do not route `view_image` through `selected_model`. Do not infer vision endpoint mode from model names. Do not store provider credentials in `settings.json`.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API service.
- **apps/web:** Not applicable; no web UI is involved.
- **packages/shared:** Not applicable as named; equivalent shared contract is the typed settings schema and tool request contract.
- **packages/utils:** Not applicable as named; small helpers may live near `src/tools/` or `src/providers/` but should not become generic abstractions without another caller.
- **Migration/ops:** Existing `~/.mc/settings.json` files deserialize with `tools.view_image` absent. Absence means `view_image` reports missing vision-model configuration when called. No migration is required and no secrets are added.

Expected source and documentation impact:

- `src/config/settings.rs`: add `ViewImageToolSettings` under `ToolSettings` with optional `vision_model`, default `absolute_paths: true`, and defaulted `max_image_bytes` validation/defaulting.
- `src/tools/`: add `view_image` schema, dispatch, absolute-path/file/type/byte validation, base64 encoding, sanitized provider error handling, bounded output, and tool display metadata.
- `src/providers/` or a focused helper module: build non-stream OpenAI-compatible Chat Completions and Anthropic Messages vision requests using existing auth/custom-provider configuration.
- `src/agent/` and session/hook surfaces: preserve normal tool-result lifecycle while ensuring image bytes and raw provider payloads are never persisted.
- `README.md`: document the settings shape, required provider/model configuration, path and size behavior, supported provider families, and no-fallback/no-secret rules.

## Verification

- **Automated:** Config tests prove `tools.view_image.vision_model`, `absolute_paths`, and `max_image_bytes` deserialize/default correctly and reject invalid provider/model/limit values.
- **Automated:** Tool schema tests prove `view_image` requires exactly an absolute image path and prompt, rejects unknown properties, and reports missing configuration clearly.
- **Automated:** Path and file tests prove relative paths, outside-cwd paths when `absolute_paths` is disabled, directories, missing files, unsupported types, unreadable files, and oversized images fail before provider submission, while cwd-contained absolute paths remain usable.
- **Automated:** Request-construction tests prove OpenAI Responses, OpenAI-compatible Chat Completions, Anthropic Messages, and Claude Code Anthropic Messages bodies include the controlled system markdown prompt, MIME-correct base64 image block, and user prompt with `stream: false`.
- **Automated:** Redaction/persistence tests prove credentials, request headers, raw bodies, image bytes, and base64 data URLs do not appear in tool results, sessions, hooks, logs, display metadata, or snapshots.
- **Manual:** In an isolated `MC_HOME`, configure one OpenAI-compatible custom provider and one Anthropic vision model; run `view_image` against a small local PNG and confirm the tool returns text while diagnostics stay bounded and secret-free.

## Notes

This ADR intentionally does not make `view_image` a generic multimodal provider abstraction. The first implementation has one job: inspect one local image through one configured vision model and return text. Broader multimodal chat, multiple images, remote URLs, image generation, OCR pipelines, and provider auto-detection need separate product and architecture decisions.

Keep test fixtures synthetic and tiny. Real screenshots can accidentally contain secrets; base64 makes those secrets portable and unpleasant.

## Status History

- 2026-08-13: Clarified that `absolute_paths = false` keeps absolute image paths cwd-bounded instead of disabling path input.
- 2026-06-20: Accepted
- 2026-06-20: Added Claude Code direct Anthropic Messages support using Claude Code OAuth headers with API-key fallback.
- 2026-08-23: Claude Code scope superseded by [ADR-0057](0057-remove-claude-code-subscription-provider.md); historical provider and OAuth details retained.
