# Implementation Plan: `src/providers/` Rust Code-Quality Remediation

## Objective
Remediate 13 verified Rust code-quality findings in `src/providers/` with surgical changes. Security first, then correctness, concurrency, organization. Each step must leave provider behavior compiling and covered by focused tests.

## Scope
- Primary source: `src/providers/**`
- Tests: provider unit tests under `src/providers/**` and existing crate tests only when needed for public API/CLI verification.
- Plan artifact: `docs/plans/providers-code-quality-remediation.md`

## Documentation Decision
- PRD: skipped. Internal security/correctness/concurrency/organization remediation; no new user-facing feature.
- ADR: skipped. No new subsystem, dependency, persistence/config format, or runtime architecture change; blocking/sync provider runtime remains.
- RFC: skipped. Findings have direct repair paths; no unresolved design tradeoff needing proposal review.

## Global Guardrails
- No new dependencies.
- Keep Rust 2024, MSRV 1.88 compatibility.
- Runtime remains blocking/synchronous: `reqwest::blocking`, threads, bounded channels.
- No changes outside `src/providers/` except existing integration tests if needed to prove public API behavior.
- Preserve existing provider output, CLI behavior, config/env behavior, and session format unless finding explicitly requires behavior change.
- Preserve all secret redaction. Test fixtures must use fake tokens only, e.g. `sk-test-FAKE`, `Bearer fake-token-FAKE`.
- Remove dead imports/exports/helpers after each task.
- Prefer local helpers over new abstractions. No broad provider rewrite.

## Current Evidence
- Observed: `OpenAiCompatibleProvider<T>` derives `Debug` while storing `api_key` in `src/providers/openai/compatible.rs:21-29`.
- Observed: `HttpRequest` derives `Debug` while storing auth-capable `headers` in `src/providers/transport.rs:21-29`.
- Observed: transport HTTP-status errors sanitize URLs, but send/build errors convert raw `reqwest` errors with `error.to_string()` in `src/providers/transport.rs:82-110`.
- Observed: `stream_with_transport_parser` receives `_parser` then retry helper creates `P::default()` per attempt in `src/providers/openai_stream.rs:61-111`.
- Observed: `ProviderConversation::as_slice()` panics for `Shared`; public `ProviderRequest::conversation_items()` calls it in `src/providers/request.rs:148-153,217-219`.
- Observed: `HttpRequest.method` exists but `ReqwestHttpTransport` hardcodes `client.post(&url)` in `src/providers/transport.rs:23-29,66-70`.
- Observed: `HttpTransport::stream_json_cancellable` default ignores cancellation in `src/providers/transport.rs:31-45`.
- Observed: `ClaudeCodeProvider::stream_cancellable` holds `auth: Mutex<ClaudeCodeAuth>` while `refresh_if_needed()` may perform network and file I/O in `src/providers/claude_code/mod.rs:72-87` and `auth.rs:124-147,225-241,372-386`.
- Observed: provider worker joins use timeout for header/stream workers, but error-body prefix reader spawns without retaining `JoinHandle` in `src/providers/transport.rs:403-437`.
- Observed: OpenAI model catalog spawns without retaining `JoinHandle`, builds fresh reqwest client, and bypasses shared transport/client pattern in `src/providers/openai/catalog.rs:21-55`.
- Observed: retry backoff uses fixed durations in `src/providers/openai_stream.rs:265-270`.
- Observed: OAuth refresh body read uses `response.text().unwrap_or_default()` in `src/providers/claude_code/auth.rs:234-241`.
- Observed: provider tests live inline in `src/providers/mod.rs`; module is large.
- Observed: SSE boundary/data/snippet helpers are duplicated between `src/providers/stream.rs:903-928,998-1005` and `src/providers/anthropic.rs:634-662` with return-type drift.

## Ordered Tasks

### Security Group

