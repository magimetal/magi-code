<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../AGENTS_CUSTOM.MD`-->
# src KNOWLEDGE BASE

## OVERVIEW
`src/` is runtime root: CLI glue, agent loop, provider streams, tool execution, sessions, prompt assembly, output rendering, optional Mission Control TUI, and experimental TUI2 workspace shell.

## STRUCTURE
```text
src/
├── lib.rs                  # crate entry boundary; intentionally small public API
├── bin/magi-code.rs        # thin binary shim
├── cli/                    # arg parsing, validation, print/interactive/TUI/subcommand routing
├── agent/                  # turn loop, prompt build, replay, tool lifecycle, cancellations
├── providers/              # Anthropic/OpenAI/Codex/Claude Code transports and stream parsing
├── tools/                  # built-in tool schemas, dispatch, cwd/root safety, display metadata
├── sessions/ context/      # JSONL lifecycle, replay, cache keys, token/context budgets
├── config/                 # settings/auth paths, config schema, hook/custom-provider/MCP config
├── output/ rendering/      # normalized events, redaction, CLI renderers, markdown/code/diff projection
├── tui/                    # Mission Control input/render/event drain/state/controller
├── tui2/                   # experimental workspace/Nexus Ratatui shell
├── skills/ subagents/      # skill discovery and bounded child-agent execution
├── commands/ hooks/ shell/ # slash commands, hook runtime, shell helpers
├── mcp/                    # MCP client: stdio/HTTP transports, OAuth, tool routing
├── self_update.rs update_check.rs  # GitHub release check, detached install
├── herdr.rs                # herd/coordination reporting helpers
└── instructions/           # runtime instruction discovery/assembly helpers
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Entry/mode routing | `lib.rs`, `bin/`, `cli/` | CLI decides mode; semantics stay below. |
| Parent agent setup | `agent/runner.rs` | Use this path for prompt/tool/profile-ready agents. |
| Turn execution | `agent/mod.rs`, `agent/tool_lifecycle.rs` | Provider stream → tool call → tool result → continuation. |
| Provider request shape | `providers/` | Keep auth/header/body quirks provider-local. |
| Tool safety/dispatch | `tools/`, `shell/` | Cwd bounds, schemas, bash/browser/file tools, hash edit, grep/ast-grep. |
| Session/replay/cache | `sessions/`, `context/`, `persistence.rs` | JSONL append/read, sidecars, structured replay, atomic writes. |
| Config/auth/models | `config/`, `login.rs`, `model_catalog.rs`, `thinking.rs` | MC_HOME, provider-keyed auth, model capabilities. |
| Prompt inputs | `instructions/`, `skills/`, `subagents/`, `../prompts/` | Discovery/filtering before provider payload. |
| User-visible output | `output/`, `rendering/`, `tool_display.rs` | Events, redaction, transcript renderers, display summaries. |
| Mission Control | `tui/` | Stable TUI; UI state only, no provider/session ownership. |
| TUI2 experiment | `tui2/` | Workspace selector/worktree shell behind `--tui-experimental`. |
| Hooks/slash commands | `hooks/`, `commands/` | Runtime extension points; preserve payload/contracts. |
| MCP servers | `mcp/` | Stdio/HTTP transports, OAuth PKCE, JSON-RPC, qualified routing. |

## CONVENTIONS
- Runtime stays blocking/synchronous unless ADR changes architecture.
- `cli/` stays glue: parse, select mode, call runtime; no provider/tool/session policy here.
- `agent/runner.rs` is construction gate for agents needing prompts, tools, skills, subagents, AGENTS context.
- Keep provider details inside `providers/`; expose normalized events/errors upward.
- Keep durable writes behind `persistence.rs`, config write helpers, and sessions write path; preserve locking/atomic semantics.
- Use typed structs across internal seams; keep loose JSON near provider/tool protocol edges.
- Add focused tests for safety, session replay, tool lifecycle, provider body shape, hook payloads, TUI drain/render changes.
- TUI/TUI2 own display/input state only. Shared runtime owns execution truth.
- Prompt-visible changes need deterministic ordering and redaction review.

## ANTI-PATTERNS
- Do not bypass `agent/runner.rs` with ad hoc provider-driving loops.
- Do not move provider/tool/session semantics into `cli/`.
- Do not make async runtime changes without architecture decision update.
- Keep cwd/root-sensitive behavior in owning modules (`tools/`, `shell/`, `subagents/`, `skills/`) with focused safety coverage.
- Keep TUI persistence boundaries in `tui/`, `tui2/`, `sessions/`, and provider payload builders explicit when those seams change.
