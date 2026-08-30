# Provider authentication

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Authenticate `openai-codex` with provider-keyed OAuth, use first-class Anthropic Messages API-key auth, or configure OpenAI-compatible custom providers without mixing credential types.

## Details

Never commit real credentials, copied tokens, account ids, terminal auth output, or transcripts containing secrets.

### Mission Control `/login`

In Mission Control, `/login` opens one staged **Connect Provider** modal. The first stage lists OpenAI Codex, Anthropic, and Custom Provider with current status; use `Up`/`Down` and `Enter` to choose one.

- **OpenAI Codex:** OAuth remains in the modal. `Ctrl-Y` copies the authorization URL, `Ctrl-O` opens it in the browser, and `Enter` submits a final redirect URL or authorization code in the transient, redacted fallback field. `Esc` cancels active OAuth.
- **API-key providers:** The modal shows environment setup guidance instead of asking for or storing an API-key value.
- **Custom Provider:** The form accepts a label, base URL, and optional API-key environment-variable name only. `Tab`/`Shift-Tab` navigate fields. Reusing an id requires explicit replacement confirmation (`Enter` replaces; `Esc` returns to the form).
- **Results:** Success closes with `Enter` or `Esc`. Errors offer `Enter` to retry, `Backspace` or `Left` to go back, or `Esc` to close. Before Saving, cancel preserves existing credentials and settings; OAuth cancellation stops active OAuth. Saving is non-cancellable once durable custom-provider persistence begins: the modal stays open and reconciles completion.

### Anthropic API-key provider: `anthropic`

`anthropic` is a first-class Anthropic Messages API provider. It uses Anthropic API billing credits and supports API-key authentication only.

Runtime auth checks `ANTHROPIC_API_KEY` first, then provider-keyed `anthropic` API-key auth in `~/.magi-code/auth.json`. OAuth and no-auth configurations are rejected. `--api-key`, `MC_API_KEY`, and OpenAI keys such as `OPENAI_API_KEY` are not used for Anthropic.
`/logout anthropic` removes only the provider-keyed local `anthropic` API-key record from `auth.json`. It cannot unset or override an active `ANTHROPIC_API_KEY`; that environment variable remains highest precedence.

```sh
export ANTHROPIC_API_KEY="<ANTHROPIC_API_KEY>"
magi-code --provider anthropic --model claude-sonnet-4-5-20250929 --print "Reply with only: ok"
```

Non-secret selected model example:

```json
{
  "agent": { "model": {
    "provider": "anthropic",
    "model": "claude-sonnet-4-5-20250929"
  }
  } }
```

Use `/setmodel anthropic/<model-name>` after model catalog discovery. Missing Anthropic auth does not block Codex or custom provider catalogs.

### Migrating retired `claude-code` selections

The `claude-code` provider and Claude Code subscription/OAuth support are retired. A stale `claude-code/<model>` selection fails instead of being silently remapped. Select `anthropic/<model>` and configure an Anthropic API key through `ANTHROPIC_API_KEY` or provider-keyed `anthropic` API-key auth in `~/.magi-code/auth.json`. The key must be an Anthropic API key; no model or auth migration is automatic, and Claude Code OAuth/subscription credentials are not migrated or reused.

### Custom OpenAI-compatible providers

Setup stores only non-secret metadata in `~/.magi-code/settings.json`: provider id, display label, normalized API-root base URL, optional API-key environment variable name, optional `models_dev_provider` namespace for catalog metadata enrichment, optional provider-local `use_responses_endpoint` endpoint mode, optional `supports_text_verbosity` capability, optional nested `fast_mode` capability metadata, and optional `extra_models` catalog override ids.

Custom providers use `{base_url}/chat/completions` by default. Set non-secret `providers.custom.<id>.use_responses_endpoint` to `true` in `settings.json` to use `{base_url}/responses` instead; model discovery still uses `{base_url}/models`. Set `supports_text_verbosity` to `true` only when provider accepts OpenAI Responses `text.verbosity`; capability defaults false. Shared `providers.openai_responses.text_verbosity` must also be set for field emission. `/login custom-provider` does not prompt for these fields, and there is no automatic endpoint detection. `openai-codex` remains separate and unaffected.

Custom providers support Fast only through explicit nested `providers.custom.<id>.fast_mode` metadata, for example `"fast_mode":{"service_tier":"priority","models":["model-name"]}`. Models match exact IDs or the sole wildcard `"*"`; capability is never inferred from provider or model names. The service tier is trimmed of outer whitespace when loaded. Model IDs are preserved exactly, are not trimmed, and leading, trailing, or internal whitespace is invalid. IDs are limited to 200 Unicode characters; runtime also rejects control characters and secret-like values, which remain runtime-only checks.

`providers.openai_responses.text_verbosity` is optional and accepts `low`, `medium`, or `high`. Codex uses the shared value first and otherwise falls back to legacy `providers.openai_codex.text_verbosity`; custom Responses providers never inherit the legacy Codex value and emit `text.verbosity` only when the shared value exists, `providers.custom.<id>.use_responses_endpoint` is enabled, and `supports_text_verbosity` is true. When no applicable value is set, the request field stays omitted. Verbosity controls visible answer detail and may affect output size, latency, and cost; it does not control reasoning effort, hidden chain-of-thought, tool calls, or hard output-token limits.

