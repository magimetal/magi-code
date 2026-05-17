<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/tools KNOWLEDGE BASE

## OVERVIEW
Built-in tool runtime for provider-called repo operations. This directory owns dispatch names, JSON argument validation, cwd/root safety, mutation locking, bounded shell output/timeouts, grep behavior, and subagent schema exposure.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Dispatch/runtime | `mod.rs` | `ToolRuntime`, aliases, mutation locks, result shape, module tests. |
| File safety | `fs.rs` | Existing/write path resolution, symlink/escape rejection, exact edit semantics. |
| Shell safety | `bash.rs`, `process.rs` | cwd preflight, timeout, process-tree termination, bounded pipes. |
| Tool schemas | `capability.rs`, `args.rs` | Provider tool definitions and argument validation. |
| Grep | `grep.rs` | `rg` fast path and Rust fallback with limits. |
| Display | `../tool_display.rs`, `../output.rs` | User-visible metadata and redaction path. |
| Subagents | `../subagents/mod.rs` | Parallel subagent tool implementation and bounds. |

## CONVENTIONS
- Scope every filesystem operation to runtime cwd/root before touching disk.
- Use exact replacement semantics for `edit`; ambiguous/missing/overlap cases are errors.
- Serialize mutations to the same normalized path.
- Keep shell output bounded and timeout-enforced; terminate child process trees on timeout.
- Preserve `bash`/`shell` alias behavior and provider schema order unless tests change intentionally.
- Add focused module tests for safety boundary changes; these tests are the seatbelt, not decoration.

## ANTI-PATTERNS
- Do not follow final symlinks or parent symlink escapes for writes.
- Do not allow `cd ..`, absolute path escapes, or child cwd escape constructs without explicit reviewed coverage.
- Do not add unbounded output, unlimited grep matches, unlimited tasks, unlimited concurrency, or recursive subagent nesting.
- Do not leak raw command payloads, credentials, or unsanitized output through display metadata.
- Do not change tool names/JSON schemas casually; provider compatibility depends on them.
