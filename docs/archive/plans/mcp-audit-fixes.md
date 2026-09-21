# MCP Audit P0/P1 Fix Plan

## Scope
Observed target: `src/mcp/**`. Implement only verified H1, M1, M2, M3, M5, L2. No P2+ unless required by tests.

Documentation: PRD skipped, bugfix/restoration only. ADR skipped, no architecture change. RFC skipped, one obvious repair path.

## Tasks

### 1. H1: stdio terminate must not hang on writer mutex
- What: make stdio shutdown/terminate avoid waiting forever on `stdin` writer lock while another thread is blocked in write/flush.
- Where: `src/mcp/stdio.rs`: `McpStdioTransport::{terminate, shutdown}`, writer-lock use around `write_message_to`, existing stdio timeout/cancel tests.
- Why: timeout/cancel path calls `close_after_inflight_failure()`; if terminate blocks on writer mutex, user-visible MCP request can hang past timeout.
- Repair direction: remove nonessential writer lock/flush from `terminate()` before child-tree termination, or use nonblocking/try-lock best-effort flush only. Ensure child termination is still attempted even if writer unavailable/poisoned.
- Acceptance: timeout/cancel still kills child; shutdown cannot be blocked by held writer lock.
- Guardrails: do not change stdio framing, request id handling, env clearing, process group behavior, or timeout duration semantics.
- Verification: add/adjust focused stdio test that holds writer lock or simulates blocked writer while `shutdown`/timeout path returns promptly. Run `cargo test --quiet mcp::stdio`; run `cargo test --quiet mcp::client::tests::mock_server_timeout_is_bounded`; run `cargo test --quiet mcp::client::tests::canceled_call_terminates_hanging_server`.

### 2. M1: stop repeated `list_tools` cursor loops
- What: reject repeated pagination cursor from server.
- Where: `src/mcp/client.rs`: `McpClient::list_tools`; `tests/fixtures/mcp/mock_stdio_server.sh` for repeated cursor mode; `src/mcp/client.rs` tests.
- Why: malicious/buggy server can return same `nextCursor` forever; current loop never ends until external timeout/cancel.
- Repair direction: track seen non-empty cursors in local `HashSet<String>`; after decoding result, if `next_cursor` already seen, return `McpError::Protocol { code: -32603, message: "MCP tools/list returned repeated pagination cursor" }` or equivalent explicit protocol error.
- Acceptance: unique cursor pages still aggregate tools; repeated cursor returns error without another duplicate request loop.
- Guardrails: do not impose arbitrary page count limit; do not reject normal `None`; do not change `Tool` schema defaults.
- Verification: add stdio fixture mode with `nextCursor:"same"` repeatedly; test `list_tools` errors and message mentions repeated cursor. Run `cargo test --quiet mcp::client::tests::list_tools` or exact new repeated-cursor test name.

### 3. M2: validate initialize protocol version
- What: enforce server `InitializeResult.protocol_version` equals supported `PROTOCOL_VERSION`.
- Where: `src/mcp/client.rs`: `McpClient::initialize`; `src/mcp/http.rs`: `capture_initialize_result` / `protocol_version` storage path; `src/mcp/protocol.rs`: `PROTOCOL_VERSION`; stdio fixture + tests; HTTP tests if needed.
- Why: client stores/uses server-selected protocol version, especially HTTP header replay; accepting unsupported version can violate MCP contract.
- Repair direction: after decode, before storing `server_info` or sending initialized notification, compare `result.protocol_version` to `PROTOCOL_VERSION`; return `McpError::Protocol { code: -32602, message: "unsupported MCP protocol version ..." }` on mismatch. Ensure HTTP does not retain/send unsupported protocol version after failed initialize; either move capture after validated client initialize or clear/gate captured value on mismatch.
- Acceptance: matching version works; mismatched version fails initialize and does not send initialized notification/start HTTP notification stream.
- Guardrails: only support current constant; do not add negotiation matrix or fallback versions.
- Verification: add stdio fixture mode returning old/future version; test initialize errors. Add HTTP mismatch test if protocol storage remains in HTTP connection layer. Run `cargo test --quiet mcp::client::tests::mock_server_initializes_lists_and_calls_tool`; run `cargo test --quiet mcp::client::tests::initialize` or exact new initialize mismatch test name.

