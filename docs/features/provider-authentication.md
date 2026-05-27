# Provider authentication

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Authenticate `openai-codex` with provider-keyed OAuth or configure OpenAI-compatible custom providers without mixing credential types.

## Details

Never commit real credentials, copied tokens, account ids, terminal auth output, or transcripts containing secrets.

### Custom OpenAI-compatible providers

Use `/login custom-provider` to add a provider. Setup stores only non-secret metadata in `~/.mc/settings.json`: provider id, display label, normalized API-root base URL, optional API-key environment variable name, and optional `models_dev_provider` namespace for catalog metadata enrichment.

Base URLs must be API roots ending in `/v1`, for example `https://provider.example/v1` or loopback development URLs such as `http://localhost:11434/v1`. Endpoint URLs such as `/responses`, `/models`, `/completions`, and `/chat/completions` are rejected. Non-loopback `http://` URLs are rejected.

Provider ids use lowercase slug syntax such as `local-provider`; `openai-codex` is reserved. You may use a custom provider id such as `openai` if you want to configure OpenAI through the custom-provider workflow. If an API-key env var is configured, only that named variable is read at runtime and it must be non-empty for the provider to be ready.

`models_dev_provider` is not auth. It is an optional exact `models.dev` provider namespace, for example `openrouter`, used only to enrich matching custom model ids with context/reasoning/output-token metadata. Unknown or absent namespaces stay conservative: no inferred context, no inferred reasoning support, and no reasoning fields in custom provider requests.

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

The login flow starts a ChatGPT account browser OAuth flow, displays the authorization URL in the active interface, binds a loopback listener to `127.0.0.1:1455` for the registered redirect URI `http://localhost:1455/auth/callback`, and stores credentials in `~/.mc/auth.json` or `$MC_HOME/auth.json`. Mission Control supports `Ctrl-Y` to copy the URL and `Ctrl-O` to open it in a browser. If loopback callback fails, both classic shell and Mission Control provide a transient manual paste fallback for the final redirect URL or authorization code.

Do not pass Codex OAuth tokens through `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY`. The runtime refuses API-key/runtime-token auth for `openai-codex` to avoid sending the wrong secret to the wrong transport.

Logout is local-only:

```text
/logout openai-codex
```

It removes the local OpenAI Codex OAuth record from `auth.json`; it does not revoke remote provider tokens or sign out browser sessions.

Live smoke after authentication:

```sh
magi-code --provider openai-codex --model gpt-5.5 --print "Reply with only: ok"
```

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
