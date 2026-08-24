<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/tools KNOWLEDGE BASE

## OVERVIEW
Built-in tool runtime: canonical dispatch/schema contracts, filesystem containment, mutation locks, bounded shell/search/web/image/subagent bridges, MCP definitions, and provider-safe results.

## STRUCTURE
```text
src/tools/
├── capability.rs, contract.rs # canonical names, order, schema metadata
├── dispatch.rs, args.rs       # typed args and implementation routing
├── runtime.rs                 # cwd/root/settings/locks/limits
├── fs.rs, workspace.rs        # path policies and workspace helpers
├── grep/, hash_edit/          # focused search and edit engines
├── bash.rs, process.rs        # bounded shell/process-tree handling
├── exa.rs, url_fetch.rs, browser.rs, view_image.rs # external bridges
├── skill.rs                   # constrained skill/reference reads
└── mod.rs                     # facade and test-only schema helpers
```

## WHERE TO LOOK
| Need | Location | Contract |
|------|----------|----------|
| Names/schemas | `capability.rs`, `contract.rs`, `args.rs` | Stable canonical order, aliases, fields, caps. |
| Dispatch/runtime | `dispatch.rs`, `runtime.rs` | Typed validation, cwd/root, shared locks, cancellation. |
| Files | `fs.rs`, `workspace.rs` | Existing/write path resolution, containment, symlink policy. |
| Search/edit | `grep/`, `hash_edit/` | Bounded search and hashline recovery. |
| Processes/bridges | `bash.rs`, `process.rs`, external modules | Timeout, output caps, cleanup, redaction. |

## CONVENTIONS
- Resolve all filesystem paths through runtime helpers; enforce canonical containment before mutation, reject final write symlinks, and serialize mutations per normalized path.
- Deserialize loose protocol JSON into typed args immediately. Keep canonical tool names, aliases, schemas, metadata keys, and `MVP_TOOL_CAPABILITIES` order stable.
- Cap output at the implementation boundary for files, processes, searches, web/browser/image content, MCP results, and child summaries. Kill process trees on timeout/cancel/truncation.
- Provider-visible result content stays bounded/sanitized; local display data carries previews/diffs. Dynamic MCP definitions remain validated and filterable.

## ANTI-PATTERNS
- Do not bypass path resolution, setting-gated absolute access, symlink checks, locks, cancellation, or explicit output caps.
- Do not add dispatch names, aliases, schema fields, metadata keys, or order casually.
- Do not route skill reads into arbitrary filesystem access or expose raw tool output/secrets.
