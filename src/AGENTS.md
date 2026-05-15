<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
Runtime source for the Rust CLI agent. Thin bin shims call the library; large single-file domains carry orchestration, safety, and persistence behavior.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Shared entry | `lib.rs`, `bin/mc.rs`, `bin/magi-code.rs` | Binaries stay minimal. |
| CLI orchestration | `cli/mod.rs` | Flags/env/config/auth; selects print, shell, or TUI. |
| Agent loop | `agent.rs` | System prompt, context fit, provider calls, tool continuation ordering. |
| Shell commands | `shell.rs`, `commands/mod.rs` | Slash command routing and persisted model/auth/session updates. |
| Providers | `providers/` | Read child AGENTS.md for API-shape/auth rules. |
| Tools | `tools/mod.rs` | Path normalization, shell checks, edit/write/read/grep. |
| Subagents | `subagents/mod.rs` | Fan-out limits, child cwd resolution, changed-file reporting. |
| TUI | `tui/` | Read child AGENTS.md before Mission Control work. |
| Config/auth | `config/mod.rs` | `McPaths`, settings/auth parsing, provider credential resolution. |
| Sessions/context | `sessions/mod.rs`, `context/mod.rs` | JSONL lifecycle, compaction, estimates, cache entries. |
| Discovery | `instructions/mod.rs`, `skills/mod.rs` | `AGENTS.md` and skill markdown/frontmatter loading. |

## CONVENTIONS
- Flat modules first; directories exist for providers and TUI because contracts span files.
- Synchronous code path unless a boundary already uses threads/channels.
- Shell/CLI state changes should surface diagnostics instead of silent drops.
- New user-visible flags/commands require README and `tests/foundation.rs` coverage.
- New exports need an outside-file import or explicit library-facing reason.

## ANTI-PATTERNS
- No real secrets in fixtures, diagnostics, README snippets, tests, or session examples.
- No broad serde `Value` plumbing where typed structs fit the boundary.
- No unbounded loops around provider tool calls, subagents, or TUI event pumping.
- No path joins that bypass cwd/root validation in tools, sessions, or child cwd handling.
- No display-only TUI state in provider payloads or JSONL session events.

## HOTSPOTS
- `agent.rs`: context assembly and provider/tool continuation order.
- `cli/mod.rs`: provider/auth/session/TUI routing convergence.
- `tools/mod.rs`: filesystem safety and mutation semantics.
- `subagents/mod.rs`: concurrency, nesting, and changed-file reporting.
- `output.rs` + `tui/state.rs`: display contracts; session/provider pollution risk.
