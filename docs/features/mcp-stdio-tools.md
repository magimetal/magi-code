# MCP stdio and HTTP tools

[Feature docs index](README.md) · [Repository README](../../README.md)

Configure Model Context Protocol (MCP) servers so their tools appear beside magi-code's built-ins. You can diagnose setup without provider credentials.

Supported transports:

- `stdio`: local child process MCP servers.
- `http`: MCP Streamable HTTP endpoints using POST/GET/DELETE.

## Configuration and approval

Server definitions use the Claude-style `.mcp.json` convention, not a universal MCP specification. magi-code loads `CONFIG_DIR/.mcp.json`, then `cwd/.mcp.json`; `CONFIG_DIR` is the resolved `MC_HOME` (default `~/.magi-code`). It does not search parent directories. A project server replaces the entire global definition with the same name, not individual fields.

Example `.mcp.json`:

```json
{
  "mcpServers": {
    "filesystem": {
      "command": "node",
      "args": ["${MCP_SERVER_DIR}/server.js"],
      "env": { "MCP_ROOT": "${MCP_ROOT:-/tmp/mcp-root}" }
    },
    "remote_search": {
      "type": "http",
      "url": "https://mcp.example.com/mcp",
      "headers": {
        "Authorization": "Bearer ${MCP_REMOTE_SEARCH_TOKEN}",
        "X-Team": "platform"
      },
      "timeout": 30
    },
    "my_oauth_server": {
      "type": "http",
      "url": "https://mcp.example.com/mcp",
      "oauth": {
        "client_id": "your-client-id",
        "scopes": ["read", "tools"],
        "authorization_server": "https://auth.example.com"
      }
    }
  }
}
```

All servers are disabled until approved. An `enabled` field in `.mcp.json` cannot grant approval. In Mission Control, `/mcp` shows each server's approval status and current redacted definition. `Up`/`Down` selects a server, `PageUp`/`PageDown` scrolls its definition, `Enter` approves or revokes it, and `Esc` closes. Changes apply on the next launch, not immediately or after `/new`.

Approvals live only in global `settings.json` at `capabilities.mcp_approvals[canonical_source_path][name]`. An approved entry contains `{"version": 1, "digest": "<64 lowercase hex characters>"}`. A revoked entry is `false`. Missing, malformed, unsupported-version, and unbound boolean approvals do not authorize execution. The view distinguishes never approved, revoked, definition changed, renewal required, and invalid approval states.

The digest is an HMAC-SHA-256 commitment to the parsed, unexpanded definition, canonical source path, and server name. Its random key lives separately in `$MC_HOME/mcp-approval.key`, with owner-only `0600` permissions on Unix. Do not share or commit this key. Losing or replacing it requires approval again. Approval records contain no definitions, credentials, or expanded environment values.

The definition covers transport, command, ordered arguments, environment names and values, URL, header names and values, timeout, and all OAuth settings. Object order and document whitespace do not matter. Parser defaults, including omitted `type: stdio`, empty collections, and the 30-second timeout, normalize consistently. String contents, argument order, URL paths/queries, and environment reference names or fallback expressions remain significant. The definition's `enabled` field is excluded.

An approval action carries the displayed source and fingerprint. Saving re-reads the definition and rejects a stale action instead of approving changed contents. Failed saves refresh the view without claiming success. Historical definitions are not stored, so the view reports invalidation without a field-by-field change history. Project settings cannot approve servers. A same-name replacement in another source requires its own approval.

Loading validates approval before expanding that same definition for launch. Newly loaded definitions must pass this check before startup or reconnection, including `serve --stdio`, which never prompts for MCP approval. Existing connections and already-started calls retain their snapshot until normal shutdown.

Changing an environment value behind an unchanged reference does not invalidate approval, even when that changes the effective command or endpoint. This binds configuration, not runtime identity: executable contents, `PATH` resolution, DNS, and remote behavior are not pinned. It is not a sandbox.


