# Shell guide

## Scope

Owns the text REPL, its session/config state, and shared platform-shell spawning.

## Where to look

| Task | Path |
| --- | --- |
| REPL, line readers, built-ins, active session | `mod.rs` |
| Interactive login/logout and auth refresh | `auth.rs` |
| Interactive compaction command | `compact.rs` |
| Platform process spawning | `runtime.rs` |

## Local rules

- `ShellState` holds active runtime state. Keep slash-command parsing shared with `../commands/mod.rs` rather than creating a second grammar.
- The REPL routes built-ins separately from normal prompts. TUI-only commands should report that limitation instead of silently becoming prompts.
- `spawn_platform_shell` sets piped output and, on Unix, a separate process group. It is a spawn helper, not the complete bounded command executor.
- Keep `ShellEnvPolicy::Ambient` and `Sanitized` distinct: Unix sanitized commands skip startup profiles and use the subprocess environment profile.
- Callers own cwd preflight, pipe limits, timeouts, cancellation, and process cleanup. Do not assume spawning alone enforces those guarantees.
- Login/logout refreshes shell auth/config state; compaction uses the existing runtime/session path. Neither helper is a generic external auth or compaction command runner.
