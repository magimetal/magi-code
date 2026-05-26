<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-05-26
**Commit:** 795e612
**Branch:** main

## OVERVIEW
Rust 2024 local CLI coding-agent crate. Ships one Cargo binary, `magi-code`; library `magi_code` exposes `run_from_env()` plus compatibility modules while provider/tool/TUI/subagent internals stay crate-private.

## STRUCTURE
```text
./
├── src/                  # blocking runtime; read src/AGENTS.md before code edits
│   ├── agent/            # turn-state helpers under src/agent.rs; child doc
│   ├── cli/              # Clap/env/settings/auth/session routing; child doc
│   ├── config/           # MC_HOME, settings.json, auth.json, providers; child doc
│   ├── providers/        # Codex/custom transports, requests, SSE; child doc
│   ├── rendering/        # Markdown/code/diff terminal projection; child doc
│   ├── tools/            # bounded built-in tool runtime and guards; child doc
│   └── tui/              # optional Mission Control ratatui UI; child doc
├── docs/                 # PRD/ADR/RFC/plans governance; child doc
├── prompts/              # runtime prompt fragments: system/tools/subagents/skills
├── config/               # example non-secret settings
├── tests/foundation.rs   # public-surface integration regressions
├── Cargo.toml            # lib `magi_code`, bin `magi-code`, Rust 2024
└── README.md             # user CLI/auth/session/tool contract
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoint | `src/lib.rs`, `src/bin/magi-code.rs` | Binary enters through `run_from_env()`. No in-repo short alias bin. |
| CLI modes/auth/settings | `src/cli/`, `src/config/`, `src/login.rs`, `src/model_catalog.rs` | Read child docs before user-visible flag/auth work. |
| Agent turn | `src/agent.rs`, `src/agent_runner.rs`, `src/agent/` | Prompt assembly, provider stream, tool continuation, cancellation. |
| Providers | `src/providers/` | Read child doc before request/SSE/auth endpoint edits. |
| Tools/skills/subagents | `src/tools/`, `src/skills/`, `src/subagents/`, `src/tool_display.rs` | Read tools child doc before safety/schema/display changes. |
| Mission Control | `src/tui/` | Read child doc before ratatui state/render/input changes. |
| Rendering | `src/rendering/`, `src/tui/render_*` | Shared terminal projection; read rendering child doc. |
| Sessions/context/cache | `src/sessions/`, `src/context/`, `src/persistence.rs`, `src/session_titles.rs` | JSONL, structured replay, cache keys, atomic writes. |
| Prompt/profile docs | `prompts/`, `src/instructions/`, `src/skills/`, `src/subagents/`, `src/primary_agents.rs` | Runtime prompt fragments and profile discovery. |
| Governance | `docs/` | PRD index through 0041; ADR index through 0023. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Shared binary entrypoint. |
| `CliArgs` / `cli::run` | struct/fn | `src/cli/mod.rs` | Startup flags and mode routing. |
| `EffectiveConfig` / `McPaths` | struct | `src/config/` | Settings/auth/path resolution. |
| `AgentSession` | struct | `src/agent.rs` | Main provider prompt/context/tool orchestration state. |
| `run_provider_once_streaming` | fn | `src/agent_runner.rs` | Shared CLI/TUI provider-turn runner. |
| `ProviderSelection` | struct | `src/providers/request.rs` | Provider/model readiness and request state. |
| `ToolRuntime` | struct | `src/tools/mod.rs` | Built-in tool dispatch under cwd/root guards. |
| `CommandRegistry` | struct | `src/commands/mod.rs` | Slash-command catalogue shared by shell/TUI. |
| `SkillDiscovery` | struct | `src/skills/mod.rs` | Skill roots, precedence, disabled filtering. |
| `SubagentProfileDiscovery` | struct | `src/subagents/profiles.rs` | Prompt-only subagent identity profiles. |
| `MissionControlState` | struct | `src/tui/state.rs` | Display-only TUI reducer state. |
| `render` | fn | `src/rendering/mod.rs` | Markdown/code/diff/plain projection. |

## CONVENTIONS
- Runtime is blocking/synchronous: `reqwest::blocking`, threads, bounded channels. Do not add async casually.
- User-visible flags, slash commands, auth, output, session semantics, prompt behavior, skills, or limits need README plus focused tests.
- Durable writes go through `persistence::atomic_write*`; auth material stays provider-keyed and private.
- Public crate exports in `src/lib.rs` are intentional compatibility surface; new exports need integration-test or external-use evidence.
- Prefer focused module tests plus `tests/foundation.rs`; avoid new test topology for one regression.
- Prompt templates are runtime inputs. Treat `prompts/*.md` like provider-visible code.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, snapshot, or document real API keys, OAuth tokens, refresh tokens, account ids, bearer headers, auth codes, or credential bodies.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not widen cwd/root access, child cwd handling, shell execution, subagent limits, skill access, provider loops, hook payloads, or event channels without safety coverage.
- Do not serialize TUI focus/layout/render state into JSONL sessions or provider payloads.
- Do not treat `docs/plans` as shipped truth when source, README, PRD/ADR indexes, or tests disagree.
- Do not add another Cargo binary target; users may define shell aliases externally.

## COMMANDS
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

## NOTES
- Generated child docs: `docs/`, `src/`, `src/agent/`, `src/cli/`, `src/config/`, `src/providers/`, `src/rendering/`, `src/tools/`, `src/tui/`.
- Live OAuth/provider/model-catalog smoke tests need credentials and network; default verification stays credential-free.
- `rg` is optional at runtime but expected for fastest `ffgrep` validation path.
