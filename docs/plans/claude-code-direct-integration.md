# Claude Code Direct Anthropic Messages Integration Plan

## Objective

Rewrite `claude-code` provider from `claude -p --output-format stream-json` subprocess execution to direct blocking HTTP Anthropic Messages API streaming. Keep provider id `claude-code`, support Claude Code OAuth subscription auth from `~/.claude` with explicit API-key fallback, preserve existing `Provider` trait and agent tool loop.

## Evidence Snapshot

- **Observed:** `src/providers/claude_code.rs` owns all current subprocess behavior: command construction, env scrubbing, stdin prompt rendering, stdout JSONL parsing, text-only fail-closed tool handling, timeout/process-tree cleanup, and subprocess-specific tests.
- **Observed:** `src/providers/anthropic.rs` already builds Anthropic Messages API bodies, headers, tool schemas, SSE parsing, `ToolCall`, `ResponseItem`, `Usage`, and `Done` events.
- **Observed:** `src/config/auth.rs::resolve_provider_credential` hard-codes `claude-code` to `ProviderCredential::NoAuth`; `ProviderCredential::is_supported_for_provider` only allows `NoAuth` for `claude-code`.
- **Observed:** `src/agent/runner.rs::provider_from_selection` creates `ClaudeCodeProvider::new(model, cwd)` only for `ProviderCredential::NoAuth` and rejects API key/OAuth for `claude-code`.
- **Observed:** `src/model_catalog.rs::claude_code_static_catalog` exposes `claude-code/sonnet`, `opus`, `haiku` as local CLI aliases, not real Anthropic model ids.
- **Observed:** `src/providers/transport.rs` already provides `ReqwestHttpTransport`, redacted HTTP errors, cancellation-aware stream reads, and idle/wall timeouts.
- **Inferred:** Smallest safe implementation is to keep `claude-code` as a first-class provider, reuse Anthropic Messages body/SSE parsing, and make auth selection explicit instead of routing generic `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY` into this provider.

## Documentation Decisions

- **PRD:** skipped for this plan. Migration changes implementation/auth internals of an existing provider; implementation tasks below include README/feature-doc updates for user-visible auth behavior.
- **RFC:** skipped. User supplied final architecture: direct HTTP Anthropic Messages API with Claude Code OAuth and API-key fallback; no competing approach remains.
- **ADR:** skipped with explicit boundary. Existing provider/auth architecture already covers provider-specific credential resolution (`openai-codex` OAuth store, `anthropic` API-key store, protected `auth.json`, `ReqwestHttpTransport`). This plan does not add magi-code OAuth persistence, change `Provider` trait, change session schema, or add a new credential backend. It reads Claude Code’s existing credential locations and only writes refreshed file-source Claude Code credentials back to the same `~/.claude/.credentials.json` file with `0600` permissions.

## Locked Implementation Decisions

- **Credential shape:** keep `ProviderCredential` unchanged. `resolve_provider_credential("claude-code", ...)` returns existing `ProviderCredential::OAuth { access, account_id: None }` for readiness only, or `ProviderCredential::ApiKey { key }` for explicit provider-keyed API-key fallback. Full refresh/source state lives in provider-internal `ClaudeCodeAuth` from `src/providers/claude_code/auth.rs`.
- **Refresh persistence:** file-source OAuth refresh writes updated Claude Code JSON atomically to `~/.claude/.credentials.json` with mode `0600`. Keychain-source OAuth refresh is read-only for v1: refresh is transparent for current run, but refreshed tokens are not written back to Keychain because `security add-generic-password -w <token-json>` would expose secrets in process argv and adding a Keychain framework dependency is outside this migration slice.
- **API-key fallback:** fallback source is only explicit provider-keyed `auth.json` record for `claude-code`. Do not use `--api-key`, `MC_API_KEY`, `OPENAI_API_KEY`, or ambient `ANTHROPIC_API_KEY` for this provider.
- **Model aliases:** use documented Anthropic model strings: `sonnet -> claude-sonnet-4-5-20250929`, `opus -> claude-opus-4-8`, `haiku -> claude-haiku-4-5-20251001` (verified from Anthropic docs search on 2026-06-16; implementation should encode source/date in test names or comments).

## Target Module Structure

Replace single-file subprocess module with provider-focused directory module:

