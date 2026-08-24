<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/ui

## OVERVIEW
Ratatui rendering components for the sidebar, tabs, panes, mobile layout, menus, dialogs, settings, and notifications.

## STRUCTURE
- `src/ui.rs`: top-level layout, `compute_view*`, and render orchestration.
- `panes.rs`, `tabs.rs`, `sidebar.rs`: main terminal and navigation surfaces.
- `dialogs.rs`, `menus.rs`, `settings.rs`, `navigator.rs`: overlays and modal screens.
- `mobile.rs`, `scrollbar.rs`, `status.rs`: responsive geometry and status affordances.
- `widgets.rs`: shared panel/modal shells and action-button geometry.
- `onboarding.rs`, `release_notes.rs`, `keybind_help.rs`: product overlays.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change layout or pane rectangles | `src/ui.rs`, `panes.rs`, `tabs.rs` | Recompute geometry before drawing. |
| Add a dialog/modal | `dialogs.rs`, `widgets.rs`, `src/app/input/modal.rs` | Reuse the existing shell, areas, buttons, and close behavior. |
| Change sidebar content | `sidebar.rs` | Keep workspace and agent-panel scroll metrics aligned with hit testing. |
| Change small-screen behavior | `mobile.rs` | Keep mobile switcher targets and input handling in sync. |
| Change terminal paint | `panes.rs` and `src/pane/terminal.rs` | UI consumes terminal snapshots; parsing stays in pane code. |

## CONVENTIONS
- `compute_view` may reconcile geometry and pane sizes; `render` should only draw from prepared state.
- Geometry helpers are shared with mouse hit testing; change both callers and tests when rectangles move.
- Use the common palette, panel shell, modal stack, button, scrollbar, and toast patterns.
- Keep rendering resilient to zero-sized or very small terminal areas.

## ANTI-PATTERNS (THIS PROJECT)
- Do not mutate application state from a render function.
- Do not read or parse PTY bytes during rendering.
- Do not invent a one-off modal or close affordance when an existing widget pattern fits.
- Do not add UI coordinates that are not exposed to the corresponding input hit tests.
