# Issue #296: Deterministic MCP SSE Shutdown Plan

## Objective

Fix issue #296: terminate MCP HTTP GET-SSE reader and socket before `shutdown()` returns, even when peer stays idle. Preserve blocking public/runtime architecture, MCP protocol, OAuth semantics, POST transport behavior, and bounded session DELETE.

## Evidence and Decision

- **Observed:** `reqwest 0.13.4` blocking `ClientBuilder` exposes `timeout` and `connect_timeout`, not `read_timeout` (`.../reqwest-0.13.4/src/blocking/client.rs:381-409`). Existing `sse_client` intentionally has connect timeout only (`src/mcp/http.rs:121-127`).
- **Observed:** `reqwest 0.13.4` async `ClientBuilder::read_timeout` is public and applies to each read (`.../async_impl/client.rs:1449-1459`), but `reqwest::blocking::Response::read` has no public cancellation handle; current reader can remain in `read_line` (`src/mcp/http.rs:575-626`).
- **Observed:** Current shutdown signals `closed`, waits 500 ms on completion channel, then drops an incomplete `JoinHandle`; handle drop detaches thread (`src/mcp/http.rs:211-236`).
- **Observed:** Existing `last_event_id` is recorded but never sent on a new GET (`src/mcp/http.rs:327-331`, `489-632`); it cannot make a blocking read cancellable.
- **Observed:** `Cargo.lock` already resolves `tokio 1.52.3`; `reqwest` blocking feature enables `tokio/sync` (`.../reqwest-0.13.4/Cargo.toml:96-103`). A direct Tokio dependency is still required to use its public runtime/watch/select APIs.
- **Decision:** Replace only GET-SSE reader with an owned current-thread Tokio runtime on its existing dedicated OS thread. Use public async `reqwest::Client`, `watch` shutdown signal, and `tokio::select!` between cancellation and `Response::chunk()`. Dropping pending `send`/`chunk` future and response on cancellation releases transport; then join reader unconditionally. Do **not** use blocking `read_timeout`, request-wide timeout polling, `ureq`, periodic reconnects, raw sockets, or detached handles.
- **Why:** Async select provides cancellation of both header wait and idle body wait without changing the synchronous caller-facing MCP path or converting an idle healthy stream into an error/reconnect loop.

## Scope

### In

- Dedicated GET-SSE transport/runtime, cancellation signal, owned join, and cleanup in `src/mcp/http.rs`.
- Chunk-safe SSE decoding in `src/mcp/sse.rs` if required to consume `Response::chunk()` without changing parser semantics.
- Direct Tokio dependency/features and lockfile resolution.
- Hermetic loopback coverage for idle cancellation, no detached reader, repeated lifecycle, pending-call completion, idempotence, and DELETE behavior.
- `CHANGELOG.md` Unreleased fix entry.

### Out

- Application-wide async/Tokio migration; async work remains inside one existing reader thread.
- MCP protocol version, reconnect/resumption policy, OAuth policy, POST request/response transport, stdio transport, user flags, settings, or public API changes.
- Increasing join timeout, raw TCP/TLS implementation, new HTTP-client crate, or periodic timeout/reconnect workaround.

## Prerequisite

### 0. Record isolated Tokio-runtime exception

- **What:** Obtain ADR approval/record through `TARS-Document-Authoring` for a direct Tokio dependency and current-thread runtime restricted to HTTP GET-SSE reader thread.
- **Where:** `docs/adr/` and ADR index, before source edits.
- **Why:** `src/AGENTS.md:47-48,60` requires ADR-level decision for async runtime changes. This plan cannot waive repository architecture policy.
- **Acceptance criteria:** ADR states synchronous MCP callers remain unchanged; runtime is created and dropped in reader thread only; no async public API or shared application runtime; cancellation/join contract and dependency features are explicit.
- **Guardrails:** Do not create ADR directly in this planning task. Do not broaden runtime use beyond GET-SSE.
- **Verification:** ADR workflow/index validation required by `docs-architectural-design-record` skill.

## Tasks

### 1. Add minimal public runtime support and replace blocking SSE client

