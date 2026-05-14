<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
Runtime source for the Rust CLI coding agent; thin bin shims call the library, and module files own distinct runtime domains.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Shared entry | `lib.rs`, `bin/mc.rs`, `bin/magi-code.rs` | Binaries should stay minimal. |
| CLI orchestration | `cli/mod.rs` | Parses flags, loads config/auth, chooses print vs interactive. |
| Prompt/tool loop | `agent.rs` | System prompt assembly, context fit, provider calls, tool continuation. |
| REPL commands | `shell.rs`, `commands/mod.rs` | Slash command routing and persisted model/auth/session updates. |
| Provider protocol | `providers/mod.rs` | SSE parsing, request bodies, headers, auth-specific transport behavior. |
| Tool execution | `tools/mod.rs` | Path normalization, shell token checks, edit/write/read/grep behavior. |
| Subagent tool | `subagents/mod.rs` | Fan-out limits, child cwd resolution, result summaries. |
| Config/auth | `config/mod.rs` | `McPaths`, settings/auth parsing, provider credential resolution. |
| Sessions/context | `sessions/mod.rs`, `context/mod.rs` | JSONL lifecycle, compaction, token estimates, cache entries. |
| Discovery | `instructions/mod.rs`, `skills/mod.rs` | `AGENTS.md` and skill markdown/frontmatter loading. |

## CONVENTIONS
- Keep module boundaries flat; add a subdirectory only when a domain stops fitting one file.
- Preserve provider separation: OpenAI API-key and Codex OAuth paths are intentionally different.
- Shell and CLI code should append session diagnostics instead of silently swallowing state changes.
- New user-visible flags/commands require README updates and foundation tests.
- New exported APIs need an external import or a clear library-facing reason.

## ANTI-PATTERNS
- No real secrets in fixtures, diagnostics, README snippets, or tests.
- No `as any` equivalent pattern via erased serde values when typed structs fit the boundary.
- No unbounded loops around provider tool calls or subagent dispatch.
- No path joins that bypass cwd/root validation in tools, sessions, or child cwd handling.

## HOTSPOTS
- `providers/mod.rs`: streaming parser and provider-specific JSON shapes.
- `tools/mod.rs`: filesystem safety and command execution semantics.
- `agent.rs`: context assembly plus tool-call continuation order.
- `subagents/mod.rs`: concurrency, nesting, and changed-file reporting.
