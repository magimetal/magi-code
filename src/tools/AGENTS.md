<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @AGENTS_CUSTOM.MD

# src/tools KNOWLEDGE BASE

## OVERVIEW
Built-in provider tool runtime. Owns dispatch names, JSON args, cwd/root containment, file mutation locks, bounded shell output/timeouts, grep behavior, skill file reads, and subagent schema exposure.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Dispatch/runtime | `mod.rs` | `ToolRuntime`, aliases, mutation locks, result shape, module tests. |
| Argument schemas | `args.rs`, `capability.rs` | Provider tool definitions and validation. |
| File safety | `fs.rs` | Existing/write path resolution, link/escape rejection, exact edit semantics. |
| Shell safety | `bash.rs`, `process.rs` | cwd preflight, timeout, process-tree termination, bounded pipes. |
| Grep | `grep.rs` | `rg` fast path and Rust fallback with limits. |
| Skill tool | `skill.rs` | UTF-8 skill/reference reads from discovered skill map only. |
| Display | `../tool_display.rs`, `../output.rs` | User-visible metadata and redaction path. |
| Subagents | `../subagents/mod.rs` | Parallel subagent implementation and bounds. |

## CONVENTIONS
- Scope every filesystem operation to runtime cwd/root before touching disk.
- `edit` uses exact replacement semantics; ambiguous, missing, or overlapping regions are errors.
- Serialize mutations to the same normalized path via shared mutation locks.
- Keep shell output bounded and timeout-enforced; terminate child process trees on timeout.
- Preserve `bash`/`shell` alias behavior and provider schema order unless tests change intentionally.
- Skill tool reads selected discovered skills; unknown names never become arbitrary paths.
- Add focused module tests for safety boundary changes; these tests are the seatbelt, not decoration.

## ANTI-PATTERNS
- Do not follow final filesystem links or parent link escapes for writes.
- Do not allow `cd ..`, absolute path escapes, or child cwd escape constructs without explicit reviewed coverage.
- Do not add unbounded output, unlimited grep matches, unlimited tasks, unlimited concurrency, or recursive subagent nesting.
- Do not leak raw command payloads, credentials, account ids, auth codes, or unsanitized output through display metadata.
- Do not change tool names, JSON schemas, or metadata shapes casually; provider compatibility depends on them.
