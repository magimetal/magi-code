<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
`src/` is the runtime root: CLI routing, agent turns, provider transports, tools, sessions, prompt assembly, hooks, output, and Mission Control projection.

## STRUCTURE
```text
src/
├── lib.rs, bin/              # public entry and thin binary shim
├── cli/, commands/           # flags, modes, slash-command routing
├── agent/                    # turns, replay, tool lifecycle, cancellation
├── providers/                # request bodies, auth, streams, timeouts
├── tools/, shell/            # dispatch, filesystem/search, bounded processes
├── sessions/, context/       # JSONL lifecycle, replay, budgets, cache context
├── config/                   # MC_HOME, settings/auth, provider readiness
├── output/, rendering/       # normalized events and terminal projection
├── tui/                      # action/controller boundary and display projection
├── instructions/, skills/    # runtime guidance discovery and assembly
├── hooks/, mcp/, lsp/        # lifecycle hooks, MCP, diagnostics bridge
└── subagents/                # bounded child-agent execution
```

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| Entry/mode routing | `lib.rs`, `bin/`, `cli/` | Keep CLI glue above runtime policy. |
| Turn execution | `agent/` | Provider stream, tool calls, continuation, persistence. |
| Request/stream shape | `providers/` | Keep auth/body quirks provider-local. |
| Tool safety | `tools/`, `shell/` | Cwd bounds, symlinks, locks, process cleanup, caps. |
| Replay/cache | `sessions/`, `context/`, `persistence.rs` | Durable source versus derived context. |
| Provider-visible inputs | `instructions/`, `skills/`, `../prompts/` | Ordering, filtering, and unique source. |
| Display | `output/`, `rendering/`, `tui/` | Events and projection, not execution truth. |

## CONVENTIONS
- Keep typed internal seams and loose JSON at protocol edges. Preserve persistence, redaction, cancellation, and bounded-output contracts in the owning module.
- `cli/` selects modes; it does not own provider, tool, session, or auth semantics. `tui/` displays worker/runtime events and does not become a second runner.
- Public exports need integration-test or external-use evidence. Prompt-visible changes need deterministic ordering and focused verification.

## ANTI-PATTERNS
- Do not bypass the agent runner with ad hoc provider loops or move provider/tool/session policy into CLI/TUI glue.
- Do not add async side paths, unbounded channels, or unbounded child/process work without an architecture and safety decision.
- Do not widen cwd/root access, skip atomic/locked writes, or persist display-only state.
