<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/state KNOWLEDGE BASE

## OVERVIEW
Display-only Mission Control state: normalized-event reducers, activity/transcript projections, focus/layout/scroll, modal state, and render-cache invalidation.

## WHERE TO LOOK
| Need | Path | Signal |
|------|------|-------|
| Module/reducers | `mod.rs` | `MissionControlState`, enums, `apply_output_event`, cache hooks. |
| Activity | `activity_state.rs` | Nodes, roots, children, subagent rows, tool lines. |
| Transcript | `transcript_state.rs` | Context usage, tool metadata, transient status filtering. |
| Modals/prompt | `modal.rs`, `prompt_state.rs` | Selection/input affordances and run lifecycle. |
| Primary agents/tests | `primary_agent_state.rs`, `tests/` | Projection and transition coverage; no child guide. |

## CONVENTIONS
- `MissionControlState` is UI projection, not execution truth. Reducers consume normalized events; provider/tool/session policy remains outside.
- `apply_output_event` updates transcript, tool rows, assistant/thinking deltas, and context usage. Final events reconcile complete text; preview loss may be partial.
- Clear live assistant/thinking redaction buffers at hard stream boundaries before non-stream rows.
- Activity ids back tree selection, transcript links, and active-tool replacement. Invalidate caches whenever source rows change.
- Modal structs contain selection, scroll, and input affordances only; controller/input owns commands and durable writes.

## ANTI-PATTERNS
- Do not serialize focus, layout, selected rows, scroll, modal, toast, cursor, or render caches into sessions, settings, provider payloads, or cache keys.
- Do not add auth, request shaping, tool dispatch, or replay logic here.
- Do not treat dropped previews as data loss, leave indices unchecked after row removal, or render raw control sequences.
- Keep selected rows and scroll offsets clamped after every reducer replacement/removal.
- Treat modal previews as navigation summaries, not durable session records.
- Add a focused reducer test for each state-transition regression.
- Keep display-only state crate-private unless an external seam is proven.
- State changes must remain reconstructible from normalized final/critical events.
