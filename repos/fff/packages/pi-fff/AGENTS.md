<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# PI-FFF KNOWLEDGE BASE

## OVERVIEW
`@ff-labs/pi-fff` is a Pi extension over `@ff-labs/fff-node`. It registers FFF-backed find/grep/multi-grep tools, bounded output, mode flags, and FFF `@`-mention autocomplete without replacing ordinary completion.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Extension lifecycle, tools, modes, output, and mentions | `src/index.ts` |
| Workspace-relative path and exclusion normalization | `src/query.ts` |
| Extension, mode, lifecycle, and autocomplete tests | `test/extension.test.ts` |
| Package registration and public dependency contract | `package.json` |

## CONVENTIONS
- Modes are `tools-and-ui`, `tools-only`, and `override`; resolve flag > environment > default and select the matching FFF/built-in tool names.
- `ensureFinder()` shares an in-flight creation promise per cwd, uses `aiMode: true`, waits for initial scan, and destroys/replaces the finder on cwd changes.
- Cursors stay opaque and bounded: grep uses native file offsets, while find uses the next page index plus query/limit context.
- Preserve native frecency order, group grep matches by first-seen file, truncate lines, cap annotations, and sample weak fuzzy matches.
- `buildQuery()` normalizes workspace-relative paths, rejects paths outside it, turns directories into parser constraints, and emits normalized `!` exclusions.
- The autocomplete provider handles only `@` prefixes, respects abort signals, and delegates other completion behavior to the current provider.

## ANTI-PATTERNS
- Do not create multiple native finders for concurrent calls or leave the old finder alive after a cwd switch.
- Do not replace the Pi editor component or intercept ordinary completions when FFF is unavailable.
- Do not expose unbounded grep context, cursor internals, or absolute paths outside the workspace.
- Do not reorder native results or make tool names/modes diverge from flags and tests.

## COMMANDS
```bash
cd packages/pi-fff && bun test test/
cd packages/pi-fff && bun run typecheck
make test-bun
```