```text
src/providers/claude_code/
├── mod.rs          # ClaudeCodeProvider<T>, Provider impl, catalog/discovery hooks
├── auth.rs         # Claude Code credential source reading, OAuth token detection, refresh
├── body.rs         # Claude Code Messages body wrapper/system-prefix behavior
├── headers.rs      # API-key vs OAuth/subscription header construction
└── tests.rs        # provider/auth/body/parser tests, no subprocess fixture tests
```

Supporting shared Anthropic code stays in `src/providers/anthropic.rs` unless extraction becomes necessary. Prefer `pub(crate)` reuse over broad refactor.

## Phase 1 — Share Anthropic Messages API primitives

### 1.1 Expose reusable body/parser helpers

- **What:** Make Anthropic Messages body/SSE pieces reusable by `claude-code` without changing external `Provider` trait.
- **Where:** `src/providers/anthropic.rs`.
- **Why:** `claude-code` target HTTP protocol is Anthropic Messages API; duplicating parser/body logic risks drift in tool calls, usage, and continuation semantics.
- **Implementation notes:**
  - Keep `AnthropicStreamParser` `pub(crate)` and use it from `claude_code::mod.rs`.
  - Add body helper option for system prefix so `claude-code` can prepend exactly `You are Claude Code, Anthropic's official CLI for Claude.` before existing `response_instructions(request)`.
  - Keep existing `anthropic_messages_body(model, request)` behavior unchanged for `ANTHROPIC_PROVIDER` by wrapping new helper.
  - Keep tool schema generation sourced from `mvp_tool_definitions_json_with_parallel_subagents` exactly as Anthropic provider does.
- **Acceptance criteria:**
  - Anthropic provider request bodies are byte-for-byte equivalent for existing tests except intentional helper visibility changes.
  - Claude Code body includes normal `messages`, `system`, `tools`, `stream:true`, `max_tokens`, and model id.
  - System prompt starts with Claude Code prefix, then existing system instructions separated by blank line.
- **Guardrails:**
  - Do not change `Provider` trait.
  - Do not change `ProviderRequest::conversation_items_iter()` semantics.
  - Do not weaken tool argument size/SSE buffer limits.
- **Verification:**
  - Add/update unit tests in `src/providers/anthropic.rs` for body compatibility and system-prefix helper.
  - `cargo test providers::tests` or focused Anthropic test names.

### 1.2 Keep direct HTTP transport path

- **What:** Route `claude-code` streaming through `stream_with_transport_parser` with `ReqwestHttpTransport` and `AnthropicStreamParser`.
- **Where:** `src/providers/claude_code/mod.rs`, `src/providers/openai_stream.rs` call site.
- **Why:** Gives cancellation, UTF-8 handling, idle timeout, and terminal-completion checks equal to Anthropic/OpenAI providers.
- **Acceptance criteria:**
  - `ClaudeCodeProvider<T: HttpTransport + Send + Sync>` mirrors `AnthropicProvider<T>` construction and testability.
  - `stream_cancellable` checks cancellation before auth refresh and before stream start.
  - Provider emits `TextDelta`, `ResponseItem`, `ToolCall`, `Usage`, `UsagePartial`, and `Done` via shared parser.
- **Guardrails:**
  - Do not spawn `claude` for provider execution.
  - Do not add async runtime.
  - Do not serialize provider internals into sessions.
- **Verification:**
  - Unit test with scripted `HttpTransport` captures `POST https://api.anthropic.com/v1/messages` and SSE output.

## Phase 2 — Auth model and resolution

### 2.1 Allow `claude-code` credentials in `ProviderCredential`

- **What:** Update provider support matrix so `claude-code` accepts OAuth and API key credentials.
- **Where:** `src/config/auth.rs`.
- **Why:** Current `NoAuth` path exists only for subprocess CLI auth; direct HTTP needs bearer/API-key headers.
- **Implementation notes:**
  - Keep `ProviderCredential` shape unchanged; do not add refresh/source fields to shared config credential enum.
  - Add provider-internal `ClaudeCodeAuth` in `src/providers/claude_code/auth.rs` with full state: `OAuth { access_token, refresh_token, expires_at_ms, source } | ApiKey { key }`.
  - `resolve_provider_credential("claude-code", ...)` calls a lightweight Claude Code credential reader and returns existing `ProviderCredential::OAuth { access, account_id: None }` for auth readiness; `provider_from_selection` calls `ClaudeCodeAuth::resolve(...)` again to build full provider auth. Duplicate read is acceptable because it keeps refresh/source out of public/shared credential model.
  - Update `is_supported_for_provider` to allow `(CLAUDE_CODE_PROVIDER, ApiKey)` and `(CLAUDE_CODE_PROVIDER, OAuth)`, not `NoAuth`.
  - Make `NoAuth` unsupported for `claude-code` after migration; missing Claude credentials should become `AuthState::Missing`.
