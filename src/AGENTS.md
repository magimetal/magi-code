<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
Blocking Rust runtime for CLI coding-agent turns. CLI assembles config/instructions/skills/session state, agent runner streams provider events, tools execute under safety guards, and output feeds print/shell/TUI surfaces.

## STRUCTURE
```text
src/
├── lib.rs                # public crate surface and shared binary entry
├── bin/magi-code.rs      # only shipped Cargo binary
├── cli/                  # read child doc before flag/auth/mode changes
├── config/               # read child doc before settings/auth/path changes
├── agent.rs agent/       # prompt assembly, structured replay, continuation helpers
├── agent_runner.rs       # provider-turn runner used by CLI and TUI
├── providers/            # read child doc before transport/auth/SSE edits
├── tools/                # read child doc before mutation/shell/schema edits
├── tui/                  # read child doc before Mission Control edits
├── rendering/            # read child doc before markdown/diff/highlight edits
├── output.rs             # redaction, visible blocks, activity metadata
├── hooks.rs              # local before/after tool-call hook runtime
├── model_catalog.rs      # provider model discovery/cache/selection
├── primary_agents.rs     # main-assistant profile discovery and prompt append
├── session_titles.rs     # append-only friendly session title metadata
└── context/ sessions/ instructions/ skills/ subagents/ commands/
```

## WHERE TO LOOK
| Need | Start Here | Contract |
|------|------------|----------|
| Startup | `lib.rs`, `bin/magi-code.rs`, `cli/mod.rs` | One shipped bin enters through `run_from_env()`. |
| Agent turn | `agent.rs`, `agent_runner.rs`, `agent/` | Preserve stream → tool call → continuation ordering. |
| Context/session | `context/mod.rs`, `sessions/mod.rs`, `persistence.rs` | Full structured replay, cache keys, JSONL append, atomic writes. |
| Config/auth/model | `config/`, `login.rs`, `model_catalog.rs`, `thinking.rs` | `MC_HOME`, provider-keyed auth, custom/catalog models, reasoning effort. |
| Instructions/skills/prompts | `instructions/mod.rs`, `skills/mod.rs`, `../prompts/` | Explicit roots, disabled filtering, deterministic diagnostics. |
| Commands | `commands/mod.rs`, `shell.rs`, `cli/interactive.rs` | Slash command parity plus TUI-only diagnostics. |
| Profiles/subagents | `primary_agents.rs`, `subagents/` | Main-agent prompt append vs bounded child delegation. |
| Display | `output.rs`, `rendering/`, `tool_display.rs` | Redact before user-visible text or metadata. |

## CONVENTIONS
- Stay blocking/synchronous unless an ADR changes runtime architecture.
- Keep module boundaries flat until a directory owns a real seam.
- Use typed structs at internal seams; reserve `serde_json::Value` for provider/tool payload internals.
- Update README plus tests for user-visible flags, auth, sessions, output, commands, rendering, prompts, skills, and limits.
- Do not add public crate exports without integration-test or external import need.
- Recoverable runtime/CLI diagnostics should be explicit, not panics.
- TUI state is display-only; provider/session/tool semantics stay in shared runtime modules.

## ANTI-PATTERNS
- Do not duplicate child-doc rules here; read matching child doc first.
- Do not bypass `agent_runner.rs` for another provider-driving surface.
- Do not widen cwd/root/session paths, shell execution, subagent nesting, skill exposure, hook payloads, provider loops, or event-drain loops without focused safety tests.
- Do not serialize TUI display state into sessions/provider messages.
- Do not leak hidden reasoning, raw SSE with credentials, API keys, OAuth tokens, auth codes, account ids, or bearer headers.