#### Task 1 — Redact `Debug` output for provider credentials and auth headers (H1)
What:
- Replace `#[derive(Debug, Clone)]` on `OpenAiCompatibleProvider<T>` with `#[derive(Clone)]` plus manual `impl<T: std::fmt::Debug> std::fmt::Debug` following `OpenAiCodexProvider`/`ClaudeCodeProvider` style.
- Replace derived `Debug` for `HttpRequest` with manual `impl std::fmt::Debug` that redacts auth-sensitive header values.
- Redact at least case-insensitive `authorization`, `x-api-key`, `api-key`, `anthropic-api-key`, and any header containing `token` or `key`. Keep non-sensitive headers visible for diagnostics.

Where:
- `src/providers/openai/compatible.rs`
- `src/providers/transport.rs`
- Provider tests under `src/providers/**`

Why:
- Prevent fake or real API keys from leaking through formatting, panic diagnostics, snapshots, or logs.

Acceptance criteria:
- `format!("{provider:?}")` for `OpenAiCompatibleProvider` contains provider/model URLs as currently useful but not `sk-test-FAKE`.
- `format!("{request:?}")` for `HttpRequest` contains header names but not fake `Authorization`, bearer, or x-api-key values.
- Existing sibling provider `Debug` tests/patterns still pass.

Test additions:
- Unit test for compatible provider debug redaction.
- Unit test for `HttpRequest` debug redaction with mixed-case auth header names.

Risk:
- Low. Debug-only output changes. Main risk is hiding too much non-secret diagnostic context; preserve header names.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers:: && cargo clippy -- -D warnings
```

#### Task 2 — Sanitize credential-bearing URLs in transport send/build errors (M7)
What:
- Ensure `ReqwestHttpTransport` send/build error strings include `sanitize_provider_error_url(&url)` rather than raw URL from `reqwest` errors.
- Move URL context into `send_provider_request_with_header_timeout` signature or wrap errors at call site after `send_provider_request_with_header_timeout(...)` returns.
- Preserve current HTTP-status path behavior.

Where:
- `src/providers/transport.rs`

Why:
- Query params or userinfo in custom provider URLs can contain credentials and currently leak on connection/DNS/TLS/send errors.

Acceptance criteria:
- Send error for URL like `http://127.0.0.1:9/v1?api_key=sk-test-FAKE#frag` excludes `sk-test-FAKE`, query, fragment, username, password.
- Error still includes sanitized endpoint host/path and operation context.

Test additions:
- Unit test using unreachable localhost port or invalid scheme path that deterministically fails before HTTP status; assert fake secret absent and sanitized URL present.

Risk:
- Medium. Error text changes may affect tests. Update only provider error tests that assert exact strings.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::transport && cargo clippy -- -D warnings
```

### Correctness Group

#### Task 3 — Make parser argument behavior explicit in retry stream path (L8)
What:
- Change `stream_with_transport_parser` to use the supplied parser for first attempt and then `P::default()` for retry attempts, or remove the parser parameter and call by type only.
- Preferred minimal path: thread parser into attempt helper for attempt 1, then reset with `P::default()` on retry to avoid carrying partial parse state across attempts.
- Update helper signatures so no ignored `_parser` remains.

Where:
- `src/providers/openai_stream.rs`
- Callers in `src/providers/openai/compatible.rs`, `src/providers/openai/codex.rs`, `src/providers/claude_code/mod.rs`, `src/providers/anthropic.rs` tests if needed.

Why:
- Current API implies caller-provided parser state matters, but implementation discards it. That is misleading and can hide test/parser state bugs.

Acceptance criteria:
- No ignored parser argument remains.
- Retry attempts still start from clean parser state.
- Existing OpenAI and Anthropic stream tests pass.

Test additions:
- Test parser that records it was used on first attempt; assert `stream_with_transport_parser(..., parser, ...)` invokes supplied parser.
- Existing retry tests continue proving parser reset between attempts.

Risk:
- Medium. Retry helper generics are shared by OpenAI-compatible, Codex, and Claude Code Anthropic parser path.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers:: && cargo clippy -- -D warnings
```

