<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/mcp KNOWLEDGE BASE

## OVERVIEW
MCP client boundary: stdio and Streamable HTTP transports, JSON-RPC, OAuth 2.1 PKCE, tool discovery, qualified routing, cancellation, and teardown.

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Client lifecycle | `client.rs` | Connect, initialize, list/call, cancellable requests. |
| Registry/routing | `manager.rs` | Settings, server isolation, `mcp__server__tool` routes/schemas. |
| Protocol | `protocol.rs`, `jsonrpc.rs` | Versioned params/results and request ids. |
| Stdio | `stdio.rs` | Child process, newline JSON-RPC, bounded stderr, reader shutdown. |
| HTTP | `http.rs`, `sse.rs` | POST JSON/SSE, best-effort GET SSE, session id, DELETE. |
| OAuth/headers | `oauth.rs`, `oauth/`, `headers.rs` | OAuth is a private facade with discovery, login, storage, and token helpers; keep PKCE/token files, env header references, and redaction behind it. |
| Schemas | `tool_schema.rs` | Name validation and provider JSON schema conversion. |

## CONVENTIONS
- Protocol version is `2025-03-26`; reject unsupported initialization. Tool names are non-empty ASCII alphanumeric/underscore/hyphen, contain no `__`, and qualified names cap at 64 bytes.
- A bad server is isolated. Duplicate qualified names are configuration errors. Provider-visible names use `mcp__server__tool`.
- Stdio uses newline-delimited JSON-RPC with a 1 MiB frame cap; EOF fails pending requests and `Drop` kills/joins the child.
- HTTP POST accepts JSON or SSE and carries the session id. HTTP GET opens notification SSE best effort; tolerate 404/405 and never block the POST request flow.
- GET-SSE runs in an isolated Tokio current-thread runtime/thread because the core stays blocking. Cancellation and shutdown stop it; teardown sends DELETE for the HTTP session.
- Request loops check `AgentCancellation`; configured timeout failure terminates the connection. OAuth token files use `$MC_HOME/mcp-tokens/`, locks, and `0600` permissions.
- Sensitive headers require `{env:VAR}` references. Sanitize URL userinfo/query/fragment and header/token values in errors and debug output.
- Keep the OAuth child modules private and never expose credentials, verifier/state values, or token contents through public MCP types or diagnostics.

## ANTI-PATTERNS
- Do not bypass route validation, name/length checks, server isolation, cancellation, or connection teardown.
- Do not store literal sensitive headers, unlocked/unprotected OAuth tokens, or URLs with secret query data in diagnostics.
- Do not turn the GET notification stream into a shared async runtime or let its failure break POST tool calls.
- Do not make MCP types public or leak tool definitions/credentials through logs and provider errors.
