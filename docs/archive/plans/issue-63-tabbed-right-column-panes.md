# Implementation Plan: Issue #63 Tabbed Right-Column Panes in Mission Control TUI

## Scope and Grounding

Implement issue #63 / PRD-0057 by adding a right-column tab strip to Mission Control. Activity remains default. Git becomes a display-only pane that lists local changed files and selected-file diffs collected outside render code.

Observed repository state:

- Rust 2024 crate: `Cargo.toml` has `edition = "2024"`, `rust-version = "1.88.0"`.
- TUI dependencies: `ratatui = 0.30.0` and `crossterm = 0.29.0` in `Cargo.toml` and `Cargo.lock`.
- TUI runtime is blocking/synchronous in `src/tui/mod.rs`, using crossterm polling, bounded TUI channel, and blocking worker threads.
- Current right column is split in `src/tui/layout.rs` into `activity_tree` and `detail` areas.
- Rendering entrypoint is `src/tui/render/mod.rs`; Activity rendering is `src/tui/render/activity.rs`.
- Input precedence already runs modal handling before autocomplete handling before keybinding lookup in `src/tui/input/mod.rs`.
- Mouse handling routes via `src/tui/input/mouse.rs` and `render::layout_for` / `TuiPane` hit testing.
- Existing diff styling is reusable through `src/rendering/diff.rs` and `src/rendering::RenderInputKind::Diff`.
- Footer branch discovery reads `.git/HEAD` directly in `src/tui/sessions/commands.rs`; no existing Git status/diff collector exists for TUI panes.

## Constraints / Guardrails

- Do not add external dependencies unless implementation proves standard library + existing dependencies cannot satisfy bounded Git collection.
- Keep render deterministic and full-frame: no `git`, shell, filesystem mutation, process spawn, or expensive data collection from `src/tui/render/**`.
- Keep Git pane state display-only. Do not serialize active tab, selected Git row, file-list scroll, diff scroll, diff text, or focus/scroll state into JSONL sessions, provider payloads, config, or tool payloads.
- Preserve Activity tree/detail behavior except vertical offset from tab strip and active-tab conditional rendering.
- Preserve autocomplete `Tab`, modal `Tab`, and `Shift-Tab` primary-agent cycling precedence exactly.
- Preserve blocking runtime architecture. No async runtime, watchers, polling loop, or filesystem notifications.
- Do not add Git mutation actions: no stage, unstage, commit, checkout, reset, stash, branch switch.
- Do not route Git pane content into prompts, context injection, sessions, tools, provider messages, or transcript.
- Keep Git command output bounded and non-interactive (`GIT_TERMINAL_PROMPT=0`, no pager, explicit cwd).
- Redact Git status paths, diff text, and stderr/error text with existing `crate::output::redact_sensitive_text` before storing in `MissionControlState`, before converting to `DisplayLine`s, and before any render-visible message.
- Bound Git process IO with spawned children and capped concurrent stdout/stderr readers; do not use `wait_with_output` for status or diff because large output can deadlock or allocate beyond pane limits.

## Assumptions / Decisions

- Activity count in tab label uses `state.nodes.len()`, matching current Activity Tree title count.
- Git count uses parsed changed-file count from `git status --porcelain=v1`.
- Git refresh uses explicit update-loop requests: `InputAction::RefreshGitPane(GitRefreshReason)` from keyboard paths and `MouseHandlingResult::git_refresh` from mouse paths. `MissionControlApp` handles those requests by collecting Git data with `self.state.cwd`; input and render never run Git commands. Refresh happens on TUI startup, Git tab activation, selected Git file change, and `RunFinished` when Git tab is active. No background watcher.
- Selected file diff combines staged and unstaged sections when both exist: `Staged diff` first, then `Unstaged diff`.
- Untracked files appear in list and show a clear message-only detail such as `Untracked file; no diff until tracked by Git`. Do not preview file contents and do not run `git add` behavior.
- `Alt-2` / ActivityTree focus controls the active right-column list: Activity tree on Activity tab, Git file list on Git tab.
- `Alt-3` / ActivityDetail focus controls the active right-column detail: Activity detail on Activity tab, Git diff on Git tab.

## Phase 1 — Add focused failing tests for input precedence and display-only state

### Task 1.1 — Add tab-cycle precedence tests

