# CLI guide

## Scope

Parses Clap arguments, validates launch modes, and hands work to runtime owners.

## Where to look

| Task | Path |
| --- | --- |
| Arguments, subcommands, startup routing | `mod.rs` |
| Cross-flag/mode validation | `validation.rs` |
| Mission Control startup | `mod.rs` |
| Session operations | `sessions.rs` |
| MCP commands | `mcp.rs` |
| Private Unix daemon start/status/stop/foreground | `mod.rs` (`DaemonCommand`), `../service/unix.rs` |

## Local rules

- Keep invalid usage distinct from runtime failure: `AppError::Usage` exits with 2; `AppError::Runtime` exits with 1.
- `--update` is standalone maintenance before TTY/config/provider/session initialization. TUI update handoffs contain restart data only; update and restart after terminal cleanup, app drop, writer-lease release, and Herdr release.
- Validate launch combinations before session/worker/provider side effects. Hidden `--app service` is retained only to return a removal usage error directing clients to wire v2 over Unix; it must never start stdio service work.
- Keep parsing in Clap types and cross-mode rules in `validation.rs`; do not scatter alternate argument parsing into runtime modules.
- Pass CLI overrides into configuration resolution instead of recreating provider/auth precedence in handlers.
- Default launch hands off to the worker-backed Mission Control runtime and requires TTY stdin/stdout. `--prompt` queues its initial input. Non-interactive clients use `daemon start-or-connect --workspace <ABSOLUTE_PATH> --executable <ABSOLUTE_IMMUTABLE_BINARY>` and application wire v2 over Unix on macOS/Linux; no Windows service transport is provided.
- Do not restore print mode, positional prompts, `--tui`, `--color`, or a text REPL.
- Session and MCP subcommands call their owning subsystems; CLI errors must not expose credentials or raw sensitive responses.
