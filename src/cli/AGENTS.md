<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/cli KNOWLEDGE BASE

## OVERVIEW
CLI boundary for Clap-like argument parsing, validation, mode selection, output selection, sessions, MCP, prompt dumps, and diagnostics. It routes work; runtime modules own behavior.

## STRUCTURE
```text
src/cli/
├── mod.rs          # args and top-level run routing
├── validation.rs   # cross-flag and mode validation
├── interactive.rs  # interactive/TUI startup
├── print.rs        # non-interactive transcript path
├── output.rs       # output-mode selection
├── sessions.rs     # session list/resume/prune routes
├── mcp.rs          # MCP setup route
├── diagnostics.rs  # diagnostic commands
└── dump_prompt.rs  # redacted prompt preview route
```

## WHERE TO LOOK
| Need | File | Signal |
|------|------|--------|
| Flags/modes | `mod.rs`, `validation.rs` | Parse once, reject invalid combinations before side effects. |
| Interactive run | `interactive.rs` | TUI/non-TUI startup and runtime handoff. |
| Plain output | `print.rs`, `output.rs` | Transcript mode and renderer selection. |
| Session/MCP | `sessions.rs`, `mcp.rs` | Command routing into owning managers. |
| Prompt/diagnostics | `dump_prompt.rs`, `diagnostics.rs` | Bounded, redacted inspection paths. |

## CONVENTIONS
- Keep CLI glue thin: parse flags, select mode, construct the runtime boundary, and return user-visible errors.
- Provider/auth/model precedence and tool/session semantics belong below `cli/`; do not recreate them in flag handlers.
- Validate path, output, provider, and mode combinations before creating sessions, starting workers, or opening providers.
- Preserve stable flag names, exit behavior, output-mode distinctions, and redacted diagnostics when changing the interface.
- Interactive workers stay on the blocking runtime/thread path; TUI launch does not introduce a second agent loop.

## ANTI-PATTERNS
- Do not drive provider streams, dispatch tools, or write session JSONL directly from CLI parsing code.
- Do not expose secrets in `--help`, prompt dumps, errors, or diagnostic output.
- Do not add a second binary target or silently reinterpret an invalid flag combination.