### 4. M3: prevent OAuth `expires_in` overflow
- What: make token expiry calculation checked.
- Where: `src/mcp/oauth.rs`: `stored_token_from_response`, OAuth tests.
- Why: current `now + seconds as i64` can wrap/truncate for large `u64`, producing invalid expiry and refresh behavior.
- Repair direction: convert with `i64::try_from(seconds)` and `now.checked_add(...)`; return `McpError::Protocol { code: -32602, message: "MCP OAuth token response expires_in is too large" }` on failure.
- Acceptance: normal `expires_in` persists same behavior; `u64::MAX` or overflowing value returns protocol error, no token written by callers.
- Guardrails: do not clamp silently; do not change token redaction/storage format.
- Verification: add unit test for overflow and normal 3600 path. Run `cargo test --quiet mcp::oauth::tests` or exact new expires overflow test name.

### 5. M5: `wait_for_pending` should fail when GET notification stream becomes unavailable
- What: wake pending HTTP async response wait when GET SSE stream fails/unavailable.
- Where: `src/mcp/http.rs`: `wait_for_pending`, `record_unavailable`, GET SSE thread; HTTP tests.
- Why: current `notification_stream_unavailable` is recorded but `wait_for_pending` ignores it, so requests accepted as async can wait until full timeout even after stream closure/error proves response cannot arrive.
- Repair direction: in `wait_for_pending` poll `notification_stream_unavailable`; if set, remove pending id and return `McpError::Transport(format!("MCP HTTP GET SSE unavailable while waiting for response: {reason}"))`. Keep timeout as fallback.
- Acceptance: async `202/204` request returns immediately/within poll interval after GET stream unavailable; normal direct POST/POST SSE unaffected.
- Guardrails: do not fail requests solely because GET unsupported before async response path unless request is actually waiting on pending; keep unsupported GET non-fatal for normal POST flow.
- Verification: add HTTP mock mode where POST `tools/call` returns 202 and GET closes/errors; test error includes GET SSE unavailable and elapsed < timeout. Run `cargo test --quiet mcp::http::tests::http_get_sse_unsupported_does_not_break_post_flow`; run `cargo test --quiet mcp::http::tests::http_get_sse_priming_does_not_break_post_flow`; run `cargo test --quiet mcp::http::tests` or exact new pending-unavailable test name.

### 6. L2: UTF-8-safe `bounded_error`
- What: bound manager errors without truncating inside UTF-8 codepoint.
- Where: `src/mcp/manager.rs`: `bounded_error`; manager tests.
- Why: `String::truncate(512)` panics if byte 512 is not char boundary; remote error text can contain multibyte chars.
- Repair direction: replace direct truncate with char-boundary truncation, e.g. walk `char_indices()` to last index <= max bytes, truncate there, append `...`. Prefer preserving existing behavior: prefix may be <= 512 bytes, final string may be 515 bytes with ellipsis.
- Acceptance: ASCII long error remains capped with ellipsis; multibyte boundary input never panics and remains valid UTF-8.
- Guardrails: do not add dependency; keep max byte cap intent.
- Verification: add unit test with repeated emoji/accent causing boundary split. Run `cargo test --quiet mcp::manager::tests` or exact new bounded-error UTF-8 test name.

## Smallest Implementation Verification
1. `cargo fmt --check`
2. Targeted checks after edits:
   - `cargo test --quiet mcp::stdio`
   - `cargo test --quiet mcp::client::tests::mock_server_timeout_is_bounded`
   - `cargo test --quiet mcp::client::tests::canceled_call_terminates_hanging_server`
   - `cargo test --quiet mcp::client::tests::list_tools`
   - `cargo test --quiet mcp::client::tests::initialize` or exact new initialize mismatch test name
   - `cargo test --quiet mcp::oauth::tests`
   - `cargo test --quiet mcp::http::tests`
   - `cargo test --quiet mcp::manager::tests`
3. Final focused suite: `cargo test --quiet mcp`
4. If output volume breaks harness, use project note fallback: `cargo test --quiet mcp`.

## Risks / Unknowns
- Observed: `docs/plans` is historical/non-authoritative, but repo already contains plan files and user requested this exact artifact.
- Inferred: H1 test may need a small test-only hook/accessor for writer lock; keep `#[cfg(test)]` only if needed.
- Inferred: HTTP M5 behavior depends on async 202/204 path; test should avoid real network beyond loopback mock server.

## Ready For Implementation
YES
