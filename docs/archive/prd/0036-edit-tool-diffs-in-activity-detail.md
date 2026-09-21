# PRD-0036: Edit Tool Diffs in Activity Detail

- **Status:** Completed
- **Date:** 2026-05-22
- **Author:** Magi Metal
- **Related:** [PRD-0003](0003-visible-tool-call-output.md), [PRD-0011](0011-assistant-markdown-code-rendering.md), [PRD-0030](0030-pending-write-edit-tool-visibility.md), [ADR-0003](../adr/0003-separate-providers-tools-and-subagents.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md)
- **Supersedes:** N/A

## Problem Statement

The `edit` tool currently exposes safe metadata and final result text in visible tool output and Mission Control activity detail, but it does not show the actual before/after changes in a readable diff form. When an agent edits a file, developers need to inspect what changed without leaving the activity detail pane, reopening files, or reconstructing the edit from replacement arguments.

This matters because `edit` is a mutating filesystem tool. The UI should make completed edits auditable and scannable while preserving the existing safety boundaries: no change to edit execution, provider-facing tool results, cwd/root guards, JSONL session intent, or secret hygiene.

## User Stories

- As a developer using Mission Control, I want the selected `edit` activity detail to show a readable diff of the changes that were actually applied so that I can review the mutation quickly.
- As a developer watching a multi-edit operation, I want inserted, removed, context, and hunk/file metadata lines to be visually distinct so that I can understand the edit without raw replacement payload noise.
- As a developer investigating a failed or partially impossible edit, I want the detail pane to clearly distinguish successful applied diffs from safe error/result text so that I do not assume a change happened when it did not.
- As a developer working near credentials or sensitive files, I want the display to avoid introducing new secret exposure beyond the file content the edit tool already read or modified.

## Scope

### In Scope

- Show an actual unified-diff-style preview for successful `edit` tool activity detail entries in Mission Control.
- Base the displayed diff on the concrete file changes made by the `edit` operation, not only on a generic success summary or raw `oldText`/`newText` argument dump.
- Render edit diffs through the existing display-only diff rendering path so file headers, hunk headers, removed lines, inserted lines, and context lines are readable in the Selected Activity Detail pane.
- Support multiple replacements in a single `edit` call with stable ordering matching the operation/result.
- Preserve existing `edit` metadata such as target path, edit count, status, and safe result text around or alongside the diff.
- Preserve readable failure handling: failed edits show safe failure output and must not imply that a diff was applied.
- Preserve existing pending/running visibility for `edit` calls; the diff appears only when enough final result/change information exists.
- Preserve provider-facing continuation payloads, session event intent, tool authorization, cwd/root safety, absolute-path policy, and edit matching/application semantics.
- Apply existing redaction/secret hygiene to runtime metadata and diagnostics. Do not add credential-bearing provider internals to activity detail.
- Add focused automated coverage for diff generation/display, multiple edits, failure/no-diff cases, and provider/session boundary preservation where implementation touches those contracts.

### Out of Scope

- Changing how `edit` validates paths, finds `oldText`, applies replacements, orders replacements, or reports success/failure to the provider.
- Adding a full file-compare viewer, side-by-side diff mode, patch application workflow, approval prompt, undo/rollback command, or interactive staging UI.
- Showing diffs for `write`, `bash`, `read`, `ffgrep`, `skill`, or `parallel_subagents` in this PRD.
- Persisting TUI-only render spans, focus/layout state, scroll state, or styled diff tokens into JSONL sessions.
- Sending display-formatted diffs back to the provider unless the tool result contract is separately and explicitly changed.
- Adding broad renderer/theme refactors beyond what is needed to reuse the existing diff roles in activity detail.
- Guaranteeing redaction of arbitrary secrets already present in edited file content; the feature must not introduce new credential metadata leaks, but users remain responsible for file content they ask tools to edit.

## Acceptance Criteria

- [x] After a successful `edit` tool call, Mission Control Selected Activity Detail includes a readable unified-diff-style representation of the actual applied change.
- [x] The displayed diff includes the edited path or safe file header, hunk/context information where practical, removed lines, and inserted lines.
- [x] Multiple replacements in one `edit` call are represented in deterministic operation order without collapsing unrelated hunks into misleading output.
- [x] The detail pane visually distinguishes diff roles using the existing rendering/theme semantics for file headers, hunk headers, removed lines, inserted lines, and context/metadata lines.
- [x] Existing `edit` metadata remains visible: status, target path, edit count, and safe result summary or error text.
- [x] Failed `edit` calls do not show an applied-change diff; they show the existing safe failure detail and, if helpful, a clear "no applied diff" style message.
- [x] Pending/running `edit` activity remains visible before completion and resolves to the final detail without duplicate activity nodes or stale pending state.
- [x] Classic shell and `--print` visible tool output remain script-safe and are not forced to include TUI-only styled spans or activity-detail-only rendering artifacts.
- [x] Provider continuation payloads remain compatible with the existing `edit` result contract; display-only diff text is not accidentally injected into provider-facing tool output.
- [x] JSONL session records retain existing `tool_call`/`tool_result` semantics and contain no TUI focus/layout/styling artifacts introduced by the diff display.
- [x] The implementation does not expose API keys, authorization headers, OAuth tokens, refresh tokens, auth codes, account ids, or raw provider credential material in diff metadata, diagnostics, or tests.
- [x] Automated tests cover a single successful edit diff, multiple edits in one call, a failed edit with no applied diff, and activity detail rendering through the diff renderer.
- [x] Automated tests cover that plain output/session/provider-facing paths are not contaminated by TUI-only styled diff state.
- [ ] Manual real-TTY smoke verification confirms the Selected Activity Detail diff is readable in Mission Control, including narrow terminal wrapping/scrolling for at least one multi-line edit.

