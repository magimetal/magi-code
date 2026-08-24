<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/commands KNOWLEDGE BASE

## OVERVIEW
Slash-command runtime: parse command text, apply session/prompt controls, and return explicit command outcomes to the active agent or TUI controller.

## STRUCTURE
```text
src/commands/
├── mod.rs       # command names, parsing, dispatch surface
├── runtime.rs   # command execution against runtime/session state
└── rewind.rs    # rewind/restore command behavior
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Command grammar | `mod.rs` | Stable names, argument parsing, unknown-command errors. |
| Runtime effects | `runtime.rs` | Session, settings, prompt, and control actions. |
| Rewind | `rewind.rs` | Validated target and durable session transition. |

## CONVENTIONS
- Parse slash commands before ordinary prompt submission and keep command arguments bounded.
- Return typed outcomes for the caller to render or route; do not mutate TUI state directly.
- Route session writes through session/config boundaries and preserve redaction, locking, and cancellation semantics.
- Keep provider-visible prompt text separate from command status, local diagnostics, and display-only metadata.
- Add focused coverage for command aliases, malformed arguments, state transitions, and user-visible errors.

## ANTI-PATTERNS
- Do not hide a command failure as a normal prompt, silently drop an invalid rewind target, or bypass session durability.
- Do not put provider request construction, tool dispatch, auth storage, or terminal rendering in this module.
- Do not expose raw session contents, credentials, or unbounded command output in results.