- **Acceptance criteria:**
  - `AuthState::for_provider("claude-code", Some(ApiKey))` is ready.
  - `AuthState::for_provider("claude-code", Some(OAuth))` is ready.
  - `AuthState::for_provider("claude-code", Some(NoAuth))` is missing.
- **Guardrails:**
  - Do not route `--api-key`, `MC_API_KEY`, `OPENAI_API_KEY`, or `openai-codex` OAuth into `claude-code`.
  - Do not route Claude Code OAuth into `anthropic` provider.
  - Keep secrets redacted in `Debug`.
- **Verification:**
  - Add focused auth-state tests in `src/config/auth.rs`.

### 2.2 Resolve `claude-code` auth with OAuth-first, API-key fallback

- **What:** Replace hard-coded `NoAuth` in `resolve_provider_credential` with provider-specific resolution.
- **Where:** `src/config/auth.rs`, `src/providers/claude_code/auth.rs`.
- **Why:** Active provider readiness must reflect available direct HTTP credentials before agent run.
- **Resolution order:**
  1. Claude Code OAuth credentials from macOS Keychain service `Claude Code-credentials`.
  2. Claude Code OAuth credentials from `~/.claude/.credentials.json`.
  3. Explicit provider-keyed `auth.json` API key record: `providers["claude-code"] = { "type": "api_key", "key": "..." }`.
- **Acceptance criteria:**
  - Valid Claude Code OAuth returns `ProviderCredential::OAuth`.
  - Missing Claude Code OAuth with provider-keyed API key returns `ProviderCredential::ApiKey`.
  - Missing both returns `None`, not `NoAuth`.
  - Expired OAuth with usable refresh token is still considered resolvable because provider refresh can occur before stream.
- **Guardrails:**
  - Do not read real `~/.claude` in tests; inject temp paths/command adapters.
  - Do not print token values, refresh tokens, account ids, credential JSON, or keychain output.
  - Do not silently fall back to API key when OAuth exists but refresh fails due invalid token; return actionable OAuth refresh error so subscription users know what broke.
- **Verification:**
  - Unit tests covering OAuth file success, missing OAuth + API key fallback, unsupported OAuth shape, and redacted errors.

## Phase 3 — Claude Code OAuth credential reader and refresh

### 3.1 Add credential-source reader

- **What:** Implement `ClaudeCodeCredentialStore` for Keychain/file reads.
- **Where:** `src/providers/claude_code/auth.rs`.
- **Why:** Direct provider needs Claude Code subscription bearer token without invoking `claude -p`.
- **Data format:**
  ```json
  {
    "claudeAiOauth": {
      "accessToken": "...",
      "refreshToken": "...",
      "expiresAt": 1234567890000,
      "scopes": ["user:inference"]
    }
  }
  ```
- **Implementation notes:**
  - Keychain read on macOS: `security find-generic-password -s 'Claude Code-credentials' -w`, bounded timeout, no shell, stderr redacted.
  - File read: default `~/.claude/.credentials.json`, parse as UTF-8 JSON, validate shape.
  - Track source as `ClaudeCredentialSource::{Keychain, File(PathBuf)}`.
  - Token kind detection: OAuth if `sk-ant-*` but not `sk-ant-api*`, or `eyJ...`, or `cc-...`; API key if `sk-ant-api*`.
- **Acceptance criteria:**
  - Parser accepts valid `claudeAiOauth` and rejects missing access/refresh with path/source context but no secret values.
  - Prefix detector classifies `sk-ant-oauth...`, JWT-like `eyJ...`, and `cc-...` as OAuth; `sk-ant-api...` as API key.
  - File permissions are checked when writing; reads should not require changing user files.
- **Guardrails:**
  - No provider stream subprocess remains.
  - Keychain command output must be redacted on error.
  - Do not scrape unrelated Claude config files.
- **Verification:**
  - Parser/prefix unit tests using temp JSON and synthetic token strings only.

### 3.2 Implement transparent refresh

