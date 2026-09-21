# PRD-0051: Custom Provider Responses Endpoint Override

- **Status:** Completed
- **Date:** 2026-05-29
- **Author:** Magi Metal
- **Related:** [PRD-0021](0021-custom-provider-login-and-multi-provider-model-selection.md), [PRD-0040](0040-model-thinking-level-control.md), [ADR-0031](../adr/0031-custom-provider-endpoint-selection-config.md), [docs/features/provider-authentication.md](../features/provider-authentication.md), [docs/features/configuration.md](../features/configuration.md)
- **Supersedes:** N/A

## Problem Statement

Custom providers currently use the OpenAI-compatible Chat Completions request path, sending assistant turns to `{base_url}/chat/completions`. That default works for existing local and hosted providers, but some OpenAI-compatible providers expose or require the newer Responses API at `{base_url}/responses`.

Users need a per-custom-provider `settings.json` switch that keeps current Chat Completions behavior by default while allowing explicit opt-in to the Responses endpoint. This lets one configured custom provider remain compatible with Chat Completions while another custom provider uses Responses, without changing provider ids, global settings, credentials, or `openai-codex` behavior.

## User Stories

- As a user with an existing custom provider, I want omitted endpoint settings to keep using the current Chat Completions path so that upgrades do not break my setup.
- As a user whose custom provider supports Responses, I want to set `custom_providers.<id>.use_responses_endpoint: true` so that `magi-code` sends assistant requests to `{base_url}/responses`.
- As a user with multiple custom providers, I want endpoint mode to be provider-specific so that each provider can match its own API compatibility surface.
- As a maintainer, I want config parsing, request construction, docs, and tests to make default and opt-in behavior explicit without leaking credentials or changing Codex provider behavior.

## Scope

### In Scope

- Add optional non-secret custom-provider setting `use_responses_endpoint` under each `custom_providers.<id>` entry in `settings.json`.
- Default `use_responses_endpoint` to `false` when absent so custom providers continue using `{base_url}/chat/completions` with the existing Chat Completions request and stream behavior.
- When `use_responses_endpoint: true` is configured for a custom provider, send assistant requests for that provider to `{base_url}/responses`.
- Keep endpoint mode scoped to custom providers only; `openai-codex` behavior, OAuth/account headers, and Codex backend request body remain unchanged.
- Preserve custom-provider auth behavior: optional bearer auth still reads only configured `api_key_env_var`; no secret value is stored in settings.
- Update user-facing settings documentation and example settings to show the option, default behavior, and safe usage.
- Add focused tests for settings defaults, explicit true/false behavior, provider-local endpoint selection, docs/examples, and unchanged Codex provider behavior.

### Out of Scope

- Changing default custom-provider behavior from Chat Completions to Responses.
- Adding a global endpoint-mode setting that affects all custom providers.
- Auto-detecting provider endpoint support from base URL, model name, label, failed requests, or model metadata.
- Accepting endpoint URLs such as `/responses`, `/completions`, or `/chat/completions` in `base_url`.
- Changing `openai-codex` auth, endpoint, headers, request body, streaming behavior, or model discovery.
- Changing custom-provider model catalog discovery; it continues to use `{base_url}/models` unless separately specified.
- Adding Mission Control setup controls for this option in v1; direct `settings.json` configuration is sufficient.
- Supporting legacy text-completions `/completions` request bodies.

## Acceptance Criteria

- [x] `CustomProviderConfig` accepts optional boolean field `use_responses_endpoint` from `settings.json` under each `custom_providers.<id>` entry.
- [x] Missing `use_responses_endpoint` deserializes to `false` and preserves current Chat Completions behavior for existing settings files.
- [x] Explicit `use_responses_endpoint: false` targets `{base_url}/chat/completions` and produces the same custom-provider request shape as current behavior.
- [x] Explicit `use_responses_endpoint: true` targets `{base_url}/responses` for assistant turns using that custom provider.
- [x] Endpoint selection is provider-local: two custom providers in one settings file can use different endpoint modes in the same process based on selected provider.
- [x] `openai-codex` continues to target its existing Codex backend Responses URL with OAuth/account headers and is not affected by custom-provider `use_responses_endpoint` settings.
- [x] Custom-provider base URL validation still rejects endpoint URLs ending in `/responses`, `/models`, `/completions`, or `/chat/completions`; users configure an API root such as `/v1`, `/v4`, `/api`, or a bare HTTPS host.
- [x] Responses-mode custom-provider requests include required model/stream fields and serialize conversation history/tool-call continuation items in provider-consumable order.
- [x] Responses-mode custom-provider streaming emits the same provider events consumed by agent runtime: text deltas, tool calls, usage when present, and final done.
- [x] Custom-provider auth remains unchanged: bearer header is included only from configured `api_key_env_var`; no fallback to `OPENAI_API_KEY`, `MC_API_KEY`, CLI API key, or `openai-codex` OAuth is introduced.
- [x] Diagnostics and failed-body handling continue to redact secrets while making selected endpoint URL/status clear enough for troubleshooting.
- [x] README, `docs/features/configuration.md`, `docs/features/provider-authentication.md`, and `config/example.settings.json` document `use_responses_endpoint`, default `false`, custom-provider-only scope, `/v1` base URL rule, and no-secret requirements.
- [x] Automated tests cover settings default/explicit true/explicit false, provider construction propagation from `EffectiveConfig`, Chat Completions default URL, Responses opt-in URL, mixed endpoint modes, and unchanged `openai-codex` behavior.
- [x] Automated tests cover Responses-mode request body and streaming parser behavior for at least assistant text and tool-call continuation.

