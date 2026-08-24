<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/input KNOWLEDGE BASE

## OVERVIEW
Terminal input translator for keys, paste, mouse, clipboard, autocomplete, selection, modal navigation, and submit gestures. It emits controller-facing actions.

## WHERE TO LOOK
| Need | Path | Signal |
|------|------|--------|
| Boundary/actions | `mod.rs` | Input handlers and command dispatch seam. |
| Key routing | `keybindings.rs` | Chords, command names, help labels. |
| Submit | `submit_command.rs` | Enter/send, command extraction, multiline rules. |
| Completion | `autocomplete.rs`, `autocomplete_sources.rs` | Ranges, candidates, cwd-relative paths, ignore filtering. |
| Mouse/clipboard | `mouse.rs`, `clipboard.rs` | Hit tests, focus, scroll, terminal clipboard. |
| Modals/selection | `modal.rs`, `selection.rs` | Modal-local navigation and copy spans. |

## CONVENTIONS
- Map raw terminal events to explicit commands before state effects; modal handlers consume keys before global shortcuts.
- Input owns focus, cursor, prompt text, selection, scroll, modal intent, and completion—not provider, tool, auth, session, or model semantics.
- Keep key names stable for help/tests. Preserve cursor movement, selection, paste, multiline submit, and cwd-relative autocomplete behavior.
- Autocomplete respects `.gitignore`, hidden-file settings, and allowed cwd/root boundaries. Mouse clicks select/focus; submit/cancel use controller paths.
- Sanitize at the established display boundary and add focused tests for chords, completion replacement, hit tests, and modal routing.

## ANTI-PATTERNS
- Do not mutate `MissionControlState` from helpers that should return actions.
- Do not put provider shaping, tool dispatch, session persistence, or terminal escape parsing here.
- Do not let keybindings depend on provider/model names, scan outside allowed roots, or duplicate binding truth in help and handlers.
- Do not bypass controller flow for submit, cancel, focus, or scroll, or log raw clipboard/prompt/path data.
- Add focused coverage for cancellation, paste boundaries, and action ordering when input paths change.
- Keep raw terminal decoding upstream; this layer handles semantic input only.
