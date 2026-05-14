<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.md (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-05-14
**Commit:** unavailable (no HEAD commit during generation)
**Branch:** master

## OVERVIEW
Rust CLI coding-agent MVP. Two binaries (`mc`, `magi-code`) share `src/lib.rs`; runtime loads repo/user `AGENTS.md`, skills, bounded tools, provider transports, sessions, context, and subagents.

## STRUCTURE
```
./
├── src/        # runtime modules; most behavior lives here
├── tests/      # integration coverage for config, discovery, sessions, commands
├── docs/       # PRD/ADR/RFC governance and implementation plans
├── Cargo.toml  # crate metadata, lib, and two bin targets
└── README.md   # user-facing setup, commands, limitations
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| CLI flags/startup | `src/cli/mod.rs`, `src/bin/*` | `run_from_env()` funnels both binaries into `cli::run`. |
| Agent loop/system prompt | `src/agent.rs` | Tool iteration cap: `MAX_TOOL_ITERATIONS = 8`. |
| Interactive slash commands | `src/shell.rs`, `src/commands/mod.rs` | Commands are registry-driven; shell persists model/auth/session state. |
| Provider transports | `src/providers/mod.rs` | `openai` and `openai-codex` use different auth/header/body rules. |
| Config/auth paths | `src/config/mod.rs` | `~/.mc` defaults; `MC_HOME` isolates tests. |
| Instruction discovery | `src/instructions/mod.rs` | Repo/user `AGENTS.md` lookup surface. |
| Skill discovery/loading | `src/skills/mod.rs` | User/repo skill roots; markdown frontmatter parser. |
| Tools | `src/tools/mod.rs` | `read`, `bash`, `edit`, `write`, `ffgrep`; path safety is central. |
| Parallel subagents | `src/subagents/mod.rs` | Concurrency/depth/task caps; same runtime surface as parent. |
| Sessions/context | `src/sessions/mod.rs`, `src/context/mod.rs` | JSONL events, compaction, token estimates, cache fingerprints. |
| Regression tests | `tests/foundation.rs` | Broad integration tests; add focused cases here first. |
| Product decisions | `docs/prd`, `docs/adr`, `docs/rfc` | Keep docs status/indexes consistent. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Shared binary entry. |
| `AgentSession` | struct | `src/agent.rs` | Builds prompts, runs provider/tool loop, records events. |
| `ToolRuntime` | struct | `src/tools/mod.rs` | Executes bounded filesystem/shell tools. |
| `Provider` | trait | `src/providers/mod.rs` | Streaming provider abstraction. |
| `EffectiveConfig` | struct | `src/config/mod.rs` | Merges CLI/env/files/defaults. |
| `SessionManager` | struct | `src/sessions/mod.rs` | Creates/resumes JSONL sessions. |
| `ContextBudget` | struct | `src/context/mod.rs` | Token budgeting and compaction settings. |
| `dispatch_parallel_subagents` | fn | `src/subagents/mod.rs` | Tool adapter for subagent fan-out. |

## CONVENTIONS
- Rust 2021; synchronous `reqwest` transport, no async runtime.
- `anyhow::Result` at orchestration boundaries; typed errors where caller needs exact config failures.
- Provider credentials are provider-keyed; Codex OAuth must not flow through OpenAI API-key paths.
- Test isolation uses `tempfile` and `MC_HOME`-style path roots; guard shared env mutation.
- Public modules are exported from `src/lib.rs`; keep binary files as thin shims.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log or embed real API keys, OAuth tokens, refresh tokens, or account ids.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not broaden filesystem tools past cwd/allowed roots without matching safety tests.
- Do not add unbounded tool/subagent loops; preserve explicit iteration/depth/concurrency caps.
- Do not overwrite JSONL/session/auth semantics without updating README and foundation tests.

## UNIQUE STYLES
- README is the source for user-visible command examples and known limitations.
- Governance docs are numbered (`0001-*`) and indexed by status.
- The project favors compact single-module domains over deep Rust module trees.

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
- `src/providers/mod.rs`, `src/tools/mod.rs`, `src/agent.rs`, and `src/subagents/mod.rs` are the largest risk hotspots.
- Live provider smoke tests require local credentials and network; keep normal tests credential-free.
- `rg`/ripgrep is expected on PATH for `ffgrep` behavior.
