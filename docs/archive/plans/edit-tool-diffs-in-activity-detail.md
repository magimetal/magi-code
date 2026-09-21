# Plan: Edit Tool Diffs in Activity Detail

## Objective

Implement readable, actual unified-diff-style output for successful `edit` tool calls in Mission Control's Selected Activity Detail, without changing edit semantics, provider-facing tool results, classic `--print`/shell tool blocks, cwd/root safety, or JSONL session contracts.

## Context and Evidence

- PRD: `docs/prd/0036-edit-tool-diffs-in-activity-detail.md` requires actual applied edit diffs in Mission Control activity detail, deterministic multi-edit output, failure/no-diff clarity, no provider/session/plain-output contamination, and focused automated coverage.
- Edit execution source of truth: `src/tools/fs.rs::ToolRuntime::edit` validates paths/counts/sizes, rejects symlinks/escapes, computes unique non-overlapping ranges against `original`, writes `next` with `atomic_write`, and currently returns `ToolResult { content: "applied N edits", metadata: { path, edits } }`.
- Display boundary: `src/tool_display.rs::format_tool_activity_detail_block` is used by `src/tui/state.rs::MissionControlState::apply_output_event` for final activity detail. `format_tool_block` is used by plain/rich non-TUI output and must stay script-safe.
- TUI rendering: `src/tui/render_activity.rs::draw_detail` switches the whole detail text to `RenderInputKind::Diff` if any line looks git-diff-like. `src/rendering/diff.rs` already classifies `diff --git`, `---`, `+++`, `@@`, `-`, `+`, and context lines into existing diff roles.
- Activity detail composition: `src/tui/activity.rs::activity_detail_text` prefixes status/id/type/metadata and then appends `Sanitized output preview` containing the block produced by `format_tool_activity_detail_block`.
- Session/provider boundary: `src/agent.rs::execute_tool_call` records `ToolResult` to JSONL, while `ProviderToolResult.output` is only `result.content`. Any display-only diff must not enter `content` or serialized session JSON.
- Ratatui/Crossterm versions observed in `Cargo.toml`: `ratatui = 0.30`, `crossterm = 0.29`.

## Assumptions

- A unified diff with one file section and hunks derived from the final before/after file text is acceptable for v1; exact byte-level edit application remains unchanged.
- The diff may be stored in a Rust display-only field on `ToolResult` using `#[serde(skip)]`, not in `content` or `metadata`, so session JSON and provider continuations remain compatible.
- No new ADR is needed because the change is a bounded display enhancement and does not change provider contracts, persisted session schema, tool authorization, edit semantics, or rendering architecture.
- README should be updated only if final user-visible wording about Mission Control/tool activity needs to mention edit diffs.

## Implementation Tasks

### 1. Add display-only edit diff data to `ToolResult`

**What**
- Add a small crate-private display payload type in `src/tools/mod.rs`, for example:
  - `ToolResultDisplay { edit_diff: Option<String> }`
  - `ToolResult { ..., #[serde(default, skip_serializing, skip_deserializing)] display: ToolResultDisplay }`
- Derive/implement `Debug`, `Clone`, `Default`, `PartialEq`, `Eq` as needed.
- Update in-repo `ToolResult` struct literals to set `display: ToolResultDisplay::default()` or provide a private constructor/helper if that is cleaner.

**References**
- `src/tools/mod.rs` (`ToolResult`, test constructors and fallback results)
- `src/agent.rs::execute_tool_call` hook-blocked/runtime-missing `ToolResult` construction
- `src/tool_display.rs` and `src/output.rs` test helpers constructing `ToolResult`

**Acceptance criteria**
- `ToolResult.content` and `ToolResult.metadata` semantics stay unchanged.
- Serializing a `ToolResult` with display diff omits the display-only field from JSON.
- Provider-facing output remains `result.content` only.

**Guardrails**
- Do not put diff text into `metadata`, `content`, provider `ProviderToolResult.output`, or any TUI focus/layout/render-span state.
- Do not make `tools` public or widen public crate exports.

**Verification**
- Add/extend a unit test in `src/tools/mod.rs` or `src/agent.rs` proving `serde_json::to_value(result)` does not contain the display-only field/diff text.
- Run targeted test: `cargo test tool_result_display --lib` (or exact added test name).