**What**
- Add tests in `src/tui/input/mod.rs` and/or `src/tui/input/keybindings.rs` proving:
  - plain `Tab` with no modal and no visible autocomplete cycles Activity → Git → Activity;
  - plain `Tab` with visible autocomplete accepts the suggestion and does not switch right-column tab;
  - plain `Tab` in `/sessions` modal moves modal focus and does not switch right-column tab;
  - `Shift-Tab` still returns `InputAction::PrimaryAgentSelectionChanged` when selection changes and never switches right-column tab.

**References**
- `src/tui/input/mod.rs`
- `src/tui/input/keybindings.rs`
- `src/tui/input/modal.rs`
- `src/tui/state/mod.rs`
- `docs/prd/0057-add-tabbed-right-column-panes-to-mission-control-tui.md`

**Acceptance Criteria**
- Tests fail before implementation for missing right-column tab cycling.
- Tests prove modal/autocomplete handlers keep higher priority than right-tab cycling.
- Tests prove `KeyCode::BackTab` with `SHIFT` still maps to primary-agent cycling outside modal context.

**Guardrails**
- Do not add a global keybinding that lets `Tab` bypass modal/autocomplete code.
- Do not change `Shift-Tab` semantics or terminal-dependent `BackTab` handling.

**Verification**
- During implementation: `cargo test tui::input::tests::plain_tab_cycles_right_column_tabs`
- During implementation: `cargo test tui::input::tests::tab_preserves_autocomplete_and_modal_precedence`
- During implementation: `cargo test tui::input::tests::shift_tab_still_cycles_primary_agent_not_right_tab`

### Task 1.2 — Add render and layout tests for tab strip and Activity offset

**What**
- Add tests in `src/tui/layout.rs`, `src/tui/render/mod.rs`, and/or `src/tui/render/activity.rs` proving:
  - layout reserves one right-column tab-strip row above right-column content;
  - Activity tab is default;
  - full render contains `[Activity N]` and `[Git M]` labels;
  - Activity tree/detail still render when Activity tab is active;
  - small terminal sizes do not panic and do not produce invalid rectangles.

**References**
- `src/tui/layout.rs`
- `src/tui/render/mod.rs`
- `src/tui/render/activity.rs`
- `src/tui/theme.rs`

**Acceptance Criteria**
- Tests fail before implementation for missing tab strip.
- Existing Activity render tests are updated only for expected y-offset/label changes.
- No full-screen brittle snapshot unless needed for one stable buffer assertion.

**Guardrails**
- Do not rewrite existing layout architecture or introduce component framework.
- Do not change left transcript/prompt/status/header geometry except effects of existing layout sizing.

**Verification**
- During implementation: `cargo test tui::layout::tests::layout_reserves_right_column_tab_strip`
- During implementation: `cargo test tui::render::tests::right_column_tabs_render_counts_and_default_activity`
- During implementation: `cargo test tui::render::tests::right_column_tabs_handle_small_terminals`

### Task 1.3 — Add Git parser/state tests before collector wiring

**What**
- Add tests for status parsing, selection clamping, scroll bounds, clean state, non-Git/error states, redaction before state storage/rendering, and combined staged/unstaged diff text.
- Keep parser tests independent from a real Git repository by using fixture strings.
- Add a fake-secret diff fixture containing values like `sk-test123` or `Authorization: Bearer tokenvalue`; assert stored diff detail and rendered `DisplayLine`s contain `<redacted>` and never the raw secret.

**References**
- `src/tui/git.rs` (new)
- `src/tui/state/git_state.rs` (new)
- `src/tui/state/mod.rs`

**Acceptance Criteria**
- `git status --porcelain=v1` fixture lines produce expected changed-file rows and status labels.
- Rename/copy lines like `R  old -> new` select display path safely.
- Empty porcelain output produces clean state.
- Selection clamps after status list shrinks.
- Diff/status/error fixtures containing fake secrets are redacted with `crate::output::redact_sensitive_text` before state storage and before render-visible lines.

**Guardrails**
- Do not require installed Git for parser/state unit tests.
- Do not parse porcelain with naive whitespace splitting that corrupts paths with spaces.

**Verification**
- During implementation: `cargo test tui::git::tests::parse_porcelain_status_rows`
- During implementation: `cargo test tui::state::git_state::tests::git_selection_clamps_after_refresh`
- During implementation: `cargo test tui::state::git_state::tests::git_diff_scroll_is_bounded`
- During implementation: `cargo test tui::git::tests::git_diff_redacts_fake_secret_before_state_storage`

## Phase 2 — Add display-only right-tab and Git pane state

### Task 2.1 — Add tab and Git state types