#### Task 4 — Eliminate `ProviderRequest::conversation_items()` panic for shared conversations (M4)
What:
- Replace public `conversation_items(&self) -> &[ProviderConversationItem]` with one of:
  1. `conversation_items(&self) -> std::borrow::Cow<'_, [ProviderConversationItem]>`; or
  2. crate-private slice-only API plus iterator/owned accessor for shared requests.
- Preferred direct fix: return `Cow<'_, [ProviderConversationItem]>`; `Owned` returns `Cow::Borrowed`, `Shared` collects chained base+turn into `Cow::Owned`.
- Keep existing iterator-based internal paths using `ProviderConversation::iter()` where no allocation is needed.

Where:
- `src/providers/request.rs`
- All call sites of `conversation_items()` in `src/providers/**` and tests.

Why:
- Public accessor should not panic for valid `ProviderRequest` constructed by crate shared-conversation path.

Acceptance criteria:
- Shared request accessor returns base+turn items in order and does not panic.
- Owned request accessor remains allocation-free through `Cow::Borrowed`.
- Provider body builders still produce same payloads.

Test additions:
- Unit test builds `ProviderRequest::from_shared_conversation(...)`, calls replacement API, asserts ordered items and no panic.
- If signature changes to `Cow`, update existing tests to compare `.as_ref()`.

Risk:
- Medium. Signature may affect tests and any public library callers. If public API compatibility is prioritized during implementation, use an additional safe accessor and make old slice accessor crate-private only if external use is absent.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::request && cargo clippy -- -D warnings
```

#### Task 5 — Honor `HttpRequest.method` in transport (M6)
What:
- Change `ReqwestHttpTransport::stream_json_cancellable` to build the request using `request.method` instead of hardcoded POST.
- Keep `HttpRequest.method: String` for smallest API ripple; parse with `reqwest::Method::from_bytes(...)` or `request.method.parse()` and return `ProviderError::transport` on invalid method.
- Preserve current JSON body behavior. For `GET` catalog requests, do not attach a JSON body unless needed by existing behavior; if using shared transport for catalog in Task 9, ensure GET sends headers and no body.

Where:
- `src/providers/transport.rs`
- Request builders in `src/providers/openai/compatible.rs`, `src/providers/openai/codex.rs`, `src/providers/claude_code/mod.rs` only if helper signatures change.

Why:
- Existing `method` field creates false behavior and blocks safe reuse for model catalog GET.

Acceptance criteria:
- POST streaming requests still use POST and pass existing tests.
- GET request path uses GET when exercised by catalog test or a transport unit test.
- Invalid method returns sanitized provider transport error, not panic.

Test additions:
- Unit test with local/fake request builder seam if available; otherwise test invalid method error and catalog path after Task 9.
- Update `HttpRequest` construction tests for unchanged fields.

Risk:
- Medium. Reqwest body handling and exact errors can shift. Keep implementation minimal and avoid changing callers until Task 9.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::transport && cargo clippy -- -D warnings
```

#### Task 6 — Make transport cancellation contract explicit (M5)
What:
- Remove the default implementation of `HttpTransport::stream_json_cancellable` so implementors must choose cancellation behavior explicitly.
- For simple test transports, implement `stream_json_cancellable` by calling `cancellation.check()?` before and between chunks, or intentionally delegate to `stream_json` with a `ponytail:` comment naming non-cancellable test-only ceiling.
- Keep `Provider::stream_cancellable` default unchanged unless provider findings require otherwise.

Where:
- `src/providers/transport.rs`
- All `impl HttpTransport` in `src/providers/**` tests and helper modules.

Why:
- A method named cancellable must not silently ignore cancellation through a trait default.

Acceptance criteria:
- `HttpTransport` has no default cancellable method body.
- Production transport checks cancellation as before.
- Test transports compile with explicit cancellation behavior.
- Existing cancellation tests still pass.

Test additions:
- Extend existing cancellation test to prove a scripted transport receives cancellation before dispatching later chunks.
- No broad new test framework.

