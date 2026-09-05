# CLI guide

## Scope

Parses Clap arguments, validates launch modes, and hands work to runtime owners.

## Where to look

| Task | Path |
| --- | --- |
| Arguments, subcommands, startup routing | `mod.rs` |
| Cross-flag/mode validation | `validation.rs` |
| Interactive and TUI startup | `interactive.rs` |
| Non-interactive run | `print.rs` |
| Runtime output sink | `output.rs` |
| Session operations | `sessions.rs` |
| MCP commands | `mcp.rs` |
| Inspection commands | `diagnostics.rs` |

## Local rules

- Keep invalid usage distinct from runtime failure: `AppError::Usage` exits with 2; `AppError::Runtime` exits with 1.
- Validate launch combinations before session/worker/provider side effects. Application-service mode rejects prompt, provider/model/auth, appearance, session-selection, and subcommand inputs intended for normal startup.
- Keep parsing in Clap types and cross-mode rules in `validation.rs`; do not scatter alternate argument parsing into runtime modules.
- Pass CLI overrides into configuration resolution instead of recreating provider/auth precedence in handlers.
- Keep the print output sink separate from provider streaming and session storage. TUI launch must hand off to the existing worker-backed runtime.
- Session, MCP, and diagnostic subcommands call their owning subsystems; CLI errors must not expose credentials or raw sensitive responses.