- **What:** Refresh expired/near-expired Claude Code OAuth access tokens before streaming.
- **Where:** `src/providers/claude_code/auth.rs`, `src/providers/claude_code/mod.rs`.
- **Why:** OAuth subscription sessions must survive access-token expiry without user intervention.
- **Refresh request:**
  - `POST https://platform.claude.com/v1/oauth/token`
  - fallback once to `https://console.anthropic.com/v1/oauth/token` if primary endpoint fails with transport/5xx or known unsupported status.
  - Form body: `grant_type=refresh_token`, `refresh_token=<token>`, `client_id=9d1c250a-e61b-44d9-88ed-5944d1962f5e`.
- **Implementation notes:**
  - Use blocking `reqwest` or project `HttpTransport` equivalent; keep tests injectable.
  - Refresh if `expiresAt` is absent or within existing skew equivalent (`OAUTH_REFRESH_SKEW_SECS = 300`). Note `expiresAt` input is milliseconds; convert carefully to seconds/`chrono`.
  - On success, use refreshed access token for current request.
  - For file source, write updated `~/.claude/.credentials.json` atomically with mode `0600` using `persistence::atomic_write_with_permissions`.
  - For Keychain source, do not write back in v1. Use refreshed token in-memory for the current run and emit no secret-bearing warning by default. If a rotated refresh token makes later runs fail, the user-facing recovery is to refresh Claude Code login. This is intentional to avoid leaking token JSON through `security` CLI argv and to avoid adding a Keychain framework dependency in this migration.
- **Acceptance criteria:**
  - Expired token triggers exactly one refresh before Messages request.
  - Fresh token skips refresh.
  - Refresh success updates in-memory auth; file source also updates atomically with `0600`; Keychain source remains read-only by design.
  - Refresh failure prevents API-key fallback when OAuth was present.
- **Guardrails:**
  - Do not log form body, access token, refresh token, or raw response.
  - Do not make unbounded retries.
  - Do not mutate `auth.json` for Claude Code OAuth unless ADR is added first.
- **Verification:**
  - Unit tests with mock refresh transport for fresh/expired/fallback endpoint/failure/redaction.
  - File-mode test on Unix for refreshed `.credentials.json` writes.

## Phase 4 — Claude Code HTTP provider

### 4.1 Replace provider struct and constructor

- **What:** Remove cwd/command fields and make provider hold model, auth, transport, and refresh store.
- **Where:** `src/providers/claude_code/mod.rs`; delete `src/providers/claude_code.rs` after moving module.
- **Why:** Direct HTTP provider no longer needs project cwd, stdin prompt rendering, or child lifecycle state.
- **Implementation notes:**
  - Shape similar to `AnthropicProvider<T>`:
    - `model: String`
    - `auth: ClaudeCodeAuth` enum: `OAuth { access, refresh/expires/source } | ApiKey { key }`
    - `transport: T`
  - `Debug` redacts auth.
  - `build_http_request(&self, request: &ProviderRequest)` returns `HttpRequest`.
- **Acceptance criteria:**
  - `ClaudeCodeProvider::new(model, auth, ReqwestHttpTransport)` constructs direct provider.
  - Tests can instantiate with scripted transport and temp credential store.
  - No `cwd`, `command`, or subprocess lifecycle state remains.
- **Guardrails:**
  - Keep exported type name `ClaudeCodeProvider` and constant `CLAUDE_CODE_PROVIDER`.
  - Do not expose provider internals publicly.
- **Verification:**
  - Compile-focused tests and provider request capture.

### 4.2 Build auth-specific headers

- **What:** Add header construction for API key and OAuth/subscription modes.
- **Where:** `src/providers/claude_code/headers.rs`.
- **Why:** Claude subscription access requires beta headers and app markers distinct from Anthropic API-key path.
- **Headers:**
  - Common: `accept: text/event-stream`, `content-type: application/json`, `anthropic-version: 2023-06-01`.
  - API key: `x-api-key: <key>`, `anthropic-beta: interleaved-thinking-2025-05-14,fine-grained-tool-streaming-2025-05-14`.
  - OAuth: `Authorization: Bearer <token>`, `anthropic-beta: interleaved-thinking-2025-05-14,fine-grained-tool-streaming-2025-05-14,claude-code-20250219,oauth-2025-04-20`, `user-agent: claude-cli/<version>`, `x-app: cli`.
- **Acceptance criteria:**
  - API-key requests never include `Authorization`.
  - OAuth requests never include `x-api-key`.
  - OAuth requests include `x-app: cli` and OAuth/Claude Code beta tokens.
