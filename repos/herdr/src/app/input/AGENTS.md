<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../AGENTS_CUSTOM.MD`-->
# src/app/input

## OVERVIEW
Maps raw terminal input to Herdr modes, hit-tested UI actions, pane forwarding, and text-entry changes.

## STRUCTURE
- `mod.rs`: dispatches keys and paste by `AppState::mode`.
- `mouse.rs`: hit testing, focus, drag/resize, scrollbars, context menus, and pane mouse forwarding.
- `modal.rs`: shared modal actions and keyboard/button bindings.
- `navigate.rs`: navigate-mode movement and terminal-direct navigation.
- `copy_mode.rs`, `selection.rs`: keyboard copy and selection behavior.
- `overlays.rs`, `settings.rs`, `sidebar.rs`, `terminal.rs`: mode-specific handlers.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a key binding path | `mod.rs`, then the mode module | Respect prefix/direct binding semantics from config. |
| Change click behavior | `mouse.rs` | Use computed hit rectangles and preserve modal priority. |
| Add a modal action | `modal.rs` | Define shared keyboard and button bindings together. |
| Change copy movement | `copy_mode.rs`, `selection.rs` | Keep pane text selection separate from sidebar selection. |
| Forward terminal input | `terminal.rs`, `mouse.rs` | Route through `TerminalRuntime`; do not write to a PTY directly. |

## CONVENTIONS
- Dispatch by `Mode`; modal and overlay handlers own their local interaction rules.
- Mouse hit testing uses the geometry prepared by `ui::compute_view` and `AppState` view areas.
- When Herdr captures no mouse, pane-only forwarding still handles app-reported mouse events.
- Platform-specific primary URL-click modifiers are compile-gated and tested in this module.
- Add tests for exact modifier matching, hit-box boundaries, and mode precedence.

## ANTI-PATTERNS (THIS PROJECT)
- Do not use stale or guessed coordinates instead of current computed layout.
- Do not let a background modal or toast steal events from the active overlay.
- Do not forward events to a pane while Herdr owns that click for a menu, split, or resize.
- Do not place terminal parser or agent-detection logic in input handlers.
