<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/app

## OVERVIEW
Application orchestration around `AppState`, terminal runtimes, input, API requests, timers, and app events.

## STRUCTURE
- `mod.rs`: `App`, event loop, render scheduling, and top-level lifecycle.
- `state.rs`: pure `AppState`, modes, view geometry state, settings overlays, and test fixtures.
- `actions.rs`: state-only mutations and notification/state-transition helpers.
- `input/`: crossterm key and mouse routing; see its child guide.
- `api.rs` and `api/`: apply socket API operations to the app.
- `runtime.rs`: drains input/API/event channels and runs scheduled work.
- `worktrees.rs`, `creation.rs`, `session.rs`: workspace creation, worktrees, and session lifecycle.
- `agent_resume.rs`, `agents.rs`, `theme_sync.rs`: cross-cutting app coordination.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add pure state | `state.rs` | Keep it constructible without PTYs. |
| Change a mutation | `actions.rs` | Prefer a small state transition with a colocated test. |
| Change event/timer behavior | `mod.rs`, `runtime.rs` | Preserve channel ownership and render invalidation. |
| Add an API operation | `api.rs`, `api/` | Apply schema validation and emit the matching event/response. |
| Change workspace creation | `creation.rs`, `worktrees.rs` | Reuse workspace/CWD rules instead of spawning directly here. |

## CONVENTIONS
- Keep `AppState` data and pure mutations separate from `App` runtime concerns.
- Mark rendering dirty and notify the render loop when an event changes visible state.
- Use existing mode transitions; input modules translate events rather than inventing state models.
- Background Git/status work returns through app events instead of mutating state from worker code.
- Test helpers such as `AppState::test_new()` and inserted test runtimes are the normal unit-test seam.

## ANTI-PATTERNS (THIS PROJECT)
- Do not put PTY I/O, terminal parsing, or ratatui drawing in `state.rs` or `actions.rs`.
- Do not mutate `AppState` from a worker without routing through the app event path.
- Do not add another all-purpose manager to `App`; extend the existing submodule boundary.
- Do not let API handlers bypass the shared state/action and response paths.