| Field | Behavior |
| --- | --- |
| `type` | `stdio` (also the default when omitted) or `http`. |
| `command` / `args` / `env` | Stdio only. Command is spawned directly. The child starts with `PATH` plus the Windows startup baseline, then receives the explicit `env` overlay. |
| `url` | HTTP only. HTTPS required except explicit loopback HTTP (`localhost`, `127.0.0.0/8`, or `[::1]`). URL credentials and redirects are rejected. |
| `headers` | HTTP only. Values support environment expansion. Static `Authorization` / `Proxy-Authorization` are mutually exclusive with `oauth`. |
| `oauth.client_id` | Optional public client id. If omitted, dynamic client registration is used when advertised. |
| `oauth.scopes` | Optional explicit scopes. If omitted, use the Bearer challenge, then protected-resource metadata, otherwise send no scope. |
| `oauth.authorization_server` | Optional authorization-server override. |
| `timeout` | Optional seconds per request; defaults to `30`, max `300`. |

Discovery parses every definition's structural fields, including server names, transport types, required fields, and JSON value types. Structural errors can block loading even for disabled servers. Only enabled entries expand environment references and validate runtime fields such as commands, URLs, headers, and timeouts. Missing environment variables in disabled entries do not block loading. Enabling through `/mcp` expands and validates the selected definition before saving approval; failure leaves the saved approval unchanged.

For enabled entries, `${VAR}` and `${VAR:-default}` expand once while loading `command`, each argument, environment values, URL, and header values. A missing variable without a default fails configuration loading. Defaults apply to unset variables; an empty variable stays empty. Expansion is not recursive or shell evaluation. Use environment references rather than storing secrets in `.mcp.json`.

Stdio servers that locate configuration or a daemon through the home directory must receive it explicitly, for example `"env": { "HOME": "${HOME}" }` for `cua-driver mcp`. Ambient `HOME` is not inherited.

`timeout` bounds each request, including authorization, response reads, and stream reconnection. During HTTP recovery, `initialize` and `notifications/initialized` share one timeout. Each `tools/list` page has its own timeout and the list is capped at 100 pages. Local catalog preparation has its own work limits. The tool-discovery caller has a separate deadline for waiting across session replacements; recovery may finish after the caller stops waiting.

Initialization requests MCP `2025-11-25` and accepts `2025-11-25`, `2025-06-18`, or `2025-03-26`. Other versions fail initialization. HTTP requests after initialization carry the negotiated version in `MCP-Protocol-Version`.

Calls to the same server can overlap, including calls from parallel subagents. Canceling or timing out a call stops waiting for that request and leaves other calls alone. If the request was sent and is still pending, magi-code attempts `notifications/cancelled` with its request ID. A cancellation or timeout does not prove the tool had no effect. Stdio only closes sibling calls if the pipe fails or a partially written message cannot be completed. On shutdown it closes stdin before falling back to process cleanup. OAuth access and refresh work is serialized; tool POSTs are not. A refresh already sent can finish and store the rotated token after its caller stops waiting. The HTTP client waits for a sent refresh within its HTTP timeout and the token-store write limit, but does not wait for OAuth discovery. When quitting the app during startup, when a new side session is closed, or when the local agent shuts down, the worker join is limited to two seconds. If the process exits before the rotated token is saved, you may need to sign in again.


## HTTP security rules

- Keep `.mcp.json` and `settings.json` non-secret. Use environment references for credentials.
- Remote MCP and OAuth endpoints must use HTTPS. HTTP is accepted only for explicit loopback hosts: `localhost`, `127.0.0.0/8`, and `[::1]`.
- URL userinfo is rejected. Query and fragment data are accepted for endpoint configuration but stripped from metadata/discovery URLs and diagnostics.
- MCP POST, GET/SSE, DELETE, OAuth discovery, registration, and token clients disable redirects. A redirect fails before credentials can reach another origin or downgrade to HTTP.
- Use environment references such as `"Authorization": "Bearer ${MCP_TOKEN}"` for sensitive headers. Configuration expands values once; the HTTP runtime accepts the resulting literal values without further expansion.
- Non-sensitive headers may use literal values, for example `"X-Team": "platform"`.
- All HTTP header values are redacted in debug output, errors, manager status, CLI diagnostics, sessions, and provider-visible paths.
- Diagnostics display sanitized URLs only: scheme, host, port, and path. Query strings, fragments, and URL credentials are not printed.
- HTTP status errors omit remote response bodies. Session IDs and event cursors are not shown. HTTP session, protocol, cursor, and content-type headers are set by the client.
- Provider auth variables are never copied into MCP HTTP headers automatically.

