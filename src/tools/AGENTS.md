# Tools agent guide

Built-in tool contracts, routing, filesystem access, and external bridges live here.

## Where to look

| Change | Files |
| --- | --- |
| Names, schema, limits | `capability.rs`, `contract.rs`, `args.rs` |
| Prompt descriptions | `descriptions.rs`, `../../prompts/tools/` |
| Routing and runtime state | `dispatch.rs`, `runtime.rs`, `mod.rs` |
| Paths and mutations | `fs.rs`, `workspace.rs`, `fs_cache.rs` |
| Anchored editing and content search | `hash_edit/`, `grep/`; read their local guides |
| AST search and outline | `ast_grep.rs`; `ast_grep/outline.rs` owns bounded structured output parsing and isolated outline config |
| Process execution | `bash.rs`, `process.rs` |
| Skill references | `skill.rs` |
| Regression coverage | `tests/` and module-local tests |

## Local contracts

- Keep capability names/order, aliases, typed arguments, dispatch, and schema metadata aligned. `MVP_TOOL_CAPABILITIES` is the canonical built-in list, not a directory inventory.
- `descriptions.rs` selects separate read/bash/browser wording when web extraction is available. Update both description variants when their shared contract changes.
- Use the runtime's per-tool absolute-path settings and filesystem resolvers. Do not replace them with a blanket root-only rule or a string-prefix check.
- Mutation locks use canonical paths, falling back to lexical normalization for missing files. Preserve final-symlink rejection, cross-process locking, and atomic writes.
- `fs.rs` rechecks parents after creation; this reduces path races but is not a complete OS sandbox.
- Keep provider result content separate from local `ToolResultDisplay` data; preserve output-limit and cancellation reporting at each bridge.
- `skill.rs` reads only discovered skills and contained references. It is not an alternate arbitrary-file reader.
