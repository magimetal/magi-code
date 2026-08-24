<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/tui/render/modals KNOWLEDGE BASE

## OVERVIEW
Ratatui modal projections and geometry helpers for auth, provider/model, sessions, skills, tools, usage, rewind, MCP, and system-prompt views.

## STRUCTURE
```text
src/tui/render/modals/
├── mod.rs           # modal dispatch, shared geometry, common styles
├── auth.rs          # login/logout/custom-provider display
├── mcp.rs           # MCP server/tool status display
├── model.rs         # model/provider selection
├── models.rs        # model list rows
├── sessions.rs      # session picker rows/details
├── skills.rs        # skill picker
├── subagents.rs     # primary/child agent selection
├── system_prompt.rs # system prompt view
├── tools.rs         # tool list/details
├── usage.rs         # context/token usage
└── rewind.rs        # rewind confirmation/display
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Dispatch/areas | `mod.rs` | Modal selection, geometry, shared projection helpers. |
| Durable workflows | modal files + `controller/app/` | Modal only displays; controller/runtime performs actions. |
| Text safety | all files | Redact/sanitize before spans, details, and snapshots. |

## CONVENTIONS
- Modal functions are pure projections of display state and bounded local data. Input hit targets may use shared area calculators.
- Keep selection/scroll/input affordances separate from settings/auth/session writes; return controller actions rather than mutating runtime state.
- Guard tiny terminal areas, keep row indices valid, window long lists, and preserve stable labels for input/help/tests.
- Never assume TestBackend proves real terminal compatibility or clipboard/browser behavior.

## ANTI-PATTERNS
- Do not call providers/tools/workers or write config/session data from modal renderers.
- Do not persist modal state, render caches, credentials, raw URLs, or unredacted diagnostics.
- Do not render control sequences or duplicate domain projection logic that belongs in shared transcript/display helpers.
