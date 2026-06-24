<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/controller KNOWLEDGE BASE

## OVERVIEW
Main event loop, event drain, input dispatch, worker lifecycle, and side-effectful TUI actions. Owns `MissionControlApp`: mutable runtime boundary between input state and display state.

## STRUCTURE
```text
src/tui/controller/
├── mod.rs             # module boundary, re-exports
├── app_support.rs     # picker sizing, update check spawn, browser open, activity namespace
├── drain.rs           # DrainResult, event application, git-refresh coalescing
├── git_refresh.rs     # GitRefreshCoordinator request coalescing, dedup, completion tracking
├── input_bridge.rs    # TerminalInputBridge crossterm event reader thread
├── pacing.rs          # RedrawIntent, cursor blink, timer math, mouse scroll coalescing
└── app/               # MissionControlApp struct + split impl blocks
    ├── mod.rs         # struct def, run() main loop, paste-burst heuristic
    ├── auth.rs        # login/logout flows, custom provider setup
    ├── catalog.rs     # model picker and model selection
    ├── compaction.rs  # /compact session compaction worker
    ├── git.rs         # git pane refresh, steering feedback sync
    ├── modals.rs      # skills/sessions/thinking/primary-agent pickers
    ├── submit.rs      # prompt submit, slash commands, steering queue, worker spawn
    └── workers.rs     # worker join, cancel, reconcile, timeout
```

## WHERE TO LOOK
| Need | Path | Signal |
|------|------|--------|
| Main loop | `app/mod.rs::run()` | Event select, drain, draw, input dispatch, timer. |
| Submit/commands | `app/submit.rs` | Slash commands, prompt submission, worker thread spawn. |
| Worker lifecycle | `app/workers.rs` | Join, cancel, reconcile outcome, timeout detach. |
| Auth flows | `app/auth.rs` | Login/logout, OAuth callback, custom provider wizard. |
| Git refresh | `git_refresh.rs`, `app/git.rs` | Request coalescing, worker spawn, steering feedback. |
| Event drain | `drain.rs` | `drain_tui_events`, output/activity/control application. |
| Redraw control | `pacing.rs` | `RedrawIntent`, blink/timer, mouse scroll batching. |

## CONVENTIONS
- `MissionControlApp` owns mutable runtime state: config, skills, commands, worker handle, git refresh coordinator, steering.
- `MissionControlState` from `state/` is display-only; app mutates it through controller methods.
- Worker threads communicate via `Sender<TuiEvent>`; final events stored in `WorkerOutcomeState`.
- `DrainResult` aggregates changed/run_finished/git_refresh/steering signals from batch event drain.
- Paste-burst heuristic: bare Enter within 10ms of last key = newline, not submit; disabled for active modals.
- Mouse scroll coalesces consecutive same-pane scroll events into one delta.
- `GitRefreshCoordinator` dedups overlapping refreshes and queues sequential follow-up work.
- Worker spawn is fire-and-forget; completion detected via `handle.is_finished()` poll in main loop.
- Cancellation sets `AtomicBool`; worker checks before provider call and during streaming.
- Steering feedback syncs from pending count changes.

## ANTI-PATTERNS
- Do not mutate `MissionControlState` directly from input handlers; route through controller actions.
- Do not block main loop on worker joins; use timeout detach.
- Do not spawn provider work outside `WorkerState` tracking.
- Do not bypass `DrainResult` for event-application state changes.
- Do not let paste-burst heuristic fire during active modals.
- Do not coalesce mouse scroll across different panes.