## Technical Surface

- **Tool runtime (`src/tools/mod.rs`):** `edit` execution remains the source of truth for what was applied. Implementation may need to capture safe before/after or applied-change data close to the successful edit path, without changing matching/application semantics.
- **Tool display (`src/tool_display.rs`):** Existing `format_tool_activity_detail_block` can be extended or paired with a narrow edit-diff detail path. It must keep safe metadata and avoid raw argument dumps as the primary UX.
- **Output contracts (`src/output.rs`):** If an output/activity detail payload needs additional display data, keep it display-oriented and do not alter provider-facing tool result content by accident.
- **Mission Control TUI (`src/tui/state/mod.rs`, `src/tui/render/activity.rs`):** Selected Activity Detail already detects git-like diffs and renders them via `RenderInputKind::Diff`; ensure edit detail text is diff-like enough to use that renderer and scrolls predictably.
- **Rendering (`src/rendering/`):** Reuse existing diff roles and highlighting from PRD-0011/ADR-0009. Add only focused refinements if current diff detection/rendering cannot handle edit-tool detail output.
- **Sessions (`src/sessions/`):** Preserve durable session event semantics. Do not persist TUI-only spans, focus, layout, or scroll state.
- **Documentation (`README.md`):** After implementation, update user-facing TUI/tool activity documentation if it describes Selected Activity Detail or edit tool visibility.
- **Related ADRs:** ADR-0003, ADR-0007, and ADR-0009 cover current tool/runtime/TUI/rendering boundaries. A new ADR is only needed if implementation changes persisted session contracts, provider tool-result contracts, or renderer architecture beyond a bounded display enhancement.

## UX Notes

- Prefer unified-diff conventions because the current renderer already recognizes git-like diff structure and users understand `-`/`+` lines.
- Keep the detail readable first, clever second. A compact header, safe metadata, and then the diff is enough.
- Use consistent ordering: status/metadata, result summary if needed, then `DIFF:` or equivalent section with the rendered diff.
- Avoid dumping raw JSON or full edit arguments in the detail pane. The diff should be the review artifact.
- For very large edits, preserve correctness and scrolling. If truncation is introduced, it must be explicit and must not affect provider/session content.
- Failure states should be boring and unmistakable. If nothing was applied, do not render a patch-shaped artifact.

## Open Questions

- Should the diff show only changed hunks with limited context, or can it show all context needed by the existing edit operation without additional size limits?
- Should classic non-TUI tool blocks also receive plain unified diff text, or should v1 keep actual diffs scoped to Mission Control activity detail only?
- If an edit touches text that looks credential-like, should activity detail apply existing line-level redaction inside diff content, or preserve exact edited file content for review?
- What maximum diff size, if any, should trigger an explicit truncation notice in the detail pane?

## Closure Notes

- Implemented display-only unified-diff-style edit previews for successful `edit` tool activity detail entries in Mission Control, based on actual applied changes with limited surrounding context.
- Preserved existing safe edit metadata and failure behavior: failed edits do not render applied-change diffs, and pending/running edit visibility remains unchanged until final result data exists.
- Preserved provider/session/plain-output boundaries: display diff data is not injected into provider-facing tool results, JSONL session semantics, or script-safe classic output.
- Added regression coverage for single and multiple edit diffs, partial-line deletions, same-line edits, failed/no-diff behavior, activity detail rendering, and diff renderer behavior.
- README documentation was updated for the user-visible activity detail behavior.
- Implementation review passed. No ADR was required because no provider contract, persisted session contract, or renderer architecture decision changed.
- Verification passed: `cargo test edit_diff --lib`, `cargo test tool_display --lib`, `cargo test tui::render_activity --lib`, `cargo test tui::state --lib`, `cargo test rendering::diff --lib`, `cargo test --quiet`, `cargo fmt --check`, and `git diff --check`.
- Manual real-TTY Mission Control smoke verification was not exercised in this agent run; narrow terminal wrapping/scrolling remains unverified manually.

## Revision History

- 2026-05-22: Status updated to Active after plan review PASS.
- 2026-05-22: Status updated to Completed after implementation review PASS; manual real-TTY smoke not exercised.