Risk:
- Medium. Many test-only transports may need small updates. Keep changes mechanical and local.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers:: && cargo clippy -- -D warnings
```

### Concurrency / Reliability Group

#### Task 7 — Refresh Claude Code auth without holding mutex across blocking I/O (M1)
What:
- Refactor Claude Code auth refresh flow:
  1. Lock `ClaudeCodeProvider.auth` briefly.
  2. If auth is API-key or OAuth does not require refresh, release lock and continue.
  3. If refresh needed, clone the OAuth credential/refresh token/source/store needed for I/O, record current token identity/version.
  4. Release lock before network refresh and file write.
  5. Reacquire lock and commit refreshed credential only if current credential still matches the one refreshed; otherwise keep newer/current state.
- Add helper methods in `ClaudeCodeAuth`/`ClaudeOAuthCredential` for snapshot/commit to keep `mod.rs` simple.
- Preserve file-lock and atomic write behavior.

Where:
- `src/providers/claude_code/mod.rs`
- `src/providers/claude_code/auth.rs`
- `src/providers/claude_code/tests.rs`

Why:
- Holding a mutex across network/file I/O serializes unrelated streams and can block all Claude Code requests behind a slow refresh.

Acceptance criteria:
- No mutex guard spans `refresh_transport.refresh(...)`, `CrossProcessFileLock::acquire`, `fs::read_to_string`, or `atomic_write_with_permissions`.
- Concurrent refresh attempts do not overwrite a newer token with stale data.
- API-key auth path still avoids refresh.
- Existing Claude Code header/body tests pass.

Test additions:
- Unit test with fake refresh transport that blocks; second thread can acquire auth/build request or observe non-blocked path where safe.
- Unit test simulates token changed before commit; stale refreshed token is not committed.
- Unit test verifies file credential write still occurs for refreshed file-sourced OAuth credential.

Risk:
- High. Auth refresh correctness and persistence are security-sensitive. Keep helper names explicit and tests hermetic with temp credentials path.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::claude_code && cargo clippy -- -D warnings
```

#### Task 8 — Retain and bound-join provider error-body reader worker (M2)
What:
- Update `read_body_prefix_with_idle_timeout` to retain the spawned reader `JoinHandle`.
- Join with existing `join_provider_worker_with_timeout` when EOF, read error, idle timeout, or receiver disconnect occurs.
- Use `thread::Builder::new().name("provider-error-body-reader"...)` for observability and error handling.
- Document any intentional detach after timeout if underlying blocking read cannot stop; note wall-clock reqwest timeout bounds abandoned read.

Where:
- `src/providers/transport.rs`

Why:
- Current untracked worker hides panics and increases thread-lifecycle ambiguity in error handling path.

Acceptance criteria:
- All exit paths either join a finished error-body reader or explicitly document bounded detach when worker remains blocked.
- Error body timeout behavior remains under existing `PROVIDER_ERROR_BODY_IDLE_TIMEOUT`.
- Redaction/truncation behavior unchanged.

Test additions:
- Unit test for stalled error body still returns timeout placeholder promptly.
- Unit test for normal error body reads joins finished worker indirectly by no panic/hang and unchanged body output.

Risk:
- Medium. Never block indefinitely on `JoinHandle::join`; only join through timeout helper.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::transport && cargo clippy -- -D warnings
```

#### Task 9 — Align model catalog fetch with shared transport/client and worker cleanup (M3)
What:
- Route OpenAI-compatible model catalog discovery through shared transport/client path rather than fresh client plus untracked worker.
- Minimal safe path:
  - Reuse `provider_client()`/`provider_client_builder()` helpers from `transport.rs` for blocking catalog fetch.
  - Retain catalog worker `JoinHandle` in `fetch_model_catalog_response_text_cancellable` and join with timeout when result/cancel/disconnect occurs.
  - Or implement a small `HttpTransport` text response helper if Task 5 makes GET reliable without forcing SSE chunk parser.
- Preserve catalog-specific response size cap `MODEL_CATALOG_SUCCESS_BODY_MAX_BYTES` and parse behavior.

Where:
- `src/providers/openai/catalog.rs`
- `src/providers/transport.rs` visibility for shared client/join helper if needed (`pub(crate)` only).
- `src/providers/openai/tests.rs`

Why:
- Catalog currently bypasses provider transport safety patterns: static client reuse, cancellation/worker cleanup, and URL sanitization.

Acceptance criteria:
- Catalog uses shared cached reqwest client or shared transport helper.
- Catalog worker handle is retained and joined/intentional detach documented.
- HTTP-status and send errors sanitize URLs.
- Success size limit and parser behavior unchanged.

Test additions:
- Catalog send-error or status-error test with credential query URL asserts fake secret absent.
- Test cancellation before/while worker waits returns cancellation and does not hang.
- Existing catalog parse tests pass.

Risk:
- Medium. Catalog fetch is user-visible model discovery. Preserve error messages except required sanitization.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::openai && cargo clippy -- -D warnings
```

