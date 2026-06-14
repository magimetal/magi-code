<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/tools KNOWLEDGE BASE

## OVERVIEW
Built-in provider tool runtime. Owns dispatch names, JSON args, cwd/root containment, file mutation locks, bounded shell output/timeouts, grep/FFF search, skill reads, subagent schema exposure, and display metadata.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Facade/schema tests | `mod.rs` | Public test surface, aliases, provider schema exposure. |
| Runtime state | `runtime.rs` | `ToolRuntime`, settings, roots, mutation locks. |
| Dispatch/results | `dispatch.rs`, `result.rs` | Tool routing and provider-visible result shape. |
| Args/schema | `args.rs`, `capability.rs`, `contract.rs` | Provider tool definitions and validation. |
| File safety | `fs.rs` | Path resolution, link/escape rejection, exact read/write/edit semantics. |
| Shell safety | `bash.rs`, `process.rs` | cwd preflight, timeouts, process-tree termination, bounded pipes. |
| Search | `grep.rs`, `fff.rs` | `rg`/FFF paths and bounded fallback behavior. |
| Skill tool | `skill.rs` | UTF-8 skill/reference reads from discovered skill map only. |
| Display/hooks | `../tool_display.rs`, `../output.rs`, `../hooks/`, `../config/hooks.rs` | Local metadata and before/after wrappers. |
| Subagents | `../subagents/` | Bounded child dispatch implementation. |

## CONVENTIONS
- Scope every filesystem operation to runtime cwd/root before disk access.
- `edit` uses exact replacement semantics; ambiguous, missing, or overlapping regions are errors.
- Serialize mutations to same normalized path through shared mutation locks.
- Keep shell output bounded and timeout-enforced; terminate child process trees on timeout.
- Preserve `bash`/`shell` alias behavior and provider schema order unless tests change intentionally.
- Skill tool reads selected discovered skills; unknown names never become arbitrary paths.
- Display diffs/previews are local display data; provider results stay sanitized and bounded.

## ANTI-PATTERNS
- Do not follow final filesystem links or parent link escapes for writes/edits.
- Do not allow cwd/root escapes, absolute-path bypasses, or child cwd escape constructs without reviewed coverage.
- Do not add unbounded output, unlimited grep matches, unlimited tasks, unlimited concurrency, or recursive subagent nesting.
- Do not leak raw command payloads, credentials, account ids, auth codes, hook full payloads, or unsanitized output through display metadata.
- Do not casually change tool names, JSON schemas, metadata shapes, or tool ordering; provider compatibility depends on them.