- **What:** Add direct `tokio` dependency pinned compatibly with resolved 1.52.3 and only features required for a current-thread runtime, time, sync/watch, network driver, and `select!`; retain existing reqwest version/features. Remove `HttpConnection.sse_client`; construct a dedicated `reqwest::Client` inside reader thread/runtime with existing connect timeout and no total request timeout. Add `watch::Sender<bool>` (or equivalent explicit async cancellation sender) owned by `HttpConnection`.
- **Where:** `Cargo.toml`, `Cargo.lock`, `src/mcp/http.rs` (`HttpConnection`, `connect_named`).
- **Why:** Public async reqwest futures can be cancelled by dropping them in `select!`; blocking response cannot expose equivalent transport cancellation.
- **Acceptance criteria:** POST and DELETE keep existing blocking `client`; GET-SSE alone uses a reader-owned async reqwest client that drops with reader; no second HTTP client crate; neither builder uses unsupported blocking `read_timeout`; failure to construct async client/runtime records bounded sanitized GET-unavailable state.
- **Guardrails:** No `tokio::spawn` onto global runtime, no async signatures above reader thread, no request-wide timeout on long-lived GET-SSE, no credentials in diagnostics, no public config.
- **Verification:** `cargo check`; inspect resolved `Cargo.lock`; focused compile/test proves configured reqwest/Tokio APIs exist.

### 2. Make idle GET-SSE wait cancellation-aware and decode chunks safely

- **What:** Build reader-owned async client and run reader body in `tokio::runtime::Builder::new_current_thread().enable_all().build()` inside existing `thread::spawn`. Build GET request with same resolved headers, OAuth token, session ID, protocol version, and `Accept`. In async loop, select cancellation receiver against both `send()` and each `response.chunk()`. On cancellation, exit without recording stream-unavailable; dropping response and reader-owned client closes its GET transport before join. On normal EOF, malformed/oversized SSE, status/content-type error, or non-cancellation transport failure, preserve bounded unavailable behavior. Feed chunks to a chunk-safe decoder that retains partial UTF-8/lines and existing SSE field/event/max-size semantics.
- **Where:** `src/mcp/http.rs` (`start_notification_stream` and small helpers); `src/mcp/sse.rs` (decoder only if existing `BufRead` API cannot be reused safely).
- **Why:** `watch` wakes selected future immediately while `Response` ownership remains in reader task; unwinding drops it and releases socket without polling or reconnection.
- **Acceptance criteria:** Peer with headers but no body bytes remains connected while open; setting shutdown wakes reader promptly; normal SSE response/error/notification dispatch remains unchanged; cancellation during pre-header GET also exits; parser does not emit partial events or weaken 1 MiB event limit.
- **Guardrails:** Do not treat cancellation as unavailable, restart GET stream, send `Last-Event-ID`, alter JSON-RPC IDs, use `unwrap` for runtime/network/parser errors, or expose response body/header/query secrets.
- **Verification:** Existing `mcp::sse` tests plus new chunk-boundary tests (split UTF-8, split CRLF, split event, EOF dispatch, oversize). Add HTTP test for cancellation during idle GET and retain POST-SSE/malformed SSE tests.

### 3. Join reader deterministically and preserve exactly-once pending completion

- **What:** In `HttpConnection::shutdown`, atomically mark closed, send watch cancellation before any wait, drain pending map, take reader `JoinHandle`, and always `join` it before session DELETE. Remove completion channel, 500 ms reader join timeout, `ThreadCompletion`, `recv_thread_completion_with_timeout`, and dead imports/constants. Keep `Drop` on same path. If test ergonomics need it, relax only HTTP connection shutdown receiver from `&mut self` to `&self`; do not change stdio shutdown.
- **Where:** `src/mcp/http.rs` (`shutdown`, `Drop`, fields/imports); `src/mcp/client.rs` only if minimal HTTP-only plumbing is proven required.
- **Why:** Joined reader proves response/socket lifetime ended. Current completion timeout proves only caller return and permits detached resource leak.
- **Acceptance criteria:** `shutdown()` returns only after reader exits; second call does nothing; no detach fallback remains; pending request receives exactly one `MCP HTTP server closed` terminal error; late response dispatch cannot double-send because map removal remains ownership boundary; DELETE runs after join and retains 500 ms bound/sanitization.
- **Guardrails:** Do not hold pending/session/protocol/thread-slot mutexes across await, join, or DELETE. Do not alter request IDs, accepted `202/204` handling, normal async response dispatch, or stdio behavior.
- **Verification:** Focused race test uses `HttpConnection` directly or minimal proven plumbing: hold async `tools/call` pending, wait until server observes it, call shutdown, assert one closed result and joined reader. Repeat shutdown and assert no second terminal delivery.

### 4. Make loopback fixture prove connection lifetime and repeated cleanup

