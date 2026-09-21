# Issue #26 Multi-File Read Tool Implementation Plan

## Objective

Implement Issue #26, "Allow the read tool to read multiple files at once", by extending the existing `read` tool to accept either the current single-file `{ "path": "..." }` shape or a new bounded multi-file `{ "paths": ["..."] }` shape.

Traceability:
- GitHub issue: https://github.com/magimetal/magi-code/issues/26
- Product scope: `docs/prd/0052-multi-file-read-tool.md` (PRD-0052, Draft)
- User workflow trigger: `$git-issue-fix --issue=26 --create-pr`

## Current Behavior / Context

Observed code surface:
- `src/tools/args.rs`: `ReadArgs` currently requires `path: String`, optional `offset`, optional `limit`, `serde(deny_unknown_fields)`, and validates line range bounds.
- `src/tools/capability.rs`: provider schema for `read` requires `path`, exposes `offset` and `limit`, rejects unknown properties, and advertises `x-maxBytes`/`x-maxLines`.
- `src/tools/fs.rs`: `ToolRuntime::read` resolves one path through `resolve_existing_for_read`, enforces `FILE_READ_MAX_BYTES`, reads UTF-8, slices by 1-based `offset` and `limit`, and returns raw selected content.
- `src/tools/mod.rs`: dispatch deserializes/validates `ReadArgs`; module tests cover single-file read, offset/limit, path escape, absolute-path setting, unknown fields, and oversized/line-limit failures.
- `src/tool_display.rs` and `src/output.rs`: read display summaries assume one `path` argument.
- `docs/features/tools-and-safety.md`: user-facing docs describe `read` as a single scoped UTF-8 text file.
- `README.md`: user-facing tool summary must describe the new multi-file shape, bounds, examples, and `ffgrep` distinction for PRD-0052 acceptance.
- `prompts/tools.md`: prompt renders generated tool descriptions from capability definitions, so schema/description changes flow into provider guidance unless another static single-file-only prompt fragment is discovered.

Constraints:
- Keep runtime synchronous/blocking.
- Do not add a new tool name.
- Do not widen cwd/root/absolute-path behavior.
- Do not change `edit`, `write`, `ffgrep`, `bash`, `skill`, `web_search`, `code_search`, or `parallel_subagents` semantics.
- No ADR needed unless implementation changes general tool schema compatibility policy or output-bounding architecture.
- Do not describe `mc` as an in-repo binary; this crate ships `magi-code` only.

## Proposed Approach

Use one tool contract with mutually exclusive input modes:

```json
{ "path": "src/tools/args.rs", "offset": 1, "limit": 2000 }
```

```json
{ "paths": ["src/tools/args.rs", "src/tools/fs.rs"], "offset": 1, "limit": 2000 }
```

Recommended v1 decisions:
- Add `FILE_READ_MAX_FILES: usize = 8` in `src/tools/args.rs`.
- Add aggregate selected-output budget for multi-file reads, reusing `FILE_READ_MAX_BYTES` as the total per-call provider-visible content cap.
- Define aggregate cap accounting as the UTF-8 byte length of the complete multi-file `ToolResult.content`, including file headers, separators, successful file content, and per-file `ERROR:` sections. Metadata is not counted toward this content cap unless implementation currently merges metadata into `ToolResult.content`.
- Preserve single-file output exactly: `{ "path": ... }` returns only selected file content as today.
- Apply `offset` and `limit` uniformly to every file in `paths`; document this behavior.
- Reject calls that include both `path` and `paths`; no precedence rule.
- Treat argument-shape errors as whole-call failures: neither `path` nor `paths`, both fields present, empty `paths`, blank path strings, too many paths, invalid `offset`, invalid `limit`, unknown fields.
- Treat per-file resolution/read/UTF-8/size/output-budget errors as file-level entries for multi-file calls. Preserve successful file sections. Set top-level `ToolResult.success` to `true` only when every requested file succeeds; set `false` for mixed or all file-level failures while still returning successful content sections.
- Use stable multi-file output sections, for example:

```text
--- FILE: src/tools/args.rs ---
<selected content>

--- FILE: missing.txt ---
ERROR: No such file or directory (os error 2)
```

## Scope Boundaries

