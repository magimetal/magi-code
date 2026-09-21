# Restore Edit Diffs In Activity Detail Plan

## Objective

Restore unified diffs for successful `edit` tool calls shown in TUI activity detail, with smallest display-only change. Keep tool safety, provider payloads, session JSONL, public API, and blocking runtime unchanged.

## Grounding Evidence

- `Cargo.toml`: Rust 2021, Ratatui `0.30`, Crossterm `0.29`; no async/runtime change needed.
- `src/tools/AGENTS.md`: edit diffs are display-only; do not serialize replacement payloads into provider results or sessions.
- `src/tools/mod.rs`: `ToolResultDisplay.edit_diff` is explicitly `skip_serializing` / `skip_deserializing`; tests assert serialization skips diff payloads.
- `src/tools/fs.rs`: successful `edit` already builds `ToolResultDisplay { edit_diff: Some(...) }` before writing the `ToolResult`.
- `src/tool_display.rs`: `format_tool_activity_detail_block()` includes `DIFF:` for successful edit results, while `format_tool_block()` intentionally omits diff in plain output.
- `src/tui/state.rs`: top-level `OutputEvent::ToolResult` already formats activity detail with `format_tool_activity_detail_block()`.
- `src/subagents/mod.rs`: `SubagentActivitySink::output_event()` converts child tool results into `ActivityEvent::FinalPreview` using `format_tool_block()`, so child edit activity detail drops `display.edit_diff` before it reaches the activity tree.

## Exact Bug Hypothesis

`edit` diffs are generated correctly by `ToolRuntime` and rendered correctly by the activity-detail formatter, but one activity-detail path uses the plain formatter. Specifically, subagent child tool results are converted to activity final previews in `src/subagents/mod.rs::SubagentActivitySink::output_event()` via `format_tool_block()`. Because plain tool blocks intentionally omit edit diffs, the final activity detail preview for edit tools has no `DIFF:` section.

Secondary check: if a top-level edit still misses diffs after this fix, inspect event ordering and id consistency between `emit_tool_started()`, `emit_tool_finished()`, and `MissionControlState::apply_output_event()`; current source suggests that path is already covered.

## Tasks

### Task 1 — Add failing regression for subagent edit activity detail

**What**

- Add a focused unit test near `subagent_activity_sink_tool_result_final_preview` in `src/subagents/mod.rs`.
- Construct `SubagentActivitySink` with captured `ActivityEvent`s.
- Send `OutputEvent::ToolResult` for an `edit` call whose `ToolResult.display.edit_diff` contains a small unified diff.
- Assert emitted `ActivityEvent::FinalPreview.preview` contains:
  - `--- TOOL START: edit ---`
  - `STATUS: success`
  - `OUTPUT:\napplied 1 edits`
  - `DIFF:\ndiff --git ...`
  - removed and inserted lines.

**References**

- `src/subagents/mod.rs`: `SubagentActivitySink`, existing `subagent_activity_sink_tool_result_final_preview` test.
- `src/tool_display.rs`: `format_tool_activity_detail_block()` expected behavior.
- `src/tools/mod.rs`: `ToolResultDisplay.edit_diff` display-only field.

**Acceptance criteria**

- Test fails before implementation because preview is built through `format_tool_block()` and lacks `DIFF:`.
- Test does not serialize `ToolResult` and does not persist diff data.

**Guardrails**

- Do not loosen tool filesystem safety.
- Do not add new public API.
- Do not change session JSONL or provider result payloads.

**Verification**

- `cargo test subagents::tests::subagent_activity_sink_edit_tool_result_final_preview_includes_diff`

### Task 2 — Use activity-detail formatter for subagent final previews

**What**

- In `src/subagents/mod.rs`, import `format_tool_activity_detail_block` instead of, or alongside, `format_tool_block`.
- Change `SubagentActivitySink::output_event(OutputEvent::ToolResult { .. })` preview construction from `format_tool_block(&call, &result)` to `format_tool_activity_detail_block(&call, &result)`.
- Keep status, metadata, ids, and `ActivityEvent::FinalPreview` delivery unchanged.

