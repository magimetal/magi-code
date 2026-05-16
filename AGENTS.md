<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.md (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-05-16
**Commit:** d2a0980
**Branch:** main

## OVERVIEW
Rust 2021 CLI coding-agent repo. One crate (`magi-code`) exposes library `magi_code` and two binaries (`mc`, `magi-code`) that both call `run_from_env()`. Runtime is synchronous: CLI orchestration, provider transports, tool execution, session/context persistence, skills/instructions, bounded subagents, structured output, and optional Mission Control TUI.

## STRUCTURE
```
./
├── src/                  # runtime source; read src/AGENTS.md before source edits
│   ├── providers/        # provider transport details; read src/providers/AGENTS.md
│   └── tui/              # Mission Control UI details; read src/tui/AGENTS.md
├── tests/                # integration coverage in foundation.rs
├── docs/                 # PRD/ADR/RFC/plans; read docs/AGENTS.md before governance edits
├── Cargo.toml            # package, lib, and bin target declarations
└── README.md             # user-facing contract for commands/auth/limits
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoints | `src/lib.rs`, `src/bin/mc.rs`, `src/bin/magi-code.rs` | Both binaries funnel through `run_from_env()`. |
| CLI behavior | `src/cli/mod.rs`, `README.md` | Flags/env/config merge, print/shell/TUI selection, documented UX. |
| Agent runtime | `src/agent.rs`, `src/agent_runner.rs` | Prompt assembly, context fit, provider streaming, tool-call continuation. |
| Commands/shell | `src/shell.rs`, `src/commands/mod.rs` | Slash commands and persisted session/model/auth changes. |
| Config/auth | `src/config/mod.rs` | `~/.mc` paths, settings, provider-keyed credentials. |
| Context/sessions | `src/context/mod.rs`, `src/sessions/mod.rs` | Token budgeting, cache, compaction, JSONL lifecycle. |
| Instructions/skills | `src/instructions/mod.rs`, `src/skills/mod.rs` | `AGENTS.md` discovery and skill markdown loading. |
| Tools | `src/tools/mod.rs`, `src/tool_display.rs` | File/shell/grep mutations plus display metadata. |
| Output/events | `src/output.rs` | Redaction, renderer events, activity tree data. |
| Persistence | `src/persistence.rs` | Atomic JSON/settings/session writes. |
| Subagents | `src/subagents/mod.rs` | Bounded fan-out, child cwd, nesting, changed-file summaries. |
| Providers | `src/providers/` | Child doc owns request/header/SSE/auth detail. |
| TUI | `src/tui/` | Child doc owns ratatui lifecycle/render/input detail. |
| Governance | `docs/prd`, `docs/adr`, `docs/rfc`, `docs/plans` | Child doc owns status/index rules. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Shared bin entry using Clap then `cli::run`. |
| `CliArgs` | struct | `src/cli/mod.rs` | User-facing option surface. |
| `AgentSession` | struct | `src/agent.rs` | Main provider/tool orchestration. |
| `run_provider_once_streaming` | fn | `src/agent_runner.rs` | Shared provider turn runner for CLI/TUI. |
| `ToolRuntime` | struct | `src/tools/mod.rs` | Bounded file, shell, edit, write, grep execution. |
| `SessionManager` | struct | `src/sessions/mod.rs` | JSONL session storage. |
| `ContextBudget` | struct | `src/context/mod.rs` | Token budget and compaction settings. |
| `EffectiveConfig` | struct | `src/config/mod.rs` | Merged defaults, settings, env, and CLI choices. |
| `MissionControlState` | struct | `src/tui/state.rs` | TUI display reducer, not provider/session state. |

## CONVENTIONS
- Blocking `reqwest` plus threads/channels; no async runtime in current architecture.
- `anyhow::Result` is normal at orchestration seams; branchable failures get explicit types only where useful.
- Provider auth is split by provider: API-key OpenAI and OAuth/access-token Codex stay separate.
- README changes accompany user-visible flags, commands, auth behavior, or limitations.
- `tests/foundation.rs` is the default regression home before adding new test topology.
- Keep `src/lib.rs` exports intentional; exported items need external imports or integration-test need.
- Write durable state through `persistence::atomic_write*`; do not hand-roll partial config/session writes.

## ANTI-PATTERNS
- Do not log, fixture, transcript, or document real API keys, OAuth tokens, refresh tokens, account ids, or credential-bearing requests.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not widen tool cwd/root access, child cwd handling, or shell execution without matching safety coverage.
- Do not add unbounded subagent counts, concurrency, nesting, provider loops, or TUI event drains.
- Do not persist TUI render/focus/layout state into JSONL sessions or provider payloads.
- Do not treat `docs/plans` as truth when README/source disagree.

## UNIQUE STYLES
- Root AGENTS.md stays navigational; defer domain rules to `docs/`, `src/`, `src/providers/`, and `src/tui/` child docs.
- Governance documents use four-digit IDs plus README status tables.
- Source modules remain flat unless a boundary already proved directory-worthy (`providers`, `tui`).
- Dry, explicit safety language is part of the user contract; avoid soothing claims about sandboxing.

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
- Existing child knowledge bases remain justified: `docs/AGENTS.md`, `src/AGENTS.md`, `src/providers/AGENTS.md`, `src/tui/AGENTS.md`.
- Hot root-level risk clusters: CLI/agent/agent_runner/tools/subagents/output/TUI state/provider auth boundaries.
- Live provider smoke tests require credentials and network; ordinary verification should stay credential-free.
- `rg` is optional for users but expected when validating fastest `ffgrep` behavior.
