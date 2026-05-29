# ADR-0006: Separate OpenAI API-Key and Codex OAuth Transports

- **Status:** Superseded by ADR-0018
- **Date:** 2026-05-13
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0001: magi-code CLI Coding Agent MVP](../prd/0001-magi-code-cli-coding-agent-mvp.md); [OpenAI API-Key and Codex-Compatible Auth/Transport Plan](../plans/openai-codex-compatible-auth-transport-plan.md); [ADR-0002](0002-use-mc-for-configuration-and-caches.md); [ADR-0005](0005-subagent-parity-and-tool-safety-boundaries.md)
- **Supersedes:** None

## Context

`magi-code` currently needs to support two OpenAI-family provider paths that look similar at the model-provider boundary but are not interchangeable at the authentication or transport layer.

The standard OpenAI Responses API uses provider `openai`, API-key credentials, and `https://api.openai.com/v1/responses`. The pi-compatible OpenAI Codex subscription path uses provider `openai-codex`, ChatGPT OAuth/access-token credentials copied from pi-compatible auth storage, and `https://chatgpt.com/backend-api/codex/responses` with Codex-specific headers and request-body shape.

The implementation plan records an observed failure where a pi `openai-codex.access` token was copied into `~/.mc/auth.json` and sent as a normal OpenAI API key to `https://api.openai.com/v1/responses`, producing a 401 for missing `api.responses.write`. That failure is an architecture signal: Codex OAuth tokens must not be treated as OpenAI API keys or as a simple OpenAI base URL override.

This ADR records the provider/auth/transport separation before implementation so future changes preserve the distinction.

## Decision Drivers

- Prevent Codex OAuth/access tokens from being routed to standard OpenAI API-key endpoints.
- Preserve pi-compatible behavior for the `openai` and `openai-codex` provider families.
- Make authentication source and credential type explicit in configuration resolution.
- Keep provider transport differences testable without coupling them to agent, tool, or subagent orchestration.
- Preserve existing MVP configuration precedence while safely migrating `~/.mc/auth.json` from a flat shape.
- Avoid logging secrets or overwriting unrelated credentials during login/logout/migration operations.

## Options Considered

### Option A: Separate provider identities, credential types, and transports

- Pros: Correctly models `openai` API-key Responses and `openai-codex` OAuth/Codex backend as different provider families; prevents credential/endpoint mismatches; matches pi-coding-agent's separation; creates clear tests for URL, headers, auth, and body shape.
- Cons: Requires a provider-keyed auth schema, migration compatibility, and separate provider construction paths.

### Option B: Single OpenAI provider with configurable base URL

- Pros: Smaller configuration surface and less initial provider code.
- Cons: Incorrectly treats Codex as a standard OpenAI-compatible endpoint; hides credential semantics; makes it easy to send OAuth tokens to API-key endpoints; does not capture required Codex headers, account-id extraction, beta header, top-level instructions, or body shape.

### Option C: Only support `openai-codex` and reject standard OpenAI API keys

- Pros: Stays closest to the original MVP phrase "OpenAI Codex provider" and avoids adding an explicit `openai` provider path.
- Cons: Does not satisfy the requirement to support both API-key and Codex-compatible auth/transport; leaves no safe path for standard OpenAI Responses API usage; keeps the reported auth mismatch likely.

## Decision

Chosen: **Separate provider identities, credential types, and transports**.

Rationale: `openai` and `openai-codex` are separate provider/auth/transport families even though both are OpenAI-family model integrations. The implementation must route each provider through its matching credential type, endpoint, headers, and request body instead of collapsing Codex into a base URL override for standard OpenAI Responses.

Specifically:

- Provider `openai` uses standard OpenAI Responses API transport with API-key auth and endpoint `https://api.openai.com/v1/responses`.
- Provider `openai-codex` uses the pi-compatible Codex transport with OAuth/access-token auth and endpoint `https://chatgpt.com/backend-api/codex/responses`.
- Codex requests must include the Codex-specific account/header behavior observed in pi-compatible implementations: `Authorization: Bearer <access>`, `chatgpt-account-id`, `OpenAI-Beta: responses=experimental`, event-stream acceptance for SSE, and top-level instructions/body fields required by the Codex backend.
- The MVP Codex transport may be SSE-first. WebSocket transport and automatic OAuth refresh may be deferred if documented and tested as unsupported or follow-up behavior.
- Auth storage must become provider-keyed while preserving legacy migration compatibility for flat `{ "api_key": "..." }` data.