**References**

- `src/subagents/mod.rs`: `SubagentActivitySink::output_event()`.
- `src/tool_display.rs`: formatter split between plain output and activity-detail output.
- `src/tui/state/activity_state.rs`: `ActivityEvent::FinalPreview` replaces preview and invalidates activity cache.

**Acceptance criteria**

- Successful subagent `edit` final preview includes diff in activity detail.
- Non-edit child tools preserve current formatted final preview shape except for existing activity-detail-only additions, e.g. successful `write` detail includes written data by current formatter contract.
- Existing bash subagent final-preview test still passes.

**Guardrails**

- Do not modify `ToolResultDisplay` serde attributes.
- Do not persist diffs to sessions.
- Do not send diff content to provider tool results.
- Do not change channel capacity or event delivery classification.

**Verification**

- `cargo test subagents::tests::subagent_activity_sink_edit_tool_result_final_preview_includes_diff`
- `cargo test subagents::tests::subagent_activity_sink_tool_result_final_preview`

### Task 3 — Confirm top-level and renderer coverage still holds

**What**

- Run existing tests proving current edit-diff pipeline outside subagents:
  - tool runtime generates display-only diff,
  - activity-detail formatter includes diff,
  - top-level TUI state includes display diff,
  - mixed activity detail with embedded diff gets diff styling.
- If any fail, fix only the failing boundary. Do not broaden serialization or safety scope.

**References**

- `src/tools/mod.rs`: `edit_diff_single_success_is_display_only_and_serialization_skips_it`.
- `src/tool_display.rs`: `edit_tool_activity_detail_includes_success_diff`, `edit_tool_block_omits_activity_diff_for_plain_output`.
- `src/tui/state.rs`: `edit_tool_result_detail_includes_display_diff`.
- `src/tui/render_activity.rs`: `mixed_activity_detail_with_embedded_diff_uses_diff_styles`.

**Acceptance criteria**

- Display diff remains available only in local display flow.
- Plain tool output still omits diff.
- Activity detail renders embedded diff lines with existing diff styling.

**Guardrails**

- Do not update README unless behavior changes beyond restoring expected TUI activity detail.
- Do not add dependencies.
- Do not alter ratatui layout/state persistence.

**Verification**

- `cargo test tools::tests::edit_diff_single_success_is_display_only_and_serialization_skips_it`
- `cargo test tool_display::tests::edit_tool_activity_detail_includes_success_diff`
- `cargo test tool_display::tests::edit_tool_block_omits_activity_diff_for_plain_output`
- `cargo test tui::state::tests::edit_tool_result_detail_includes_display_diff`
- `cargo test tui::render_activity::tests::mixed_activity_detail_with_embedded_diff_uses_diff_styles`

### Task 4 — Run scoped final checks

**What**

- Re-read modified files after edits.
- Run formatting and focused tests. Run broader Rust check if focused tests pass.

**References**

- `src/subagents/mod.rs`
- `src/tool_display.rs`
- `src/tui/state.rs`
- `src/tui/render_activity.rs`

**Acceptance criteria**

- All new and existing focused tests pass.
- `cargo fmt --check` passes.
- `cargo check` passes.

**Guardrails**

- Do not run destructive commands.
- Do not commit without explicit request.

**Verification**

- `cargo fmt --check`
- focused `cargo test ...` commands from Tasks 2 and 3
- `cargo check`

## Risks / Unknowns

- **Observed:** Top-level TUI activity detail already uses `format_tool_activity_detail_block()`; missing diffs likely affect subagent child tool activity detail, not the direct top-level edit path.
- **Observed:** Persisted session history cannot reconstruct edit diffs because diffs are intentionally display-only and skipped by serde.
- **Inferred:** Switching subagent final previews to activity-detail formatting may make successful child `write` previews include written data, matching existing activity-detail behavior but expanding that behavior into subagent child detail previews.
- **Unknown:** User report may refer to direct top-level activity detail. If so, first failing test should target the full agent-to-TUI event path before changing subagent code.
