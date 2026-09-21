# Mission Control TUI grapheme scroll/border fix plan

## Status

Draft plan for implementation handoff. No production code changed by this plan.

## Problem statement

Observed: Mission Control estimates wrapped row counts and split points with `char` iteration, while Ratatui renders `Paragraph` text through styled grapheme clusters.

- `src/tui/transcript.rs:202-205` calls `ratatui_word_wrapped_line_rows`, which iterates `line.chars()` at `src/tui/transcript.rs:405-488` and widths each char through `UnicodeWidthChar`.
- `src/tui/state/mod.rs:727-759` uses those row estimates for transcript overflow and render scroll. Same mismatch affects activity detail via `src/tui/state/mod.rs:925-973`.
- Ratatui 0.30 exposes `Paragraph::line_count(width)` at `ratatui-widgets-0.3.0/src/paragraph.rs:331-358`; implementation feeds `Span::styled_graphemes` into `WordWrapper`, whose core loop is at `ratatui-widgets-0.3.0/src/reflow.rs:88-164`.
- `src/tui/transcript_cards.rs:1358-1499` hand-wraps wide transcript-card body spans by char plus zero-width followers. ZWJ emoji, VS16 emoji, and combining-mark text can split as non-rendered units, causing right `│` fake borders to land early/late or wrap.
- `src/tui/state/activity_state.rs:219-224` truncates labels by char count, not display width.
- `src/subagents/mod.rs:42` serializes `parallel_subagents` output as pretty JSON, so child markdown output appears as long JSON string lines with literal `\n` when any TUI path renders raw result content. Current `src/tool_display.rs:156-176` already summarizes `parallel_subagents`; implementation must verify no fallback path reintroduces raw JSON strings.

Impact: scroll offset and viewport math desync from visible Ratatui rows; transcript card borders corrupt around emoji/combining text; parallel subagent result previews can create huge physical lines that amplify wrapping bugs.

## Documentation decision

- PRD: skipped. Bugfix restores existing Mission Control rendering behavior; no new user-facing feature.
- RFC: skipped. One obvious implementation path: align estimators/splitters with Ratatui grapheme behavior.
- ADR: skipped. No new subsystem, persistence model, provider/tool contract, or dependency architecture if implementation reuses Ratatui APIs. If implementer adds a direct `unicode-segmentation` dependency, reevaluate ADR need only if project dependency policy requires it.

## Constraints and guardrails

- Do not implement outside Mission Control display/tool-preview code needed for this bug.
- Preserve ASCII/simple Unicode output shape.
- Do not change provider payload, `ToolResult.content`, JSONL persistence format, cwd/root safety, subagent scheduler semantics, or tool execution limits.
- Prefer Ratatui public APIs already present through `ratatui = 0.30` and `ratatui-core = 0.1.0`; avoid new dependency unless implementation proves needed.
- If using `unicode_segmentation` directly, add explicit direct dependency in `Cargo.toml`; do not rely on transitive dependency from Ratatui.
- Keep tests focused in existing module test areas.

## Phase P0 — Make row/selection math match Ratatui

### Task 1 — Replace transcript row estimator with Ratatui parity

What: Replace char-based `ratatui_word_wrapped_line_rows` with Ratatui-parity row counting. Use exact render input shape where available: count `Line<'static>`/`Vec<Line<'static>>` through `ratatui::widgets::Paragraph::new(lines).wrap(Wrap { trim: false }).line_count(width)`, not only flattened `String`, because renderer iterates `Span::styled_graphemes` per span. Keep a plain-text helper only for activity/detail text that truly renders as plain projected text, and preserve trailing empty-line behavior.

Where:
- `src/tui/transcript.rs:202-205` (`ratatui_wrapped_visual_rows`)
- `src/tui/transcript_cards.rs:595-597` (`visual_line_rows`) must stop flattening `Line` text before counting rows; count the actual `Line`/span structure through the same Paragraph wrapping path.
- `src/tui/transcript.rs:405-488` (`ratatui_word_wrapped_line_rows`, removable if unused)
- `src/tui/state/mod.rs:727-759` consumers: no semantic rewrite, only benefit from corrected row count
- `src/tui/state/mod.rs:925-973` consumers: no semantic rewrite, only benefit from corrected row count
- `src/tui/render/transcript.rs:45-53` actual transcript render uses `Paragraph::new(visible.lines).wrap(Wrap { trim: false })`; row-count helpers must mirror this input shape.