### 2. Generate actual edit diffs inside the successful edit path

**What**
- In `src/tools/fs.rs::ToolRuntime::edit`, after `original` and `next` are computed and before/after `atomic_write`, build a unified-diff-style string from the actual final before/after texts.
- Keep range validation/application exactly as-is: compute matches against `original`, sort ranges for overlap prevention, write `next` unchanged.
- Add local helper(s) in `src/tools/fs.rs` or a narrow submodule, such as:
  - `edit_unified_diff(display_path: &Path, original: &str, next: &str) -> String`
  - line-based hunk generation with **3 context lines by default** around changed ranges.
  - deterministic hunk merging when changed ranges are near enough that their 3-line context windows overlap or touch; merged hunks must preserve file order and never duplicate context lines.
- Do **not** use a whole-file hunk fallback for large files or large edits. If the implementation introduces display truncation for very large generated diffs, the truncation must be display-only and include an explicit visible notice such as `DIFF TRUNCATED: showing first <N> lines; file content and provider/session result are unaffected.`
- Include headers that the existing renderer recognizes, for example:
  - `diff --git a/<path> b/<path>`
  - `--- a/<path>`
  - `+++ b/<path>`
  - `@@ -old_start,old_len +new_start,new_len @@`
- Set `result.display.edit_diff = Some(diff)` only after successful validation and only for the success result.

**References**
- `src/tools/fs.rs::ToolRuntime::edit`
- `src/tools/args.rs` edit bounds: `FILE_EDIT_TARGET_MAX_BYTES`, `FILE_EDIT_MAX_COUNT`, `FILE_EDIT_TEXT_MAX_BYTES`
- `src/rendering/diff.rs` expected recognizable diff line prefixes

**Acceptance criteria**
- Single successful edit produces a diff from actual `original` to actual `next`.
- Multiple replacements produce deterministic limited-context hunks in final file/order of application without misleading collapsed unrelated regions.
- Hunk context defaults to 3 unchanged lines before/after each changed region.
- Nearby changed regions with overlapping/touching context windows are merged deterministically into one hunk; unrelated regions remain separate hunks.
- Large files/edits do not fall back to whole-file hunks. Any diff truncation is display-only and includes an explicit visible truncation notice.
- Failed edit paths return no display diff.
- The file content after edit remains identical to current behavior.

**Guardrails**
- Do not change path resolution, symlink rejection, cwd/root checks, matching uniqueness, overlap detection, edit ordering, file locks, target/write size limits, or `atomic_write` usage.
- Do not use whole-file hunks as an easy fallback for large files/edits; keep output bounded by limited-context hunks and explicit display-only truncation if needed.
- Do not add a dependency unless a standard-library implementation proves insufficient; if a dependency is proposed, stop and reassess because this feature should not need one.
- Redact the path/header using existing display redaction at presentation time; do not mutate actual file content for display generation.

**Verification**
- Add `src/tools/mod.rs` or `src/tools/fs.rs` tests for:
  - one successful edit: file content changes and `result.display.edit_diff` contains `---`, `+++`, `@@`, `-old`, `+new`.
  - multiple edits: output order is deterministic, includes both changed regions, merges nearby overlapping context windows, and keeps unrelated regions in separate limited-context hunks.
  - large-file/large-edit case: no whole-file hunk fallback; if truncation exists, `result.display.edit_diff` or the formatted activity detail includes an explicit display-only truncation notice.
  - failed edit: `result.success == false` and serialized/session-visible result lacks diff text.
- Run targeted tests, e.g. `cargo test edit_diff --lib` plus existing edit tests.

### 3. Append edit diffs only to activity-detail formatting

**What**
- Extend `src/tool_display.rs::format_tool_block_with_options` to distinguish activity detail from standard output more explicitly (rename `include_write_payload` to something like `activity_detail` if helpful).
- Keep `format_tool_block` unchanged for classic output.
- In `format_tool_activity_detail_block`, for successful `edit` results with `result.display.edit_diff`, append a clear section after the safe result output, for example:
  - `DIFF:`
  - `<unified diff>`
- For failed edits, do not append any patch-shaped diff. Optionally append a plain non-diff line such as `APPLIED_DIFF: none (edit failed)` only if tests confirm it does not trigger diff rendering misleadingly.
- Apply `redact_sensitive_text` to the displayed diff string before appending, consistent with existing display redaction.

