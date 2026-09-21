# Remove Mission Control Git Diff Pane

> **Historical compression references:** Production curated compression was removed separately. The preservation constraints below describe this plan's original scope, not current behavior.

## Objective

Completely remove Mission Control Git right-column pane and functionality used only by it. Retain shared Git/diff behavior: footer branch display, `#git-status` prompt injection, `.gitignore` autocomplete, generic `RenderInputKind::Diff` activity rendering, provider-visible bash Git diff compression, GitHub tools, and shared ActivityTree/Detail panes.

## Evidence and scope

- Observed: dedicated pane implementation lives in `src/tui/git.rs`, `src/tui/state/git_state.rs`, `src/tui/render/git.rs`, `src/tui/controller/git_refresh.rs`, and `src/tui/controller/app/git.rs`.
- Observed: pane wiring spans `src/tui/mod.rs`, `src/tui/events/delivery.rs`, `src/tui/controller/{mod.rs,drain.rs,pacing.rs}`, `src/tui/controller/app/{mod.rs,reducer.rs,submit.rs}`, `src/tui/state/mod.rs`, `src/tui/render/mod.rs`, `src/tui/input/{mod.rs,mouse.rs,keybindings.rs}`.
- Observed: pane tests are embedded in deleted Git modules plus focused key/help/render/controller/state tests in TUI test modules.
- Inferred: no Cargo dependency is pane-exclusive. Do not change `Cargo.toml` or `Cargo.lock` unless post-edit compiler/dependency inspection proves otherwise.

## Implementation sequence

### 1. Delete dedicated pane modules and tests

- **What:** Delete pane-only files and their embedded tests:
  - `src/tui/git.rs`
  - `src/tui/state/git_state.rs`
  - `src/tui/render/git.rs`
  - `src/tui/controller/git_refresh.rs`
  - `src/tui/controller/app/git.rs`
- **Where:** Module declarations/re-exports must be removed in `src/tui/mod.rs`, `src/tui/state/mod.rs`, `src/tui/render/mod.rs`, `src/tui/controller/mod.rs`, and `src/tui/controller/app/mod.rs`.
- **Why:** These files own Git pane collection, state, rendering, refresh coalescing, and pane controller behavior; keeping any creates dead or partial pane code.
- **Acceptance:** No deleted path remains referenced by Rust module declarations, imports, re-exports, or tests.
- **Guardrails:** Do not move Git collection into another module. Do not remove `current_git_branch`, prompt injection, autocomplete Gitignore handling, generic diff rendering, GitHub tools, or bash output compression.
- **Verification:** `rg -n "mod git|git_state|render::git|GitRefreshCoordinator|refresh_git_pane|collect_rendered_diff|collect_status" src/tui` returns no pane references after later edits; filesystem check confirms five files absent.

### 2. Remove pane state and right-column tab model

- **What:** In `src/tui/state/mod.rs`, remove `git_state` module declaration, Git re-exports, `right_column_tab`, `git_pane`, and `pending_git_refresh_request_id`. Remove Git-only methods and branches found by symbol search, including `RightColumnTab`, `GitPaneState`, `GitChangedFile`, `GitPaneStatus`, `RenderedGitDiff`, `selected_git_file`, `replace_git_status`, `replace_git_diff_text`, `select_previous_git_file`, `select_next_git_file`, `scroll_git_files_*`, `scroll_git_diff_*`, `set_right_column_tab`, `cycle_right_column_tab`, `right_column_tab`, and `git_changed_count`.
- **Where:** Keep `TuiFocusPane::ActivityTree`, `TuiFocusPane::ActivityDetail`, `activity_scroll`, `detail_scroll`, and shared activity selection/scroll methods. Keep shared `TuiPane::ActivityTree` and `TuiPane::Detail` geometry.
- **Why:** Remove display state and selectors used only by Git while preserving Activity pane state.
- **Acceptance:** `MissionControlState::default()` contains no Git pane/tab/pending-refresh fields; Activity selection and detail scrolling remain valid.
- **Guardrails:** Do not serialize or add replacement state. Do not rename shared ActivityTree/Detail panes merely because Git previously reused their rectangles.
- **Verification:** `rg -n "GitPane|GitChangedFile|RightColumnTab|git_pane|pending_git_refresh|selected_git|scroll_git|right_column_tab" src tests` returns no matches outside historical plan text or explicitly retained documentation references.

### 3. Collapse right-column rendering and layout to Activity only