Why: scroll overflow and render scroll must use same line count as Ratatui render, or emoji/combining text drifts.

Acceptance criteria:
- `ratatui_wrapped_visual_rows("a👨‍👩‍👧‍👦b", width)` equals the project Ratatui-parity helper for tested widths.
- Same parity for explicit fixtures `⌨️`, `e\u{0301}`, tabs, blank lines, trailing newline, plus a separate control-filter fixture.
- A multi-span `Line::from(vec![Span::styled(...), Span::styled(...)])` fixture gets the same row count from `visual_line_rows` as `Paragraph::new(vec![line]).wrap(Wrap { trim: false }).line_count(width)`.
- Existing ASCII row-count tests still pass or are updated only where old expected values encoded char-mismatch behavior.

Guardrails:
- Do not enable `trim: true`; existing logic modeled untrimmed wrapping.
- Do not count Block borders/padding; helper must use bare Paragraph, no Block.
- Do not add broad TUI render refactor.

Verification:
- Add unit tests in `src/tui/transcript.rs` test module.
- Run `cargo test ratatui_wrapped_visual_rows`.

### Task 2 — Align visual row byte ranges/selection with grapheme units

What: Update `visual_row_ranges`, `push_visual_line_rows`, `VisualUnit`, and `byte_index_for_row_column` so row boundaries and byte positions advance by grapheme cluster, not by `char`. Also update render-side selection slicing so highlight spans never slice inside ZWJ, VS16, or combining-mark clusters.

Where:
- `src/tui/transcript.rs:229-237` (`text_position_for_visual_cell` caller)
- `src/tui/transcript.rs:237-384` (`visual_row_ranges`, `push_visual_line_rows`, `push_units_as_row`)
- `src/tui/transcript.rs:386-403` (`byte_index_for_row_column`)
- `src/tui/render/transcript.rs:166-184` (`display_width_for_prefix`)
- `src/tui/render/transcript.rs:186-224` (`line_with_rendered_selection`, `byte_index_for_display_column`)

Why: selection/copy cursor placement must not place byte offsets inside ZWJ/VS16/combining grapheme clusters after row-count parity is fixed.

Acceptance criteria:
- Selection hit-testing and rendered selection highlight over `👨‍👩‍👧‍👦`, `⌨️`, and `e\u{0301}` text returns/slices byte indexes at grapheme boundaries only.
- Row count from `visual_row_ranges(text, width).len()` matches `ratatui_wrapped_visual_rows(text, width)` for fixtures.

Guardrails:
- Preserve empty-line/trailing-newline behavior from current tests.
- If Ratatui public iterators cannot provide original byte offsets, add direct `unicode-segmentation = "1.13"` dependency and use offset-preserving grapheme indices; do not rely on transitive Ratatui dependency.
- Preserve zero-width control filtering semantics: Ratatui `Span::styled_graphemes` filters graphemes containing controls; do not let raw controls reappear.

Verification:
- Add unit tests in `src/tui/transcript.rs` for grapheme boundary selection.
- Add/extend tests in `src/tui/render/transcript.rs` for rendered selection highlight on grapheme clusters.
- Run `cargo test text_position_for_visual_cell` and `cargo test ratatui_wrapped_visual_rows`.

## Phase P0 — Fix wide transcript-card borders

### Task 3 — Replace card span splitter with Ratatui grapheme iteration

What: Replace `next_display_width_unit` char/zero-width-follower splitter with a grapheme-cluster unit source. Prefer a small local helper that creates `Span::styled(...).styled_graphemes(Style::default())` or equivalent Ratatui public grapheme iterator so splitting, width, and control filtering match renderer.

Where:
- `src/tui/transcript_cards.rs:1240-1251` (`push_wide_spans` call path)
- `src/tui/transcript_cards.rs:1285-1304` (`push_wide_assistant_spans` call path)
- `src/tui/transcript_cards.rs:1358-1373` (`wide_body_line` padding/right border)
- `src/tui/transcript_cards.rs:1376-1418` (`wrap_spans_to_width`)
- `src/tui/transcript_cards.rs:1421-1472` (`wrap_assistant_spans_to_width`)
- `src/tui/transcript_cards.rs:1484-1499` (`next_display_width_unit`, removable/replaced)
- `src/tui/transcript_cards.rs:1620` any remaining internal truncation/splitting caller found during edit

