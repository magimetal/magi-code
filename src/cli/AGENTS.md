<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD

# src/cli KNOWLEDGE BASE

## OVERVIEW
CLI boundary for Clap/env/settings/auth/session mode selection. It routes into print, interactive shell, or TUI; runtime provider/tool/session semantics stay outside this directory.

## WHERE TO LOOK
| Need | Start Here | Contract |
|------|------------|----------|
| User args + mode routing | `mod.rs` | `CliArgs`, `run`, TUI validation, summary output. |
| One-shot output | `print.rs` | Script-friendly streaming and final summaries. |
| Interactive shell | `interactive.rs` | Slash-command loop, login/logout/model/new diagnostics. |
| Diagnostics | `diagnostics.rs` | Recoverable config/auth errors should be actionable. |
| Binary entry | `../lib.rs`, `../bin/magi-code.rs` | `run_from_env()` is the only shipped binary path. |

## CONVENTIONS
- Keep CLI as orchestration glue; do not move provider transport, tool execution, session persistence, or TUI worker logic here.
- User-visible flags, slash-command behavior, auth flow, and limitations need README plus foundation or module tests.
- Preserve script-safe output in print mode; do not mix status chatter into machine-readable paths.
- Config/auth failures should return clear diagnostics, not panics.
- Keep `CliArgs` as the documented user surface; avoid hidden env-only behavior.

## ANTI-PATTERNS
- Do not add an `mc` Cargo binary target; users may alias `magi-code` externally.
- Do not bypass `CommandRegistry` for slash-command parity.
- Do not route secret values into logs, summaries, errors, fixtures, or session diagnostics.
- Do not make TUI assumptions leak into print or interactive shell mode.