**What**
- Add a small `RightColumnTab` enum to TUI state with variants `Activity` and `Git`; default `Activity`.
- Add Git pane state containing:
  - status kind: not loaded, clean, ready rows, non-Git/error message;
  - changed-file rows with porcelain status text, path, staged/unstaged flags;
  - selected row index;
  - file-list scroll;
  - diff detail text and pre-rendered `DisplayLine`s;
  - diff scroll and cached visual row counts if needed.
- Add state helpers:
  - `cycle_right_column_tab()`;
  - `set_right_column_tab(tab)`;
  - `right_column_tab()`;
  - `git_changed_count()`;
  - `replace_git_status(rows/message)`;
  - `select_next_git_file`, `select_previous_git_file`, `click_git_file_row`;
  - `scroll_git_files_*`, `scroll_git_diff_*`.

**References**
- `src/tui/mod.rs` (add `mod git;`, app refresh helper, and `InputAction::RefreshGitPane` handling)
- `src/tui/state/mod.rs`
- `src/tui/state/git_state.rs` (new; wire with `mod git_state;`)
- `src/rendering/mod.rs`

**Acceptance Criteria**
- Activity remains default for `MissionControlState::default()`.
- Git pane selection, list scroll, and diff scroll are display-only fields on `MissionControlState`.
- Replacing status rows clamps selected row and scroll.
- Updating selected file resets diff scroll and stores rendered diff/plain display lines outside render.

**Guardrails**
- Do not derive or implement `Serialize`/`Deserialize` for right-tab or Git pane state.
- Do not put Git pane state in session structs, provider request structs, config structs, or `ShellState`.
- Do not make new public crate exports.

**Verification**
- During implementation: `cargo test tui::state::git_state`
- During implementation: `rg -n "RightColumnTab|GitPane|git_pane|git_status|git_diff" src/sessions src/providers src/agent src/config` returns no serialization/provider/config usage except allowed local TUI references if any.

### Task 2.2 — Reset display-only Git state at intentional UI boundaries

**What**
- Decide reset behavior for existing UI boundaries:
  - `/new` session reset should keep current focus behavior but clear stale Git pane status/diff or refresh after command completes.
  - session switch should clear stale Git status/diff and refresh if Git tab is active.
  - TUI startup initializes Git status once for count display.
- Keep Activity reset semantics unchanged.

**References**
- `src/tui/state/mod.rs`
- `src/tui/sessions/commands.rs`
- `src/tui/mod.rs`

**Acceptance Criteria**
- New session/session switch cannot show stale selected diff from previous cwd/session context.
- Activity nodes, transcript, and existing scroll reset behavior remain unchanged unless already reset by current code.

**Guardrails**
- Do not persist Git state to make it survive restarts.
- Do not rerun provider/session replay for Git pane refresh.

**Verification**
- During implementation: `cargo test tui::sessions::commands::tests::execute_new_session_command_switches_session_and_resets_ui`
- During implementation: add focused assertion that Git pane state is cleared or refreshed as chosen.

## Phase 3 — Add bounded Git data collection outside render

### Task 3.1 — Add TUI-local Git collector

**What**
- Add `src/tui/git.rs` with pure parser helpers plus command helpers for status/diff collection; wire it from `src/tui/mod.rs` with `mod git;`.
- Use direct `std::process::Command` with no shell:
  - `git -c core.quotepath=false status --porcelain=v1 --untracked-files=normal`
  - `git -c core.quotepath=false diff --cached -- <path>` when staged content exists
  - `git -c core.quotepath=false diff -- <path>` when unstaged content exists
- Set safe env/config for commands:
  - `current_dir` = active TUI cwd from `MissionControlApp` / `self.state.cwd`;
  - `GIT_TERMINAL_PROMPT=0`;
  - `GIT_PAGER=cat` or equivalent no-pager env;
  - `stdin(Stdio::null())`, `stdout(Stdio::piped())`, and `stderr(Stdio::piped())`;
  - short timeout using spawned child polling and kill-on-timeout, without async runtime.
- Implement bounded process capture without `wait_with_output`:
  - spawn child with piped stdout/stderr;
  - take both pipes immediately;
  - drain stdout and stderr concurrently on two short-lived reader threads into capped byte buffers;
  - keep reading and discarding after cap so child cannot block on a full pipe;
  - poll `try_wait()` until exit or timeout;
  - on timeout, kill child, wait for exit, then join both reader threads;
  - decode lossy UTF-8, mark `stdout_truncated` / `stderr_truncated`, redact with `crate::output::redact_sensitive_text`, then return typed sanitized output.
