<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-08-23T20:59:58Z
**Commit:** 847e5bfd0
**Branch:** worktree/quiet-field-1915

## OVERVIEW
Rust 2024 local CLI coding-agent crate. Ships `magi-code` binary and `magi_code::run_from_env()` library entry.

Runtime is blocking/synchronous: `reqwest::blocking`, threads, bounded channels, JSONL sessions, local tools, and optional Ratatui Mission Control TUI. Provider/tool/TUI/subagent internals stay crate-private unless tests prove public surface need.

## STRUCTURE
```text
magi-code/
├── src/          # runtime code; read src/AGENTS.md before source edits
│   ├── agent/                 # provider turn loop, tool lifecycle, replay, hooks, cancellation
│   ├── tools/                 # built-in tool runtime, schemas, safety, bounded external bridges
│   ├── providers/             # OpenAI Codex, Anthropic Messages API, custom OpenAI-compatible transports
│   ├── sessions/              # JSONL sessions, metadata sidecars, titles, pruning, compaction
│   ├── output/                # normalized output events, redaction, CLI transcript renderers
│   ├── tui/                   # Mission Control TUI display/input/controller/state/render
│   ├── mcp/                   # MCP stdio/HTTP client, OAuth, JSON-RPC, tool routing
│   ├── hooks/                 # hook runtime: payload, lifecycle records, activity bridge
│   ├── config/                # settings/auth paths, schemas, provider auth readiness
│   └── herdr.rs               # herd/coordination reporting helpers
├── prompts/      # provider-visible prompt/tool templates; read prompts/AGENTS.md before prompt edits
├── docs/         # feature, PRD, ADR, RFC, and historical plan docs; read docs/AGENTS.md before governance/user docs
├── tests/        # integration/public API checks
├── scripts/      # profiling/cache-audit helpers
├── config/       # example non-secret settings
├── evals/        # eval harness crate (magi-code-evals)
└── Cargo.toml    # single bin + library crate metadata
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoint | `src/lib.rs`, `src/bin/magi-code.rs`, `src/cli/mod.rs` | Binary enters through `run_from_env()`. |
| CLI/auth/settings | `src/cli/`, `src/config/`, `src/login.rs`, `src/model_catalog.rs` | Clap/env/settings routing; Codex OAuth, Anthropic API-key auth, and configured custom-provider auth. |
| Agent turn | `src/agent/` | Prompt assembly, provider stream, tool continuation, session persistence. |
| Providers | `src/providers/` | OpenAI Codex, Anthropic Messages API, and custom OpenAI-compatible request/auth/stream paths. |
| Tools/skills/subagents | `src/tools/`, `src/skills/`, `src/subagents/` | Built-in dispatch, cwd/root safety, bounded child runs. |
| MCP servers | `src/mcp/` | Stdio/HTTP, OAuth PKCE, JSON-RPC, qualified routing. |
| Rendering/output | `src/output/`, `src/rendering/`, `src/tui/render/` | Events, redaction, transcript projection. |
| Governance | `docs/prd/`, `docs/adr/`, `docs/rfc/`, `docs/release.md` | Shipped scope and decisions; plans are historical. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Public binary entry. |
| `CliArgs` / `run` | struct/fn | `src/cli/mod.rs` | Mode routing and CLI flags. |
| `AgentSession` | struct | `src/agent/mod.rs` | Main turn/session boundary. |
| `OpenAiCodexProvider` / `OpenAiCompatibleProvider` | structs | `src/providers/openai/` | Codex OAuth transport and configured compatible endpoints. |
| `AnthropicProvider` | struct | `src/providers/anthropic.rs` | Anthropic Messages API-key transport and SSE parser. |
| `ToolRuntime` | struct | `src/tools/runtime.rs` | Built-in tool runtime state and safety settings. |
| `McpManager` | struct | `src/mcp/manager.rs` | MCP server registry and qualified tool routing. |
| `HookRuntime` | struct | `src/hooks/runtime.rs` | Hook execution and redacted lifecycle payloads. |
| `SessionManager` / `Session` | structs | `src/sessions/manager.rs` | JSONL session lifecycle. |

## CONVENTIONS
- User-visible flags, slash commands, auth, output, sessions, prompts, skills, rendering, and limits: update README plus focused tests.
- Durable writes go through `persistence::atomic_write*`; preserve auth/settings/session locking.
- Public exports in `src/lib.rs` need integration-test or external-use evidence.
- Prompt templates are runtime inputs. Treat them as provider-visible code.
- Provider auth is explicit: `openai-codex` uses OAuth, `anthropic` uses an API key, and custom providers use their configured env var or no-auth mode.
- `MC_HOME` selection happens before settings reads. `settings.json` is non-secret; `auth.json` is protected.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, snapshot, or document credentials, bearer headers, account ids, or auth codes.
- Do not widen cwd/root access, shell execution, subagent limits, provider loops, hook payloads, or event channels without safety coverage.
- Do not serialize TUI focus/layout/render state into sessions or provider payloads.
- Do not bypass MCP route validation or hook payload redaction.
- Do not add another Cargo binary target.
- Do not treat `docs/plans` as shipped truth when source, README, decisions, or tests disagree.

## UNIQUE STYLES
- Project docs use compressed, telegraphic guidance.
- Runtime stays blocking/synchronous; async requires architecture decision update.
- JSONL sessions are durable replay format; keep fields explicit and redacted.
- Hierarchical `AGENTS.md` files are generated; place manual memory in matching `AGENTS_CUSTOM.MD`.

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
- Distribution architecture uses Cargo reinstall; first crates.io publication remains manual and must not be claimed complete here.
- Regenerate hierarchy with `$generate-agent-docs --create-new --filename=AGENTS.md --create-symlink=false`.
