<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/controller KNOWLEDGE BASE

## OVERVIEW
Mission Control controller: event drain, action dispatch, redraw pacing, input bridge, worker lifecycle, and side-effectful UI commands.

## STRUCTURE
```text
src/tui/controller/
├── mod.rs, app_support.rs  # boundary, picker sizing, browser/activity helpers
├── drain.rs                # event application and `DrainResult`
├── pacing.rs               # redraw intent, blink/timer, scroll coalescing
└── app/                    # `MissionControlApp` split implementations
    ├── mod.rs              # loop and app state
    ├── auth.rs, catalog.rs # login/provider and model selection
    ├── compaction.rs       # compaction worker
    ├── modals.rs           # picker actions
    ├── submit.rs           # prompt/slash/steering and worker spawn
    └── workers.rs          # cancel/join/reconcile/timeout
```

## WHERE TO LOOK
| Need | Path | Signal |
|------|------|-------|
| Main loop | `app/mod.rs::run()` | Event select, drain, draw, input, timer. |
| Event state effects | `drain.rs` | Output/activity/control → reducers and redraw intent. |
| Submit | `app/submit.rs` | Prompt, slash command, steering, worker start. |
| Worker lifecycle | `app/workers.rs` | Cancellation, join polling, final reconciliation, detach timeout. |
| Auth/catalog | `app/auth.rs`, `app/catalog.rs` | UI workflows that call runtime boundaries. |

## CONVENTIONS
- Input handlers produce explicit controller actions; reducers apply display effects. Do not use direct global state mutation as the boundary.
- Worker threads are tracked and polled with `is_finished()`; cancellation uses the shared atomic flag and joins never block the main loop.
- `DrainResult` is the event-application contract. Keep redraw/pacing decisions bounded and preserve critical event reconciliation.

## ANTI-PATTERNS
- Do not block on worker joins, bypass `DrainResult`, spawn provider work outside `WorkerState`, or make input fire provider work directly.
- Do not let paste-burst or scroll coalescing alter modal routing or cross pane boundaries.
