<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
Blocking Rust runtime for CLI coding-agent turns. Owns CLI orchestration, provider streams, tool execution, session persistence, prompt assembly, rendering, and optional Mission Control TUI.

## STRUCTURE
```text
src/
├── lib.rs              # public crate surface and binary entry
├── bin/magi-code.rs    # only shipped Cargo binary
├── cli/                # flags, print/shell/TUI mode routing
├── config/             # MC_HOME paths, settings, auth metadata, hooks config
├── agent/              # read child doc before turn-flow edits
├── providers/          # read child doc before transport/auth/SSE edits
├── tools/              # read child doc before tool/schema/safety edits
├── tui/                # read child doc before Mission Control edits
├── context/ sessions/  # replay, token budgets, cache, JSONL lifecycle
├── instructions/ skills/ subagents/ commands/ hooks/ shell/
└── rendering/          # markdown/code/diff projection shared by output/TUI
```

## WHERE TO LOOK
| Task | Location | Contract |
|------|----------|----------|
| Startup/modes | `lib.rs`, `bin/magi-code.rs`, `cli/` | One binary enters through `run_from_env()`. |
| Agent turn | `agent/mod.rs`, `agent/runner.rs` | Preserve stream → tool call → continuation ordering. |
| Context/session | `context/`, `sessions/`, `persistence.rs` | Structured replay, JSONL append, token budget/cache, atomic writes. |
| Config/auth/model | `config/`, `login.rs`, `model_catalog.rs`, `thinking.rs` | `MC_HOME`, provider-keyed auth, catalog cache, reasoning effort. |
| Instructions/prompts/skills | `instructions/mod.rs`, `skills/mod.rs`, `../prompts/` | Deterministic discovery, disabled filtering, prompt-template validation. |
| Display | `output.rs`, `rendering/`, `tool_display.rs` | Redaction, metadata, previews, screenshots. |
| Bash mode | `bash_mode.rs`, `cli/interactive.rs`, `tui/` | Bang-prefixed transient shell path, not session persistence. |

## CONVENTIONS
- Keep runtime blocking/synchronous unless ADR changes architecture.
- Keep CLI as orchestration glue; provider/tool/session semantics live below it.
- Use typed structs at internal seams; keep raw `serde_json::Value` near provider/tool payload boundaries.
- Recoverable runtime diagnostics return explicit errors, not panics.
- Add focused module tests when touching safety, session replay, tool lifecycle, provider request shape, or TUI drains.
- TUI state is display-only; shared runtime owns execution truth.

## ANTI-PATTERNS
- Do not bypass `agent/runner.rs` with another provider-driving loop.
- Do not widen cwd/root/session paths, shell execution, subagent nesting, skill exposure, hook payloads, provider loops, or event drains without focused coverage.
- Do not add public crate exports without `tests/foundation.rs` or external-use evidence.
- Do not leak hidden reasoning, raw SSE with credentials, API keys, OAuth tokens, auth codes, account ids, bearer headers, or credential bodies.
