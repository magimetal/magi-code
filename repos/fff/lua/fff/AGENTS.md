<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF LUA API KNOWLEDGE BASE

## OVERVIEW
`lua/fff` is the Neovim-facing API and lifecycle layer. It owns configuration, lazy Rust initialization, public search commands, directory changes, cache controls, and integration with the picker UI.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Public setup, file search, live grep, cache and scan commands | `main.lua` |
| Lazy init, global autocmds, cwd changes, and shared state | `core.lua` |
| Defaults, validation, migrations, layout/grep/frecency settings | `conf.lua` |
| Lua-to-native search wrappers and scan metadata | `fuzzy.lua`, `file_picker/` |
| Native library loading/download fallback | `rust/init.lua`, `download.lua` |
| Preview, path/location, highlights, and utility behavior | `file_picker/`, `location_utils.lua`, `highlights.lua`, `utils.lua` |

## CONVENTIONS
- `main.lua` is the public Lua contract. Use `vim.validate` and typed Lua docs for public inputs; preserve result fields, modes, locations, pagination, and callbacks.
- `core.ensure_initialized()` is idempotent and starts databases/picker lazily. Directory changes are canonicalized and reindexed asynchronously; do not wait on an unrelated old scan.
- Route engine work through `fff.fuzzy`/`fff.file_picker` and the `fff-nvim` bridge. Do not duplicate query parsing or search scoring in Lua.
- Core defaults are narrow, while Lua exposes explicit scope flags: symlink following and filesystem-root scanning are opt-in; home scanning is frontend-configured.
- Keep migration warnings and nested layout/preview/keymap names in `conf.lua` aligned with README and user-facing docs; update README for new public options/highlights/shortcuts.

## ANTI-PATTERNS
- Do not call blocking native scans, database work, or lock-heavy reindex paths on the Neovim event loop.
- Do not silently change public table keys, mode names, callback timing, or default search limits.
- Do not compare raw cwd strings when deciding whether to reindex; canonicalize paths as `core.lua`/`main.lua` do.
- Do not bypass shared picker state or create a second native backend from a Lua helper.

## COMMANDS
```bash
make test-lua
make test-lua-snap
make test-version
```