In scope:
- `read` argument parsing and validation for `path` or bounded `paths`.
- Provider schema and generated tool description.
- Runtime aggregation with existing path safety, UTF-8, byte, offset, and line-limit behavior reused per file.
- Display metadata/labels for multi-file calls in shell and Mission Control summaries.
- Focused tests for schema, validation, runtime output, mixed failures, bounds, and compatibility.
- User-facing docs for tool contract and safety behavior, including README coverage required by PRD-0052.
- Final `--create-pr` handoff steps after implementation verification.

Out of scope:
- Glob expansion, recursive directory reads, file discovery, or search.
- Binary/non-UTF-8 reads.
- Per-file custom offsets/limits.
- New tool name or aliases.
- Changes to settings defaults, persistence format, provider transport, or TUI state model.
- PRD/ADR status changes unless separately assigned in documentation mode.

## Implementation Tasks

### Task 1 — Extend read argument model

What:
- Update `src/tools/args.rs` `ReadArgs` from required `path: String` to a compatibility struct with `path: Option<String>`, `paths: Option<Vec<String>>`, `offset`, and `limit`.
- Add `FILE_READ_MAX_FILES: usize = 8`.
- Add helper methods such as `requested_paths(&self) -> &[String]` or consume into an enum/vector after validation.
- Validate:
  - `offset != 0`
  - `limit != 0`
  - `limit <= FILE_READ_MAX_LINES`
  - exactly one of `path` or `paths`
  - `path.trim()` and every `paths[]` item non-empty
  - `paths` non-empty and `paths.len() <= FILE_READ_MAX_FILES`

References:
- `src/tools/args.rs`
- `src/tools/mod.rs` dispatch path for `ToolCapability::Read`
- PRD-0052 acceptance criteria: schema compatibility; argument validation; single-file preservation; bounded file count.

Acceptance criteria:
- Existing `{ "path": "a.txt" }` deserializes and validates.
- `{ "paths": ["a.txt", "b.txt"] }` deserializes and validates.
- Invalid shapes produce clear errors before filesystem access.
- Unknown properties remain rejected by `serde(deny_unknown_fields)`.

Guardrails:
- Do not allow both `path` and `paths`.
- Do not silently drop blank paths.
- Do not introduce path normalization in args validation; filesystem helpers own path policy.

Verification:
- Add focused unit/runtime tests in `src/tools/mod.rs` for valid single-file, valid multi-file, neither field, both fields, blank path, empty `paths`, too many paths, invalid offset, and invalid limit.

### Task 2 — Update provider-visible `read` schema and description

What:
- Add `arg_key::PATHS` constant in `src/tools/contract.rs`.
- Update `ToolCapability::Read` description in `src/tools/capability.rs` to mention one file or bounded multiple files.
- Update read parameters schema to include:
  - `path: string`
  - `paths: array`, `minItems: 1`, `maxItems: FILE_READ_MAX_FILES`, item strings with `minLength: 1`
  - `offset` and `limit` unchanged
  - `additionalProperties: false`
  - mutually exclusive `path`/`paths` shape using `oneOf`/`not` or equivalent JSON Schema supported by current provider contract tests
  - `x-maxBytes`, `x-maxLines`, and `x-maxFiles`
- Ensure generated prompt/tool guidance from capability data describes both shapes, bounds, examples if supported by existing description style, and the distinction that `ffgrep` remains for discovery/search.

References:
- `src/tools/contract.rs`
- `src/tools/capability.rs`
- `prompts/tools.md`
- PRD-0052 acceptance criteria: provider schema supports `path`; provider schema supports `paths`; unknown properties rejected; documented maximum; prompt/tool guidance covers shape, bounds, examples, and `ffgrep` distinction.

Acceptance criteria:
- Provider definition still contains canonical `read` tool name and same tool ordering.
- Schema exposes both `path` and `paths` while requiring exactly one mode.
- Schema advertises file-count and line/byte bounds.
- Provider-facing guidance no longer implies `read` is single-file only.

Guardrails:
- Do not remove `path` from schema.
- Do not add a new `read_many` tool.
- Do not change unrelated tool schemas or ordering.
- Do not make `read` sound like search, glob, or discovery; keep `ffgrep` guidance explicit.

Verification:
- Extend capability/module tests to assert read schema properties, `paths.maxItems == FILE_READ_MAX_FILES`, `additionalProperties == false`, and mutually exclusive shape exists.
- Read back generated or source prompt/tool guidance paths touched during implementation and confirm they mention `path`, `paths`, max files, byte/line bounds, examples where available, and `ffgrep` distinction.

### Task 3 — Refactor read runtime around single-file helper