#### Task 10 — Add bounded jitter to retry backoff (L6)
What:
- Change `provider_retry_backoff(attempt)` to add deterministic bounded jitter without new dependencies.
- Preferred no-dependency path: derive a small jitter from `Instant::now()` or a local atomic counter and clamp base duration to ±20% or ±50ms, whichever is simpler and tested.
- Keep cancellation-aware sleep unchanged.

Where:
- `src/providers/openai_stream.rs`

Why:
- Fixed retry timing can synchronize concurrent failed requests and worsen upstream pressure.

Acceptance criteria:
- Attempt 1 and 2 delays remain near current 250ms and 750ms bases within documented bounds.
- No jitter makes delay zero or negative.
- Tests remain deterministic enough by validating range, not exact duration.

Test additions:
- Unit test for `provider_retry_backoff` range over several calls.
- Existing retry tests updated if they assume exact durations; prefer no wall-clock dependence.

Risk:
- Low. Timing changes only retry failures before semantic progress. Keep bounds narrow.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::openai_stream && cargo clippy -- -D warnings
```

### Error Handling Group

#### Task 11 — Preserve OAuth refresh body-read errors with redacted context (L7)
What:
- Replace `response.text().unwrap_or_default()` with explicit error handling.
- If body read fails, return an error containing status/operation and redacted read error context.
- If status is non-success and body read succeeds, preserve current redacted snippet behavior.
- If success body read fails, report parse/read failure rather than passing empty text to JSON parser.

Where:
- `src/providers/claude_code/auth.rs`
- `src/providers/claude_code/tests.rs`

Why:
- Swallowing body-read errors hides network/codec problems and can produce misleading “missing access token” errors.

Acceptance criteria:
- Body read failure appears as `Claude Code OAuth refresh response body read failed` or equivalent, redacted.
- Non-success status still includes redacted snippet when body read succeeds.
- No refresh token/access token appears in error text.

Test additions:
- Unit test via fake refresh transport or factored helper that simulates body read error and asserts contextual redacted error.
- Existing parse/refresh failure tests pass.

Risk:
- Low. Error message changes only failure path.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::claude_code && cargo clippy -- -D warnings
```

### Organization / Maintainability Group

#### Task 12 — Move `src/providers/mod.rs` inline tests to `src/providers/tests.rs` (L9)
What:
- Move inline `#[cfg(test)] mod tests { ... }` from `src/providers/mod.rs` into new `src/providers/tests.rs`.
- Keep `#[cfg(test)] mod tests;` in `mod.rs`, matching `openai/mod.rs` and `claude_code/mod.rs` pattern.
- Adjust imports from `super::*` as needed; do not widen production visibility unless compiler proves test-only access needs `pub(crate)`.

Where:
- `src/providers/mod.rs`
- New `src/providers/tests.rs`

Why:
- Reduces provider module bloat and aligns with existing submodule test layout.

Acceptance criteria:
- `src/providers/mod.rs` is production module glue plus exports, not a large test container.
- All moved tests still run under same module path or updated equivalent path.
- No production visibility widened only for tests if `pub(super)`/`use super::*` works.

Test additions:
- No new behavior tests required; this is move-only. Existing provider tests are the acceptance check.

