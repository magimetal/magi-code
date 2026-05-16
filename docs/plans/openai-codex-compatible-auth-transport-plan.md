# OpenAI API-Key and Codex-Compatible Auth/Transport Plan

- **Status:** Implemented; live smoke pending
- **Date:** 2026-05-13
- **Objective:** Historical implementation plan for supporting both standard OpenAI API-key Responses transport and pi-compatible ChatGPT/Codex subscription auth/transport without treating a Codex OAuth access token as a normal OpenAI API key.
- **Primary context:** `src/config/mod.rs`, `src/providers/mod.rs`, `src/cli/mod.rs`, `src/shell.rs`, `tests/foundation.rs`, `docs/prd/0001-magi-code-cli-coding-agent-mvp.md`, `docs/plans/magi-code-mvp-implementation-plan.md`
- **Observed live failure:** copying pi `openai-codex.access` into `~/.mc/auth.json` caused a 401 for missing `api.responses.write`, because the pre-fix implementation sent that token as `Authorization: Bearer ...` to `https://api.openai.com/v1/responses`.
- **Pi evidence inspected:** `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/src/core/auth-storage.ts`, `/Users/magimetal/Dev/_third-party/pi-mono/packages/coding-agent/docs/providers.md`, `/Users/magimetal/Dev/_third-party/pi-mono/packages/ai/src/providers/openai-codex-responses.ts`, `/Users/magimetal/Dev/_third-party/pi-mono/packages/ai/src/utils/oauth/openai-codex.ts`, `/Users/magimetal/Dev/_third-party/pi-mono/packages/ai/src/models.generated.ts`.

## Post-Implementation Reconciliation

Document governance for this provider/auth split was completed by PRD-0001's post-completion amendment and ADR-0006. The planned source work is treated as implemented for documentation alignment, while opt-in live provider smoke remains an explicit verification gap and must not be claimed as passed without credentials and recorded evidence.

## Pre-Implementation State Summary

- **Observed:** `Auth` is a flat `{ "api_key": "..." }` schema in `src/config/mod.rs`.
- **Observed:** `EffectiveConfig` exposes only `api_key`, so provider selection cannot distinguish OpenAI API key credentials from Codex OAuth/access-token credentials.
- **Observed:** `ProviderSelection` defaults to provider `openai-codex`, but `OpenAiCodexProvider` always builds a standard OpenAI Responses request to `https://api.openai.com/v1/responses`.
- **Observed:** `src/cli/mod.rs` rejects every provider except `openai-codex`, then constructs `OpenAiCodexProvider` with `api_key` and `ReqwestHttpTransport`.
- **Observed:** `/login <api-key>` overwrites `~/.mc/auth.json` with the flat schema and has no provider-aware credential shape.
- **Observed from pi:** pi stores provider-keyed auth entries such as `{ "openai": { "type": "api_key", "key": "sk-..." }, "openai-codex": { "type": "oauth", "access": "...", "refresh": "...", "expires": 123 } }`.
- **Observed from pi:** standard OpenAI API-key auth is provider `openai`; ChatGPT/Codex subscription auth is provider `openai-codex`.
- **Observed from pi:** Codex-compatible subscription transport targets `https://chatgpt.com/backend-api/codex/responses` (or WebSocket equivalent), requires `Authorization`, `chatgpt-account-id` extracted from the JWT claim `https://api.openai.com/auth.chatgpt_account_id`, `originator: pi`, `OpenAI-Beta: responses=experimental` for SSE, `accept: text/event-stream`, and Codex-specific body fields such as `instructions`, `input`, `include: ["reasoning.encrypted_content"]`, `prompt_cache_key`, `tool_choice`, and `parallel_tool_calls`.

## Target Behavior

1. `provider=openai` uses standard OpenAI Responses API with API-key auth and `https://api.openai.com/v1/responses`.
2. `provider=openai-codex` uses pi-compatible Codex subscription transport with Codex access token auth and `https://chatgpt.com/backend-api/codex/responses`.
3. Auth resolution supports both current legacy flat `api_key` and provider-keyed pi-compatible entries during migration.
4. A Codex token must never be silently sent to the OpenAI API-key endpoint.
5. Missing or wrong auth must produce diagnostics naming the selected provider, accepted auth sources, and the likely mismatch.

