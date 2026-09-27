# Tools agent guide

Built-in contracts, routing, filesystem access, and external bridges live here.

## Where to look

| Change | Files |
| --- | --- |
| Canonical registry, schemas, arguments | `capability.rs`, `contract.rs`, `args.rs` |
| Provider descriptions | `capability.rs` |
| Routing and runtime state | `dispatch.rs`, `runtime.rs`, `../tools.rs` |
| Path policy, writes, traversal | `fs.rs`, `workspace.rs`, `fs_cache.rs` |
| Anchored editing and content search | `hash_edit/`, `grep/`; read their local guides |
| AST search and outline | `ast_grep.rs`; `ast_grep/search.rs`, `ast_grep/outline.rs`, `ast_grep/embedded.rs` |
| Process execution | `bash.rs`, `process.rs` |
| Opt-in inferred shell file activity | `bash_file_tracking.rs`; display: `../tui/state/session_files.rs` |
| Public research and page cache | `exa.rs`; URL open uses `url_fetch.rs` |
| Discovered skill references | `skill.rs` |
| Regression coverage | `tests/` and module-local tests |

## Local contracts

- `MVP_TOOL_CAPABILITIES` is the canonical built-in registry, not a directory inventory. Keep its order, aliases, typed arguments, dispatch, descriptions, and schemas aligned.
- `ceiling.rs` intersects persisted task permissions with the runtime; inspection is a deny-by-default allowlist enforced in schemas and dispatch, including MCP and aliases. Never relax it through text or command matching. Trusted hooks/runtime persistence remain outside this tool-level guarantee.
- Resolve paths with each tool's runtime absolute-path setting and filesystem policy; neither blanket root-only checks nor string-prefix checks replace these policies.
- Mutation locks use canonical paths, with lexical normalization for missing paths. Preserve final-symlink rejection, cross-process locks, and atomic writes. `fs.rs` rechecks parents after creation; this reduces races but is not a complete OS sandbox.
- Prose protection runs on prepared before/after content under mutation locks in `fs.rs` and `hash_edit/tool.rs`, before writes. Do not assess raw patch syntax or report service failures as prose defects.
- Keep provider content separate from local `ToolResultDisplay` data. Preserve cancellation and output-limit reporting across bridges.
- Bash file tracking uses bounded background inference and local `inferred_file_activity` metadata. Never feed guesses into `touched_paths`, `changed_paths`, read snapshots, or provider content; preserve inferred labels on replay.
- `read` accepts only local files and discovered skills. Use per-target line selectors only for local files; skill files and references always load in full and reject line selectors. Unselected local reads default to 400 lines. Keep runtime-only `path` alias for replay compatibility.
- `skill.rs` reads discovered skills and contained references, not arbitrary files.
- AST search, read-only rewrite previews, and outline are embedded: no external CLI, project configs, or custom extractors. Preserve bounded reads, bundled outline rules, and cooperative parsing deadlines.
- `find` passes cancellation and traversal bounds to the shared walker. Keep exact-count/completion flags truthful when deadlines, entry limits, and walk diagnostics overlap; paging a partial scan is not scan resumption.

## Web routing

- `exa.rs` selects Codex search from dispatch provider/model context and calls `providers/openai/codex/web_search.rs` under `src/`; other search uses Exa with environment-only `EXA_API_KEY`.
- Codex rejects domain/date filters, returns synthesis/citations without page-cache insertion, and never falls back to Exa on errors. Do not add MCP fallback.
- Direct URL open uses protected `url_fetch.rs` transport without credentials. Cached open is bounded, runtime-local, shared by runtime clones, and never refetches on a miss.