Risk:
- Low. Move-only import churn. Main risk is accidental visibility broadening or test path name changes.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers:: && cargo clippy -- -D warnings
```

#### Task 13 — Extract shared SSE helpers (L10)
What:
- Add `src/providers/sse.rs` with shared helpers:
  - `next_sse_event_boundary(buffer: &str) -> Option<(usize, usize)>`
  - `sse_data(raw_event: &str) -> Option<Cow<'_, str>>`
  - `diagnostic_snippet(text: &str) -> String`
- Update `src/providers/mod.rs` with `mod sse;`.
- Replace duplicate helpers in `src/providers/stream.rs` and `src/providers/anthropic.rs` with imports from `crate::providers::sse`.
- Normalize Anthropic parser to accept `Cow<str>` without extra allocation when possible.

Where:
- New `src/providers/sse.rs`
- `src/providers/mod.rs`
- `src/providers/stream.rs`
- `src/providers/anthropic.rs`

Why:
- Duplicated SSE parsing and diagnostic snippets have already drifted (`Cow` vs `String`). Shared helpers reduce future parser divergence.

Acceptance criteria:
- OpenAI and Anthropic stream parsers produce identical events/errors as before.
- Shared helper tests cover LF, CRLF, mixed boundary variants, multi-line `data:` events, missing data, redaction/truncation/newline escaping.
- No duplicated helper definitions remain in parser files.

Test additions:
- Unit tests in `src/providers/sse.rs` for boundaries/data/snippet.
- Existing parser tests continue passing.

Risk:
- Medium. Parser behavior is protocol-sensitive. Keep helper output identical to current OpenAI behavior, then adapt Anthropic call sites.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet providers::sse && cargo test --quiet providers::stream && cargo test --quiet providers::anthropic && cargo clippy -- -D warnings
```

## Parallelization Plan

Sequential prerequisites:
1. Task 1 before any debug/error snapshot updates, because redaction tests affect shared fixtures.
2. Task 5 before Task 9 if catalog will rely on `HttpRequest.method == "GET"`.
3. Task 6 before broad provider test cleanup, because `HttpTransport` impls in tests will change.
4. Task 12 after behavior tasks if moved tests would otherwise increase merge/import churn.

Can run in parallel after Task 1 if separate agents coordinate files:
- Task 2 (`transport.rs`) and Task 11 (`claude_code/auth.rs`) can run independently, but both touch error wording/redaction tests.
- Task 3 (`openai_stream.rs`) and Task 4 (`request.rs`) can run independently.
- Task 7 (`claude_code/**`) and Task 8 (`transport.rs`) can run independently.
- Task 10 (`openai_stream.rs`) should not overlap Task 3 because both edit retry/stream helper area.
- Task 13 (`sse.rs`, `stream.rs`, `anthropic.rs`) should wait until Task 3 finishes to reduce stream parser conflicts.

Recommended execution shape:
- Phase A sequential: Tasks 1, 5, 6.
- Phase B parallel lanes:
  - Lane 1: Tasks 2, 8, 9 (`transport`/catalog).
  - Lane 2: Tasks 3, 10, 13 (`openai_stream`/SSE parsers).
  - Lane 3: Tasks 7, 11 (`claude_code` auth).
  - Lane 4: Task 4 (`request`).
- Phase C sequential cleanup: Task 12, dead-code pass, full verification.

## Final Verification Gate
Run after all tasks and dead-code cleanup:
```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
cargo run --bin magi-code -- --help
```

User-required equivalent gate also includes plain full test command:
```bash
cargo test
```
Note: repo custom guidance prefers `cargo test --quiet` in harness to avoid bounded-output broken pipe; if plain `cargo test` fails only from harness output limits, rerun `cargo test --quiet` and record exact evidence.

## Final Acceptance Criteria
- All 13 findings have a code change or explicit in-code/test-backed contract change.
- No fake secret token from tests appears in debug output, errors, snapshots, or docs.
- All provider request/stream/catalog/auth tests pass.
- No unused imports, unused exports, unreferenced helper files, or stale duplicate SSE helpers remain.
- No new dependencies, no async runtime, no broad provider rewrite.
