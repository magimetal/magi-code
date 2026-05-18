<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
Synchronous Rust runtime. CLI assembles config/instructions/skills/session state, agent runner streams provider turns, tools mutate under cwd/root guards, and output events feed classic CLI plus Mission Control TUI.

## STRUCTURE
```text
src/
├── lib.rs                # public crate surface and shared binary entry
├── cli/                  # Clap/env/settings/auth/session mode selection
├── agent.rs              # prompt/context assembly and tool-call continuation
├── agent_runner.rs       # single streaming provider-turn runner
├── tools/                # read child doc before mutation/shell/tool schema edits
├── providers/            # read child doc before transport/auth/SSE edits
├── tui/                  # read child doc before Mission Control edits
├── output.rs             # redaction, renderer events, activity metadata
├── subagents/            # bounded parallel child sessions
└── config/ context/ sessions/ instructions/ skills/ commands/ rendering/
```

## WHERE TO LOOK
| Need | Start Here | Contract |
|------|------------|----------|
| Startup flow | `lib.rs`, `cli/mod.rs` | The `magi-code` bin calls `run_from_env`; `cli::run` owns cwd, config, roots, mode. |
| Print/shell modes | `cli/print.rs`, `cli/interactive.rs`, `shell.rs` | Keep slash commands and one-shot output script-safe. |
| Prompt turn | `agent.rs`, `agent_runner.rs` | Preserve streaming/tool-result continuation order. |
| Context/session | `context/mod.rs`, `sessions/mod.rs`, `persistence.rs` | Token estimates, context cache, JSONL append, atomic writes. |
| Runtime config | `config/mod.rs` | `MC_HOME`, settings/auth precedence, provider-keyed credentials. |
| Instructions/skills | `instructions/mod.rs`, `skills/mod.rs` | Explicit roots only; deterministic diagnostics. |
| Display pipeline | `output.rs`, `rendering/`, `tool_display.rs` | Redact secrets before surfacing events/text. |

## CONVENTIONS
- Stay blocking/synchronous unless an ADR changes the architecture.
- Keep module boundaries flat until a directory owns a real seam.
- Use typed structs at internal seams; reserve `serde_json::Value` for provider/tool payload internals.
- Update README plus tests for user-visible flags, auth, session, output, command, and limit changes.
- Do not add public crate exports without integration-test or external import need.
- Recoverable runtime/CLI diagnostics should be explicit, not panics.

## ANTI-PATTERNS
- Do not duplicate provider, tool, or TUI child-doc rules here; read the relevant child doc first.
- Do not bypass `agent_runner.rs` for another provider-driving surface.
- Do not widen cwd/root/session paths, shell execution, subagent nesting, or event-drain loops without focused safety tests.
- Do not serialize TUI display state into sessions/provider messages.
- Do not leak hidden reasoning, raw SSE with credentials, API keys, OAuth tokens, account ids, or bearer headers.
