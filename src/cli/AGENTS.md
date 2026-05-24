<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD

# src/cli KNOWLEDGE BASE

## OVERVIEW
CLI boundary for Clap/env/settings/auth/session mode selection. It routes into self-update, one-shot print, classic shell, or TUI; provider transport, tool execution, session persistence, and TUI worker semantics stay outside this directory.

## WHERE TO LOOK
| Need | Start Here | Contract |
|------|------------|----------|
| User args + mode routing | `mod.rs` | `CliArgs`, `run`, update/TUI validation, summary output. |
| One-shot output | `print.rs` | Script-safe streaming, visible tool blocks, no duplicate final output. |
| Interactive shell | `interactive.rs` | Slash-command loop, login/logout/model/new diagnostics. |
| Diagnostics | `diagnostics.rs` | Recoverable config/auth errors should be actionable. |
| Config/auth details | `../config/`, `../login.rs`, `../model_catalog.rs` | CLI selects; these modules own schema and provider auth rules. |
| Binary entry | `../lib.rs`, `../bin/magi-code.rs` | `run_from_env()` is the only shipped binary path. |

## CONVENTIONS
- Keep CLI as orchestration glue; do not move provider transport, tool execution, session persistence, or TUI worker logic here.
- User-visible flags, slash-command behavior, auth flow, update flow, and limitations need README plus foundation or module tests.
- Preserve script-safe output in print mode; do not mix status chatter into machine-readable paths.
- Config/auth failures should return clear diagnostics, not panics.
- Keep `CliArgs` as documented user surface; avoid hidden env-only behavior.
- `--update` is standalone: no session, provider, model, key, TUI, print, or prompt combination.

## ANTI-PATTERNS
- Do not add another Cargo binary target; users may define shell aliases externally.
- Do not bypass `CommandRegistry` for slash-command parity.
- Do not route secret values into logs, summaries, errors, fixtures, or session diagnostics.
- Do not make TUI assumptions leak into print or classic shell mode.
- Do not let provider credentials become install/update credentials.
