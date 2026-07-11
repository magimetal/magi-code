# ADR-0050: Isolate Async Runtime for MCP HTTP GET-SSE Cancellation

- **Status:** Accepted
- **Date:** 2026-07-10
- **Decision Maker:** magimetal
- **Related:** [Issue #296](https://github.com/magimetal/magi-code/issues/296); [deterministic MCP SSE shutdown plan](../plans/issue-296-deterministic-mcp-sse-shutdown.md); [`src/mcp/http.rs`](../../src/mcp/http.rs); [`src/AGENTS.md`](../../src/AGENTS.md); [ADR-0045: MCP Stdio Client Tools](0045-mcp-stdio-client-tools.md)
- **Supersedes:** None

## Context

Issue #296 requires `HttpConnection::shutdown()` to terminate the MCP HTTP GET-SSE reader and its socket before returning, including when the peer has accepted headers and remains idle. magi-code runtime is intentionally blocking/synchronous and uses `reqwest::blocking` for MCP HTTP transport.

Observed in the issue plan: reqwest 0.13.4 blocking `ClientBuilder` exposes connect and total timeouts but no public read timeout. Blocking response reads provide no cancellation handle, so an idle `read_line` can outlive the current bounded completion wait. Dropping an incomplete reader `JoinHandle` detaches its OS thread and does not prove transport cleanup. The existing `Cargo.lock` already resolves Tokio transitively, but using Tokio runtime and watch/select APIs requires a direct dependency declaration.

The change is confined to the long-lived HTTP GET-SSE reader. POST request/response behavior, bounded session DELETE, OAuth semantics, MCP protocol behavior, public synchronous APIs, and the rest of the application remain blocking.

## Decision Drivers

- Make idle GET-SSE shutdown cancellation-capable and deterministic.
- Preserve blocking caller and MCP API boundaries.
- Confine async runtime, client, and transport ownership to one existing reader OS thread.
- Preserve long-lived healthy SSE streams without timeout-driven reconnects.
- Keep dependency features and lifecycle rules explicit and auditable.
- Prove socket/reader termination, pending-call completion, and idempotent cleanup with hermetic tests.

## Options Considered

### Option A: Keep blocking reqwest and add a read-timeout or polling workaround

- Pros: Preserves current client and avoids async code.
- Cons: Rejected because reqwest 0.13.4 blocking client has no public `read_timeout`; request-wide timeout would terminate healthy idle streams or require reconnect policy. Polling cannot interrupt a blocked read.

### Option B: Detach or extend the existing reader completion timeout

- Pros: Smallest source change and keeps current transport.
- Cons: Rejected because a timeout only bounds caller waiting. Dropping `JoinHandle` detaches the reader and does not prove response/socket termination, leaving the issue unresolved.

### Option C: Use another blocking HTTP client or raw socket transport

- Pros: Could expose different read or socket controls.
- Cons: Rejected because it adds a client or protocol implementation, expands TLS/OAuth behavior risk, and does not fit the narrow lifecycle fix. Raw transport would duplicate HTTP/TLS semantics.

### Option D: Add an application-wide async runtime or migrate MCP to async

- Pros: Broad async cancellation and ecosystem support.
- Cons: Rejected because it changes established runtime architecture, expands API and lifecycle scope, and is unnecessary for one GET-SSE reader.

### Option E: Use an isolated current-thread Tokio runtime for GET-SSE only

- Pros: Async reqwest futures can be cancelled by `tokio::select!`; cancellation covers header wait and idle body wait; existing synchronous callers and other MCP transports remain unchanged; unconditional join proves reader exit.
- Cons: Adds a direct Tokio dependency and a confined mixed blocking/async boundary. Requires explicit runtime ownership and chunk-safe SSE decoding.

## Decision

Chosen: **Option E: use an isolated current-thread Tokio runtime for the MCP HTTP GET-SSE reader only.**

The existing dedicated reader OS thread will create and own a current-thread Tokio runtime and an async reqwest client. The client and runtime are not shared with application code. `HttpConnection` owns a Tokio `watch` cancellation sender. The reader selects cancellation against both async request header completion and each `Response::chunk()` operation. Cancellation drops the pending future and response, then drops reader-owned client/runtime as the reader exits. `HttpConnection::shutdown()` sends cancellation, drains pending calls, takes the reader handle, and joins it unconditionally before issuing session DELETE. No detached-reader fallback remains.

Implementation must add only direct Tokio features required by the current-thread runtime, I/O driver, synchronization/watch channel, and cancellation/select path. No global runtime, `tokio::spawn` on shared runtime, async signatures above the reader thread, request-wide timeout for the long-lived GET, reconnect loop, `Last-Event-ID` change, or new HTTP client is allowed.

SSE parsing must retain existing field/event and 1 MiB event-limit semantics across arbitrary chunk boundaries. If needed, a small decoder may retain partial UTF-8 and line/event state; parser behavior is not otherwise changed. Cancellation is normal shutdown, not GET-unavailable failure. EOF, malformed/oversized SSE, status/content-type failure, and non-cancellation transport errors retain bounded unavailable behavior.

## Consequences

- **Positive:** Idle GET-SSE cancellation wakes immediately without relying on unsupported blocking read timeout.
- **Positive:** Unconditional reader join establishes that reader-owned response and client have been dropped before shutdown proceeds to DELETE.
- **Positive:** Synchronous MCP callers, POST transport, DELETE behavior, OAuth semantics, and public API remain unchanged.
- **Positive:** Healthy long-lived SSE connections are not converted into timeout/reconnect cycles.
- **Negative:** Tokio becomes a direct dependency and async code exists inside one otherwise blocking transport boundary.
- **Negative:** Chunk-based reading requires decoder coverage for split UTF-8, CRLF, and events.
- **Negative:** HTTP/2 cancellation proves future/reader completion and transport ownership release, while loopback peer-EOF tests can directly prove socket closure under HTTP/1.
- **Follow-on constraints:** Do not widen Tokio usage, introduce a shared runtime, or migrate other MCP transports without a new or superseding ADR. Keep runtime/client/cancellation state private to GET-SSE reader lifecycle.

## Implementation Impact

- **`Cargo.toml` / `Cargo.lock`:** Add direct Tokio dependency with minimal features required by the confined runtime and cancellation implementation; inspect resolved dependency changes.
- **`src/mcp/http.rs`:** Replace only GET-SSE blocking reader setup with reader-owned async reqwest/runtime, cancellation sender, and unconditional join. Remove completion-channel timeout/detach path. Preserve POST client and bounded DELETE.
- **`src/mcp/sse.rs`:** Add or adapt only chunk-safe decoder state if existing line-reader parser cannot consume async chunks without semantic change.
- **Tests:** Extend hermetic MCP HTTP/SSE coverage for idle cancellation, cancellation before headers, peer EOF, repeated lifecycle, pending-call exactly-once completion, and idempotent shutdown. Add decoder boundary tests while retaining existing protocol/error tests.
- **Other modules:** No public API, settings, protocol, OAuth, stdio, provider, or application-wide runtime changes.
- **Migration/ops:** No user configuration or persistence migration. Release note may reference deterministic MCP GET-SSE shutdown and ADR-0050.

## Verification

- **Automated:** Run formatting, focused SSE decoder tests, exact HTTP shutdown/cancellation tests, MCP tests, full tests, check, and clippy with warnings denied. Confirm Cargo.lock resolves intended Tokio features and no unsupported blocking `read_timeout` is used.
- **Automated:** Assert idle peer EOF after shutdown, cancellation during pre-header wait, repeated initialize/shutdown leaves no active reader peers, pending call receives exactly one closed result, and second shutdown has no effect.
- **Manual:** Review that runtime construction/drop occurs only on reader thread; no async type or shared runtime crosses synchronous MCP boundary; diagnostics contain no credentials or response secrets.

## Notes

This ADR records a narrow exception to the blocking-runtime rule, not an application async migration. The issue plan is historical sequencing; source and tests must remain authoritative. Revisit only if MCP transport becomes broadly async, shared cancellation infrastructure is required, or reqwest exposes a suitable blocking read-cancellation contract.

## Status History

- 2026-07-10: Accepted
