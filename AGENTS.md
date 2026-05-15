<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.md (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-05-15
**Commit:** 61db64a
**Branch:** main

## OVERVIEW
Rust 2021 CLI coding-agent MVP. Two binaries (`mc`, `magi-code`) share one synchronous runtime for instructions, skills, providers, bounded tools, sessions, context, subagents, and optional Mission Control TUI.

## STRUCTURE
```
./
├── src/        # runtime domains; see src/AGENTS.md
├── tests/      # integration coverage concentrated in foundation.rs
├── docs/       # PRD/ADR/RFC governance plus implementation plans
├── Cargo.toml  # lib crate + mc/magi-code bin targets
└── README.md   # user-facing commands, auth, limitations
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Startup/flags | `src/cli/mod.rs`, `src/bin/*` | `run_from_env()` funnels both bins into `cli::run`. |
| Agent loop | `src/agent.rs` | Prompt assembly, context fit, provider/tool continuation; cap stays explicit. |
| Shell commands | `src/shell.rs`, `src/commands/mod.rs` | Registry-driven slash commands; session/model/auth state persists here. |
| Providers | `src/providers/` | Separate OpenAI API-key vs Codex OAuth transport rules. |
| Config/auth | `src/config/mod.rs` | `~/.mc` defaults; tests isolate with temp roots/env. |
| Instructions/skills | `src/instructions/mod.rs`, `src/skills/mod.rs` | `AGENTS.md` discovery and markdown skill loading. |
| Tools | `src/tools/mod.rs` | Path safety, mutation semantics, bash/read/edit/write/ffgrep. |
| Subagents | `src/subagents/mod.rs` | Bounded fan-out, child cwd, nesting, result summaries. |
| TUI | `src/tui/` | Opt-in ratatui Mission Control; display state only. |
| Tests | `tests/foundation.rs` | Add focused regression cases before broad rewrites. |
| Decisions | `docs/prd`, `docs/adr`, `docs/rfc` | Status/index tables are part of the contract. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Shared binary entry. |
| `AgentSession` | struct | `src/agent.rs` | Provider loop and tool-call continuation. |
| `ToolRuntime` | struct | `src/tools/mod.rs` | Bounded filesystem/shell execution. |
| `Provider` | trait | `src/providers/openai.rs` | Streaming provider abstraction. |
| `EffectiveConfig` | struct | `src/config/mod.rs` | Merged CLI/env/file/default settings. |
| `SessionManager` | struct | `src/sessions/mod.rs` | JSONL session lifecycle. |
| `ContextBudget` | struct | `src/context/mod.rs` | Token budget and compaction settings. |
| `MissionControlState` | struct | `src/tui/state.rs` | TUI display-only reducer state. |

## CONVENTIONS
- Synchronous runtime: `reqwest` blocking, threads/channels for TUI/subagents, no Tokio.
- `anyhow::Result` at orchestration seams; typed errors only where callers branch.
- Provider credentials are provider-keyed; Codex OAuth never rides API-key paths.
- New user-visible flags/commands require README and foundation coverage.
- Export from `src/lib.rs` only when an external import or library-facing reason exists.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, display, or transcript real API keys, OAuth tokens, refresh tokens, or account ids.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not broaden tool cwd/root access without matching safety tests.
- Do not add unbounded provider/tool/subagent/TUI loops; preserve caps and backpressure.
- Do not persist TUI-only render/lifecycle state into JSONL or provider payloads.

## UNIQUE STYLES
- README is the user contract; docs/plans are historical unless source agrees.
- Governance docs use four-digit IDs and indexed status tables.
- Flat Rust modules are preferred until a domain proves it needs a directory.

## COMMANDS
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin mc -- --help
cargo run --bin magi-code -- --help
```

## NOTES
- Largest risk files: `src/agent.rs`, `src/cli/mod.rs`, `src/tools/mod.rs`, `src/subagents/mod.rs`, `src/output.rs`, `src/tui/state.rs`.
- Live provider smoke tests need credentials/network; normal tests stay credential-free.
- `rg` is optional for users but expected when validating fastest `ffgrep` behavior.
