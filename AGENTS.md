<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-05-18
**Commit:** 294efc4
**Branch:** main

## OVERVIEW
Rust 2021 local CLI coding-agent MVP. One crate (`magi-code`) exposes library `magi_code`, the `magi-code` binary, synchronous provider streaming, bounded file/shell tools, JSONL sessions, skills/instructions, subagents, and optional ratatui Mission Control TUI. Users who want `mc` should define an external shell alias; it is not a compiled binary target.

## STRUCTURE
```text
./
├── src/                  # runtime source; read src/AGENTS.md before code edits
│   ├── providers/        # transport/auth/SSE boundary; read child doc
│   ├── tools/            # cwd/root-guarded mutation and shell tools; read child doc
│   └── tui/              # Mission Control UI; read child doc
├── tests/foundation.rs   # integration/regression coverage for public crate behavior
├── docs/                 # PRD/ADR/RFC/plans governance; read docs/AGENTS.md
├── Cargo.toml            # crate, lib, bin, dependency surface
└── README.md             # user-facing CLI/auth/session/tool contract
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoints | `src/lib.rs`, `src/bin/magi-code.rs` | Binary calls `run_from_env()`. |
| CLI modes | `src/cli/`, `README.md` | Flag/env/settings precedence; print/shell/TUI dispatch. |
| Agent turn | `src/agent.rs`, `src/agent_runner.rs` | Prompt/context, provider stream, tool-call continuation. |
| Tools | `src/tools/`, `src/tool_display.rs` | Read child doc before changing mutation/shell behavior. |
| Provider transport | `src/providers/` | Read child doc before auth/body/SSE changes. |
| TUI | `src/tui/` | Read child doc before Mission Control changes. |
| Config/state | `src/config/`, `src/sessions/`, `src/context/`, `src/persistence.rs` | `~/.mc`, JSONL, cache, atomic writes. |
| Instructions/skills | `src/instructions/`, `src/skills/` | Explicit AGENTS roots and skill markdown discovery. |
| Subagents | `src/subagents/` | Bounded parallel child sessions and changed-file summary. |
| Governance | `docs/` | Current PRD index reaches 0011; source/README win over old plans. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Shared binary entry. |
| `CliArgs` / `cli::run` | struct/fn | `src/cli/mod.rs` | User option surface and mode selection. |
| `AgentSession` | struct | `src/agent.rs` | Main orchestration state. |
| `run_provider_once_streaming` | fn | `src/agent_runner.rs` | Shared CLI/TUI provider turn runner. |
| `ToolRuntime` | struct | `src/tools/mod.rs` | Built-in tool dispatch with scope checks. |
| `MissionControlState` | struct | `src/tui/state.rs` | Display-only TUI reducer. |
| `ProviderSelection` | struct | `src/providers/request.rs` | Provider/auth readiness. |
| `ContextBudget` | struct | `src/context/mod.rs` | Token budgeting and compaction. |

## CONVENTIONS
- Runtime is synchronous: blocking `reqwest`, threads, and channels; no casual async runtime insertion.
- Public exports in `src/lib.rs` are intentional and integration-tested; new exports need outside-file use.
- User-visible flags, auth, commands, output, or limits need README and regression coverage.
- Durable writes go through `persistence::atomic_write*`; auth material keeps private permissions.
- Prefer focused tests in `tests/foundation.rs` or module-local unit tests before new test topology.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, or document real API keys, OAuth tokens, refresh tokens, account ids, bearer headers, or credential-bearing bodies.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not widen cwd/root access, child cwd handling, shell execution, subagent limits, or provider loops without safety coverage.
- Do not persist TUI focus/layout/render state into JSONL sessions or provider payloads.
- Do not treat `docs/plans` as shipped truth when source, README, PRD/ADR indexes, or tests disagree.

## COMMANDS
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

## NOTES
- Existing/generated child docs: `docs/AGENTS.md`, `src/AGENTS.md`, `src/providers/AGENTS.md`, `src/tools/AGENTS.md`, `src/tui/AGENTS.md`.
- Live provider smoke tests require credentials and network; default verification should stay credential-free.
- `rg` is optional at runtime but expected for fastest `ffgrep` path validation.