- Apply redaction to status output, diff output, stderr, command errors, timeout messages, and combined staged/unstaged detail text before storing in Git pane state or rendering with `RenderInputKind::Diff`.
- Return typed results: ready rows, clean, non-Git, command error, timeout.

**References**
- `src/tui/git.rs` (new)
- `src/tui/mod.rs`
- `src/rendering/mod.rs`
- `src/rendering/diff.rs`

**Acceptance Criteria**
- Git commands run only from collector/update paths, never render functions.
- Non-Git directories and command failures produce displayable Git pane messages, not panics.
- Output is bounded and redacted before storing in state.
- Diff content is sanitized, then rendered with existing diff roles via `RenderInputKind::Diff` before it reaches render functions.
- A fake secret in status, stderr, or diff output is not present in stored Git state, `DisplayLine` text, or rendered Git pane text.
- Bounded capture drains stdout/stderr concurrently, kills on timeout, joins readers, marks truncation, and never uses `wait_with_output` for Git commands.

**Guardrails**
- Do not use `git status` output from `#git-status` prompt injection; that is provider-context behavior and must stay separate.
- Do not use shell strings or unescaped paths; pass `--` and path as separate args.
- Do not add background watcher or unbounded refresh loop.
- Do not log raw stderr if it can be huge; store bounded sanitized display message.
- Do not call `wait_with_output`, `.output()`, shell wrappers, or single-pipe reads for Git status/diff collection.

**Verification**
- During implementation: `cargo test tui::git::tests::git_command_result_bounds_stdout_and_stderr`
- During implementation: `cargo test tui::git::tests::git_command_capture_drains_stdout_and_stderr_without_deadlock`
- During implementation: `cargo test tui::git::tests::git_command_timeout_kills_child_and_joins_readers`
- During implementation: `cargo test tui::git::tests::git_command_output_is_sanitized_and_truncation_marked`
- During implementation: `cargo test tui::git::tests::git_diff_command_uses_double_dash_path_argument`

### Task 3.2 — Wire refresh points into app loop/update path

**What**
- In `MissionControlApp::run`, perform initial bounded Git status refresh after `MissionControlState` construction and footer context application by calling an app helper such as `self.refresh_git_pane(&mut state, GitRefreshReason::StatusAndSelectedDiff)`.
- Add a concrete refresh request type, for example `GitRefreshReason::{StatusOnly, StatusAndSelectedDiff, SelectedDiffOnly}` in the TUI-local Git/input surface.
- Extend keyboard handling so `InputAction::RefreshGitPane(reason)` means input already updated display-only selection/tab state and the app loop must run Git collection next.
- Extend mouse handling so `MouseHandlingResult { git_refresh: Option<GitRefreshReason>, .. }` carries the same request after tab clicks or Git row clicks.
- In `MissionControlApp` key/mouse match arms, when a refresh request is returned, run the bounded collector with `&self.state.cwd`, update Git pane state, and set `needs_redraw = true`.
- After `RunFinished`, refresh Git status/diff if Git tab is active from the app loop path, not from `drain_tui_events_with_pacer` and not from render.
- Keep commands synchronous and bounded; update `state.status` with concise sanitized errors only if useful, while Git tab itself shows detailed bounded sanitized state.

**References**
- `src/tui/mod.rs`
- `src/tui/input/mod.rs`
- `src/tui/input/mouse.rs`
- `src/tui/git.rs` (new)
- `src/tui/state/mod.rs`

**Acceptance Criteria**
- Git tab count and list update on startup and activation.
- File selection updates selected diff without render-side Git work.
- Keyboard and mouse paths request Git refresh explicitly through `InputAction::RefreshGitPane` or `MouseHandlingResult::git_refresh`; only `MissionControlApp` executes the collector.
- Collector uses `self.state.cwd` for `Command::current_dir`, so session cwd, not input/render context, controls Git scope.
- Provider worker, TUI channel capacity, and event drain behavior remain unchanged.

**Guardrails**
- Do not block render with unbounded process execution.
- Do not send Git pane content over `TuiEvent` unless a later implementation proves thread offload is needed; v1 can stay synchronous/bounded in app update path.
- Do not refresh on every frame or every poll tick.
- Do not run Git collection in `input::handle_key*`, `input::mouse::handle_mouse_event`, `render::*`, or `state::*`; those paths may only mutate/request display state.

