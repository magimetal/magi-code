# PRD-0056: Edit Tool Multiple Match Replacement

- **Status:** Completed
- **Date:** 2026-05-31
- **Author:** Magi Metal
- **Related:** [Issue #59](https://github.com/magimetal/magi-code/issues/59)
- **Supersedes:** N/A

## Problem Statement

The built-in `edit` tool currently rejects an edit when `oldText` appears more than once in the target file. That default protects users from accidental broad mutations, but it also blocks intentional repeated replacements such as renaming repeated text, updating duplicated config snippets, or normalizing repeated documentation lines in one controlled tool call.

Users need an explicit opt-in that lets the assistant replace every occurrence of a matching `oldText` while preserving the current ambiguity error by default. The feature must make the risky behavior visible in the provider schema, keep existing path and mutation safety, and avoid changing single-match edit semantics.

## User Stories

- As a coding-agent user, I want repeated replacements to require an explicit opt-in so that existing ambiguous edit protection remains safe by default.
- As an assistant, I want the `edit` schema to expose `allow_multiple_matches` so that I can intentionally replace every matching occurrence when the user asks for a broad repeated change.
- As a maintainer, I want focused tests proving default ambiguity behavior is unchanged so that existing callers and safety assumptions do not regress.
- As a reviewer, I want successful multi-match edits to report applied replacement counts clearly so that broad file mutations are auditable.

## Scope

### In Scope

- Add optional `allow_multiple_matches` boolean argument to the `edit` tool schema and argument parsing.
- Default `allow_multiple_matches` to `false` when omitted.
- Preserve current ambiguous-match failure when `allow_multiple_matches` is omitted or explicitly `false` and an `oldText` appears more than once.
- When `allow_multiple_matches` is `true`, replace every non-overlapping occurrence of each `oldText` match instead of failing with the ambiguity error.
- Preserve existing edit safety: cwd/root path policy, symlink rejection, mutation lock, edit count/text size limits, target/write size limits, atomic write, overlap detection, and failure-before-write semantics.
- Preserve existing behavior for missing `oldText`, empty `oldText`, single-match edits, multi-edit ordering, activity detail diffs, provider-visible result shape, and script-safe output unless implementation needs a small count clarification.
- Add focused automated tests for schema exposure, default false behavior, explicit false behavior, true multi-match replacement, interaction with multiple edit entries, and existing safety failures.
- Update user-facing tool documentation and prompt/tool guidance if current docs describe the `edit` schema or ambiguity behavior.

### Out of Scope

- Changing the `edit` tool name, top-level `path`/`edits` shape, or `oldText`/`newText` field names.
- Adding regex, glob, case-insensitive, whole-word, or range-limited replacements.
- Adding interactive approval, dry-run, undo/rollback, patch application, or staged editing workflows.
- Changing `read`, `write`, `ffgrep`, `bash`, `skill`, `web_search`, `code_search`, or `parallel_subagents` semantics.
- Widening filesystem access, absolute-path defaults, symlink handling, mutation locks, or atomic-write behavior.
- Adding new persistence, configuration, provider transport, TUI layout, or rendering architecture.

## Acceptance Criteria

- [x] Provider tool definition for `edit` exposes optional `allow_multiple_matches` as a boolean while preserving required `path` and `edits` fields.
- [x] Deserialization accepts omitted `allow_multiple_matches` and treats it as `false`.
- [x] With `allow_multiple_matches` omitted, an `oldText` that appears more than once still fails with the existing ambiguous-match behavior and does not write the file.
- [x] With `allow_multiple_matches: false`, an `oldText` that appears more than once still fails with the existing ambiguous-match behavior and does not write the file.
- [x] With `allow_multiple_matches: true`, an `oldText` that appears multiple times is replaced at every non-overlapping occurrence in the target file.
- [x] Single-match edits behave the same with `allow_multiple_matches` omitted, `false`, or `true`.
- [x] Missing `oldText`, empty `oldText`, edit count/text size limits, target/write size limits, path validation, symlink rejection, mutation locking, and atomic write behavior remain unchanged.
- [x] Multi-edit calls remain deterministic and reject overlapping replacement ranges before writing.
- [x] Successful multi-match replacement reports enough result/display metadata for users to tell how many edit entries and/or occurrences were applied without exposing credential-bearing data.
- [x] Existing edit activity detail diff behavior remains based on actual applied changes and handles multi-match replacements without provider/session/TUI state contamination.
- [x] Focused tests cover schema generation, omitted default false, explicit false, true replacing multiple occurrences, single-match compatibility, overlap rejection, and failure-before-write on ambiguous default behavior.
- [x] README and prompt/tool guidance are updated if they document the `edit` schema or ambiguity behavior.
- [x] Existing verification commands pass for implementation: `cargo fmt --check`, `cargo check`, focused edit/tool tests, `cargo test`, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`.

## Technical Surface

- **Tool arguments (`src/tools/args.rs`):** Extend `EditArgs` with `allow_multiple_matches: Option<bool>` or an equivalent defaulting shape while keeping `#[serde(deny_unknown_fields)]`.
- **Tool capability schema (`src/tools/capability.rs`):** Add optional boolean `allow_multiple_matches` to the provider-visible `edit` parameters without making it required.
- **Tool runtime (`src/tools/fs.rs`):** Adjust edit matching so default/false keeps the ambiguous error and true expands each `oldText` into all non-overlapping match ranges before overlap validation and write.
- **Tool display (`src/tool_display.rs`) and output metadata (`src/output.rs` if touched):** Preserve current result/display boundaries; include occurrence counts only if needed for auditability and tests.
- **Prompt/docs (`prompts/tools.md`, `README.md` if applicable):** Document default-safe ambiguity behavior and the explicit opt-in for replacing all matches.
- **Tests (`src/tools/*` focused module tests):** Cover schema, argument parsing, runtime replacement behavior, safety regressions, and display/diff implications if output metadata changes.
- **Related ADRs:** None. This extends an existing tool argument and behavior branch inside current filesystem tool architecture; no new subsystem, dependency, persistence, provider transport, or runtime architecture decision is required.

## UX Notes

Expected assistant-facing use keeps current safe default:

```json
{
  "path": "README.md",
  "edits": [{ "oldText": "old", "newText": "new" }]
}
```

Explicit broad replacement requires opt-in:

```json
{
  "path": "README.md",
  "allow_multiple_matches": true,
  "edits": [{ "oldText": "old", "newText": "new" }]
}
```

Failure message for omitted/false should remain clear that the `oldText` is ambiguous and should not imply a partial edit happened. Successful true-mode output should be concise and auditable, especially when one edit entry applies to many occurrences.

## Resolved Decisions

- Successful multi-match edits report both edit entry count and replacement occurrence count in result content, metadata, and tool display metadata without exposing `oldText`/`newText` payloads.
- Multiple edit entries that resolve to identical or overlapping ranges continue to fail through existing overlap detection before writing.

## Revision History

- 2026-05-31: Marked Completed after Issue #59 implementation and verification; acceptance criteria checked.
- 2026-05-31: Marked Active for Issue #59 implementation start; scope unchanged.
- 2026-05-31: Draft created for Issue #59 edit-tool multi-match replacement scope.
