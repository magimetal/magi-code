# src/tui/controller agent guide

## Overview

The controller owns Mission Control's event drain, action dispatch, redraw pacing, input bridge, worker lifecycle, and side-effectful UI commands.

## Structure

```text
src/tui/controller/
├── mod.rs, app_support.rs  # controller boundary and shared UI helpers
├── drain.rs                # event application and `DrainResult`
├── pacing.rs               # redraw intent, blink/timer, and scroll coalescing
└── app/                    # `MissionControlApp` split implementations
    ├── mod.rs               # loop, app state, and module wiring
    ├── actions.rs           # action context and control flow
    ├── display_reducer.rs   # display-only command application
    ├── reducer.rs           # input actions and session-switch effects
    ├── startup.rs           # readiness and initial-prompt fence
    ├── submit.rs            # prompt, slash, steering, and worker start
    ├── workers.rs           # cancel/join/reconcile/timeout
    ├── fast_mode_persistence.rs # global fast-mode save worker and failures
    └── auth.rs, catalog.rs, compaction.rs, modals.rs, theme.rs # workflows
```

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Main loop | `app/mod.rs::run()` | Event select, bounded drain, draw, input, and timer. |
| Event effects | `drain.rs` | Output/activity/control → state reducers and redraw intent. |
| Input actions | `app/actions.rs`, `app/reducer.rs` | Typed context, app control flow, state effects, and session validation. |
| Startup | `app/startup.rs` | Critical/decorative readiness, paint fence, and bounded joins. |
| Run lifecycle | `app/submit.rs`, `app/workers.rs` | Prompt submission, cancellation, completion, and final reconciliation. |
| Durable UI handoffs | `app/fast_mode_persistence.rs`, `app/modals.rs`, `app/auth.rs`, `app/theme.rs` | Worker-backed settings/auth/theme effects and bounded status. |

## Local conventions

- Input handlers emit actions; reducers apply display effects and explicitly call owning runtime/config/session APIs for durable work.
- Worker threads are tracked and polled with `is_finished()`; cancellation uses the shared atomic flag and the main loop never blocks on joins.
- Keep `DrainResult` as the event-application contract. Preserve critical-event reconciliation and bounded redraw/pacing decisions.
- Fast-mode persistence keeps request identity, pending state, cleanup, and failure handling in its dedicated runtime; do not update durable state optimistically.

## Boundaries

- Do not spawn provider work outside the worker path, block on joins, bypass `DrainResult`, or let input helpers perform durable work directly.
- Do not let stale session results, modal scope changes, or paste/scroll coalescing cross their request, pane, or reducer boundaries.