- **Guardrails:**
  - Do not include tokens in error messages or snapshots.
  - Do not infer API-key mode from OAuth-looking token prefixes.
- **Verification:**
  - Header unit tests with placeholder secrets and assertions on key presence only.

### 4.3 Build Messages body with Claude Code identity

- **What:** Use Anthropic Messages body with Claude Code system preamble and real model ids.
- **Where:** `src/providers/claude_code/body.rs`, `src/providers/anthropic.rs` helper.
- **Why:** Target API expects standard Messages schema while Claude Code subscription access expects Claude Code identity prompt.
- **Acceptance criteria:**
  - Body includes `system` starting with `You are Claude Code, Anthropic's official CLI for Claude.`.
  - Body preserves existing conversation order, response items, and tool results.
  - `request.tools_enabled()` controls tools exactly as Anthropic provider does.
  - `stream` follows `ProviderRequest.stream`.
- **Guardrails:**
  - Do not reintroduce old rendered transcript prompt.
  - Do not strip tool results or response items from continuation requests.
- **Verification:**
  - Unit tests for simple message, system prompt order, tool call continuation body, and tools disabled body.

## Phase 5 — Agent factory and auth wiring

### 5.1 Update provider factory

- **What:** Construct direct `ClaudeCodeProvider` for OAuth/API-key credentials.
- **Where:** `src/agent/runner.rs::provider_from_selection`.
- **Why:** Runtime must stop spawning CLI and start direct HTTP on active `claude-code` selection.
- **Implementation notes:**
  - `(CLAUDE_CODE_PROVIDER, ProviderCredential::OAuth { .. })` -> call `ClaudeCodeAuth::resolve(&config.paths, config.auth.as_ref())?`, require OAuth result, then `ClaudeCodeProvider::new(selection.model.clone(), claude_auth, ReqwestHttpTransport)`.
  - `(CLAUDE_CODE_PROVIDER, ProviderCredential::ApiKey { key })` -> build `ClaudeCodeAuth::ApiKey { key }` and `ClaudeCodeProvider::new(selection.model.clone(), claude_auth, ReqwestHttpTransport)`.
  - `(CLAUDE_CODE_PROVIDER, ProviderCredential::NoAuth)` -> actionable missing-auth error.
  - Keep OpenAI Codex and Anthropic rejection messages explicit.
- **Acceptance criteria:**
  - `claude-code` no longer accepts `NoAuth`.
  - API-key auth path is allowed only through explicit provider-keyed credential resolution.
  - OAuth refresh closure/store is wired before stream.
- **Guardrails:**
  - Do not change custom-provider behavior.
  - Do not change bash-mode auth bypass.
- **Verification:**
  - Unit tests around `provider_from_selection` if existing harness supports it; otherwise auth tests plus `cargo check`.

### 5.2 Update CLI/login/docs auth contract

- **What:** Make user-visible auth guidance match new behavior.
- **Where:** `README.md`, `docs/features/configuration.md` or existing auth docs, `config/example.settings.json` if provider auth examples exist.
- **Why:** `claude-code` no longer depends on installed `claude` subprocess; users need to know OAuth source and API-key fallback.
- **Acceptance criteria:**
  - Docs say `claude-code` first reads Claude Code OAuth from Keychain/`~/.claude/.credentials.json`.
  - Docs say API-key fallback uses explicit provider-keyed magi-code auth, not `--api-key`, ambient `ANTHROPIC_API_KEY`, or `MC_API_KEY`.
  - Docs include sanitized setup shape for fallback:
    ```json
    {
      "claude-code": { "type": "api_key", "key": "<ANTHROPIC_API_KEY>" }
    }
    ```
  - Docs warn API-key fallback bills Anthropic API credits, unlike subscription OAuth.
- **Guardrails:**
  - No real token examples.
  - Do not tell users to paste Claude refresh tokens into magi-code config.
- **Verification:**
  - Manual doc readback plus `cargo run --bin magi-code -- --help` after implementation.

## Phase 6 — Model aliases and catalog behavior

### 6.1 Map aliases to real Anthropic model ids

- **What:** Replace local CLI alias descriptions with actual target model ids for requests.
- **Where:** `src/model_catalog.rs`, `src/providers/request.rs` if default model resolution maps aliases.
- **Why:** Direct HTTP API cannot send opaque CLI aliases unless Anthropic accepts them; user requirement says aliases should map to real model IDs.
- **Alias table:**
  - `claude-code/sonnet` -> `claude-sonnet-4-5-20250929`.
  - `claude-code/opus` -> `claude-opus-4-8`.
  - `claude-code/haiku` -> `claude-haiku-4-5-20251001`.