**References**
- `src/tool_display.rs::format_tool_block`, `format_tool_activity_detail_block`, `format_tool_block_with_options`
- `src/output.rs::PlainOutputRenderer` uses `format_tool_block`
- `src/tui/state.rs::apply_output_event` uses `format_tool_activity_detail_block`

**Acceptance criteria**
- Mission Control final activity detail block contains status/path/edit count/output summary plus diff for successful edits.
- Classic plain/rich tool output from `format_tool_block` does not include the diff.
- Failed edit activity detail shows failure output and no applied diff.
- Raw `oldText`/`newText` argument keys are still not dumped as the primary UX.

**Guardrails**
- Do not leak raw credential-like metadata; use existing redaction for diff display and path labels.
- Do not include diff in pending/running blocks.
- Do not change `parallel_subagents` safe-output handling.

**Verification**
- Add/extend `src/tool_display.rs` tests:
  - `edit_tool_activity_detail_includes_success_diff`
  - `edit_tool_block_omits_activity_diff_for_plain_output`
  - `failed_edit_activity_detail_omits_diff`
  - redaction test for diff lines containing credential-like tokens if feasible.

### 4. Ensure TUI detail renders the embedded diff readably

**What**
- Inspect `src/tui/render_activity.rs::looks_like_git_diff` and `draw_detail` after the block format is known.
- If the activity detail includes prose before `DIFF:`, keep the existing whole-detail `RenderInputKind::Diff` path if it renders metadata acceptably; otherwise add a minimal mixed rendering helper that renders non-diff prefix as plain lines and only the diff section via `RenderInputKind::Diff`.
- Prefer the smallest change. The current detector already recognizes `--- ` headers anywhere in the detail text, so a git-like diff section should trigger diff roles.

**References**
- `src/tui/render_activity.rs::draw_detail`, `looks_like_git_diff`, `display_line_to_tui_line`
- `src/rendering/diff.rs::render_diff`, `classify_diff_line`
- `src/tui/theme.rs` diff role styling through `MATRIX_GREEN.display_role`

**Acceptance criteria**
- File headers, hunk headers, removed lines, inserted lines, and context lines use existing diff roles/colors in Selected Activity Detail.
- Non-diff metadata remains readable.
- Detail scrolling/wrapping continues to use existing `detail_render_scroll`/`detail_visual_rows` behavior.

**Guardrails**
- Do not mutate business/tool state from rendering code.
- Do not introduce TUI persistence, new channels, or alternate render architecture.
- Do not print directly to stdout/stderr from TUI render code.

**Verification**
- Add/extend tests where practical:
  - `src/rendering/diff.rs` role classification for edit-style diff headers/hunks.
  - `src/tui/render_activity.rs` mixed prose-plus-diff render test proving the Selected Activity Detail path uses diff roles/styles for embedded edit diffs, not just that `DIFF:` text exists. Prefer `ratatui::backend::TestBackend` to render `draw_detail`, or extract the smallest pure helper that converts detail text into rendered `Line`s/roles if direct private rendering is awkward.
  - The mixed render fixture must contain normal activity prose/metadata before `DIFF:` plus `diff --git`, `---`, `+++`, `@@`, removed, inserted, and context lines; assertions must verify file header, hunk header, removed, and inserted roles/styles are present while prose remains readable.
  - `src/tui/state.rs` activity detail text after a synthetic edit `OutputEvent::ToolResult` contains the diff section and remains selected/finalized without duplicate nodes.
- Manual real-TTY smoke after implementation: run `magi-code --tui`, trigger an edit with at least two replacements, select the edit activity, confirm readability and scrolling in a narrow terminal.

### 5. Preserve provider/session/plain-output boundaries

**What**
- Audit all paths after implementation:
  - `src/agent.rs::execute_tool_call` must continue recording session `tool_result` with serialized `ToolResult` that omits display-only diff.
  - `ProviderToolResult.output` must remain `result.content.clone()`.
  - `src/output.rs::PlainOutputRenderer` and `RichTranscriptRenderer` must continue using summaries or `format_tool_block`, not activity-detail diff blocks.
- Add tests that explicitly fail if diff text enters these boundaries.

