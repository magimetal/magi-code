<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF MCP KNOWLEDGE BASE

## OVERVIEW
`fff-mcp` is the stdio MCP server. It talks directly to `fff-search`, exposes file discovery and content-search tools, and formats bounded AI-oriented output with opaque pagination cursors.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| MCP tool schemas, handlers, query parsing, pagination | `src/server.rs` |
| Provider-visible search guidance | `src/main.rs` (`MCP_INSTRUCTIONS`) |
| Result budgets, context, definition expansion, formatting | `src/output.rs` |
| Opaque grep/file cursor storage | `src/cursor.rs` |
| Startup, git-root discovery, flags, stdio transport | `src/main.rs` |
| Diagnostics and update notices | `src/healthcheck.rs`, `src/update_check.rs` |

## CONVENTIONS
- `grep` is the default for a known identifier; `find_files` explores names/modules; `multi_grep` is OR search for several identifiers. Keep this synchronized with `MCP_INSTRUCTIONS`.
- Grep constraints are inline; `multi_grep` receives constraints separately. Prefer broad extension/directory constraints and literal identifiers over whole expressions or regex.
- Normalize invalid/non-positive `maxResults` to the documented default. Cursors stay opaque, bounded, and based on core file-offset pagination.
- Output is bounded by line length, file size, matches per file, context, and definition expansion. Preserve read suggestions and definition markers.
- The server discovers a Git worktree when possible, initializes the core picker, and uses direct core calls rather than the C ABI.

## ANTI-PATTERNS
- Do not weaken or contradict `MCP_INSTRUCTIONS`; it is part of the provider-facing tool contract.
- Do not emit unbounded previews, expose cursor internals, or silently broaden the indexed root.
- Do not encourage complex regex/whole-expression searches when a literal identifier or `multi_grep` is sufficient.
- Do not hold a write lock across search or introduce blocking work into the MCP request path without accounting for core lifecycle.

## COMMANDS
```bash
cargo test -p fff-mcp
cargo run -p fff-mcp -- --help
make build
```
