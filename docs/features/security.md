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
- The `ax` child runs directly with a minimized environment; probes retain a limited OS/runtime allowlist, and Windows execution retains required OS variables. It is bounded to 30s, 64 KiB stdout, and 16 KiB stderr. Failed parser output is discarded; no `ax` URL fetch or cache is used. Magi-code never installs `ax` or rewrites `curl`; install the separate binary only through the official [ax install guidance](https://ax.yusuke.run/#install).
- `bash` / `shell` has guardrails but no OS-level isolation. Use additional sandboxing for hostile repositories or untrusted prompts.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
