# Input agent guide

## Where to look

| Task | Location |
| --- | --- |
| Command facade and action/display split | `../input.rs`; viewport types: `viewports.rs` |
| Binding truth and help labels | `keybindings.rs` |
| Key classification and command mapping | `classify.rs`, `keys.rs`, `binding_commands.rs` |
| Enter/send and multiline parsing | `submit_command.rs` |
| Slash, skill, context, file candidates | `autocomplete_sources.rs` |
| Modal ownership and settings scope | `modal.rs` |
| Hit testing and selection intent | `mouse.rs` |
| Terminal clipboard handoff | `clipboard.rs` |

## Local contracts

- Production classifiers emit commands; controller reducers apply effects. Mutable key-handler wrappers in `../input.rs` are test adapters.
- Other dialogs own input. Header modals share focus with Prompt: letters/numbers/slash autofocus it; unpinned Tab cycles only Prompt/Transcript; clicks focus without reordering. `Alt-A` pins all column modals, adding them after Transcript in the Tab cycle and allowing Transcript selection/scrolling. Pinned modals ignore Esc; autocomplete still dismisses with Esc. Editing, paste, submission, and autocomplete work while modals stay open. Rail clicks and `Shift-Tab` preserve the stack; pinned modals hide on Changes and must not capture its input. Close controls and scrolling target the hovered modal independently of keyboard focus; hit tests share rendering geometry, including always-visible Hide hints and header checkboxes in small viewports.
- Derive help labels and behavior from `keybindings.rs`, not independent binding lists.
- Preserve prompt selection, paste boundaries, multiline submission, and command ordering.
- Reuse `../autocomplete.rs` for matching/replacement and `../selection.rs` for byte-range selection models.
- File completion canonicalizes cwd and delegates walking to `crate::tools::autocomplete_file_paths`. Pass the `.gitignore` toggle and both candidate/visited-entry limits; keep traversal policy in that shared tool helper rather than adding a TUI walker.
- Convert only paths under the canonical root to slash-normalized relative candidates, then sort and deduplicate. Walking/canonicalization failure produces no candidates.
- Raw terminal capture belongs in `../controller/input_bridge.rs`. Clipboard, prompt, and path contents must not become debug logs.