Why: fake borders are literal text inside `Paragraph`; every body line must have exact display width before appending the right `│`.

Acceptance criteria:
- Every wide card line containing border chars has `UnicodeWidthStr::width(rendered_line_text) == width` for target widths.
- A `TestBackend` render places the right border `│` at the expected final column for wide cards with `👨‍👩‍👧‍👦`, `⌨️`, and `e\u{0301}`, with no border spill onto following row.
- Existing button hit target in bottom border still matches previous test expectations.

Guardrails:
- Do not replace fake card borders with Ratatui `Block`; that would alter transcript copy/hit-test behavior beyond bug scope.
- Do not change compact card layout except through shared fixed grapheme helper if required.
- Preserve existing styles across split spans.

Verification:
- Extend existing tests near `src/tui/transcript_cards.rs:2357` wide border coverage.
- Add focused tests for `wrap_spans_to_width` near existing tests around `src/tui/transcript_cards.rs:2518`.
- Run `cargo test wide_tool_card_border_spans_match_header_and_keep_button_hit_target` and new grapheme-specific test names.

### Task 4 — Cap preview width where line-count-only bounds still allow huge lines

What: Add display-width-aware truncation to `bounded_lines` or its call sites so child/tool previews cannot inject 7k-11k-column physical lines into card body rendering. Use a local constant such as `PREVIEW_LINE_MAX_DISPLAY_WIDTH: usize = 240` and suffix `… [truncated]`; exact value can change only with a test expectation in the same patch.

Where:
- `src/tui/transcript_cards.rs:850` tool preview body assignment
- `src/tui/transcript_cards.rs:956` child subagent preview body assignment
- `src/tui/transcript_cards.rs:1719-1725` `bounded_lines`

Why: line count cap alone does not cap physical width; long escaped JSON/result lines still stress wrapping and border code.

Acceptance criteria:
- Preview lines exceeding chosen display-width cap are truncated at grapheme boundary and suffixed with existing/clear truncation marker.
- Multiline normal previews still show same first N lines.
- Width cap applies only to TUI preview text, not provider result content or session JSONL.

Guardrails:
- Pick a local fixed cap tied to current preview role; do not add settings/config.
- Do not truncate persisted `ToolResult.content`.

Verification:
- Add `bounded_lines_truncates_long_display_width_without_breaking_graphemes` in `src/tui/transcript_cards.rs` tests.
- Run `cargo test bounded_lines`.

## Phase P1 — Display-width labels and parallel_subagents preview formatting

### Task 5 — Truncate activity labels by display width

What: Replace char-count truncation in `bounded_transcript_label` with grapheme/display-width truncation that respects `max_width`.

Where:
- `src/tui/state/activity_state.rs:200-216` task-label caller context
- `src/tui/state/activity_state.rs:219-224` `bounded_transcript_label`
- `src/tui/state/activity_state.rs:575-627` other callers that depend on the helper

Why: activity labels with wide emoji/fullwidth/combining characters currently exceed intended UI width or split glyphs.

Acceptance criteria:
- Returned label display width is `<= max_width` plus ellipsis policy explicitly accounted for.
- No returned label splits `👨‍👩‍👧‍👦`, `⌨️`, or combining-mark graphemes.
- Existing ASCII labels truncate identically except parameter rename from chars to width if needed.

Guardrails:
- Do not change activity metadata source values.
- Do not change task identity/agent labels beyond display truncation.

Verification:
- Add unit tests in `src/tui/state/activity_state.rs` or existing state tests.
- Run `cargo test bounded_transcript_label`.

### Task 6 — Prevent parallel_subagents raw JSON newline strings in TUI display

What: Verify current TUI path first: `src/tool_display.rs:156-176` summarizes `parallel_subagents`, but any path rendering `result.content` raw must parse JSON and build bounded display text from summary/status metadata only. Do not render raw child output by default; if a preview must mention child output/error, use counts/truncation flags and session path metadata, not full child markdown. Parsing can use `serde_json::Value`; if typed parsing is preferred, add `Deserialize` derives to `ParallelSubagentsOutput`, `ParallelSubagentsSummary`, `SubagentTaskResult`, and `SubagentStatus` in `src/subagents/dto.rs`.