Provider ids use lowercase slug syntax such as `local-provider`; `openai-codex` is reserved. You may use a custom provider id such as `openai` if you want to configure OpenAI through the custom-provider workflow. If an API-key env var is configured, only that named variable is read at runtime and it must be non-empty for the provider to be ready.

If provider `/models` omits a working model, add provider-local non-secret `extra_models`. Example for Z.ai Coding Plan:

```json
{
  "providers": { "custom": {
    "zai": {
      "label": "Z.ai",
      "base_url": "https://api.z.ai/api/coding/paas/v4",
      "api_key_env_var": "ZAI_API_KEY",
      "extra_models": ["glm-5.2"]
    }
  }
  } }
```

`extra_models` augments discovered `/models` results and dedupes if upstream later lists same model. It does not store API keys, does not accept `zai/glm-5.2` qualified ids, and does not change chat-completions vs responses endpoint behavior.

`models_dev_provider` is not auth. It is optional non-secret exact `models.dev` provider namespace metadata, for example `openrouter`, used only to enrich matching custom model ids with context/reasoning/output-token metadata. Explicit values override provider-id fallback. When omitted, magi-code uses the custom provider id (`providers.custom.<id>`) as the exact `models.dev` namespace; a custom provider id `openai` therefore uses namespace `openai`. Enrichment still requires exact namespace and model id matches, with no label, host, model-prefix, or base-URL inference. If your provider id differs from the desired `models.dev` namespace, set `models_dev_provider` explicitly; for example, provider id `custom-openai` using the OpenAI API root needs `models_dev_provider: "openai"` to use OpenAI metadata.

```sh
# No-auth local provider:
magi-code --provider local-provider --model model-name --print "Reply with only: ok"

# Env-var-backed provider:
export HOSTED_PROVIDER_API_KEY="<CUSTOM_PROVIDER_API_KEY>"
magi-code --provider hosted-provider --model model-name --print "Reply with only: ok"
```

Use `/logout <custom-provider-id>` to remove local custom provider metadata. This does not touch credentials, sessions, unrelated settings, or other providers.

### Codex backend provider: `openai-codex`

`openai-codex` uses the Codex backend responses endpoint at `https://chatgpt.com/backend-api/codex/responses` and requires provider-keyed OAuth credentials plus a ChatGPT account id.

Recommended setup:

```text
/login openai-codex
```

The login flow starts a ChatGPT account browser OAuth flow, displays the authorization URL in the active interface, binds a loopback listener to `127.0.0.1:1455` for the registered redirect URI `http://localhost:1455/auth/callback`, and stores credentials in `~/.magi-code/auth.json` or `$MC_HOME/auth.json`. In Mission Control, these steps run inside the Connect Provider modal; the authorization URL is intentionally visible there for copying or opening, but remains transient and is redacted from debug and log output. The manual fallback input is transient, visually redacted, never stored in settings/sessions or included in model-visible events; it is sent only to the OAuth token exchange when explicitly submitted.

Do not pass Codex OAuth tokens through `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY`. The runtime refuses API-key/runtime-token auth for `openai-codex` to avoid sending the wrong secret to the wrong transport.

Logout is local-only:

```text
/logout openai-codex
```

It removes the local OpenAI Codex OAuth record from `auth.json`; it does not revoke remote provider tokens or sign out browser sessions.

`auth.json` remains private and owner-only on Unix. It may contain non-secret internal `revision` and `provider_generations` metadata alongside provider records for refresh coordination. Users must not edit this metadata. Provider generations survive logout, so a delayed refresh cannot mistake a removed and later recreated record for the same provider record (same-provider ABA protection).

Before Codex use, near-expired or expired credentials are refreshed when a refresh token is available. Applicable auxiliary work, including model discovery, uses the same refresh-before-use path. Network token exchange runs outside the auth locks. The commit reacquires the in-process lock and then the cross-process file lock, and succeeds only when the same provider generation and full source record still match. Stale or competing refresh responses cannot overwrite newer auth; stale refresh errors are checked against current state so a newer usable credential can win. Auth writes preserve unrelated provider records.

Live smoke after authentication:

```sh
magi-code --provider openai-codex --model gpt-5.5 --print "Reply with only: ok"
```

#### Fast mode

Enable Fast with `/fast on` or by setting the global `agent.fast.enabled` to `true`.

Codex runtime OAuth Responses requests always include the Codex-only `x-codex-routing-hint` header with `model=<normalized-model>`, whether Fast is enabled or not. This model-only hint is not sent on model-catalog or custom-provider requests and is omitted if it is not a valid HTTP header value. When Fast is enabled and a service tier is selected, the hint additionally includes `;tier=<service-tier-id>`, and the request body includes `service_tier` with the exact catalog-advertised Fast service-tier ID. Codex catalog discovery reads current `service_tiers` and legacy `additional_speed_tiers`; the Fast display/name match is case-insensitive, and the matched tier ID is sent unchanged.

If explicit service-tier metadata is present but has no Fast entry, the request stays Standard. With missing service-tier metadata or no matching catalog entry, the compatibility fallback applies only to strictly normalized Codex GPT versions `>=5.4` and uses `fast`. Unsupported providers or models do not request a Fast service tier.

Fast selection is not an entitlement check. Do not infer subscription access from a GPT version alone: the provider controls tier availability, routing, actual speed, and credit/billing behavior. ChatGPT-auth responses may report a different tier such as `default` even when the request is correctly formed, so a reported tier does not prove faster execution.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
