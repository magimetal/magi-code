# src/tui/input agent guide

## Overview

This directory translates semantic terminal input—keys, paste, mouse, clipboard, modal navigation, completion, and submit gestures—into controller-facing commands and actions.

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Input boundary | `mod.rs` | `InputCommand`, action/display split, viewport routing, and command classification. |
| Key routing | `keybindings.rs` | Chords, command names, and help labels. |
| Submit | `submit_command.rs` | Enter/send, command extraction, multiline rules, and startup submission. |
| Completion sources | `autocomplete_sources.rs` | Slash/skill/file/context candidates, cwd-relative paths, and ignore filtering. |
| Shared completion state | `../autocomplete.rs` | Candidate kinds, token ranges, matching, selection, and replacement text. |
| Shared text selection | `../selection.rs` | Prompt/transcript positions and normalized byte ranges. |
| Mouse/clipboard/modals | `mouse.rs`, `clipboard.rs`, `modal.rs` | Hit tests, focus, modal-local routing, and terminal clipboard. |

## Local conventions

- Map raw semantic events to explicit commands before state effects; modal handlers consume keys before global shortcuts.
- Input owns focus, cursor, prompt text, selection intent, scroll intent, modal intent, and completion—not provider, tool, auth, session, or model semantics.
- Keep key names stable for help/tests. Preserve cursor movement, selection, paste boundaries, multiline submit, and cwd-relative autocomplete behavior.
- Autocomplete respects `.gitignore`, hidden-file settings, and allowed cwd/root boundaries. Submit, cancel, focus, scroll, and copy go through controller actions.
- Keep raw terminal decoding upstream. Do not log raw clipboard, prompt, or path data; add focused coverage when action ordering or boundaries change.

## Boundaries

- Do not mutate `MissionControlState` from input helpers, bypass controller flow, scan outside allowed roots, or duplicate binding truth in help and handlers.
- Do not put provider shaping, tool dispatch, session persistence, or terminal escape parsing here.