## OAuth HTTP authentication

OAuth is explicit and interactive:

```sh
magi-code mcp login my_oauth_server
magi-code mcp logout my_oauth_server
magi-code mcp list
```

Behavior:

- `mcp login <server>` discovers OAuth metadata, uses Authorization Code + PKCE S256, binds its callback to localhost only, and stores the resulting tokens locally.
- `mcp logout <server>` deletes the local token file only; it does not revoke remote tokens.
- `mcp list` shows OAuth status: authenticated, not authenticated, expired, refreshable, or invalid.
- Normal agent runs never open a browser. If auth is missing or expired without refresh, diagnostics tell you to run `magi-code mcp login <server>`.

Discovery and compatibility:

- Use the Bearer challenge’s resource metadata URL first, then the endpoint-specific and root well-known locations. For issuer metadata, try the OAuth and OpenID Connect well-known locations in order. Each probe has its own short timeout within the request deadline. An explicitly configured issuer can fill in for an empty or missing issuer list, even if the challenge probe fails. It cannot override a conflicting nonempty list or replace a different resource already bound to a stored sign-in. If discovery is incomplete and the identity appears to differ from a stored sign-in, try again first. If the problem continues after the server recovers, run `magi-code mcp login <server>`. A confirmed change calls for signing in again without a retry. An explicit new login warns before proceeding with fallback resource metadata.
- Configured scopes take precedence. If they do not include scopes requested in the Bearer challenge, login warns without adding scopes. If a call is refused for insufficient scope, set oauth.scopes, approve the changed definition, and log in again. The refused call is not repeated.
- D66: Missing or null PKCE metadata produces a warning, not a refusal. This is an exception to MCP authorization. Login still uses S256 and the verifier; a declared list without S256 is refused.
- D67: Magi-code accepts advertised resources at the same origin with an equal or segment-parent path and sends that resource in authorization, token exchange, and refresh. This is an exception to RFC 9728’s exact identifier matching. Magi-code does not claim full MCP authorization conformance.
- The pasted fallback needs the complete loopback callback address, including its query and state. A bare code is not accepted.

Token storage:

- Tokens live under `$MC_HOME/mcp-tokens/<server>.json`.
- Token files are written with `0600` permissions on Unix.
- Tokens never belong in `settings.json`.
- Tokens, client secrets, authorization codes, PKCE verifier/state values, and bearer headers are redacted from logs, errors, Debug output, CLI diagnostics, sessions, and provider-visible tool output.

Security and limits:

- OAuth is mutually exclusive with static `Authorization` and `Proxy-Authorization` headers for the same server.
- PKCE S256 is used for all login flows.
- The callback listener binds only to 127.0.0.1 on an OS-assigned port.
- OAuth backchannel requests do not follow redirects. Discovered URLs must use HTTPS, except explicitly approved loopback HTTP origins. Unapproved localhost and literal private, loopback, or link-local destinations are refused. For a trusted private sign-in origin, configure `oauth.authorization_server`. DNS names that resolve to private addresses are not blocked.
- A stored sign-in may need renewal if the approved MCP endpoint, advertised resource, selected authorization server, issuer, or token endpoint changes, under the current policy. A transient discovery error calls for retrying, not signing in again. Legacy tokens without a bound token endpoint, expired tokens without refresh, and rejected refresh tokens also require login.
- Client Credentials and Device Code grants are not supported.
- Login is an explicit CLI command, not automatic during agent/tool execution.

## Tool names

Discovered MCP tools are namespaced as:

```text
mcp__<server>__<tool>
```

Example: server `filesystem` tool `read_file` becomes `mcp__filesystem__read_file`. MCP tool names are case-sensitive, 1 to 128 ASCII characters, and may contain letters, digits, underscores, hyphens, and dots. If the name cannot fit the legacy spelling (for example, it has a dot or double underscore, or would exceed 64 bytes), magi-code uses a stable `mcp__alias__v1__…` name and starts the tool description with the server and original name. Use the alias shown by `mcp test` for exclusions and hook filters. Hooks receive the alias as the tool name; the MCP server receives the original name.