What:
- Extract current `ToolRuntime::read` single-file logic in `src/tools/fs.rs` into a helper that reads one requested path with shared `offset`/`limit` and returns structured data:
  - requested path label
  - resolved/canonical path when successful
  - selected content
  - selected content UTF-8 byte length
  - total lines
  - truncation flag
  - error string for failures
- Keep the existing single-file `path` behavior and output unchanged by calling the helper and returning the selected content directly.
- For `paths`, iterate in requested order and reuse `resolve_existing_for_read` for every file.
- Enforce per-file `FILE_READ_MAX_BYTES` before reading content, as today.
- Enforce aggregate selected-output cap for multi-file content: the UTF-8 byte length of the full `ToolResult.content` string, including every header, separator, successful content block, and `ERROR:` text, must not exceed `FILE_READ_MAX_BYTES`.
- When a successful file section or error section would exceed the aggregate cap, include a bounded `ERROR:` section for that requested path if it fits; otherwise stop appending sections and return a clear aggregate-cap message that still keeps total `ToolResult.content` within `FILE_READ_MAX_BYTES`.
- Build multi-file `ToolResult.content` as grouped sections. Include file-specific errors without hiding successful sections.
- Set metadata for multi-file calls with stable fields such as `paths`, `files`, `succeeded`, `failed`, `offset`, `limit`, `byte_limit`, `line_limit`, `file_limit`, `truncated`, and per-file result summaries if useful.

References:
- `src/tools/fs.rs`
- `src/tools/contract.rs` metadata keys if adding shared constants
- PRD-0052 acceptance criteria: path handling; offset/limit; grouped output; bounded total output; mixed success/error behavior.

Acceptance criteria:
- Single-file output content and core metadata remain compatible.
- Multi-file output labels each requested path.
- Path safety, absolute-path setting, UTF-8, file size, offset, and limit behavior match existing read semantics per file.
- Mixed success/error output includes successes and distinguishable errors.
- Tool result status is success only when all requested files succeed.
- Aggregate cap test proves full multi-file `ToolResult.content` byte length, not only raw selected file contents, stays within `FILE_READ_MAX_BYTES`.

Guardrails:
- Do not bypass `resolve_existing_for_read`.
- Do not expose unrelated host paths in per-file error text beyond existing read diagnostics; prefer requested path labels in output headers.
- Do not make multi-file reads recursive or glob-aware.
- Do not let output cap become `FILE_READ_MAX_FILES * FILE_READ_MAX_BYTES`.

Verification:
- Add tests for:
  - reading two files in order
  - mixed existing/missing file preserves existing file content and marks failure
  - offset/limit applies to every file
  - absolute paths allowed by default and rejected when `tools.read.absolute_paths=false`
  - oversized file becomes per-file error in multi-file mode
  - aggregate output cap proves `ToolResult.content.as_bytes().len() <= FILE_READ_MAX_BYTES` including headers and `ERROR:` text
  - single-file existing tests still pass unchanged

### Task 4 — Update tool display summaries and transcript metadata

What:
- Update `src/tool_display.rs` read metadata rendering to show `PATH` for single-file calls and a concise `PATHS: N` or comma-limited redacted path list for multi-file calls.
- Update `src/output.rs` labels/summaries so Mission Control and classic display do not show bare `read` for `{ "paths": [...] }`; required label behavior: `tool_display_summary` returns `read 2 files` for arguments equivalent to `{ "paths": ["a", "b"] }`.
- Ensure `format_tool_block` includes `PATHS: 2` or a redacted multi-path list for the same multi-file arguments.
- Add display/summary metadata for path count where useful.

References:
- `src/tool_display.rs`
- `src/output.rs`
- `src/tools/contract.rs` display/summary label constants
- PRD-0052 technical surface: tool display/output.

Acceptance criteria:
- Single-file display remains `read <path>` style.
- Multi-file display indicates file count and keeps output readable.
- Display code redaction behavior stays intact.
- `tool_display_summary` test covers `{ "paths": ["a", "b"] } -> read 2 files`.
- `format_tool_block` test covers multi-file arguments and asserts `PATHS: 2` or a redacted path list is rendered.

Guardrails:
- Do not serialize display-only additions into provider payloads unless already part of `ToolResult` metadata.
- Do not include file contents in pending/summary metadata.
- Do not weaken redaction helpers.

Verification:
- Add or adjust focused tests in the existing display/output test modules for:
  - `tool_display_summary` on multi-file args returns `read 2 files`
  - `format_tool_block` on multi-file args includes `PATHS: 2` or a redacted multi-path list
  - single-file display behavior remains unchanged

