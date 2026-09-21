# Mission Control display label removal plan

## Objective
Remove selected duplicate/low-value Mission Control UI labels while preserving underlying state:
- Remove thinking token amount from transcript header context label.
- Remove activity/file counts from right-column pane border titles.
- Keep context tracking, reasoning token tracking, thinking level settings, and right-tab counts unchanged.

## Status update — 2026-06-10

Completed: Mission Control display label removal is implemented. Transcript context header now omits thinking-token amounts, Activity/Git pane borders omit duplicate counts, and right-column tab counts remain visible. Verification covered focused render tests, `cargo fmt --check`, and `cargo clippy -q --all-targets -- -D warnings`.

## Observed code paths
- Ratatui `0.30`, Crossterm `0.29` in `Cargo.toml`.
- Transcript header right label is rendered in `src/tui/render/transcript.rs::draw_transcript` via `context_usage_title(...)`.
- Thinking token amount is appended inside `src/tui/render/transcript.rs::context_usage_title` when `reasoning_tokens: Option<usize>` is `Some`.
- Activity pane count is rendered in `src/tui/render/activity.rs::draw_tree` as right-aligned title `format!("{} Activities", state.nodes.len())`.
- Git pane file count is rendered in `src/tui/render/git.rs::draw_file_list` as right-aligned title `format!("{} Files", state.git_changed_count())`.
- Right-tab counts live in `src/tui/render/mod.rs::right_tab_labels` as `[Tab] Activity {}` and `[Tab] Git {}`; these must remain.

## Docs decision
- PRD: skipped; display-only polish, no new product surface.
- ADR: skipped; no architecture/persistence/config/contract change.
- RFC: skipped; one obvious rendering-only path.

## Implementation tasks

### 1. Remove thinking token display from transcript context title
- What: Change `context_usage_title` so output always contains only context percent/limit: `🗄️Context {percent}/{limit}`.
- Where: `src/tui/render/transcript.rs::context_usage_title`.
- Why: User wants current context shown without adjacent thinking amount; tracking remains available in state/events.
- Acceptance criteria:
  - Header no longer renders `🧠Thinking:` or reasoning token number next to context usage.
  - `ContextUsageState.reasoning_tokens` remains populated and passed through unchanged.
  - No event/state/provider code touched for thinking tracking.
- Guardrails:
  - Do not remove `reasoning_tokens` fields from `ContextUsageState`, `OutputEvent`, provider usage, activity metadata, or subagent usage paths.
  - Do not remove thinking level UI/settings such as `[Alt-T]` prompt control or `MissionControlState::thinking_label`.
- Verification:
  - Update `src/tui/render/transcript.rs` tests for `context_usage_title_uses_icon_labels_and_compact_limit`, `context_usage_title_uses_fixed_width_volatile_fields`, and separator test expectations.
  - Update `src/tui/render/mod.rs::render_transcript_shows_context_usage_on_right_border` to assert context usage + `latest` remain and `Thinking` is absent.
  - Run `cargo test -q context_usage_title`.
  - Run `cargo test -q render_transcript_shows_context_usage_on_right_border`.

### 2. Remove activity count from Activity Tree pane border
- What: Delete right-aligned `.title(...)` that renders `"{} Activities"`.
- Where: `src/tui/render/activity.rs::draw_tree`.
- Why: Same number already appears on right-column `[Tab] Activity {count}` label; border count duplicates it.
- Acceptance criteria:
  - Activity Tree border title still shows `Activity Tree [Alt-1]`.
  - Border no longer shows `N Activities`.
  - Header tab still shows `[Tab] Activity N`.
- Guardrails:
  - Do not change `state.nodes`, activity tree rows, selection, scrolling, expansion, or detail rendering.
  - Do not edit `src/tui/render/mod.rs::right_tab_labels` except if tests need import visibility only.
- Verification:
  - Update/replace `activity_tree_header_uses_split_count_and_dim_hotkey` to assert `N Activities` is absent while title/hotkey styles remain.
  - Add or keep full render assertion that `[Tab] Activity N` still appears if existing coverage is insufficient.
  - Run `cargo test -q activity_tree_header`.

### 3. Remove file count from Git Changes pane border
- What: Delete right-aligned `.title(...)` that renders `"{} Files"`.
- Where: `src/tui/render/git.rs::draw_file_list`.
- Why: Same number already appears on right-column `[Tab] Git {count}` label; border count duplicates it.
- Acceptance criteria:
  - Git Changes border title still shows `Git Changes [Alt-1]`.
  - Border no longer shows `N Files`.
  - Header tab still shows `[Tab] Git N`.
- Guardrails:
  - Do not change `git_changed_count`, git status loading, file rows, selection, diff rendering, or tab behavior.
- Verification:
  - Extend `src/tui/render/git.rs` tests or add focused render assertion for absent `N Files` and retained `[Tab] Git N`.
  - Run `cargo test -q git_tab_renders_changed_files_and_selected_diff` or new focused test name.

### 4. Run formatting and focused compile/test checks
- What: Verify rendering-only edits compile and behavior matches assertions.
- Where: Repository root.
- Why: Prevent Ratatui title-chain or test expectation regressions.
- Acceptance criteria:
  - Formatting passes.
  - Focused render tests pass.
  - No unused imports remain after removing right-aligned pane title chains.
  - No unrelated files changed.
- Guardrails:
  - Do not run broad snapshot acceptance or full-suite rewrite.
  - Do not alter terminal lifecycle/event handling.
- Verification commands:
  - `cargo fmt --check`
  - `cargo test -q context_usage_title`
  - `cargo test -q render_transcript_shows_context_usage_on_right_border`
  - `cargo test -q activity_tree_header`
  - `cargo test -q git_tab_renders_changed_files_and_selected_diff`
  - `cargo test -q right_column_tabs_render_counts_and_default_activity`
  - `cargo clippy -q --all-targets -- -D warnings`
  - Optional if touched test names differ: `cargo test -q tui::render`

## Risks / unknowns
- Risk: Removing `reasoning_tokens` parameter from `context_usage_title` could trigger unused variable warnings. Prefer changing function signature and call site together, or prefix unused parameter only if preserving signature is valuable for tests. Smaller path: remove parameter from function and call site.
- Risk: Removing right-aligned pane title chains leaves `Alignment` imports unused in `src/tui/render/activity.rs` and `src/tui/render/git.rs`; implementation must remove them to satisfy clippy.
- Unknown: Exact header width in live terminal may hide tab labels at narrow widths; plan preserves existing tab generation and click hit testing.

## Ready for implementation
YES