**Verification**
- During implementation: focused `MissionControlApp` tests if practical for activation/RunFinished refresh hooks.
- During implementation: `rg -n "Command::new\(\"git\"\)|git status|git diff|wait_with_output|\.output\(\)" src/tui/render src/tui/input src/tui/state` returns no matches.
- During implementation: `rg -n "RefreshGitPane|GitRefreshReason|git_refresh|refresh_git_pane" src/tui/mod.rs src/tui/input src/tui/input/mouse.rs` confirms refresh requests are handled by `MissionControlApp`.

## Phase 4 — Implement tab-strip layout and rendering

### Task 4.1 — Extend layout with right tab strip

**What**
- Update `TuiLayout` to include a `right_tabs: Rect` area and adjusted right-column content areas below it.
- Add `TuiPane::RightTabs` for hit testing.
- Keep existing `activity_tree` and `detail` rect names as right-column list/detail content areas below the tab strip.
- Ensure small terminal layouts use saturating/min-safe rect math.

**References**
- `src/tui/layout.rs`
- `src/tui/render/mod.rs`
- `src/tui/input/mouse.rs`

**Acceptance Criteria**
- `layout_for` returns one top row for right tabs when body height permits.
- `activity_tree.y` starts below `right_tabs.y`.
- `detail` remains directly below `activity_tree`.
- `pane_at` detects `TuiPane::RightTabs` before activity/detail content.

**Guardrails**
- Do not add nested guidance files.
- Do not change header/status/prompt ownership.

**Verification**
- During implementation: `cargo test tui::layout`

### Task 4.2 — Render tab strip and active pane contents

**What**
- Add right tab strip renderer, either in `src/tui/render/mod.rs` or a small focused `src/tui/render/right_column.rs`.
- Render labels in compact form: `[Activity N] [Git M]`.
- Style active tab using existing Mission Control theme conventions; inactive tab muted.
- In `draw_with_effects`, draw tab strip, then:
  - Activity tab: call existing `activity::draw_tree` and `activity::draw_detail` with adjusted areas;
  - Git tab: call new `git::draw_file_list` and `git::draw_diff_detail` with adjusted areas.
- Extract shared `DisplayLine` → `Line` helper if needed so Activity detail and Git diff use same role styling.

**References**
- `src/tui/render/mod.rs` (add `mod git;` / right-column renderer wiring)
- `src/tui/render/activity.rs`
- `src/tui/render/git.rs` (new)
- `src/tui/theme.rs`
- `src/rendering/mod.rs`

**Acceptance Criteria**
- Activity tab is visually active by default.
- Git tab renders file list + diff detail when active.
- Clean state renders `No changed files`.
- Non-Git/error state renders bounded readable message.
- Render functions use only `MissionControlState` data and deterministic helpers.

**Guardrails**
- Do not run Git commands, read filesystem, mutate state, or compute command output in render.
- Do not duplicate diff styling logic; reuse existing display roles.

**Verification**
- During implementation: `cargo test tui::render::tests::right_column_tabs_render_counts_and_default_activity`
- During implementation: `cargo test tui::render::git::tests::git_tab_renders_clean_state`
- During implementation: `cargo test tui::render::git::tests::git_tab_renders_changed_files_and_selected_diff`

### Task 4.3 — Preserve Activity behavior under tab-strip offset

**What**
- Update Activity row-area calculations and tests to use adjusted content area below tab strip.
- Keep Activity tree selection, expansion/collapse, follow-tail, detail scroll, status marks, redaction, and activity detail text unchanged.

**References**
- `src/tui/render/activity.rs`
- `src/tui/state/mod.rs`
- `src/tui/input/mouse.rs`

**Acceptance Criteria**
- Existing Activity tests pass after expected geometry updates.
- Mouse click on Activity rows still selects/toggles parent rows with row math adjusted for tab strip.
- Activity detail scroll still uses content area height/width.

**Guardrails**
- Do not change `ActivityEvent`, `ActivityNode`, tool lifecycle display, or visual pacer semantics.

**Verification**
- During implementation: `cargo test tui::render::activity`
- During implementation: `cargo test tui::input::mouse::tests::mouse_activity_tree_click_selects_and_second_click_toggles`

## Phase 5 — Implement keyboard and mouse interactions

### Task 5.1 — Plain Tab cycles right-column tab with precedence preserved

**What**
- Add `InputAction::RefreshGitPane(GitRefreshReason)` and a direct branch in `handle_key_inner_at` after modal handling and autocomplete handling, before normal keybinding lookup.
- On `KeyCode::Tab` + `KeyModifiers::NONE`, call `state.cycle_right_column_tab()`; if the resulting active tab is Git, return `InputAction::RefreshGitPane(GitRefreshReason::StatusAndSelectedDiff)`, otherwise return `InputAction::None` with state changed.
- `MissionControlApp` matches `RefreshGitPane` and runs the Git collector with `self.state.cwd` before redraw.

