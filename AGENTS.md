<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-07-08T00:00:00Z
**Commit:** 0a568546
**Branch:** main

## OVERVIEW
Rust 2024 local CLI coding-agent crate. Ships one Cargo binary, `magi-code`, plus library entry `magi_code::run_from_env()`.

Runtime is blocking/synchronous: `reqwest::blocking`, threads, bounded channels, JSONL sessions, local tools, optional Ratatui Mission Control TUI, and experimental TUI2 workspace shell. Provider/tool/TUI/subagent internals stay crate-private unless tests prove public surface need.

## STRUCTURE
```text
magi-code/
├── src/          # runtime code; read src/AGENTS.md before source edits
│   ├── agent/                 # provider turn loop, tool lifecycle, replay, hooks, cancellation
│   ├── tools/                 # built-in tool runtime, schemas, safety, bounded external bridges
│   ├── providers/             # OpenAI Codex, Anthropic, Claude Code, OpenAI-compatible transports
│   ├── sessions/              # JSONL sessions, metadata sidecars, titles, pruning, compaction
│   ├── output/                # normalized output events, redaction, CLI transcript renderers
│   ├── tui/                   # Mission Control TUI display/input/controller/state/render
│   ├── tui2/                  # experimental workspace/Nexus Ratatui shell
│   ├── mcp/                   # MCP stdio/HTTP client, OAuth, JSON-RPC, tool routing
│   ├── hooks/                 # hook runtime: payload, lifecycle records, activity bridge
│   ├── config/                # settings/auth paths, schemas, provider auth readiness
│   └── self_update.rs update_check.rs herdr.rs
├── prompts/      # provider-visible prompt/tool templates; read prompts/AGENTS.md before prompt edits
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
| MCP servers | `src/mcp/` | Stdio/HTTP transports, OAuth PKCE flow, JSON-RPC, tool routing. Protocol version 2025-03-26. |
| Hook runtime | `src/hooks/` | Before/after tool/assistant/reasoning hooks, bounded shell exec, context injection, lifecycle records. |
| Rendering/output | `src/output/`, `src/rendering/`, `src/tui/render/` | Events, redaction, markdown/code/diff/plain projection, terminal/TUI display. |
| Sessions/context/cache | `src/sessions/`, `src/context/`, `src/persistence.rs` | JSONL, metadata sidecars, structured replay, cache keys, atomic writes, locks. |
| TUI | `src/tui/`, `src/tui2/` | Mission Control and experimental workspace shell; provider work stays in shared runtime. |
| Prompt/profile docs | `prompts/`, `src/instructions/`, `src/primary_agents.rs`, `src/subagents/profiles.rs` | Runtime prompt fragments and profile discovery. |
| Governance | `docs/prd/`, `docs/adr/`, `docs/rfc/`, `docs/release.md` | Shipped decisions and product scope; `docs/plans/**` is historical sequencing. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Public binary entry. |
| `CliArgs` / `run` | struct/fn | `src/cli/mod.rs` | Mode routing and CLI flags. |
| `AgentSession` | struct | `src/agent/mod.rs` | Main turn/session boundary. |
| `AgentOutputSink` | trait | `src/agent/mod.rs` | CLI/TUI output event bridge. |
| `ToolRuntime` | struct | `src/tools/runtime.rs` | Built-in tool runtime state and safety settings. |
| `McpManager` | struct | `src/mcp/manager.rs` | MCP server registry: connect, route tools, qualified names `mcp__server__tool`. |
| `HookRuntime` | struct | `src/hooks/runtime.rs` | Hook execution: phase dispatch, payload, bounded shell, failure policy. |
| `OpenAiCodexProvider` / `OpenAiCompatibleProvider` | structs | `src/providers/openai/` | OpenAI-family provider transports. |
| `AnthropicProvider` | struct | `src/providers/anthropic.rs` | Anthropic Messages API-key provider. |
| `ClaudeCodeProvider` | struct | `src/providers/claude_code.rs` | Claude Code CLI bridge. |
| `SessionManager` / `Session` | structs | `src/sessions/manager.rs` | JSONL session lifecycle. |
| `Settings` | struct | `src/config/settings.rs` | Non-secret config model and schema generation. |
| `Tui2App` / `WorkspaceState` | structs | `src/tui2/` | Experimental workspace/Nexus tab shell. |
| `ThinkingLevel` | enum | `src/thinking.rs` | Public reasoning-effort config type. |
| `MissionControlApp` | struct | `src/tui/controller/app/mod.rs` | TUI main loop, event drain, input dispatch, worker lifecycle. |

## CONVENTIONS
- User-visible flags, slash commands, auth, output, session semantics, prompts, skills, rendering, limits: update README plus focused tests.
- Durable writes go through `persistence::atomic_write*`; auth/settings/session read-modify-write paths must respect existing locking.
- Public exports in `src/lib.rs` are intentional compatibility surface; new exports need integration-test or external-use evidence.
- Prefer focused module tests plus `tests/foundation.rs`; avoid new test topology for one regression.
- Prompt templates in `prompts/*.md` and `prompts/tools/*.md` are runtime inputs. Treat like provider-visible code.
- `MC_HOME` selection happens before settings reads. `settings.json` is non-secret; `auth.json` is protected.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, snapshot, or document real API keys, OAuth tokens, refresh tokens, account ids, bearer headers, auth codes, or credential bodies.
- Do not widen cwd/root access, child cwd handling, shell execution, subagent limits, skill access, provider loops, hook payloads, event channels, or TUI drain loops without safety coverage.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`, `anthropic`, or `claude-code`.
- Do not serialize TUI focus/layout/render state into JSONL sessions or provider payloads.
- Do not bypass `McpManager` route validation or accept unqualified MCP tool names.
- Do not bypass hook payload redaction or inject raw hook stdout into provider context.
- Do not add another Cargo binary target; users may define shell aliases externally.
- Do not treat `docs/plans` as shipped truth when source, README, PRD/ADR indexes, or tests disagree.

## UNIQUE STYLES
- Project docs use compressed, telegraphic guidance; prefer direct rules over generic Rust advice.
- Runtime stays blocking/synchronous (`reqwest::blocking`, threads, bounded channels); async requires an ADR-level decision.
- JSONL session files are durable replay format; keep session fields explicit and redacted.
- Hierarchical `AGENTS.md` files are generated knowledge-base docs; place manual memory in matching `AGENTS_CUSTOM.MD`.

## COMMANDS
```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

## NOTES
- Live OAuth/provider/model-catalog smoke tests need credentials and network; default verification stays credential-free.
- Hierarchical generated docs exist because `$generate-agent-docs --create-new --filename=AGENTS.md --create-symlink=false` requested them.
