<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../AGENTS_CUSTOM.MD`-->
# FFF PICKER UI KNOWLEDGE BASE

## OVERVIEW
`fff.picker_ui` is the modular Neovim picker: floating windows and prompt, shared state, search/pagination, list and grep rendering, navigation, preview, selection, and cleanup.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Coordinator and public picker operations | `picker_ui.lua` |
| Single shared state table and selection reset | `picker_ui_state.lua` |
| Buffers, windows, keymaps, and focus | `ui_creator.lua` |
| Search, history, grep modes, and pagination | `search_manager.lua`, `grep_renderer.lua` |
| Full-list rendering and cursor-line mapping | `renderer.lua`, `list_renderer.lua` |
| File/grep item rendering and highlights | `file_renderer.lua`, `grep_renderer.lua`, `combo_renderer.lua` |
| Cursor movement, page wrap, and preview scrolling | `navigation.lua` |
| Preview debounce, location highlighting, and titles | `preview_manager.lua` |
| Resize/close and layout decisions | `layout_manager.lua`, `../layout.lua` | Screen layout and prompt/preview placement. |
| Module map and coordinator contract | `README.md` |

## CONVENTIONS
- `picker_ui.lua` wires modules with `module.init(M)`. Stateful modules use one `picker_ui_state.state` table and call back through the parent.
- Prompt position is a layout invariant. Top and bottom prompts reverse list iteration, padding, separators, scroll correction, and cursor mapping; cover both paths in UI tests.
- `list_renderer` maps each item to selectable content even with virtual headers/context lines; the cursor must never land on a virtual header.
- File pagination is page-index based; grep pagination is file-offset based. Preserve prefetch margins, history, suggestion fallbacks, and mode-specific selection.
- Preview updates are debounced; close must clean every window, buffer, timer, namespace, preview state, and focus autocmd. Schedule buffer/window mutations to avoid re-entry.
- Snapshot output is UI behavior. Keep path shortening, separators, scrollbar, prompt-side layout, highlights, and debug scores stable unless the change is intentional.

## ANTI-PATTERNS
- Do not assume the prompt is always at the top or treat list buffer order as screen order.
- Do not put selection/cursor logic in renderer-only modules or index virtual rows as selectable items.
- Do not block the UI on native searches or let a stale timer mutate a closed picker.
- Do not close only the visible window; release all picker resources and focus state.

## COMMANDS
```bash
make test-lua
make test-lua-snap
```