- **Implementation notes:**
  - Add `resolve_claude_code_model_alias(model: &str) -> &str/String` near provider request/model code.
  - Keep displayed ids `claude-code/sonnet`, `opus`, `haiku` for backward compatibility, but send resolved model id in HTTP body.
  - Add a test/comment noting alias source/date from Anthropic docs search on 2026-06-16.
- **Acceptance criteria:**
  - Existing user selection `claude-code/sonnet` still works.
  - Captured HTTP body contains real Anthropic model id, not `sonnet`.
  - Static catalog descriptions no longer claim auth/model availability is managed by Claude Code CLI.
- **Guardrails:**
  - Do not change provider id.
  - Do not remove old aliases without explicit migration approval.
- **Verification:**
  - Unit tests for alias mapping and request body model id.

## Phase 7 — Tool call round-trip

### 7.1 Preserve provider-to-agent tool call events

- **What:** Ensure Claude Code direct stream emits tool calls exactly like Anthropic provider.
- **Where:** `src/providers/claude_code/mod.rs` using `AnthropicStreamParser`; existing agent loop in `src/agent/mod.rs` / `src/agent/provider_stream.rs`.
- **Why:** Agent tool execution depends on `ProviderEvent::ToolCall` plus `ProviderEvent::ResponseItem` to build continuation context.
- **Acceptance criteria:**
  - `content_block_start` with `tool_use` starts pending tool.
  - `input_json_delta` accumulates bounded JSON.
  - `content_block_stop` emits `ResponseItem(function_call)` then `ToolCall` with parsed arguments.
  - Agent executes tool and sends `ProviderToolResult` back in next request body as Anthropic `tool_result`.
- **Guardrails:**
  - Do not execute Claude-hosted tools or permission events outside magi-code tool runtime.
  - Do not skip `ResponseItem`; session replay/continuation needs it.
- **Verification:**
  - Provider parser/body tests for tool use and tool result.
  - Existing agent tool-loop tests should pass unchanged; add provider-specific scripted transport test if needed.

## Phase 8 — Dead code removal

### 8.1 Delete subprocess implementation and tests

- **What:** Remove old subprocess-only code and replace tests with direct HTTP/auth tests.
- **Where:** `src/providers/claude_code.rs` -> delete after module move; remove imports from `tools::process` if unused.
- **Delete targets:**
  - `CLAUDE_COMMAND`, `ClaudeCommandSpec`, `command_spec`, `with_command`.
  - `spawn_claude_code`, `write_prompt_to_child`, stdin writer helpers.
  - stdout line reader, bounded JSON line reader, child wait/termination path.
  - `render_claude_code_prompt`, `ClaudeCodeStreamParser`, permission/text-only parser helpers.
  - subprocess fixture tests creating fake shell scripts.
- **Why:** Objective requires direct HTTP provider and all subprocess code removed from `claude_code.rs`.
- **Acceptance criteria:**
  - `rg 'Command::new|process::Command|Stdio|Child|claude -p|render_claude_code_prompt|ClaudeCodeStreamParser|spawn_claude_code|with_command' src/providers/claude_code* src/providers/claude_code` finds no provider subprocess execution code.
  - No unused imports/exports remain.
  - `tools::process` remains only where other features need it.
- **Guardrails:**
  - Do not remove generic process helpers used by bash/browser/hooks.
  - Do not remove cancellation/timeout coverage from HTTP path; rely on transport tests.
- **Verification:**
  - `rg` checks above.
  - `cargo clippy -- -D warnings` catches unused code.

## Phase 9 — Test strategy

### 9.1 Unit tests

- **What:** Add focused tests for auth parsing/refresh, headers, body, alias mapping, stream parser reuse.
- **Where:** `src/providers/claude_code/tests.rs`, `src/config/auth.rs` tests, `src/model_catalog.rs` tests, `src/providers/anthropic.rs` tests.
- **Why:** Direct provider has high auth/security risk and no live credentials in CI.
- **Acceptance criteria:**
  - OAuth credential file parse success/failure.
  - Prefix detection for OAuth vs API key.
  - Refresh fresh/expired/fallback/failure behavior with fake transport.
  - Header mode exclusivity.
  - Body system prefix and tool continuation.
  - SSE emits text/tool/done through `AnthropicStreamParser`.
  - Alias maps to real model id.
