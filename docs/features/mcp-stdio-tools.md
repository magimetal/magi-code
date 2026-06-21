# MCP stdio tools

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Configure local Model Context Protocol (MCP) stdio servers so their tools appear beside built-in magi-code tools, then diagnose server startup without provider credentials.

## Settings

MCP servers live in non-secret `~/.mc/settings.json` under `mcp_servers`:

```json
{
  "mcp_servers": {
    "filesystem": {
      "type": "stdio",
      "command": "node",
      "args": ["/path/to/server.js"],
      "env": {
        "MCP_ROOT": "/tmp/mcp-root"
      },
      "enabled": true,
      "timeout": 30
    }
  }
}
```

Fields:

| Field | Behavior |
| --- | --- |
| `type` | Phase 1 supports only `stdio`. |
| `command` | Required executable. Passed directly; no shell expansion. |
| `args` | Optional argv list. Passed exactly. |
| `env` | Optional non-secret environment map for the child process. |
| `enabled` | Optional; defaults to `true`. Disabled servers are skipped. |
| `timeout` | Optional seconds per request; defaults to `30`, max `300`. |

Server ids must use ASCII letters, digits, `_`, or `-`, and cannot contain `__`.

## Tool names

Discovered MCP tools are namespaced as:

```text
mcp__<server>__<tool>
```

Example: server `filesystem` tool `read_file` becomes `mcp__filesystem__read_file`. MCP tool names follow the same safe-name rules and cannot contain `__`.

## Diagnostics

Diagnostics read `MC_HOME` and `settings.json`, do not attach/create sessions, and do not require provider auth.

```sh
magi-code mcp list
```

Prints configured servers, type, enabled/disabled state, and connection result. Enabled servers are started long enough to run initialize and `tools/list`; failures are reported with phase diagnostics on stderr. The command exits `0` if the list command itself ran, even when individual servers fail.

```sh
magi-code mcp test filesystem
```

Starts only the selected server, runs initialize and `tools/list`, prints server name/version/protocol plus discovered tool names/descriptions, then shuts down. It exits non-zero for missing, disabled, spawn, initialize, or list failures.

## Security and limits

- `settings.json` is non-secret. Do not store API keys, OAuth tokens, bearer headers, or private credentials in `mcp_servers.*.env`.
- MCP child processes do not inherit the full magi-code environment. magi-code passes configured `env` plus minimal `PATH` only.
- Commands are spawned directly, never through a shell.
- Diagnostics do not print configured env values or raw JSON-RPC request/response bodies.
- MCP tool output is bounded before provider visibility. Text is truncated at caps; image/audio/resource content blocks are redacted placeholders.
- One failed MCP server does not prevent normal agent startup; connected servers still contribute tools.

## Phase 1 limitations

Supported now: stdio transport and MCP tools (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`).

Not supported in Phase 1: HTTP transport, OAuth, resources, prompts, sampling, elicitation, live `tools/list_changed` refresh, and magi-code-as-MCP-server mode.

## Related docs

- [PRD-0066: MCP Stdio Tools Client Support](../prd/0066-mcp-stdio-tools-client-support.md)
- [ADR-0045: MCP Stdio Client Tools](../adr/0045-mcp-stdio-client-tools.md)
- [Configuration](configuration.md)
- [Tools and safety model](tools-and-safety.md)

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
