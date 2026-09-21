# ADR-0018: Codex OAuth and Custom Chat Completions Provider Boundary

- **Status:** Accepted
- **Date:** 2026-05-20
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0006](0006-separate-openai-api-key-and-codex-oauth-transports.md); [ADR-0011](0011-dynamic-provider-model-catalog-discovery.md); [ADR-0015](0015-optional-auth-for-custom-openai-compatible-providers.md); [PRD-0021](../prd/0021-custom-provider-login-and-multi-provider-model-selection.md); [PRD-0022](../prd/0022-custom-provider-tui-setup-ux-refinement.md); [`src/providers/`](../../src/providers/); [`src/config/mod.rs`](../../src/config/mod.rs); [`src/model_catalog.rs`](../../src/model_catalog.rs)
- **Supersedes:** ADR-0006 and ADR-0015

## Context

ADR-0006 split first-class `openai` API-key Responses transport from `openai-codex` OAuth/Codex transport. ADR-0015 then added optional authentication for custom OpenAI-compatible providers while preserving that first-class `openai` provider.

The runtime now favors one stable built-in provider plus explicit user-configured integrations:

1. `openai-codex` remains first-class because it uses ChatGPT/Codex OAuth credentials, Codex backend endpoints, account-id headers, and Codex-specific request metadata.
2. OpenAI API-compatible endpoints are better represented by the custom provider workflow, including OpenAI itself when a user wants to configure it as provider id `openai`.
3. Custom providers interoperate most broadly through `/v1/chat/completions` plus `/v1/models`, rather than assuming the OpenAI Responses API shape.

Keeping a built-in `openai` API-key provider beside configurable custom providers duplicated auth surfaces, preserved legacy `OPENAI_API_KEY` fallback behavior, and made it easier to route the wrong credential family to the wrong transport.

## Decision Drivers

- Keep Codex OAuth transport isolated from API-key and custom-provider credentials.
- Reduce built-in provider surface area to the provider that has non-standard OAuth/backend requirements.
- Let users configure OpenAI or compatible endpoints uniformly through the custom-provider setup flow.
- Avoid implicit `OPENAI_API_KEY`, legacy top-level auth, or `MC_API_KEY` fallbacks for provider ids that are not explicitly configured.
- Improve compatibility with local and third-party OpenAI-compatible servers that expose Chat Completions but not Responses.
- Preserve optional auth for local/trusted providers without reading unrelated ambient credentials.

## Options Considered

### Option A: Keep first-class `openai` Responses provider and custom providers

- Pros: Maintains historical behavior and direct `OPENAI_API_KEY` convenience.
- Cons: Duplicates configuration paths, keeps legacy auth fallback semantics, and makes the provider boundary more confusing as custom providers become the general API-compatible path.

### Option B: Remove first-class `openai`; use custom providers for all OpenAI-compatible API-key/no-auth endpoints

- Pros: One explicit configuration flow for API-compatible endpoints; no built-in `OPENAI_API_KEY` magic; preserves strong Codex separation; supports provider ids such as `openai` as user-owned custom definitions.
- Cons: Users who relied on `--provider openai` plus `OPENAI_API_KEY` must configure a custom provider record first.

### Option C: Keep first-class `openai` but switch it and custom providers to Chat Completions

- Pros: Broad protocol compatibility while preserving a shortcut for OpenAI.
- Cons: Still keeps duplicate provider/auth paths and does not address legacy fallback confusion.

## Decision

Chosen: **Remove first-class `openai`; use custom providers for OpenAI-compatible endpoints.**

The runtime has one built-in provider id, `openai-codex`. It requires provider-keyed OAuth credentials and continues to target the Codex backend. It must not accept `--api-key`, `MC_API_KEY`, `OPENAI_API_KEY`, custom-provider env vars, no-auth mode, or standard API-key auth.

All OpenAI-compatible API-key or no-auth endpoints are represented as configured custom providers. The custom provider id `openai` is allowed; `openai-codex` remains reserved. A custom provider stores only non-secret metadata: provider id, display label, API-root base URL, and optionally the name of an environment variable that supplies a bearer/API key at runtime.

Custom provider requests derive:

- `POST {base_url}/chat/completions` for streaming model interaction.
- `GET {base_url}/models` for model discovery.

Endpoint URLs such as `/responses`, `/models`, `/completions`, and `/chat/completions` are rejected during base URL normalization because custom providers must be configured with an API root URL such as `/v1`, `/v4`, `/api`, or a bare HTTPS host.

Custom provider request bodies use Chat Completions `messages`, function tool schemas, `tool_choice: "auto"`, and tool-result continuation messages. Streaming parses Chat Completions text deltas, streamed tool-call argument fragments keyed by index/id, terminal `tool_calls` finish reasons, and `[DONE]` completion events.

## Consequences

- **Positive:** Provider readiness and auth resolution are easier to reason about: built-in Codex is OAuth-only; custom providers are explicitly configured and may be env-var-backed or no-auth.
- **Positive:** `OPENAI_API_KEY` and legacy top-level API-key records no longer implicitly activate provider `openai`.
- **Positive:** OpenAI-compatible local servers and third-party providers that expose Chat Completions work through the same custom-provider transport and model catalog path.
- **Positive:** Users can still name a custom provider `openai` when they want that provider id in model selection and settings.
- **Negative:** Existing users of the former built-in `openai` provider must create a custom provider entry before using OpenAI API-key access.
- **Negative:** Responses-only providers are no longer supported by the generic custom-provider path unless a future first-class provider decision adds that transport explicitly.

## Implementation Impact

- `src/providers/`: remove `OPENAI_PROVIDER`/`OPENAI_RESPONSES_URL` from the public provider boundary, replace `OpenAiResponsesProvider` with `OpenAiCompatibleProvider`, and build Chat Completions requests for custom providers.
- `src/providers/stream.rs`: parse Chat Completions SSE event shapes, including streamed tool-call fragments and `[DONE]`.
- `src/config/mod.rs`: stop resolving `OPENAI_API_KEY` or legacy API-key auth for provider `openai`; allow `openai` as a custom provider id while keeping `openai-codex` reserved.
- `src/agent/runner.rs`: construct only `OpenAiCodexProvider` for built-in Codex and `OpenAiCompatibleProvider` for configured custom providers.
- `src/model_catalog.rs`: aggregate custom provider catalogs through the custom provider transport only.
- Documentation: update README and changelog to describe the Codex-plus-custom-provider model and remove built-in `openai` auth guidance.

## Verification

- **Automated:** Config tests prove `OPENAI_API_KEY`, `MC_API_KEY`, and legacy API-key records do not create built-in `openai` readiness.
- **Automated:** Provider tests prove custom providers target `/chat/completions`, build Chat Completions tool schemas and tool-result messages, and omit authorization for no-auth providers.
- **Automated:** Stream parser tests prove Chat Completions text deltas, tool calls, and `[DONE]` events produce the expected provider events.
- **Automated:** Model catalog tests prove custom-provider slash-delimited model IDs remain provider-qualified and usable.
- **Manual:** Configure OpenAI as a custom provider with id `openai`, base URL `https://api.openai.com/v1`, and an API-key environment variable; verify a one-shot prompt and model discovery without exposing credentials.

## Status History

- 2026-05-20: Accepted