## Technical Surface

- **Configuration (`src/config/custom_provider_config.rs`, `src/config/settings.rs`, `src/config/mod.rs`):** Add `use_responses_endpoint: bool` with serde default `false`, preserve non-secret settings semantics, and validate it as boolean config only.
- **Provider construction (`src/agent/runner.rs`, compaction/session-title provider paths if applicable):** Pass selected custom provider endpoint mode into custom provider construction wherever assistant-style requests are built.
- **Provider implementation (`src/providers/openai.rs`, `src/providers/mod.rs`, `src/providers/request.rs`, `src/providers/stream.rs`):** Select Chat Completions or Responses endpoint/body/parser mode per custom-provider instance while preserving shared `ProviderEvent` output.
- **Model catalog (`src/model_catalog.rs`):** Keep custom model discovery on `{base_url}/models`; endpoint mode must not change catalog URL selection.
- **Docs/examples (`README.md`, `docs/features/configuration.md`, `docs/features/provider-authentication.md`, `config/example.settings.json`):** Document JSON placement and behavior boundaries without adding secret values.
- **Tests (`src/config/*`, `src/providers/*`, `src/agent/runner.rs`, docs/example checks as appropriate):** Cover default compatibility, opt-in Responses behavior, mixed providers, auth boundaries, and event parsing.
- **Related ADRs:** [ADR-0031](../adr/0031-custom-provider-endpoint-selection-config.md) records the provider-level endpoint selector, Chat Completions default, and custom-provider-only boundary.

## UX Notes

Users configure endpoint mode directly in `~/.mc/settings.json`:

```json
{
  "custom_providers": {
    "hosted-provider": {
      "label": "Hosted Provider",
      "base_url": "https://provider.example/v1",
      "api_key_env_var": "HOSTED_PROVIDER_API_KEY",
      "use_responses_endpoint": true
    }
  }
}
```

- Omitted or `false` means existing Chat Completions mode.
- `true` means Responses mode for that custom provider only.
- `base_url` remains an API root URL such as `/v1`, `/v4`, `/api`, or a bare HTTPS host; do not put `/responses` or `/chat/completions` in settings.
- Setting stores no secret. Secret values remain environment variables named by `api_key_env_var`.

## Completion Evidence

- Final implementation review passed for PRD-0051 scope.
- Delivered provider-local `custom_providers.<id>.use_responses_endpoint` with default `false`; absent/`false` custom providers use `{base_url}/chat/completions`, and `true` providers use `{base_url}/responses`.
- Preserved boundaries: `openai-codex` remains unchanged, custom-provider model catalog stays on `{base_url}/models`, auth still reads only configured `api_key_env_var`, and base URL validation still rejects endpoint paths.
- Repository readback found docs/examples/tests covering settings defaults and explicit true/false, provider construction propagation, mixed provider endpoint modes, request body/streaming behavior, diagnostics redaction, catalog URL stability, and unchanged Codex behavior.

## Resolved / Deferred Questions

- `/login custom-provider` remains settings-file-only for this endpoint mode in v1; setup prompting is deferred to future scope.
- Responses-mode custom providers include `store: false` by default.
- Explicit reasoning effort is emitted only when the selected custom provider/model has explicit reasoning support metadata; unsupported or unknown combinations omit it.

## Revision History

- 2026-05-29: Marked Completed after final implementation review passed; delivered provider-local `use_responses_endpoint`, Chat Completions default compatibility, Responses opt-in, `/models` catalog stability, unchanged `openai-codex` behavior, docs/examples, and focused tests.
- 2026-05-29: Marked Active after planning approval and corrected ADR-0031 link.
- 2026-05-29: Draft created.
