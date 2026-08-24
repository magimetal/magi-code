<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/sessions KNOWLEDGE BASE

## OVERVIEW
Mission Control session picker command/workflow plus history projection: `commands.rs` owns picker actions, session loading, and bounded previews; `history.rs` maps replayed events into display state.

## STRUCTURE
```text
src/tui/sessions/
├── mod.rs       # picker module boundary and display types
├── commands.rs  # picker commands/workflows, rows, previews, and session switching
└── history.rs   # session event → display projection only
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Picker workflows | `commands.rs` | Picker commands, scoped rows, bounded previews, and session switching. |
| History projection | `history.rs` | Projection-only hydration of bounded session events into display state. |
| Durable source | `../../sessions/` | JSONL/session manager remains authoritative. |

## CONVENTIONS
- `commands.rs` owns picker command/workflow logic and bounded session reads; route durable changes through session/command APIs.
- `history.rs` is projection-only: map bounded session events into display state without writes or command execution.
- Treat metadata and previews as cache/navigation data; load durable truth through the session boundary when an action needs it.
- Keep list ordering, selection bounds, preview size, and display labels deterministic. Normalize paths for display without exposing sensitive internals.
- Picker actions return controller commands; opening, resuming, pruning, or rewinding use explicit command/session runtime boundaries.
- Sanitize preview text and preserve redaction/byte caps. Missing or corrupt metadata should degrade to a bounded row, not crash the TUI.

## ANTI-PATTERNS
- Do not write JSONL, trust stale sidecars as truth, or embed full session content in UI state.
- Do not render malformed line text, credentials, raw provider data, or unbounded previews.
- Do not let history projection execute commands or let a picker bypass action routing.

