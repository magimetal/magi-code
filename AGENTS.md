<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-05-19
**Commit:** 82c2501
**Branch:** main

## OVERVIEW
Rust 2021 local CLI coding-agent crate. Ships one binary, `magi-code`; library `magi_code` exposes the stable entry and selected types while provider, tool, TUI, subagent, session, instruction, and skill internals stay in `src/`.

## STRUCTURE
```text
./
├── src/                  # runtime source; read src/AGENTS.md before code edits
│   ├── cli/              # flags/env/settings/auth/session routing; child doc
│   ├── providers/        # OpenAI + Codex transport/auth/SSE; child doc
│   ├── rendering/        # terminal markdown/code/diff projection; child doc
│   ├── tools/            # scoped read/write/edit/bash/grep/subagents; child doc
│   └── tui/              # optional Mission Control ratatui UI; child doc
├── docs/                 # PRD/ADR/RFC/plans governance; child doc
├── tests/foundation.rs   # integration/regression public behavior checks
├── Cargo.toml            # crate, lib, bin, dependency surface
└── README.md             # user-facing CLI/auth/session/tool contract
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoint | `src/lib.rs`, `src/bin/magi-code.rs` | Binary calls `run_from_env()`. No in-repo `mc` bin. |
| CLI/auth/config | `src/cli/`, `src/config/`, `src/login.rs`, `src/model_catalog.rs` | Read `src/cli/AGENTS.md`. |
| Agent turn | `src/agent.rs`, `src/agent_runner.rs`, `src/agent/` | Prompt/context, streaming, tool continuation. |
| Providers | `src/providers/` | Read child doc before request/SSE/auth edits. |
| Tools/subagents | `src/tools/`, `src/subagents/`, `src/tool_display.rs` | Read tools child doc before safety changes. |
| TUI | `src/tui/` | Read child doc before Mission Control work. |
| Rendering | `src/rendering/`, TUI render modules | Read rendering child doc for markdown/diff/highlight rules. |
| Sessions/context | `src/sessions/`, `src/context/`, `src/persistence.rs` | JSONL append, cache, token estimates, atomic writes. |
| Governance | `docs/` | PRD index reaches 0017; ADR index reaches 0012. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Shared binary entry. |
| `CliArgs` / `cli::run` | struct/fn | `src/cli/mod.rs` | User option surface and mode routing. |
| `AgentSession` | struct | `src/agent.rs` | Main prompt/context/tool orchestration state. |
| `run_provider_once_streaming` | fn | `src/agent_runner.rs` | Shared CLI/TUI provider-turn runner. |
| `ProviderSelection` | struct | `src/providers/request.rs` | Provider readiness and request state. |
| `ToolRuntime` | struct | `src/tools/mod.rs` | Built-in tool dispatch with cwd/root guards. |
| `MissionControlState` | struct | `src/tui/state.rs` | Display-only TUI reducer. |
| `render` | fn | `src/rendering/mod.rs` | Markdown/code/diff/plain projection. |

## CONVENTIONS
- Runtime is blocking/synchronous: `reqwest::blocking`, threads, bounded channels. Do not add async casually.
- User-visible flags, slash commands, auth, output, limits, or docs promises need README plus focused tests.
- Durable writes go through `persistence::atomic_write*`; auth material remains provider-keyed and private.
- Public crate exports in `src/lib.rs` are intentional; new exports need external/import or integration-test evidence.
- Prefer focused module tests and `tests/foundation.rs`; avoid new test topology for one regression.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, snapshot, or document real API keys, OAuth tokens, refresh tokens, account ids, bearer headers, or credential bodies.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not widen cwd/root access, child cwd handling, shell execution, subagent limits, provider loops, or event channels without safety coverage.
- Do not serialize TUI focus/layout/render state into JSONL sessions or provider payloads.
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
- Generated child docs: `docs/`, `src/`, `src/cli/`, `src/providers/`, `src/rendering/`, `src/tools/`, `src/tui/`.
- Live OAuth/provider/model-catalog smoke tests need credentials and network; default verification should stay credential-free.
- `rg` is optional at runtime but expected for fastest `ffgrep` validation path.