Where:
- `src/subagents/mod.rs:32-46` source of JSON `ToolResult.content`; do not change provider/session contract unless explicitly required
- `src/tool_display.rs:18-94` TUI/activity detail formatter path
- `src/tool_display.rs:156-176` `parallel_subagents_safe_output`
- `src/tui/state/mod.rs:1465-1489` detail preview insertion path
- `src/tui/transcript_cards.rs:807-860`, `src/tui/transcript_cards.rs:937-983`, `src/tui/transcript_cards.rs:1106-1156` card body/child projection paths that consume preview text

Why: pretty JSON escapes child markdown newlines into long single physical lines; display should show bounded batch/task summary text and avoid massive raw JSON line widths.

Acceptance criteria:
- TUI activity detail/card preview for a fixture `ParallelSubagentsOutput` with child output `"line 1\nline 2"` does not contain literal `\\n` from a JSON string and does not render the full child markdown by default.
- Provider/tool result content remains valid JSON for agent continuation and session persistence.
- Existing summary metadata display (`total`, `completed`, `failed`, `total_tokens`) remains visible, with bounded per-child status/session/truncation metadata if added.

Guardrails:
- Do not expose raw full child output beyond existing summary-only Mission Control invariant unless separately approved.
- Redact through existing `redact_sensitive_text` boundary.
- Do not alter subagent cwd/path/session safety or scheduler behavior.

Verification:
- Add/extend tests in `src/tool_display.rs` for `format_tool_activity_detail_block` with `parallel_subagents` JSON content that contains escaped child newlines; assert no raw JSON mega-line or literal `\\n` appears in display.
- Add TUI state/card regression if raw JSON still reaches transcript card body.
- Run `cargo test parallel_subagents_safe_output` and new test names.

## Full verification expectation

Targeted first:

```bash
cargo test ratatui_wrapped_visual_rows
cargo test text_position_for_visual_cell
cargo test wide_tool_card_border_spans_match_header_and_keep_button_hit_target
cargo test bounded_lines
cargo test bounded_transcript_label
cargo test parallel_subagents_safe_output
```

Then broad checks:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy --all-targets --all-features -- -D warnings
```

Manual TUI smoke:

1. Start Mission Control.
2. Produce transcript/user/assistant/tool/subagent preview text containing:
   - `👨‍👩‍👧‍👦`
   - `⌨️`
   - `e\u{0301}` combining-mark text
   - parallel_subagents child markdown with multiple newlines
3. Scroll transcript and activity detail with keyboard and mouse wheel.
4. Confirm viewport moves one visible row at a time, no jump/desync, no right-border wrap/corruption, and no literal JSON `\\n` mega-line in displayed preview.

## Risks

- `Paragraph::line_count` is marked unstable in Ratatui docs. Risk acceptable for local parity because renderer uses same code path; if API changes on future Ratatui upgrade, tests catch mismatch.
- Grapheme splitting across styled spans can still be impossible to join when ZWJ sequence is split by style boundary. Guardrail: preserve style but do not merge adjacent spans unless evidence shows existing renderer treats split spans as separate graphemes too.
- Direct `unicode-segmentation` dependency would require `Cargo.toml` and `Cargo.lock` changes. Avoid by using Ratatui `Span::styled_graphemes` if feasible.
- Preview width cap may hide more long content in cards. Mitigation: activity detail/session JSON still retain existing full/truncated content; use clear truncation marker.

## Rollback notes

- P0 row estimator can roll back by reverting `src/tui/transcript.rs` helper changes and associated tests.
- P0 card border fix can roll back by reverting `src/tui/transcript_cards.rs` wrapping helper changes only.
- P1 preview/label changes are independent; revert `src/tui/state/activity_state.rs` and `src/tool_display.rs` changes separately if needed.
- No migration or persisted-data rollback required if implementation keeps `ToolResult.content` and JSONL unchanged.

## Implementation readiness

Ready after plan review. P0 should land before P1; do not start P1 preview formatting until P0 grapheme row/border tests pass.