**References**
- `src/tui/input/mod.rs`
- `src/tui/input/keybindings.rs`
- `src/tui/mod.rs`
- `src/tui/state/mod.rs`

**Acceptance Criteria**
- `Tab` switches tabs only when no modal and no autocomplete is active.
- Autocomplete `Tab`, modal `Tab`, and `Shift-Tab` primary-agent cycling keep existing behavior.
- Input returns explicit `InputAction::RefreshGitPane(GitRefreshReason::StatusAndSelectedDiff)` when switching to Git; no before/after inference is required in render or input.

**Guardrails**
- Do not add `Tab` to `DEFAULT_KEYBINDINGS` if that risks bypassing precedence.
- Do not change `Enter` autocomplete behavior.
- Do not call Git collector from `handle_key_inner_at`; it only mutates/request state.

**Verification**
- During implementation: `cargo test tui::input::tests::plain_tab_cycles_right_column_tabs`
- During implementation: `cargo test tui::input::tests::tab_preserves_autocomplete_and_modal_precedence`

### Task 5.2 — Route list/detail movement by active right-column tab

**What**
- Keep existing focus panes but branch behavior when `state.right_column_tab == Git`:
  - ActivityTree focus + `Up`/`Down` moves Git file selection and returns `InputAction::RefreshGitPane(GitRefreshReason::SelectedDiffOnly)` when selection changes;
  - ActivityDetail focus + `Up`/`Down`/`PageUp`/`PageDown` scrolls Git diff;
  - mouse wheel over right list/detail scrolls Git list/diff when Git tab is active.
- Preserve Activity behavior when Activity tab is active.
- Keep all Git data collection in `MissionControlApp::refresh_git_pane`; input state helpers only update selected index/scroll and request refresh.

**References**
- `src/tui/input/mod.rs`
- `src/tui/input/keybindings.rs`
- `src/tui/input/mouse.rs`
- `src/tui/state/mod.rs`

**Acceptance Criteria**
- Git file selection supports keyboard movement and clamps at bounds.
- Git diff supports keyboard/mouse scrolling and clamps at bounds.
- Activity selection/detail scrolling remains unchanged on Activity tab.

**Guardrails**
- Do not add Git-specific focus values unless tests prove current focus model cannot express required behavior.
- Do not let Git scroll corrupt prompt, transcript, help, modal, or Activity scroll fields.

**Verification**
- During implementation: `cargo test tui::input::tests::git_tab_arrows_move_files_and_scroll_diff`
- During implementation: `cargo test tui::input::mouse::tests::git_tab_mouse_wheel_scrolls_hovered_right_pane`

### Task 5.3 — Mouse click switches tabs and selects Git files

**What**
- Add a shared hit-test helper for tab labels based on `right_tabs` area and rendered label widths.
- On left click inside Activity/Git tab label, set active tab and clear text selection if needed.
- Extend `MouseHandlingResult` with `git_refresh: Option<GitRefreshReason>`; clicking Git tab returns `StatusAndSelectedDiff`, clicking a Git file row returns `SelectedDiffOnly`, and the app loop performs collection.
- On left click inside Git file list, focus right list, select clicked visible file, and request selected diff refresh outside render.

**References**
- `src/tui/input/mouse.rs`
- `src/tui/layout.rs`
- `src/tui/render/mod.rs`
- `src/tui/state/mod.rs`

**Acceptance Criteria**
- Clicking `[Activity N]` switches to Activity without changing Activity selection.
- Clicking `[Git M]` switches to Git and returns a Git refresh request handled by `MissionControlApp`.
- Clicking a Git file row selects it and requests diff refresh through `MouseHandlingResult::git_refresh`.
- Existing prompt/transcript selection/copy and Activity click behavior remain intact.

**Guardrails**
- Do not make Git pane mouse-only; keyboard path must work.
- Do not change clipboard/copy behavior for prompt/transcript drag selection.

**Verification**
- During implementation: `cargo test tui::input::mouse::tests::mouse_click_switches_right_column_tabs`
- During implementation: `cargo test tui::input::mouse::tests::git_file_click_selects_visible_row_and_refreshes_diff`
- During implementation: `cargo test tui::input::mouse`

## Phase 6 — Update help, feature docs, changelog, and PRD references

### Task 6.1 — Update in-TUI help text

