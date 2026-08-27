<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/tui/controller/app KNOWLEDGE BASE

## OVERVIEW
`MissionControlApp` local split: typed actions, reducer effects, startup readiness, modal-scoped settings, and durable-effect handoffs. Shared controller lifecycle stays in the parent guide.

## STRUCTURE
```text
src/tui/controller/app/
├── actions.rs     # ActionContext and app-local control flow
├── reducer.rs     # input action application and session-switch effects
├── startup.rs     # readiness gates, initial prompt, and bounded startup joins
└── modals.rs      # scoped picker rows and settings-effect handoffs
```

## WHERE TO LOOK
| Need | File | Signal |
|------|------|--------|
| Action contract | `actions.rs`, `reducer.rs` | `InputAction`, `ActionContext`, and `AppControlFlow`; input is data only. |
| State effects | `reducer.rs` | `apply_input_action`, session-switch validation, and explicit durable effects. |
| Startup readiness | `startup.rs` | `PendingStartupPrompt`, critical/decorative loads, paint fence, and bounded joins. |
| Modal scopes | `modals.rs` | Global/project rows, selection transitions, and refreshed derived settings. |
| Durable handoff | `reducer.rs`, `modals.rs` | Rewind/settings/session effects call owning APIs and report bounded status. |

## CONVENTIONS
- Keep `InputAction` and `ActionContext` typed and data-only; input helpers do not perform durable work.
- Keep `apply_input_action` as the action application seam; helper methods return bounded state changes or events.
- Session-switch completions must match their request id and generation before replacing the active state.
- `startup.rs` keeps critical readiness separate from decorative loads; `PendingStartupPrompt` waits for a painted frame.
- Modal scope changes preserve global/project separation and refresh effective disabled settings after writes.
- Durable effects call config/session/checkpoint APIs explicitly; UI status is sanitized and bounded before display.

## ANTI-PATTERNS
- Do not mutate app state from key/mouse helpers; produce an `InputAction` and route it through the reducer.
- Do not apply a stale session-switch result after the active request or session generation changes.
- Do not let decorative startup data gate critical readiness or let a queued prompt bypass the paint fence.
- Do not mix global and project settings rows or treat modal rows as durable configuration truth.
- Do not persist focus, layout, modal selection, or other display-only state from this split.
- Do not make reducer/modal state the durable source of truth; report runtime outcomes instead.
