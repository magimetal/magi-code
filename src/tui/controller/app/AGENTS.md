# src/tui/controller/app agent guide

## Overview

This directory splits `MissionControlApp` into typed action, reducer, startup, submit, worker, modal, and durable-effect modules. Shared controller lifecycle remains in the parent guide.

## Where to look

| Need | File | Signal |
| --- | --- | --- |
| App state and loop | `mod.rs` | `MissionControlApp`, event loop, request ids, and module wiring. |
| Action contract | `actions.rs`, `reducer.rs` | `ActionContext`, `AppControlFlow`, typed input actions, and session-switch validation. |
| Display effects | `display_reducer.rs` | Display-only command application and copy results. |
| Startup readiness | `startup.rs` | Critical/decorative loads, `PendingStartupPrompt`, paint fence, and bounded joins. |
| Prompt/run flow | `submit.rs`, `workers.rs` | Prompt/slash/steering submission, cancellation, join polling, and final reconciliation. |
| Settings/auth/theme | `modals.rs`, `auth.rs`, `catalog.rs`, `theme.rs` | Picker workflows and owning API handoffs. |
| Compaction and fast mode | `compaction.rs`, `fast_mode_persistence.rs` | Compaction lifecycle and global fast-mode persistence worker. |

## Local conventions

- Keep `InputAction` and `ActionContext` typed and data-only. Route input through `reduce_input_command`/`apply_input_action`; helpers must not mutate app state as a hidden boundary.
- Session-switch completions must match request id and session generation before replacing active state.
- Keep critical startup readiness separate from decorative loads, and require the painted-frame barrier before launching the queued initial prompt.
- Fast-mode writes are global durable effects. Keep pending/request-id matching, worker cleanup, delivered-failure handling, and restart-required retry blocking intact; memory changes follow successful persistence events.
- Modal scope changes preserve global/project separation and refresh derived disabled settings. UI status is sanitized and bounded before display.

## Boundaries

- Do not make reducer/modal state the durable source of truth or persist focus, layout, selection, modal, or other display-only state.
- Do not apply stale worker/session results, let decorative startup data gate readiness, or let a queued prompt bypass its input/paint fence.