## Implementation Tasks

### Task 1 — Governance check before coding

- **What:** Confirm whether adding `provider=openai` is an amendment to completed PRD-0001 or can be treated as a clarification of the existing OpenAI Codex provider surface. If it is a scope expansion, update PRD/ADR in `DOCUMENT_AUTHORING` mode before source changes.
- **References:**
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md` Scope and Out of Scope
  - `docs/adr/0003-separate-providers-tools-and-subagents.md`
  - `docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md`
- **Acceptance criteria:**
  - A documented decision exists for supporting `openai` API-key Responses in addition to `openai-codex` subscription transport.
  - If PRD/ADR is updated, index tables under `docs/prd/README.md` or `docs/adr/README.md` are updated by the document-authoring workflow.
- **Guardrails:**
  - Do not implement additional third-party providers.
  - Do not reopen unrelated MVP decisions.
- **Verification:**
  - Manual: read PRD/ADR status and confirm the dual-transport decision is recorded or explicitly deemed a clarification.

### Task 2 — Replace flat auth model with provider-aware credential resolution

- **What:** Add provider-keyed auth parsing while preserving legacy compatibility. Introduce credential types equivalent to pi’s API key and OAuth/access-token entries.
- **References:**
  - `src/config/mod.rs`
  - `src/shell.rs`
  - `tests/foundation.rs`
  - Pi reference: `src/core/auth-storage.ts`
- **Acceptance criteria:**
  - `~/.mc/auth.json` accepts pi-compatible entries:
    - `openai: { "type": "api_key", "key": "sk-..." }`
    - `openai-codex: { "type": "oauth", "access": "...", "refresh": "...", "expires": 123, "accountId": "optional" }`
  - Legacy `{ "api_key": "..." }` still works as a deprecated fallback for `openai` or the configured provider only when unambiguous.
  - CLI `--api-key` and `MC_API_KEY` remain highest precedence runtime overrides.
  - `OPENAI_API_KEY` applies only to provider `openai`, not `openai-codex`.
  - Config exposes a typed `ResolvedAuth`/`ProviderCredential` instead of only `api_key` where provider construction happens.
- **Guardrails:**
  - Do not log credential values.
  - Do not execute command-backed auth values in this implementation unless explicitly approved; pi supports them, but this plan only requires literal and environment-derived keys.
  - Do not delete legacy auth during read-only loading.
- **Verification:**
  - Add unit tests covering CLI > env > auth precedence per provider.
  - Add unit tests proving `OPENAI_API_KEY` is ignored for `openai-codex` unless the selected provider is `openai`.
  - Add unit tests for legacy `{api_key}` fallback and provider-keyed auth parsing.

### Task 3 — Split provider implementations by transport

- **What:** Rename or split the current provider so standard Responses and Codex-compatible Responses are separate implementations selected by provider id.
- **References:**
  - `src/providers/mod.rs`
  - `src/cli/mod.rs`
  - Pi reference: `packages/ai/src/providers/openai-codex-responses.ts`
- **Acceptance criteria:**
  - `OpenAiResponsesProvider` builds standard API-key requests to `https://api.openai.com/v1/responses` for provider `openai`.
  - `OpenAiCodexProvider` builds Codex-compatible requests to `https://chatgpt.com/backend-api/codex/responses` for provider `openai-codex`.
  - Shared SSE parsing and runtime `ProviderEvent` mapping remain reused.
  - Request construction tests assert URLs, headers, auth source, and body shape for both providers.
- **Guardrails:**
  - Do not couple provider code to local tool execution.
  - Do not change agent/session orchestration except where provider construction requires typed auth.
  - Keep mock transport tests network-free.
- **Verification:**
  - Add provider request construction tests for `openai` standard Responses.
  - Add provider request construction tests for `openai-codex` Codex-compatible SSE.