**References**
- `src/agent.rs::execute_tool_call`
- `src/agent/tool_continuation.rs::function_call_output_item` (provider continuation item construction)
- `src/output.rs::PlainOutputRenderer`, `RichTranscriptRenderer`, `tool_display_summary`
- `src/sessions/` JSONL event expectations, if existing tests cover session serialization

**Acceptance criteria**
- Provider continuation output for an edit remains `applied N edits` or existing failure text.
- JSON serialization of `ToolResult` does not include diff text or display-only field names.
- Plain `--print` style visible tool block does not include `DIFF:` or hunk lines.

**Guardrails**
- Do not change provider request/response schema or session event type names.
- Do not add TUI render spans, focus/layout state, or scroll state to JSONL.

**Verification**
- Add unit tests for provider/session/plain-output contamination, likely in `src/tool_display.rs`, `src/output.rs`, and/or the module where `ToolResult` serialization is tested.
- Run targeted tests by exact names.

### 6. Update documentation only for the user-visible TUI behavior

**What**
- Update `README.md` Mission Control/tools text to mention that completed successful `edit` activities can show applied diffs in Selected Activity Detail.
- Keep wording narrow: classic visible tool blocks remain plain/script-safe; pending edit entries still omit replacement payloads.

**References**
- `README.md` sections: `Mission Control TUI`, `Tools and safety model`
- `docs/prd/0036-edit-tool-diffs-in-activity-detail.md` for acceptance wording

**Acceptance criteria**
- README accurately describes the new TUI detail behavior without promising diff output in `--print` or provider/session content.

**Guardrails**
- Do not describe an in-repo `mc` binary; use `magi-code` only.
- Do not document secrets as guaranteed redacted if they are actual edited file content beyond existing redaction heuristics.

**Verification**
- Read back the edited README sections.

## Final Verification Strategy

Run focused tests first, then broader checks:

```bash
cargo test edit_diff --lib
cargo test tool_display --lib
cargo test tui::render_activity --lib
cargo test tui::state --lib
cargo test rendering::diff --lib
cargo fmt --check
cargo test
```

If exact module filters differ after naming tests, use the nearest exact test names. Full `cargo test` is preferred; if too expensive, run the smallest relevant subset and report the unrun remainder.

Manual smoke after automated checks:

1. Launch `cargo run --bin magi-code -- --tui` from a disposable repo/worktree.
2. Trigger an `edit` that performs at least two replacements in one file.
3. Select the final edit activity.
4. Confirm status/path/edit count/output summary remain visible, the diff is readable, added/removed/header/hunk lines are visually distinct, and narrow terminal scrolling/wrapping remains usable.
5. Confirm classic `--print` output for a similar edit does not include the activity-detail diff.

## Risks and Mitigations

- **Risk:** Adding diff to `metadata` would leak to JSONL sessions.
  **Mitigation:** Use a `serde(skip)` display-only field and tests proving serialized output omits diff text.
- **Risk:** Whole-detail diff rendering may classify metadata lines as context.
  **Mitigation:** Add an objective mixed prose-plus-diff TUI render test. Accept whole-detail rendering only if metadata stays readable and diff-role styling is asserted; otherwise implement a minimal mixed renderer for the `DIFF:` section only.
- **Risk:** Multi-edit hunks are hard to implement correctly.
  **Mitigation:** Prefer a simple deterministic line diff/hunk algorithm with bounded target size and focused tests over clever patch minimization.
- **Risk:** Secret-like edited file content appears in diff.
  **Mitigation:** Apply existing `redact_sensitive_text` at display formatting; do not claim arbitrary file secret redaction beyond existing heuristics.
- **Risk:** Large edit diffs could become unreadable or accidentally emit whole-file hunks.
  **Mitigation:** Require 3-line limited-context hunks, deterministic merge of nearby hunks, no whole-file fallback for large files/edits, and an explicit display-only truncation notice if truncation is introduced.
- **Risk:** Struct field additions require updating many tests/constructors.
  **Mitigation:** Keep the new display payload defaultable and crate-private; update only local constructors and helpers.

## ADR Need

No ADR is expected. The plan preserves provider tool-result contracts, JSONL session semantics, TUI state persistence boundaries, and renderer architecture. Create an ADR only if implementation discovers a need to persist diffs, change provider continuations, or replace the rendering/activity-detail architecture.