An unusable or duplicate name is omitted without hiding the other tools. `mcp test` reports every omission before informational notices. If a server declares support for task-augmented tool calls, its task-required tools are unavailable; ordinary tools, including task-optional tools, remain callable. Malformed optional task metadata is treated as absent. Magi-code does not execute MCP tasks.

## Tool call arguments

Direct provider calls require nonblank `intent` plus an `arguments` object. `intent` explains why the tool is needed; `arguments` contains the server's inputs. Code Mode calls take only `arguments`; the outer `code_mode` intent covers them. Even tools with no inputs require `arguments: {}`.

```javascript
tools.call("mcp__filesystem__read_file", {
  arguments: {path: "README.md"}
});
```

The harness validates direct-call intent before execution and forwards only `arguments` to the MCP server. Server-owned fields, including any `intent` field inside `arguments`, remain unchanged. The outer call rejects fields other than `intent` and `arguments`. Session history and hooks retain the full call. Built-ins use the same intent validation without the MCP argument wrapper; client-registered tools keep their declared schemas without an added intent requirement.

Magi-code checks tool schemas offline and defaults to JSON Schema 2020-12 when no dialect is declared. It also accepts drafts 4, 6, 7, and 2019-09. External references are never fetched and leave the tool available with its schema marked not checked. An invalid schema or unsupported dialect can make a tool unavailable; older negotiated versions can keep a tool with an implicit schema. Magi-code checks only schema keywords it can evaluate within local limits. Other keywords, ambiguous references, and schemas that exceed those limits leave the tool available and are marked as not checked. The server validates arguments.

If structured tool output fails the declared output schema, magi-code omits just the structured value and adds a note. If checking would exceed a local limit, the structured value is kept under normal output limits and marked as not checked. Neither case changes the server’s success or error status. On 2025-06-18 and 2025-03-26, a non-object value that matches its schema is kept. Resource links are shown as bounded, redacted text. Query, fragment, and URL credentials are removed from the link and from labels that are URLs with a host or use the `file:` scheme. Malformed labels containing :// and labels with the blob: scheme are withheld. Ordinary labels remain text. Magi-code does not fetch, open, or subscribe to links.

## Server messages and live tool discovery

Servers may send requests while idle or during tool calls. `ping` receives an empty result; other methods receive `-32601 Method not found`. No roots, sampling, or elicitation capabilities are advertised. Replies preserve integer or string IDs (up to 256 bytes); unusable IDs are ignored. Each server is limited to 32 replies per one-second window. Stdio writes share the existing serialized writer; HTTP uses a bounded control queue with session-scoped replies and cancellation notifications.

Servers advertising `capabilities.tools.listChanged: true` can send `notifications/tools/list_changed`. Notifications coalesce until the next user turn. Before preparing that turn, the worker repeats paginated `tools/list` with the normal timeout, cancellation, naming, schema conversion, and route validation. Other servers keep their startup snapshot.

An invalid or failed refresh retains the previous snapshot and schedules one retry at the next user turn. Further attempts require another notification. `/mcp` shows the retained tool count and stale status. No refresh happens during provider requests or their continuations. Calls already dispatched may finish; later calls to removed names use the normal unknown-tool path.

Each run and its children retain a frozen catalog, even if another conversation refreshes the shared manager. Refreshed tools still pass through configured permissions, task ceilings, inspection restrictions, subagent profiles, and independent direct/Code Mode exclusions. Sorted tool-definition digests avoid replacing an unchanged snapshot; the final advertised definitions contribute to the prompt-cache key.

Approval covers the canonical source, server name, and unexpanded server definition—not discovered tools. Tool changes need no re-approval. Changing the server definition still requires approval renewal and restart.

## Stream resumption and session recovery