**What**
- Update `help_text()` to document:
  - `[Tab]` cycles right-column Activity/Git panes when no autocomplete or modal is active;
  - autocomplete `Tab` still accepts suggestions;
  - `/sessions` modal `Tab` remains modal focus;
  - Git tab basics: changed files list, selected diff, clean state, no Git mutations.

**References**
- `src/tui/input/keybindings.rs`
- `docs/prd/0057-add-tabbed-right-column-panes-to-mission-control-tui.md`

**Acceptance Criteria**
- Help text includes right-column tab switching and Git pane behavior.
- Existing help tests still prove bracketed key labels are visible.

**Guardrails**
- Do not remove existing modal/autocomplete help copy.

**Verification**
- During implementation: `cargo test tui::input::keybindings::tests::help_text_brackets_visible_key_labels`
- During implementation: add `help_text_documents_right_column_tabs_and_git_pane`.

### Task 6.2 — Update user docs and changelog

**What**
- Update `docs/features/mission-control-tui.md` controls and behavior sections.
- Update `README.md` only if quick-start/feature summary needs a short mention of Git tab or `Tab` behavior.
- Add an `Unreleased` changelog entry under `### Added` for issue #63 / PRD-0057.

**References**
- `docs/features/mission-control-tui.md`
- `README.md`
- `CHANGELOG.md`
- `docs/prd/0057-add-tabbed-right-column-panes-to-mission-control-tui.md`

**Acceptance Criteria**
- User docs match implemented key precedence and Git pane behavior.
- Changelog entry is under `[Unreleased]` and names issue #63.
- No docs mention an in-repo `mc` binary.

**Guardrails**
- Do not change PRD status inside code implementation; PRD-0057 status is handled by the separate documentation-governance workflow.
- Do not document Git mutation actions.

**Verification**
- During implementation: `rg -n "mc --|cargo run --bin mc|stage|unstage|commit from Git tab" README.md docs/features/mission-control-tui.md CHANGELOG.md` should show no forbidden docs.

## Phase 7 — Run focused and full verification

### Task 7.1 — Focused verification

**What**
- Run targeted tests for changed modules first.

**References**
- `src/tui/input/mod.rs`
- `src/tui/input/mouse.rs`
- `src/tui/layout.rs`
- `src/tui/render/mod.rs`
- `src/tui/render/git.rs`
- `src/tui/state/git_state.rs`
- `src/tui/git.rs`

**Acceptance Criteria**
- All targeted tests pass.
- Any failure is fixed before broader checks.

**Guardrails**
- Do not skip failing tests or mark tests ignored to pass verification.

**Verification**
- `cargo test tui::git`
- `cargo test tui::state::git_state`
- `cargo test tui::layout`
- `cargo test tui::input::keybindings`
- `cargo test tui::input::tests::plain_tab_cycles_right_column_tabs`
- `cargo test tui::input::tests::tab_preserves_autocomplete_and_modal_precedence`
- `cargo test tui::input::mouse`
- `cargo test tui::render::git`
- `cargo test tui::render::tests::right_column_tabs_render_counts_and_default_activity`

### Task 7.2 — Full repository verification

**What**
- Run standard repository checks after focused tests pass.

**References**
- `Cargo.toml`
- `Cargo.lock`
- `src/tui/**`
- `docs/features/mission-control-tui.md`
- `README.md`
- `CHANGELOG.md`

**Acceptance Criteria**
- Formatting, typecheck, tests, clippy, and help output all pass.
- Static searches prove render and serialization guardrails.

**Guardrails**
- Do not claim verification without command output.
- If any standard check fails, fix it or report exact blocker before PR.

**Verification**
- `cargo fmt --check`
- `cargo check`
- `cargo test`
- `cargo clippy -- -D warnings`
- `cargo run --bin magi-code -- --help`
- `rg -n "Command::new\(\"git\"\)|git status|git diff|wait_with_output|\.output\(\)" src/tui/render src/tui/input src/tui/state` must return no matches.
- `rg -n "RightColumnTab|GitPane|git_pane|git_diff|git_status" src/sessions src/providers src/agent src/config` must return no provider/session/config serialization use.
- `rg -n "redact_sensitive_text|RefreshGitPane|GitRefreshReason|git_refresh|refresh_git_pane|stdout_truncated|stderr_truncated" src/tui src/output.rs` must show redaction, refresh request wiring, and truncation markers in the TUI Git implementation.

### Task 7.3 — Manual TUI smoke checks

**What**
- Run Mission Control locally in a Git repository and verify visible behavior.

**References**
- `src/tui/mod.rs`
- `src/tui/render/**`
- `docs/features/mission-control-tui.md`

