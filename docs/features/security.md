# Security notes

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Keep credentials out of docs, sessions, transcripts, update flows, and provider-mismatched auth paths while understanding local tool boundaries.

## Details

- Do not commit `~/.magi-code/auth.json`, access tokens, refresh tokens, API keys, account ids, transcripts containing secrets, or live auth output.
- Use provider-keyed auth records so OpenAI API keys and Codex OAuth tokens cannot be confused.
- For Anthropic, use `ANTHROPIC_API_KEY` or the provider-keyed `anthropic` API-key record; OAuth and OpenAI keys are not substitutes.
- Prefer environment variables for short-lived local smoke tests and `~/.magi-code/auth.json` with restrictive permissions for longer-lived local use.
- On Unix, `auth.json` must be owner-only (`0600` or stricter); CLI writes use `0600`, and symlinked auth files are rejected before parsing.
- Review tool calls and transcript output when working in sensitive repositories.
- Provider credentials are assistant transport credentials only. They are never used for Cargo, Git, or GitHub authentication.
- Set `MC_HOME` to an isolated directory when testing with disposable config/state.
- `read` URL resources fetch public HTTP(S) only: no auth/custom headers/cookies/body, no redirects, no JavaScript rendering, and no local/private destinations; 512 KiB download cap and 48 KiB redacted output cap. It rejects private, loopback, link-local, unspecified, and multicast resolved IPs before network access and pins validated DNS addresses into the request.
- `web_extract` is advertised only when compatibility probes accept a compatible external `ax` for the current provider-run invocation. It uses the same protected public URL fetch, accepts successful HTML GETs only, and allows no redirects, no JavaScript rendering, and no local/private destinations; authentication, custom headers, cookies, bodies, and custom methods are rejected. It uses no ambient proxy and passes decoded HTML—not a URL—to `ax` through stdin. Detection runs once for that invocation and is cached for inherited subagents; it does not copy, hash, or cryptographically pin the binary.
- The `ax` child runs directly with a minimized environment; compatibility probes use the Ast-grep/`ax` probe profile below, while HTML execution uses the direct-`ax` profile below. It is bounded to 30s, 64 KiB stdout, and 16 KiB stderr. Failed parser output is discarded; no `ax` URL fetch or cache is used. Magi-code never installs `ax` or rewrites `curl`; install the separate binary only through the official [ax install guidance](https://ax.yusuke.run/#install).
- `bash` / `shell` has guardrails but no OS-level isolation. Use additional sandboxing for hostile repositories or untrusted prompts.

## Subprocess environment boundaries

The profiled child processes below use explicit deny-by-default environment profiles rather than inheriting all ambient variables. Credential-shaped ambient variables are excluded from every profile. The ambient user shell is the intentional exception.

| Workload | Environment and invocation |
| --- | --- |
| Ambient user shell (`bash` / `shell`) | On Unix, inherits the full ambient environment and invokes `/bin/bash -lc`. On Windows, it uses PowerShell (`pwsh`, then `powershell.exe`) with `-NoProfile -NonInteractive -Command`. It has no OS-level sandbox. |
| Sanitized hooks | On Unix, invokes `/bin/bash --noprofile --norc -c`. On Windows, it uses PowerShell (`pwsh`, then `powershell.exe`) with `-NoProfile -NonInteractive -Command`. Both use the Shell profile: `PATH`, `HOME`, `USER`, `LOGNAME`, `SHELL`, `TMPDIR`, `LANG`, and the exact locale list below, plus the Windows startup baseline on Windows. |
| Ast-grep / `ax` probe | `PATH`, `HOME`, `TMPDIR`, `LANG`, the exact locale list below, plus the Windows startup baseline on Windows. |
| Browser | `PATH`, `HOME`, `USER`, `TMPDIR`, `LANG`, `DISPLAY`, `WAYLAND_DISPLAY`, `XDG_RUNTIME_DIR`, `XAUTHORITY`, the exact locale list below, plus the Windows startup baseline on Windows. |
| Direct `ax` HTML execution | No general ambient environment; on Windows, only the startup baseline below. |
| LSP | `PATH` only. |
| MCP stdio | `PATH` plus the Windows startup baseline on Windows, then the explicit configured MCP `env` overlay. |

For the Shell, Ast-grep/`ax` probe, and Browser profiles, the locale entries are exactly `LC_CTYPE`, `LC_NUMERIC`, `LC_TIME`, `LC_COLLATE`, `LC_MONETARY`, `LC_MESSAGES`, `LC_PAPER`, `LC_NAME`, `LC_ADDRESS`, `LC_TELEPHONE`, `LC_MEASUREMENT`, `LC_IDENTIFICATION`, and `LC_ALL`; no other `LC_*` variables are included. The Windows startup baseline is exactly `ComSpec`, `PATHEXT`, `SystemRoot`, and `WINDIR`, where the profile includes it. These are environment controls, not OS-level sandboxing; host and explicitly configured child processes retain normal permissions.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