### Task 4 — Implement Codex-compatible headers and token validation

- **What:** Build Codex SSE request headers/body using the pi-compatible minimum viable shape and fail early when a token cannot provide the ChatGPT account id.
- **References:**
  - `src/providers/mod.rs`
  - Pi reference: `openai-codex-responses.ts` functions `resolveCodexUrl`, `buildRequestBody`, `extractAccountId`, `buildSSEHeaders`
- **Acceptance criteria:**
  - Codex endpoint resolves to `/codex/responses` from default base URL `https://chatgpt.com/backend-api`.
  - Codex requests include `Authorization: Bearer <access>`, `chatgpt-account-id`, `originator: pi` or an approved magi-code originator if governance chooses, `OpenAI-Beta: responses=experimental`, `accept: text/event-stream`, and JSON content type.
  - Account id is extracted from JWT claim `https://api.openai.com/auth.chatgpt_account_id`; if missing, a clear auth mismatch diagnostic is returned before network I/O.
  - Codex body includes `model`, `store: false`, `stream: true`, `instructions`, `input`, `include: ["reasoning.encrypted_content"]`, `prompt_cache_key` when a session id is available, `tool_choice: "auto"`, `parallel_tool_calls: true`, and converted tool definitions.
- **Guardrails:**
  - Do not send Codex JWTs to `api.openai.com/v1/responses`.
  - Do not require WebSocket transport in the first implementation; SSE is sufficient for parity with the failed smoke test. WebSocket can be a follow-up.
- **Verification:**
  - Unit test: invalid/non-JWT Codex token fails before `HttpTransport::stream_json` is called.
  - Unit test: valid fake JWT produces expected `chatgpt-account-id` header.
  - Unit test: Codex request body differs from standard Responses body as expected.

### Task 5 — Update CLI/shell provider selection and diagnostics

- **What:** Allow both `openai` and `openai-codex`, select the matching provider implementation, and update `/login`, `/logout`, `/model`, summary output, and missing-auth text.
- **References:**
  - `src/cli/mod.rs`
  - `src/shell.rs`
  - `src/commands/mod.rs`
- **Acceptance criteria:**
  - `--provider openai` with API key uses `OpenAiResponsesProvider`.
  - `--provider openai-codex` with provider-keyed Codex OAuth/access token uses `OpenAiCodexProvider`.
  - Unsupported providers still fail clearly with a list of supported values.
  - `/login <api-key>` writes a provider-keyed API-key entry for the active provider when the active provider accepts API keys.
  - `/logout` removes only the active provider credential instead of wiping unrelated credentials.
  - Summary output shows selected provider and auth configured status without exposing secrets.
- **Guardrails:**
  - Do not build a full OAuth browser login flow unless separately planned; importing pi’s already-issued `openai-codex` auth JSON is enough for this objective.
  - Do not overwrite unrelated provider credentials in `~/.mc/auth.json`.
- **Verification:**
  - Shell tests for login/logout preserving unrelated auth entries.
  - CLI tests or unit tests for provider selection and unsupported-provider diagnostics.
  - Manual: run `mc --provider openai --model <responses-model> --print "hi"` with `OPENAI_API_KEY` in an isolated `MC_HOME`.

### Task 6 — Add transport/auth regression tests for the reported failure

- **What:** Add tests that encode the exact failure mode and the intended routing fix.
- **References:**
  - `src/providers/mod.rs`
  - `src/config/mod.rs`
  - `tests/foundation.rs`
- **Acceptance criteria:**
  - A provider-keyed `openai-codex` OAuth/access credential never constructs `https://api.openai.com/v1/responses`.
  - A provider-keyed `openai` API-key credential always constructs `https://api.openai.com/v1/responses`.
  - A Codex token with no `api.responses.write` scope is not described as an OpenAI API-key failure; diagnostic identifies likely wrong transport/auth pairing.
- **Guardrails:**
  - Do not use real credentials in tests.
  - Use fake JWTs with non-secret payloads.