## Consequences

- **Positive:** The reported failure mode becomes testable and preventable: an `openai-codex` OAuth/access credential must never construct a request to `https://api.openai.com/v1/responses`.
- **Positive:** Users can configure both standard OpenAI API-key and pi-compatible Codex credentials without one provider overwriting or misusing the other.
- **Positive:** Provider tests can assert transport URL, headers, credential type, and request-body shape independently from higher-level agent behavior.
- **Negative:** Configuration and provider construction become more explicit and slightly larger than a single `api_key` string.
- **Negative:** Imported Codex access tokens may expire until OAuth refresh support is implemented.
- **Follow-on constraints:** Any future OpenAI-family provider variant must declare its credential type and transport semantics explicitly; it must not be added as a silent base URL override if auth/header/body behavior differs.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API app.
- **apps/web:** Not applicable; no web UI is involved.
- **packages/shared:** Not applicable as named; equivalent shared runtime contracts should introduce typed provider credentials such as API-key and OAuth/access-token entries.
- **packages/utils:** Not applicable as named; equivalent utility code should centralize secret-safe auth parsing, JWT account-id extraction, and request construction helpers where useful.
- **Migration/ops:** `~/.mc/auth.json` should become provider-keyed and pi-compatible, for example:

  ```json
  {
    "openai": { "type": "api_key", "key": "sk-..." },
    "openai-codex": {
      "type": "oauth",
      "access": "...",
      "refresh": "...",
      "expires": 123,
      "accountId": "optional"
    }
  }
  ```

  Legacy flat `{ "api_key": "..." }` may be migrated or treated as a deprecated fallback for `openai` when unambiguous. Login/logout and migration code must preserve unrelated provider credentials.

Additional source-level impact expected by the plan:

- `src/config/mod.rs`: parse provider-keyed auth, expose typed resolved credentials, preserve deterministic precedence, and support legacy fallback.
- `src/providers/mod.rs`: split standard OpenAI Responses from Codex-compatible transport while reusing safe streaming/event parsing where possible.
- `src/cli/mod.rs` and `src/shell/mod.rs`: allow both `openai` and `openai-codex`, construct the matching provider, and keep diagnostics provider-specific.
- Tests: cover auth precedence, schema migration, transport URL/header/body construction, and the regression where Codex credentials must not hit the standard OpenAI endpoint.

## Verification

- **Automated:** Add tests proving provider `openai` with API-key credentials constructs `https://api.openai.com/v1/responses`; provider `openai-codex` with OAuth/access credentials constructs `https://chatgpt.com/backend-api/codex/responses`; Codex tokens are not accepted as standard OpenAI API keys; unsupported or mismatched auth produces provider-specific diagnostics without logging secrets.
- **Automated:** Add auth-storage tests proving provider-keyed entries preserve unrelated credentials, legacy `{ "api_key": "..." }` remains a controlled migration path, and credential file writes use owner-only permissions where the platform supports it.
- **Manual:** In an isolated `MC_HOME`, smoke `--provider openai` with `OPENAI_API_KEY` and `--provider openai-codex` with a copied pi-compatible Codex credential. Confirm streaming behavior and confirm no request sends a Codex token to `api.openai.com/v1/responses`.

## Notes

Security constraints for implementation:

- Never log API keys, OAuth access tokens, refresh tokens, JWT payloads containing sensitive claims, or full auth file contents.
- Write credential files with `0600` permissions where supported.
- Preserve unrelated provider credentials during `/login`, `/logout`, migration, and auth-file updates.
- Treat OAuth refresh as deferrable only if the user-facing limitation is documented and expired-token diagnostics are clear.
- Do not execute command-backed auth entries in the first implementation unless a later decision explicitly allows it.

This ADR does not supersede ADR-0005. It refines the provider side of the provider/tool/subagent boundary by defining two concrete OpenAI-family provider transports.

## Status History

- 2026-05-13: Accepted