- **Guardrails:**
  - No live network tests in default suite.
  - No real `~/.claude` or Keychain mutation in tests.
  - No token-like literals that redaction might hide in snapshots except fake redaction-specific values.
- **Verification:**
  - Focused `cargo test claude_code`.
  - Focused `cargo test config::auth` if filters match.

### 9.2 Integration/regression tests

- **What:** Prove provider factory and auth readiness behavior.
- **Where:** Existing integration tests under `tests/` or module tests around `runner`/config if available.
- **Why:** Current regressions likely come from provider selection/auth mismatch, not parser internals.
- **Acceptance criteria:**
  - `claude-code` with OAuth credential constructs provider.
  - `claude-code` with provider-keyed API key constructs provider.
  - `claude-code` with no credential is missing/auth error.
  - Global `--api-key`/`MC_API_KEY` does not satisfy `claude-code`.
- **Guardrails:**
  - Keep tests hermetic with temp `MC_HOME` and temp Claude credential path injection.
  - Do not require network or installed Claude CLI.
- **Verification:**
  - Focused tests first, then full command list in final verification.

## Phase 10 — Migration and compatibility

- **Provider id:** Keep `CLAUDE_CODE_PROVIDER = "claude-code"`.
- **Selection aliases:** Keep `claude-code/sonnet`, `claude-code/opus`, `claude-code/haiku`; map to real model ids internally.
- **Runtime behavior:** Users no longer need `claude` executable for provider execution, but OAuth source still depends on Claude Code login artifacts.
- **Auth behavior:** Existing no-auth `claude-code` runs become missing-auth errors if Claude credentials cannot be found. Error must say where magi-code looked and how to fix: run Claude Code login to populate Keychain/`~/.claude`, or configure explicit provider-keyed API key.
- **Billing:** API-key fallback uses Anthropic API credits; OAuth subscription path uses Claude Code subscription access. Docs and error messages must make this explicit.
- **Security:** Do not migrate/copy OAuth tokens into magi-code `auth.json`. API keys remain in existing protected `auth.json` path.
- **Live smoke:** Optional manual smoke may be run only with real user credentials and must not be part of default CI.

## Risk Assessment

- **High — OAuth credential access stability.** Keychain output format or `.credentials.json` shape may differ by Claude Code version. Mitigation: parser tests for expected shape, redacted actionable errors, file fallback, and no panics.
- **High — Token refresh persistence.** File-source refresh persists safely; Keychain-source refresh is v1 read-only and may require user `claude auth login` if refresh-token rotation invalidates the stored item. Mitigation: document recovery, keep current run transparent, and avoid argv secret exposure.
- **High — Accidental API billing.** API-key fallback could surprise subscription users. Mitigation: OAuth-first resolution, no generic API-key routing, docs/error warning.
- **Medium — Header/beta contract drift.** OAuth subscription headers may be gated by Anthropic. Mitigation: exact beta list from research, request-capture tests, manual credential smoke.
- **Medium — Model alias staleness.** Real Anthropic model ids change. Mitigation: isolate alias mapping in one function and test; verify current ids before implementation.
- **Medium — Tool continuation regressions.** Reusing Anthropic parser/body should reduce risk, but system prefix/body changes can break tool loops. Mitigation: scripted SSE tool-call test plus continuation body test.
- **Low — Public API churn.** `ProviderCredential` stays unchanged; provider-internal `ClaudeCodeAuth` contains refresh/source fields. Mitigation: keep tests around readiness/factory behavior.

## Final Verification Commands

Run after implementation:

```sh
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test
cargo run --bin magi-code -- --help
```

Focused preflight commands during implementation:

```sh
cargo test claude_code
cargo test anthropic
cargo test config::auth
cargo test model_catalog
rg 'Command::new|process::Command|Stdio|Child|claude -p|render_claude_code_prompt|ClaudeCodeStreamParser|spawn_claude_code|with_command' src/providers/claude_code* src/providers/claude_code
```

## Ready For Implementation

YES. Decisions locked in this plan: unchanged `ProviderCredential` shape with provider-internal `ClaudeCodeAuth`, read-only Keychain refresh persistence for v1, provider-keyed API-key fallback only, and explicit alias mapping to real Anthropic model ids.