- **Verification:**
  - `cargo test config auth_provider_resolution`
  - `cargo test providers openai_responses_request_construction`
  - `cargo test providers codex_compatible_request_construction`

### Task 7 — Live smoke strategy

- **What:** Add opt-in live smoke coverage and manual checks for both auth modes.
- **References:**
  - `src/cli/mod.rs`
  - `docs/prd/0001-magi-code-cli-coding-agent-mvp.md` provider acceptance criterion
- **Acceptance criteria:**
  - Live tests are ignored or gated by explicit environment variables.
  - Smoke A: `provider=openai`, standard `OPENAI_API_KEY`, standard Responses endpoint, simple prompt streams text.
  - Smoke B: `provider=openai-codex`, pi-compatible `~/.mc/auth.json` entry copied from pi, Codex endpoint, simple prompt streams text and does not return missing `api.responses.write`.
  - Smoke C: negative mismatch test with Codex token under `openai` or legacy flat auth returns a local diagnostic or expected 401 classified as auth/transport mismatch.
- **Guardrails:**
  - Never run live tests by default in CI/local unit checks.
  - Use isolated `MC_HOME` during manual smoke; do not mutate the developer’s real `~/.mc`.
- **Verification:**
  - `MC_LIVE_OPENAI=1 cargo test -- --ignored live_openai_responses`
  - `MC_LIVE_CODEX=1 cargo test -- --ignored live_openai_codex_compatible`
  - Manual isolated smoke commands documented in the implementation PR or follow-up note.

## Required Code Changes Summary

- `src/config/mod.rs`: provider-aware auth schema, credential enum, per-provider resolution, legacy fallback, diagnostics.
- `src/providers/mod.rs`: split standard OpenAI Responses from Codex-compatible transport; add Codex URL/header/body construction and JWT account-id extraction; keep parser reuse.
- `src/cli/mod.rs`: allow `openai` and `openai-codex`, construct correct provider based on typed auth, update unsupported-provider and missing-auth diagnostics.
- `src/shell.rs`: provider-keyed `/login` and `/logout`, preserve unrelated credentials, update auth status text.
- `tests/foundation.rs` and provider tests: cover auth schema, precedence, routing, request shape, mismatch regression, and shell persistence.

## Documentation / ADR Impact

- **PRD impact:** likely required. PRD-0001 currently says providers other than OpenAI Codex are out of scope while this change adds explicit `openai` API-key transport. Treat as either a PRD amendment or a documented clarification before source implementation.
- **ADR impact:** recommended. Add or update an ADR documenting the distinction between provider identity (`openai` vs `openai-codex`), credential types, and transport endpoints. This prevents a future regression where Codex subscription tokens are routed to standard OpenAI Responses.
- **Plan impact:** this plan supersedes only the provider/auth subsection of `docs/plans/magi-code-mvp-implementation-plan.md`; it does not alter tool, subagent, context, or slash-command scope.

## Open Risks / Unknowns

- **Observed:** pi supports OAuth refresh with locking; this plan does not implement refresh. Imported Codex access tokens may expire until refresh support is added.
- **Observed:** pi has WebSocket transport with SSE fallback. This plan starts with SSE only; parity may be incomplete for performance/session caching.
- **Unknown:** whether OpenAI/Codex backend requires `originator: pi` specifically or accepts a magi-code originator. Start with pi-compatible value unless governance rejects it.
- **Unknown:** exact live Codex model availability for the copied subscription token; smoke should use the model known to work in pi.
- **Inferred:** a fake JWT is enough for local construction tests because only payload parsing is needed before mocked transport.

## Implementation Order

1. Completed: Task 1 governance check via PRD-0001 amendment and ADR-0006.
2. Completed: auth schema/resolution and tests.
3. Completed: split providers and request construction tests.
4. Completed: Codex-compatible header/body/JWT handling and mismatch regression tests.
5. Completed: CLI/shell selection and diagnostics.
6. Completed: non-live verification.
7. Pending opt-in evidence: isolated live smokes for both `openai` and `openai-codex`.
