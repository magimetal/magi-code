# PRD-0052: Multi-File Read Tool

- **Status:** Completed
- **Date:** 2026-05-29
- **Author:** Magi Metal
- **Related:** [Issue #26](https://github.com/magimetal/magi-code/issues/26)
- **Supersedes:** N/A

## Problem Statement

Magi-code's built-in `read` tool currently reads one UTF-8 text file per tool call. When the assistant needs related context from multiple files, it must issue several sequential `read` calls. That creates avoidable provider/tool-turn overhead and makes cross-file inspection slower and harder to review in transcripts.

Users need the `read` tool to accept multiple files in one call while preserving existing single-file behavior. The feature must keep the current safety posture: bounded UTF-8 reads, cwd/root path validation, clear diagnostics, and predictable provider-visible output.

## User Stories

- As a coding-agent user, I want the assistant to read several known files in one tool call so that small cross-file investigations take fewer turns.
- As an assistant, I want a provider-visible `read` schema that still accepts existing single-file calls and also supports multi-file input so that older behavior does not break.
- As a maintainer, I want multi-file reads to enforce per-call and per-file bounds so that one request cannot produce unbounded provider-visible output.
- As a reviewer, I want multi-file output grouped by file path with individual success or error results so that transcripts show exactly which file content came from which source.

## Scope

### In Scope

- Extend the built-in `read` tool provider schema and argument parsing to support multiple file paths in one call.
- Preserve existing single-file calls using the current `path` argument when feasible.
- Add a multi-file argument shape, expected to be `paths: string[]`, with strict validation for non-empty path strings and bounded item count.
- Reuse existing read path resolution, absolute-path setting, cwd/root guardrails, UTF-8 handling, offset/line-limit behavior, and size/output limits wherever possible.
- Return per-file output sections that identify each requested path and show either bounded content or a clear per-file error.
- Ensure partial failures do not hide successful reads unless implementation determines all-or-nothing behavior is safer and documents that choice.
- Add focused tests for schema compatibility, argument validation, multi-file success, mixed success/error output, bounds enforcement, and preservation of existing single-file behavior.
- Update user-facing tool documentation and prompt/tool guidance if current docs describe `read` as single-file only.

### Out of Scope

- Recursive directory reads, glob expansion, file discovery, or search behavior; `ffgrep` remains the tool for finding files/content.
- Reading binary files, non-UTF-8 files, or remote files.
- Per-file custom offsets or limits in v1 unless implementation discovers a simple, compatible shape required by provider ergonomics.
- Changing `edit`, `write`, `ffgrep`, `bash`, `skill`, `web_search`, `code_search`, or `parallel_subagents` semantics.
- Widening path safety beyond existing `read` behavior or changing `tools.read.absolute_paths` defaults.
- Adding a new tool name for multi-file reading.

## Acceptance Criteria

- [x] Provider tool definition for `read` supports existing `{ "path": "..." }` calls without breaking current single-file behavior.
- [x] Provider tool definition for `read` supports a multi-file call shape with `paths: string[]` and rejects unknown properties.
- [x] Argument validation rejects calls with neither `path` nor `paths`, empty `paths`, empty/blank path strings, and more paths than the documented maximum.
- [x] Argument validation rejects ambiguous calls that provide both `path` and `paths`, unless implementation documents and tests a deterministic precedence rule.
- [x] Relative and absolute path handling for every requested file follows the existing `read` tool cwd/root and `tools.read.absolute_paths` behavior.
- [x] Existing `offset` and `limit` line-range arguments continue to work for single-file calls and have documented, tested behavior for multi-file calls.
- [x] Multi-file output is grouped by requested file, includes the requested path label for each section, and makes file-specific errors distinguishable from file content.
- [x] Multi-file reads enforce a documented maximum file count per call and bounded total provider-visible output.
- [x] When one file in a multi-file call fails validation or read, the tool returns a clear per-file error while preserving successful file results, or explicitly uses and documents all-or-nothing failure semantics.
- [x] Existing tests for single-file read still pass without requiring callers to migrate to `paths`.
- [x] Focused automated tests cover multi-file schema generation, successful reads of two or more files, invalid empty `paths`, too many files, mixed success/error behavior, offset/limit behavior, and absolute-path opt-out behavior where relevant.
- [x] README and prompt/tool guidance describe the new multi-file call shape, bounds, examples, and when to prefer `ffgrep` for discovery/search.
- [x] Existing verification commands pass for implementation: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`.

## Technical Surface

- **Tool arguments (`src/tools/args.rs`):** Extend `ReadArgs` beyond the current single `path` field while preserving deserialization for existing calls.
- **Tool capability schema (`src/tools/capability.rs`):** Update provider-visible `read` JSON schema to expose the multi-file shape, strict validation, and documented bounds.
- **Tool runtime (`src/tools/fs.rs`, `src/tools/mod.rs`):** Reuse existing bounded read implementation per file, aggregate results, and preserve path safety and output caps.
- **Tool display/output (`src/tool_display.rs`, `src/output.rs`, `src/tui/` as needed):** Keep multi-file read labels concise and readable in classic shell and Mission Control activity views.
- **Prompt/docs (`prompts/tools.md`, `README.md`):** Document `path` compatibility, `paths` usage, limits, and `ffgrep` distinction.
- **Tests (`src/tools/mod.rs` and related focused module tests):** Add regression coverage for schemas, validation, single-file compatibility, multi-file output, and safety bounds.
- **Related ADRs:** None created for completed Issue #26 implementation; implementation preserved existing tool safety/schema architecture without requiring a separate architecture decision.

## UX Notes

Expected assistant-facing use remains simple:

```json
{ "path": "src/tools/args.rs" }
```

```json
{ "paths": ["src/tools/args.rs", "src/tools/fs.rs", "src/tools/capability.rs"] }
```

Multi-file output should be easy to scan, using stable file headers and preserving existing line-number/range formatting where present. Errors should name the affected requested path and reason, without exposing unrelated host paths or secrets.

## Completion Evidence

- Final implementation review passed for PRD-0052 scope.
- Delivered `read` support for both existing `path` calls and bounded `paths` calls with a documented maximum of 8 files per call.
- Preserved existing read safety: cwd/root validation, `tools.read.absolute_paths`, UTF-8 behavior, offset/limit line bounds, per-file safety checks, and provider-visible output caps.
- Delivered grouped multi-file output with requested-path labels, mixed success/error handling, concise display summaries, and aggregate output bounding.
- Updated provider schema, prompt/tool guidance, README, changelog, and focused tests for schema compatibility, validation failures, multi-file success, mixed errors, bounds, offset/limit behavior, absolute-path opt-out behavior, and single-file compatibility.
- Verification passed: `cargo fmt --check`; `cargo check`; `cargo test -- --quiet`; `cargo clippy -- -D warnings`; `cargo run --bin magi-code -- --help`; `git diff --check`.

## Resolved Questions

- Maximum files per call is 8.
- `offset` and `limit` apply uniformly to each file in a multi-file `paths` call.
- Mixed success/error results are used so readable files remain visible when another requested file fails.
- Multi-file reads enforce an aggregate provider-visible output cap in addition to existing per-file bounds.

## Revision History

- 2026-05-29: Marked Completed after final implementation review PASS; delivered bounded multi-file `read` support with single-file compatibility, strict validation, reused safety, grouped output, mixed error handling, aggregate cap, display summaries, docs, and focused tests.
- 2026-05-29: Moved to Active for Issue #26 implementation start after plan review PASS.
- 2026-05-29: Draft created for Issue #26 multi-file `read` tool scope.
