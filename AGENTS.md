<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-06-15T00:00:00Z
**Commit:** 7f4afa5a
**Branch:** main

## OVERVIEW
Rust 2024 local CLI coding-agent crate. Ships one Cargo binary, `magi-code`, plus library entry `magi_code::run_from_env()`.

Runtime is blocking/synchronous: `reqwest::blocking`, threads, bounded channels, JSONL sessions, local tools, optional Ratatui Mission Control TUI. Provider/tool/TUI/subagent internals stay crate-private unless tests prove public surface need.

## STRUCTURE
```text
magi-code/
├── src/          # runtime code; read src/AGENTS.md before source edits
│   ├── mcp/                   # Model Context Protocol client: stdio/HTTP transports, OAuth, JSON-RPC, tool routing
│   ├── hooks/                 # hook runtime: payload, lifecycle records, activity bridge, provider context injection
│   ├── self_update.rs         # GitHub release detached install
│   ├── update_check.rs        # release update checks
│   └── herdr.rs               # herd/coordination helpers
├── prompts/      # provider-visible prompt templates; read prompts/AGENTS.md before prompt edits
├── docs/         # feature docs, PRDs, ADRs, RFCs; read docs/AGENTS.md before governance/user docs
├── tests/        # integration/public API checks
├── scripts/      # profiling/cache-audit helpers
├── config/       # example non-secret settings
├── evals/        # eval harness crate (magi-code-evals)
└── Cargo.toml    # single bin + library crate metadata
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoint | `src/lib.rs`, `src/bin/magi-code.rs`, `src/cli/mod.rs` | Binary enters through `run_from_env()`. No in-repo short alias bin. |
| CLI/auth/settings | `src/cli/`, `src/config/`, `src/login.rs`, `src/model_catalog.rs` | Clap/env/settings auth/session routing; provider semantics stay below CLI. |
| Agent turn | `src/agent/` | Prompt assembly, provider stream, tool continuation, cancellation, session persistence. |
| Providers | `src/providers/` | OpenAI Codex, Anthropic API, Claude Code CLI, custom OpenAI-compatible transports. |
| Tools/skills/subagents | `src/tools/`, `src/skills/`, `src/subagents/`, `src/tool_display.rs` | Built-in dispatch, cwd/root safety, skills, bounded child runs, display metadata. |
| MCP servers | `mcp/` | Stdio/HTTP transports, OAuth PKCE flow, JSON-RPC, tool routing. Protocol version 2025-03-26. |
| Hook runtime | `hooks/` | Before/after tool/assistant/reasoning hooks, bounded shell exec, context injection, lifecycle records. |
| Self-update | `self_update.rs`, `update_check.rs` | GitHub release check, detached install. |
| Mission Control TUI | `src/tui/` | Ratatui display/input/events only; provider work stays in shared runtime. |
| Rendering/output | `src/rendering/`, `src/output.rs`, `src/tui/render/` | Markdown/code/diff/plain projection and redacted presentation. |
| Sessions/context/cache | `src/sessions/`, `src/context/`, `src/persistence.rs` | JSONL, structured replay, cache keys, atomic writes, cross-process locks. |
| Prompt/profile docs | `prompts/`, `src/instructions/`, `src/primary_agents.rs`, `src/subagents/profiles.rs` | Runtime prompt fragments and profile discovery. |
| Governance | `docs/prd/`, `docs/adr/`, `docs/rfc/`, `docs/release.md` | Shipped decisions and product scope; `docs/plans/**` is historical sequencing. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Public binary entry. |
| `CliArgs` / `run` | struct/fn | `src/cli/mod.rs` | Mode routing and CLI flags. |
| `AgentSession` | struct | `src/agent/mod.rs` | Main turn/session boundary. |
| `ToolRuntime` | struct | `src/tools/runtime.rs` | Built-in tool runtime state and safety settings. |
| `McpManager` | struct | `src/mcp/manager.rs` | MCP server registry: connect, route tools, qualified names `mcp__server__tool`. |
| `McpClient` | struct | `src/mcp/client.rs` | MCP JSON-RPC client: initialize, list_tools, call_tool. Stdio + HTTP transports. |
| `HookRuntime` | struct | `src/hooks/runtime.rs` | Hook execution: phase dispatch, payload, bounded shell, failure policy. |
| `OpenAiCodexProvider` / `OpenAiCompatibleProvider` | structs | `src/providers/openai/` | OpenAI-family provider transports. |
| `AnthropicProvider` | struct | `src/providers/anthropic.rs` | Anthropic Messages API-key provider. |
| `ClaudeCodeProvider` | struct | `src/providers/claude_code.rs` | Claude Code CLI bridge. |
| `SessionManager` | struct | `src/sessions/mod.rs` | JSONL session lifecycle. |
| `Settings` | struct | `src/config/settings.rs` | Non-secret config model and schema generation. |
| `ThinkingLevel` | enum | `src/thinking.rs` | Public reasoning-effort config type. |
| `MissionControlApp` | struct | `src/tui/controller/app/mod.rs` | TUI main loop, event drain, input dispatch, worker lifecycle. |

## CONVENTIONS
- User-visible flags, slash commands, auth, output, session semantics, prompts, skills, rendering, limits: update README plus focused tests.
- Durable writes go through `persistence::atomic_write*`; auth/settings/session read-modify-write paths must respect existing locking.
- Public exports in `src/lib.rs` are intentional compatibility surface; new exports need integration-test or external-use evidence.
- Prefer focused module tests plus `tests/foundation.rs`; avoid new test topology for one regression.
- Prompt templates in `prompts/*.md` are runtime inputs. Treat like provider-visible code.
- `MC_HOME` selection happens before settings reads. `settings.json` is non-secret; `auth.json` is protected.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, snapshot, or document real API keys, OAuth tokens, refresh tokens, account ids, bearer headers, auth codes, or credential bodies.
- Do not widen cwd/root access, child cwd handling, shell execution, subagent limits, skill access, provider loops, hook payloads, event channels, or TUI drain loops without safety coverage.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`, `anthropic`, or `claude-code`.
- Do not serialize TUI focus/layout/render state into JSONL sessions or provider payloads.
- Do not bypass `McpManager` route validation or accept unqualified MCP tool names.
- Do not widen MCP qualified name limits (64 bytes) or tool name charset without focused tests.
- Do not bypass hook payload redaction or inject raw hook stdout into provider context.
- Do not add another Cargo binary target; users may define shell aliases externally.
- Do not treat `docs/plans` as shipped truth when source, README, PRD/ADR indexes, or tests disagree.

## UNIQUE STYLES
- Project docs use compressed, telegraphic guidance; prefer direct rules over generic Rust advice.
- Runtime stays blocking/synchronous (`reqwest::blocking`, threads, bounded channels); async requires an ADR-level decision.
- Prompt templates in `prompts/*.md` are runtime code inputs; edit and verify them like source.
- JSONL session files are durable replay format; keep session fields explicit and redacted.
- Hierarchical `AGENTS.md` files are generated knowledge-base docs; place manual memory in matching `AGENTS_CUSTOM.MD`.

## COMMANDS
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

## NOTES
- Live OAuth/provider/model-catalog smoke tests need credentials and network; default verification stays credential-free.
- Hierarchical generated docs exist because `$generate-agent-docs --create-new --filename=AGENTS.md --create-symlink=false` requested them.