- **What:** Extend `src/mcp/http.rs` test fixture with synchronized GET-open/GET-peer-closed observations. Allow hanging GET handler to observe EOF independently so POST/DELETE can proceed; retain deterministic shutdown and worker cleanup. Add bounded repeated initialize/initialized/shutdown loop with active-reader/peer-close assertions.
- **Where:** `src/mcp/http.rs` test module (`Mode`, `Seen`, `MockServer`, hanging GET handler, new tests).
- **Why:** Existing `http_shutdown_is_bounded_when_get_sse_read_stalls` only checks caller latency, not reader/socket termination.
- **Acceptance criteria:** Idle SSE test observes GET accepted, `shutdown()` completes inside stated deadline, and server observes peer EOF before assertion completes; repeated cycles leave zero active hanging peers after each cycle; pending-call test returns once; existing DELETE/session/OAuth tests remain green.
- **Guardrails:** Tests use loopback only; no sleep-only proof, global production counters, live providers, tokens, or timing thresholds tighter than scheduler-safe bound.
- **Verification:** Exact new focused tests for idle peer closure, cancellation before GET headers, repeated lifecycle, pending terminal delivery, and idempotence; run existing normal session DELETE test.

### 5. Release record and regression validation

- **What:** Add concise `CHANGELOG.md` Unreleased Fixed entry for deterministic MCP HTTP GET-SSE shutdown; run focused then full checks.
- **Where:** `CHANGELOG.md`; files changed by Tasks 1-4.
- **Why:** Issue workflow requires release record; lifecycle change crosses transport boundary.
- **Acceptance criteria:** Entry makes no protocol/config claim; no unrelated files or dead imports/fields/helpers remain.
- **Guardrails:** No README/settings docs change unless implementation changes a user-visible contract. No secrets in fixtures, output, diffs, or changelog.
- **Verification:** Sequence below.

## Files Expected to Change

- `Cargo.toml` — direct Tokio runtime dependency/features.
- `Cargo.lock` — dependency resolution, including any Tokio macro support required by selected API.
- `src/mcp/http.rs` — reader-owned async GET client, watch cancellation, unconditional join, lifecycle fixture/tests.
- `src/mcp/sse.rs` — chunk-safe decoder and focused tests, only if needed.
- `src/mcp/client.rs` — only if proven necessary for HTTP shutdown test plumbing.
- `CHANGELOG.md` — Unreleased Fixed entry.
- `docs/adr/<assigned-slug>.md` and index — prerequisite, authored by delegated documentation subagent.

## Verification Sequence

1. ADR workflow/index validation before implementation.
2. `cargo fmt --check`
3. `cargo test --quiet mcp::sse`
4. Run exact new `mcp::http` tests for idle GET peer closure, cancellation before headers, repeated lifecycle, pending shutdown result, and idempotence.
5. `cargo test --quiet mcp::http`
6. `cargo test --quiet mcp`
7. `cargo check`
8. `cargo test --quiet`
9. `cargo clippy -- -D warnings`
10. Re-read changed files; `git diff --check`; `git status --short`; commit only after applicable checks pass.

## Documentation Decision

- **PRD:** Skipped. Bugfix restores lifecycle behavior; no product surface.
- **RFC:** Skipped. Local-source evidence selects one minimal path; no competing proposal remains.
- **ADR:** Required before implementation. Isolated async runtime/direct Tokio dependency materially changes established blocking architecture; repository source policy requires ADR. This plan task cannot author it directly.
- **README/features:** Skipped. No flag, setting, auth, protocol, or user-facing configuration changes.

## Risks / Unknowns

- **Risk:** Adding direct Tokio macros/runtime features may add resolved packages despite Tokio already being transitive. **Mitigation:** keep feature list minimal, inspect lock diff, and record rationale in ADR.
- **Risk:** Async chunk decoder could diverge from line-based parser at byte boundaries. **Mitigation:** extract/reuse parser state; add split UTF-8/CRLF/event tests before replacing reader.
- **Risk:** HTTP/2 cancellation may close a stream rather than entire connection. **Mitigation:** acceptance requires reader future completion/join; loopback test proves HTTP/1 peer EOF, and no shared reader state survives.
- **Unknown:** Exact scheduler-safe shutdown deadline. **Decision:** use bounded test deadline materially above cancellation/join scheduling, assert server-observed EOF rather than elapsed time alone.

## Ready For Implementation

NO — implementation blocker is ADR approval/creation by `TARS-Document-Authoring`; source plan is otherwise evidence-backed and executable.