- **What:** In `src/tui/render/mod.rs`, remove `mod git`, Git imports, Git/Activity match branching, Git tab labels, Git tab hit-testing, and right-tab rendering. Render Activity tree/detail directly. In `src/tui/layout.rs`, remove the right-column tab-strip area and `TuiPane::RightTabs`; split the right column directly into ActivityTree and Detail, preserving existing Activity geometry and small-terminal-safe layout behavior.
- **Where:** `src/tui/render/mod.rs`, `src/tui/layout.rs`, plus tests under `src/tui/render/tests*` and `src/tui/layout.rs` that assert tab-strip geometry or Git labels.
- **Why:** A complete pane removal must remove visible Git labels, tab strip, tab hit target, and unused layout area rather than leave an empty tab affordance.
- **Acceptance:** Mission Control renders one right-column Activity tree/detail pair; no `[Tab] Git`, `Git Changes`, or `Git Diff` text exists; `pane_at` recognizes only retained panes; activity layout tests assert direct right-column geometry.
- **Guardrails:** Preserve transcript/activity/detail/prompt/status/help layout, activity diff styling, zero-size guards, and saturating coordinate math.
- **Verification:** Focused layout/render tests; textual search for `RightTabs`, `[Tab] Git`, `Git Changes`, `Git Diff`, `draw_file_list`, and `draw_diff_detail` returns no source/test matches.

### 4. Remove Git event and refresh lifecycle wiring

- **What:** Remove `TuiEvent::GitRefresh` from its enum declaration in `src/tui/mod.rs`, its critical-delivery branch in `src/tui/events/delivery.rs`, and all construction/application paths. In `src/tui/controller/drain.rs`, remove Git fields from `DrainResult`, Git refresh coalescing, tool-result/run-finished Git refresh derivation, Git event matching, and `apply_git_refresh_result`. In `src/tui/controller/pacing.rs`, remove Git refresh aggregation while preserving footer branch aggregation and other redraw signals. Remove `git_refresh` field/initialization and all pane refresh calls from `src/tui/controller/app/mod.rs`, `reducer.rs`, and `submit.rs`; preserve session switching, worker completion, footer branch refresh, steering feedback, and redraw behavior.
- **Where:** Exact files above; inspect `src/tui/mod.rs` for enum declaration before editing because prior investigation did not capture its line range.
- **Why:** Removing producers but leaving critical event or drain state creates dead lifecycle code; removing event handling without preserving unrelated completion/session state risks behavior regressions.
- **Acceptance:** No Git refresh worker/thread, coordinator, request ID, event, drain result member, redraw side effect, or tool-result-triggered pane refresh remains. `RunFinished`, session switch, footer branch loading, steering, and provider worker reconciliation still flow through existing paths.
- **Guardrails:** Do not remove the independent `FooterGitBranchLoaded` event or `current_git_branch` worker. Do not change provider/tool execution or session persistence. Do not remove generic `ToolCapability::Bash`, `Write`, `HashEdit`, or `Subagents` handling; remove only pane refresh side effects.
- **Verification:** `rg -n "GitRefresh|git_refresh|refresh_git|spawn_git|GitStatusUpdate|RenderedGitDiff" src tests` returns no pane lifecycle matches; inspect `RunFinished`, session switch, footer branch, and steering branches after edits.

### 5. Remove Git keyboard, mouse, and help behavior; preserve shared input

- **What:** In `src/tui/input/mod.rs`, remove Git imports, `RefreshGitPane`, Tab-to-Git switching, Git selection branches, and Git diff scrolling branches. Make Tab retain its non-Git behavior (or fall through to existing action behavior) without right-column tab cycling. In `src/tui/input/mouse.rs`, remove `GitFiles`/`GitDiff` targets, Git-specific refresh result field, Git tab click handling, Git list/detail scrolling and click selection; retain ActivityTree/Detail mouse focus, selection, and scrolling. In `src/tui/input/keybindings.rs`, remove Git tab help text and update/remove tests asserting Git help.
- **Where:** `src/tui/input/{mod.rs,mouse.rs,keybindings.rs}` and any nearby tests discovered by symbol search.
- **Why:** Input must not expose controls for removed UI or emit actions no controller handles.
- **Acceptance:** No key or mouse path can select/scroll/activate Git pane; Activity navigation and detail scrolling still work; autocomplete Tab/Enter/modal precedence remains unchanged; help text contains no Git pane contract.
- **Guardrails:** Keep `#git-status` autocomplete/context-injection candidate and `.gitignore` file completion. Keep modal handling before global input and preserve prompt editing/submit behavior.
- **Verification:** Focused input/mouse/help tests; search for `RightColumnTab`, `RefreshGitPane`, `GitFiles`, `GitDiff`, `git_refresh`, and Git-pane help phrases returns no source/test matches. Confirm retained `git-status` autocomplete tests still exist.

### 6. Reconcile documentation and generated knowledge files