### Task 5 — Update user-facing docs and prompt guidance

What:
- Update `docs/features/tools-and-safety.md` `read` contract to document:
  - single-file `path`
  - multi-file `paths`
  - JSON examples for both shapes
  - maximum file count (`FILE_READ_MAX_FILES`, expected 8)
  - 1 MiB per-file read limit
  - aggregate multi-file `ToolResult.content` cap, counted as UTF-8 bytes including headers and errors
  - uniform `offset`/`limit` across all requested paths
  - partial/mixed failure behavior
  - `ffgrep` remains for discovery/search, glob-like matching, and finding files/content before reading known paths
- Update `README.md` explicitly, not optionally, so PRD-0052 acceptance is satisfied. README must describe the multi-file `read` shape, bounds, examples or concise example syntax, and when to prefer `ffgrep` for discovery/search.
- Ensure generated prompt/tool guidance changes through `src/tools/capability.rs`; if implementation discovers any static prompt fragment with single-file-only wording, update that fragment too.

References:
- `docs/features/tools-and-safety.md`
- `README.md`
- `prompts/tools.md`
- `src/tools/capability.rs`
- PRD-0052 acceptance criteria: README and prompt/tool guidance describe new shape, bounds, examples, and `ffgrep` distinction.

Acceptance criteria:
- Docs show JSON examples for `path` and `paths`.
- README explicitly states both shapes and relevant bounds.
- Docs state bounds and failure behavior.
- Docs and prompt/tool guidance do not imply `read` performs search or glob expansion.
- `ffgrep` distinction appears in both README/user docs and provider-facing guidance.

Guardrails:
- Do not document unimplemented behavior.
- Do not add credential-bearing examples.
- Do not mention `mc` as an in-repo binary.

Verification:
- Read back `docs/features/tools-and-safety.md` and `README.md` after edits.
- Confirm README includes `path`, `paths`, max file count, byte/line or aggregate output bounds, example syntax, and `ffgrep` distinction.
- Confirm prompt/tool guidance source or generated description includes both shapes, bounds, examples where supported, and `ffgrep` distinction.

### Task 6 — Run focused and full verification

What:
- After implementation, run focused tests first, then repository checks.

References:
- `src/tools/mod.rs`
- `src/tools/capability.rs`
- `src/tool_display.rs`
- `src/output.rs`
- `docs/features/tools-and-safety.md`
- `README.md`

Acceptance criteria:
- All PRD-0052 acceptance criteria that apply to implementation are covered by tests or docs.
- Existing single-file behavior remains covered.
- No unused imports/exports/constants remain.
- README and prompt/tool guidance acceptance is verified by read-back, not assumed.

Guardrails:
- Do not skip failing tests.
- Do not mask errors with broad `anyhow` messages if a precise validation message is available.
- Do not leave dead constants or helper functions.

Verification commands:

```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

Manual/read-back verification:
- Inspect changed docs and generated/source prompt guidance for PRD-0052 terms: `path`, `paths`, max files, byte/line/aggregate bounds, examples, and `ffgrep` distinction.
- Inspect changed display tests for exact `read 2 files` summary and `PATHS: 2` or redacted path list block assertion.
- Inspect aggregate-cap test to confirm byte accounting targets full `ToolResult.content`.

### Task 7 — Final PR handoff for `--create-pr`

What:
- Prepare repository handoff after code/docs/tests pass for `$git-issue-fix --issue=26 --create-pr`.
- Inspect final diff and status.
- Check dead code and unused imports/exports/constants before committing.
- If the workflow requires it and credentials/remotes are available, commit and push the branch.
- Create a pull request that references GitHub issue #26 and PRD-0052, summarizes implementation scope, and includes verification command output.

References:
- `git status --short`
- `git diff --stat`
- `git diff -- README.md docs/features/tools-and-safety.md src/tools/ src/tool_display.rs src/output.rs`
- GitHub issue: https://github.com/magimetal/magi-code/issues/26
- PRD: `docs/prd/0052-multi-file-read-tool.md`

Acceptance criteria:
- Working tree contains only intended changes for Issue #26.
- Diff shows no unrelated files or dead code.
- PR body references `Fixes #26` or equivalent issue linkage and cites `PRD-0052`.
- PR body includes verification commands and results.
- If commit/push/PR cannot be completed due to missing credentials, remote permissions, or policy, final response reports exact blocker and leaves branch ready for handoff.

