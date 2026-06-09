<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT KNOWLEDGE BASE

**Generated:** 2026-06-09T01:21:05Z
**Commit:** e71a79a7
**Branch:** main

## OVERVIEW
Rust 2024 local CLI coding-agent crate. Ships one Cargo binary, `magi-code`, plus library entry `magi_code::run_from_env()`.

Runtime is blocking/synchronous: `reqwest::blocking`, threads, bounded channels. Provider/tool/TUI/subagent internals stay crate-private unless tests prove public surface need.

## STRUCTURE
```text
magi-code/
├── src/          # runtime, CLI, providers, tools, TUI; read child doc before source edits
├── prompts/      # provider-visible prompt templates
├── docs/         # PRD/ADR/RFC/features/release; read child doc before governance edits
├── tests/        # integration/public API checks
├── scripts/      # profiling/cache-audit helpers and fixtures
├── config/       # default/user-facing config artifacts
└── Cargo.toml    # single bin + library crate metadata
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entrypoint | `src/lib.rs`, `src/bin/magi-code.rs` | Binary enters through `run_from_env()`. No in-repo short alias bin. |
| CLI/auth/settings | `src/cli/`, `src/config/`, `src/login.rs`, `src/model_catalog.rs` | Clap/env/settings/auth/session routing; provider semantics stay outside CLI. |
| Agent turn | `src/agent/`, `src/agent/mod.rs` | Prompt assembly, provider stream, tool continuation, cancellation, session persistence. |
| Providers | `src/providers/` | Codex OAuth vs custom OpenAI-compatible transports, request bodies, SSE, retries, redaction. |
| Tools/skills/subagents | `src/tools/`, `src/skills/`, `src/subagents/`, `src/tool_display.rs` | Built-in dispatch, cwd/root safety, skills, bounded child runs, display metadata. |
| Mission Control TUI | `src/tui/` | Ratatui display/input/events only; provider work stays in shared runtime. |
| Rendering/output | `src/rendering/`, `src/output.rs`, `src/tui/render/` | Markdown/code/diff/plain projection and redacted presentation. |
| Sessions/context/cache | `src/sessions/`, `src/context/`, `src/persistence.rs` | JSONL, structured replay, cache keys, atomic writes. |
| Prompt/profile docs | `prompts/`, `src/instructions/`, `src/primary_agents.rs`, `src/subagents/profiles.rs` | Runtime prompt fragments and profile discovery. |
| Governance | `docs/prd/`, `docs/adr/`, `docs/rfc/`, `docs/release.md` | Shipped decisions and product scope; `docs/plans/**` is historical sequencing. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `run_from_env` | fn | `src/lib.rs` | Public binary entry. |
| `CliArgs` / `run` | struct/fn | `src/cli/mod.rs` | Mode routing and CLI flags. |
| `AgentSession` | struct | `src/agent/mod.rs` | Main turn/session boundary. |
| `ToolRuntime` | struct | `src/tools/mod.rs` | Built-in tool dispatch and safety settings. |
| `OpenAiCodexProvider` / `OpenAiCompatibleProvider` | structs | `src/providers/openai.rs` | Provider transports. |
| `SessionManager` | struct | `src/sessions/mod.rs` | JSONL session lifecycle. |
| `Settings` | struct | `src/config/settings.rs` | Non-secret config model. |
| `ThinkingLevel` | enum | `src/thinking.rs` | Public reasoning-effort config type. |

## CONVENTIONS
- User-visible flags, slash commands, auth, output, session semantics, prompts, skills, rendering, limits: update README plus focused tests.
- Durable writes go through `persistence::atomic_write*`; auth material stays provider-keyed and private.
- Public exports in `src/lib.rs` are intentional compatibility surface; new exports need integration-test or external-use evidence.
- Prefer focused module tests plus `tests/foundation.rs`; avoid new test topology for one regression.
- Prompt templates in `prompts/*.md` are runtime inputs. Treat like provider-visible code.
- `MC_HOME` selection happens before settings reads. `settings.json` is non-secret; `auth.json` is protected.

## ANTI-PATTERNS (THIS PROJECT)
- Do not log, fixture, snapshot, or document real API keys, OAuth tokens, refresh tokens, account ids, bearer headers, auth codes, or credential bodies.
- Do not widen cwd/root access, child cwd handling, shell execution, subagent limits, skill access, provider loops, hook payloads, event channels, or TUI drain loops without safety coverage.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Do not serialize TUI focus/layout/render state into JSONL sessions or provider payloads.
- Do not add another Cargo binary target; users may define shell aliases externally.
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
- Live OAuth/provider/model-catalog smoke tests need credentials and network; default verification stays credential-free.
- `rg` is optional at runtime but expected for fastest `ffgrep` validation path.
- Nested generated docs exist because `$generate-agent-docs --create-new` explicitly requested hierarchy.