Magi-code keeps an event cursor for each SSE stream, including streams started by POST. It resumes an interrupted stream using GET and that stream's `Last-Event-ID`, without repeating the POST. Without a cursor, a broken POST stream reports that the operation may have run. On the older revisions, a POST stream that ends cleanly without a cursor can still receive its reply from the listener. It respects SSE `retry`, limits consecutive failed reconnects to three, and stops waiting at the request deadline. Clean server-initiated polling cycles do not count as failures. Their reconnect delay limits the polling rate but does not consume the listener recovery budget. Failure of the optional notification stream leaves ordinary POSTs available.

If a session-bound request gets HTTP 404, magi-code starts a new session, discards cursors from the old one, and lists tools again. Calls still waiting on the old session fail; a call that may have run is not retransmitted. The current turn can use a tool after recovery if its descriptor has not changed. New or changed tools appear at the next user turn; missing tools are not called with stale definitions. A 401 retains the existing single retry after a token refresh. Other HTTP errors do not cause tools to run again. A replacement after a notification GET failure opens a new listener only if the retired session had both opened a listener and completed a caller request. A 404 on the listener during recovery replaces that session again without a listener. A POST or call-resume 404 opens a listener on the replacement if one has previously opened on that connection. Sessions without listeners do not receive unsolicited list_changed notices. If recovery itself fails, magi-code tries again at the next user turn. When a recovery list page was sent but times out, magi-code marks recovery failed, attempts one cancellation notice, then attempts a session DELETE. For OAuth, the notice uses the saved bearer and is skipped if no bearer is saved; it never starts token work. Shutdown skips the notice but allows the pending DELETE its normal time limit. A 404 on a reply to a server request, such as a ping, starts a replacement immediately only on the first session or after a caller request has succeeded. Otherwise it also waits for the next turn. Tool discovery shares one deadline and a limit of three sessions when waiting for recovery, even if it retries the list. Each page request still has its own timeout.

## Diagnostics

Diagnostics read the resolved configuration directory, global settings approvals, and both `.mcp.json` sources. They do not attach/create sessions or require provider auth.

```sh
magi-code mcp list
```

Prints configured servers, type, enabled/disabled state, OAuth auth status when configured, and connection result. Enabled servers are started long enough to run initialize and `tools/list`; failures are reported with phase diagnostics on stderr. HTTP servers are shown as `http <sanitized-url>`. The command exits `0` if the list command itself ran, even when individual servers fail.

```sh
magi-code mcp test remote_search
```

Starts only the selected server, runs initialize and `tools/list`, prints server name/version/protocol plus discovered tool names/descriptions, then shuts down. For HTTP servers, shutdown sends best-effort session `DELETE` when the server issued an MCP session id. It exits non-zero for missing, disabled, spawn/connect, initialize, or list failures.

### Startup policy by interface

`magi-code mcp list` and `magi-code mcp test` diagnose servers without opening a conversation. List reports individual failures without blocking other servers. Mission Control requires every enabled MCP server to connect, initialize, and discover tools before running queued prompts. If startup fails, it restores the terminal, exits nonzero, and leaves the queue unrun.

Mission Control restores the terminal before cleanup. HTTP waits can be interrupted, and cleanup does not wait on a stalled OAuth worker. Cancellation and a detached worker do not guarantee the remote operation had no side effects.

## Supported MCP surface

Supported now:

- `stdio` transport.
- Streamable HTTP transport with POST JSON-RPC, optional GET SSE notifications, and DELETE session termination.
- `initialize`, `notifications/initialized`, `tools/list`, and `tools/call`.
- HTTP `Mcp-Session-Id` tracking and `MCP-Protocol-Version` headers after initialize.
- Per-stream SSE resumption and HTTP session recovery.
- Server-initiated `ping` and method-not-found replies on stdio and HTTP.
- Turn-boundary tool refresh for servers advertising `tools.listChanged`.

Not supported:

- Client Credentials OAuth grant.
- Device Code OAuth grant.
- SSE transport other than Streamable HTTP response parsing.
- WebSocket transport.
- MCP resources, prompts, sampling, elicitation.
- magi-code-as-MCP-server mode.

## Related docs

- [Configuration](configuration.md)
- [Tools and safety model](tools-and-safety.md)

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