Guardrails:
- Do not commit failing verification.
- Do not include secrets, tokens, credential files, or local-only paths in PR body.
- Do not commit unrelated local changes.
- Do not rewrite history unless explicitly requested.

Verification:
- Run `git status --short` and inspect output.
- Run `git diff --stat` and inspect scope.
- Review final diff for unused imports/exports/constants and unrelated changes.
- Confirm PR text includes issue #26, PRD-0052, implementation summary, and verification output before creating it.

## First Shippable Slice

Ship one PR that changes only the existing `read` tool contract and docs:
1. Args/schema support for `paths` with strict validation.
2. Runtime multi-file aggregation using existing read safety helpers.
3. Display labels for multi-file calls.
4. Focused tests plus existing full checks.
5. User docs, README, and prompt/tool guidance updates.
6. Final PR handoff for `--create-pr`.

Do not split unless implementation reveals provider JSON Schema compatibility problems requiring a separate compatibility PR.

## Risks / Tradeoffs

- **Provider schema compatibility:** `oneOf`/`not` may behave differently across providers. Mitigation: keep runtime validation authoritative and add tests for generated schema shape; if provider compatibility is uncertain, use permissive schema with both optional fields plus strong description/runtime validation.
- **Output size:** Per-file 1 MiB multiplied by multiple files would be too large. Mitigation: cap the UTF-8 byte length of the complete multi-file `ToolResult.content`, including headers and errors.
- **Top-level success semantics:** Mixed success/error with `success=false` may look like total failure in UI, but preserves safety and makes failures visible. Mitigation: content includes successful sections and docs explain mixed behavior.
- **Display noise:** Long path lists can clutter TUI/activity rows. Mitigation: summarize as `read N files` and keep full path labels in tool output sections.
- **Docs drift:** README, docs, and provider guidance could diverge. Mitigation: read-back verification must check all three surfaces for shape, bounds, examples, and `ffgrep` distinction.
- **Draft PRD status:** PRD-0052 is Draft. Implementation can proceed for Issue #26, but completion should update PRD status separately only if assigned in documentation mode.

## Acceptance Criteria Traceability

| PRD-0052 criterion | Planned coverage |
| --- | --- |
| Existing `{ "path": "..." }` works | Tasks 1, 3, tests |
| `paths: string[]`, unknown properties rejected | Tasks 1, 2, tests |
| Reject missing/empty/blank/too many args | Task 1 tests |
| Reject both `path` and `paths` | Task 1 tests |
| Existing cwd/root/absolute-path behavior | Task 3 tests |
| Offset/limit behavior documented/tested | Tasks 1, 3, 5 tests/docs |
| Grouped per-file output/errors | Task 3 tests |
| Max file count and total output bound | Tasks 1, 2, 3, 5 tests/docs |
| Mixed failures preserve successes | Task 3 tests/docs |
| Single-file tests still pass | Tasks 3, 6 |
| Focused automated tests | Tasks 1–4, 6 |
| README/prompt/tool guidance | Tasks 2, 5, 6 read-back |
| Full verification commands | Task 6 |
| `--create-pr` handoff | Task 7 |

## Open Questions / Unknowns

- **Observed:** Issue #26 body is empty; PRD-0052 provides the detailed scope.
- **Inferred:** `FILE_READ_MAX_FILES = 8` is a safe first limit because it meaningfully reduces tool turns without creating large output bursts.
- **Unknown:** Whether every configured provider honors `oneOf`/`not` exactly. Runtime validation must remain source of truth.
- **Unknown:** Whether maintainers prefer `ToolResult.success=false` for mixed success/error or `true` with per-file failures. This plan recommends `false` for visibility.
- **Unknown:** Whether commit/push/PR creation can complete in harness without credentials or remote permissions; Task 7 reports blocker if not.

## Planning-Time Verification

Planning did not run build/lint/test commands per constraints. Planning verification required for this artifact:
- Read back this plan file.
- Confirm plan references PRD-0052 and Issue #26.
- Confirm README update is required, not optional.
- Confirm final PR handoff for `--create-pr` exists.
- Confirm aggregate cap accounting targets full UTF-8 byte length of `ToolResult.content`, including headers and errors.
- Confirm display/output tests require `tool_display_summary` to return `read 2 files` for `{ "paths": ["a", "b"] }` and `format_tool_block` to include `PATHS: 2` or a redacted path list.
- Confirm README read-back verification exists.