- **What:** Update user-visible help assertions and any current README/feature documentation found by a case-insensitive search to remove claims that Mission Control has Git tabs/panes. Do not edit generic Git/diff tool-output documentation, `#git-status`, footer branch, or provider compression docs. Regenerate hierarchical `AGENTS.md` files through repository generator if source-map documentation is maintained as generated output; do not hand-edit generated `AGENTS.md` files.
- **Where:** `src/tui/input/keybindings.rs` tests/help first; then `README.md`, `docs/features/`, and generated TUI `AGENTS.md` files only when search confirms stale current claims.
- **Why:** User-visible documentation must not advertise removed controls, while shared Git capabilities remain documented accurately.
- **Acceptance:** Current docs/help describe Activity-only right column; no current user-facing text advertises Git pane/tab. Generic Git/diff capabilities remain documented.
- **Guardrails:** No PRD, ADR, or RFC creation/status change. Do not rewrite historical `docs/plans/issue-63-tabbed-right-column-panes.md` or other historical plans; plans are non-authoritative. Do not alter generic Git compression semantics or docs.
- **Verification:** `rg -ni "git (pane|tab|changes|diff)|right column.*git|activity/git" README.md docs/features src/tui --glob '!**/AGENTS.md'`; read updated help/docs; run generator only if required by repository workflow.

### 7. Remove dead tests/imports and validate retained boundaries

- **What:** Delete Git-only tests in removed files and remove stale test fixtures/imports/helpers from remaining TUI tests. Add or retain focused Activity-only layout/render/input checks if existing tests lose coverage through branch deletion; no new Git tests are needed because Git pane is intentionally removed.
- **Where:** `src/tui/controller/app/mod.rs` tests, `src/tui/controller/drain.rs` tests, `src/tui/input/{mod.rs,mouse.rs,keybindings.rs}` tests, `src/tui/render/tests*`, `src/tui/layout.rs`, and any residual files found by compiler/search.
- **Why:** Dead test code can preserve removed contracts or fail compilation; retained-boundary checks prove shared behavior was not accidentally deleted.
- **Acceptance:** No unused imports/exports/constants/helpers remain; tests cover Activity layout/render/input and retained shared Git boundaries where existing tests already cover them.
- **Guardrails:** Do not add tests for removed pane behavior. Do not remove tests for `RenderInputKind::Diff`, `#git-status`, `current_git_branch`, Gitignore completion, GitHub tools, or `bash.git_diff` compression.
- **Verification:** Run focused retained tests first, then full commands in Verification.

## Retained boundaries

- `src/tui/sessions/commands.rs::current_git_branch` and footer branch loading in `src/tui/controller/app/mod.rs` remain.
- `src/agent/prompt_injections.rs` `#git-status` and its tests remain.
- `src/tui/input/autocomplete_sources.rs` Gitignore-aware filesystem completion and tests remain.
- Generic `src/rendering` diff projection, `src/tui/activity.rs` activity diff sections, and activity-detail diff detection remain.
- `src/agent/tool_output_compression.rs` `bash.git_diff` and its docs/tests remain.
- GitHub/resource tools and TUI2 Git worktree detection remain; TUI2 is separate workspace functionality, not Mission Control pane code.
- Shared `TuiPane::ActivityTree`, `TuiPane::Detail`, ActivityTree state, Detail state, and Activity render/input behavior remain.

## Documentation decision

Skip PRD, ADR, and RFC. Observed change is removal of an existing isolated UI feature, not a new product surface, architectural boundary, persistence/config format, dependency, or public contract. Update current help/feature text only when stale pane claims exist. Historical plans remain unchanged.

## Risks / unknowns

- Removing right-tab layout changes right-column vertical geometry; update layout assertions and manually inspect Activity tree/detail proportions.
- Tab behavior may have overlapping autocomplete/modal semantics; preserve precedence and test modal/autocomplete paths.
- Git refresh currently piggybacks on tool results and run completion; remove only refresh side effects so worker/session/reconciliation remains intact.
- Generated AGENTS files currently advertise Git pane modules; regeneration may touch more than TUI files. Keep generated-doc regeneration separate and limited to stale structural knowledge.
- Full verification is not run during planning; compiler may reveal additional cfg/test-only references not found by text search.

## Verification

Run from repository root after implementation:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
rg -n "GitRefresh|git_refresh|GitPane|GitChangedFile|GitPaneStatus|RenderedGitDiff|RightColumnTab|RightTabs|RefreshGitPane|draw_diff_detail|draw_file_list|selected_git|scroll_git|git_pane" src tests README.md docs/features
rg -n "RenderInputKind::Diff|git-status|current_git_branch|gitignore|bash.git_diff" src docs tests
```

Expected residual search behavior: first command returns no Mission Control pane symbols; second command returns retained shared Git/diff symbols. Also inspect `git diff --check`, `git status --short`, changed-file inventory, and final diff for unrelated edits. No credentials, sessions, generated build output, or historical plan rewrites may be included.

## Implementation status

Completed pane removal. Shared Git/diff boundaries retained. Verification: formatting, check, tests (one unrelated flaky CLI smoke failure on initial full run), clippy, and CLI help.