**Acceptance Criteria**
- Launch shows Activity selected by default.
- `[Activity N] [Git M]` appears in right column.
- `Tab` switches tabs when prompt has no visible autocomplete.
- `#`/`@`/`$` autocomplete still accepts with `Tab` and does not switch tabs.
- `/sessions` modal `Tab` still changes modal focus.
- `Shift-Tab` still cycles primary agent.
- Git tab lists changed files and selected diff.
- Clean repository shows `No changed files`.
- Mouse click on tab labels switches tabs.
- Mouse wheel scrolls hovered Git list/diff.

**Guardrails**
- Do not use live provider credentials or submit prompts for this UI smoke unless already configured and explicitly needed.

**Verification**
- `cargo run --bin magi-code -- --tui`
- Manual observations recorded in PR body.

## Phase 8 — Commit, push, and create PR

### Task 8.1 — Final diff review and dead-code cleanup

**What**
- Review local changes before commit.
- Remove unused imports, dead helper functions, unused exports, stale tests, and obsolete docs text.
- Verify no nested `AGENTS.md` or `AGENTS_CUSTOM.MD` files were added.

**References**
- Full changed file set.
- `AGENTS.md`
- `AGENTS_CUSTOM.MD`

**Acceptance Criteria**
- Diff is scoped to issue #63 / PRD-0057.
- No unrelated refactors or public API expansion.
- No dead code, unused imports, or stale docs remain.

**Guardrails**
- Do not commit generated secrets, credentials, OAuth data, account IDs, or local session artifacts.
- Do not add a second Cargo binary target.

**Verification**
- `git diff --stat`
- `git diff --check`
- `rg -n "gho_|sk-[A-Za-z0-9]|Bearer [A-Za-z0-9._-]+|\"authorization\"\s*:|\"token\"\s*:|\"accountId\"\s*:" . --glob '!target/**'` should find no secrets.
- `find . -path './target' -prune -o \( -name 'AGENTS.md' -o -name 'AGENTS_CUSTOM.MD' \) -print | sort` should show only root guidance files.

### Task 8.2 — Commit and push branch

**What**
- Commit focused issue #63 changes.
- Push branch `issue-63`.

**References**
- Branch: `issue-63`
- Issue: `#63`
- PRD: `docs/prd/0057-add-tabbed-right-column-panes-to-mission-control-tui.md`

**Acceptance Criteria**
- Commit message references issue #63.
- Remote branch contains all verified changes.

**Guardrails**
- Do not rewrite history unless explicitly requested.
- Do not include plan-only artifacts in commit unless plan artifact is intended part of issue workflow.

**Verification**
- `git status --short`
- `git add -- <changed files>`
- `git commit -m "Add Mission Control right-column tabs"`
- `git push -u origin issue-63`

### Task 8.3 — Create PR linked to issue #63

**What**
- Create GitHub PR with summary, tests, manual TUI smoke notes, and issue link.

**References**
- Issue #63
- PRD-0057
- Branch `issue-63`

**Acceptance Criteria**
- PR title clearly names Mission Control right-column Activity/Git tabs.
- PR body includes:
  - summary of Activity/Git tabs;
  - key precedence notes;
  - Git collection outside render;
  - verification command output;
  - manual TUI smoke result;
  - `Closes #63`.

**Guardrails**
- Do not claim unchecked manual behavior.
- Do not expose local paths containing credentials or user-private data beyond repo path context.

**Verification**
- `gh pr create --fill --body-file <prepared-body-file>` or equivalent `gh pr create` command.
- `gh pr view --web` optional if browser validation requested.

## Risks / Unknowns

- Git command timeout implementation needs careful stdlib process handling to avoid orphan processes while preserving blocking runtime simplicity; concurrent pipe draining is mandatory to avoid stdout/stderr deadlocks.
- Porcelain path parsing for rename/copy and unusual filenames needs focused tests; v1 porcelain without `-z` is simpler but paths with newlines remain poor terminal UX.
- Synchronous Git refresh can briefly delay UI if repository is huge; bounded timeout/output caps limit damage without adding watchers or async.
- Diff/status/error redaction must happen before Git pane state storage and before render-visible lines; tests need fake secrets in diff and stderr fixtures because real secrets must never be committed.
- Existing focus enum names are Activity-specific; plan keeps them to avoid broad refactor, but docs/help should describe them as right-column list/detail when Git tab is active.
- PRD-0057 is Completed after separate documentation-governance completion; implementation should not change PRD status during code work.
