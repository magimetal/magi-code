# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD (if present)

# PROJECT GUIDANCE

## Overview
Rust 2024 local CLI coding-agent crate. Ships one Cargo binary, `magi-code`; library `magi_code` exposes `run_from_env()` plus compatibility modules while provider/tool/TUI/subagent internals stay crate-private.

Root `AGENTS.md` and `AGENTS_CUSTOM.MD` are the only repository guidance files. Do not add or rely on nested `AGENTS.md` or `AGENTS_CUSTOM.MD`; older `docs/plans/**` references to nested guidance are historical execution notes.

## Where to look
| Task | Location | Notes |
|------|----------|-------|
| Entrypoint | `src/lib.rs`, `src/bin/magi-code.rs` | Binary enters through `run_from_env()`. No in-repo short alias bin. |
| CLI modes/auth/settings | `src/cli/`, `src/config/`, `src/login.rs`, `src/model_catalog.rs` | Clap/env/settings/auth/session routing; keep provider/tool semantics outside CLI. |
| Agent turn | `src/agent/mod.rs`, `src/agent/runner.rs`, `src/agent/` | Prompt assembly, provider stream, tool continuation, cancellation. |
| Providers | `src/providers/` | Codex OAuth and custom OpenAI-compatible transports, request bodies, SSE, retries, redaction. |
| Tools/skills/subagents | `src/tools/`, `src/skills/`, `src/subagents/`, `src/tool_display.rs` | Built-in tool dispatch, cwd/root safety, skills, bounded subagents, display metadata. |
| Mission Control TUI | `src/tui/` | Optional ratatui UI; display/input/events only, provider work stays in shared runtime. |
| Rendering | `src/rendering/`, `src/tui/render/` | Markdown/code/diff/plain projection; presentation-only. |
| Sessions/context/cache | `src/sessions/`, `src/context/`, `src/persistence.rs`, `src/sessions/titles.rs` | JSONL, structured replay, cache keys, atomic writes. |
| Prompt/profile docs | `prompts/`, `src/instructions/`, `src/primary_agents.rs`, `src/subagents/profiles.rs` | Runtime prompt fragments and profile discovery. |
| Governance | `docs/prd/`, `docs/adr/`, `docs/rfc/`, `docs/release.md` | PRD/ADR status/indexes are shipped governance; `docs/plans/**` is sequencing history. |

## Core constraints
- Runtime is blocking/synchronous: `reqwest::blocking`, threads, bounded channels. Do not add async casually.
- User-visible flags, slash commands, auth, output, session semantics, prompt behavior, skills, rendering, or limits need README plus focused tests.
- Durable writes go through `persistence::atomic_write*`; auth material stays provider-keyed and private.
- Public crate exports in `src/lib.rs` are intentional compatibility surface; new exports need integration-test or external-use evidence.
- Prefer focused module tests plus `tests/foundation.rs`; avoid new test topology for one regression.
- Prompt templates in `prompts/*.md` are runtime inputs. Treat them like provider-visible code.

## Subsystem guardrails
- CLI stays orchestration glue. Preserve script-safe print output, `CommandRegistry` parity, and standalone `--update` behavior.
- Config keeps `MC_HOME` selection before settings reads; `settings.json` is non-secret; `auth.json` is provider-keyed and protected.
- Providers keep Codex OAuth transport separate from custom providers. Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- Agent flow preserves assistant delta flush, provider response item ordering, duplicate tool-call suppression, tool lifecycle events, and continuation semantics.
- Tools scope filesystem operations to runtime cwd/root before disk access; keep mutation locks, exact edit semantics, shell timeouts, process-tree termination, bounded output, and `ffgrep` limits.
- Hooks are local wrappers; provider-visible tool results must not include hook diagnostics or raw hook payloads.
- Rendering is deterministic and presentation-only. Redact before text becomes metadata, transcript output, rendered content, or previews.
- TUI `MissionControlState` is display-only; do not serialize focus/layout/modal/scroll/toast/render state into sessions or provider payloads. Critical events must not be lossy; preview deltas may drop.
- Parallel subagent dispatch remains bounded and explicit; do not bypass `ToolDispatchContext` or child cwd safety.
- Governance status changes require document body and README index agreement, with PRD/ADR cross-links when both exist.

## Anti-patterns
- Do not log, fixture, snapshot, or document real API keys, OAuth tokens, refresh tokens, account ids, bearer headers, auth codes, or credential bodies.
- Do not widen cwd/root access, child cwd handling, shell execution, subagent limits, skill access, provider loops, hook payloads, event channels, or TUI drain loops without focused safety coverage.
- Do not serialize TUI focus/layout/render state into JSONL sessions or provider payloads.
- Do not treat `docs/plans` as shipped truth when source, README, PRD/ADR indexes, or tests disagree.
- Do not add another Cargo binary target; users may define shell aliases externally.
- Do not create compatibility shim nested AGENTS files.

## Commands
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

## Notes
- Live OAuth/provider/model-catalog smoke tests need credentials and network; default verification stays credential-free.
- `rg` is optional at runtime but expected for fastest `ffgrep` validation path.
