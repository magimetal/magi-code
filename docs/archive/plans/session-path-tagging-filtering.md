# Plan: Per-Session Path Tagging and `/sessions` Path Filtering

## Objective
Add session scope tagging so new persisted sessions store a resolved repository/cwd grouping path, and `/sessions` only lists sessions matching current resolved path.

## Documentation Decision
PRD: skipped by task constraint (`DOCUMENTATION: none`). ADR: skipped because change stays within existing sessions metadata/JSONL architecture. RFC: skipped because grouping key decision is resolved in this plan.

## Observed Current State
- `src/cli/mod.rs` resolves startup cwd with `env::current_dir()?`, creates/resumes `Session` through `SessionManager`, then passes same `cwd` into print/TUI paths.
- `src/sessions/manager.rs` creates `Session { id, path }` only; `SessionManager::create()` intentionally does **not** create JSONL until first append.
- `src/sessions/event.rs` serializes explicit JSONL event fields: `event_type`, `timestamp`, `session_id`, `cwd`, `payload`.
- `src/sessions/write.rs` appends events through `record_session_event(..., cwd, ...)` / `Session::append_owned()`, redacts payloads, and updates metadata sidecar after each append.
- `src/sessions/metadata.rs` owns listing sidecar schema (`SessionMetadataRecord`, schema version `2`) and summaries consumed by list UI.
- `/sessions` TUI command path:
  - `src/tui/input/submit_command.rs` maps slash command to `TuiSubmitCommand::Sessions`.
  - `src/tui/controller/app/submit.rs` calls `open_sessions_modal(...)`.
  - `src/tui/controller/app/modals.rs` calls `session_picker_rows(&self.state.session_manager, self.state.active_session_id())`.
  - `src/tui/sessions/commands.rs::session_picker_rows()` calls `manager.list_metadata_summaries()`, reverses newest-first, and builds picker rows.
  - `src/tui/sessions/commands.rs::execute_prune_sessions_command()` refreshes open picker rows after pruning and must be updated with any `session_picker_rows` signature change.
- `ShellState` carries `cwd` in `src/shell/mod.rs`; `MissionControlApp` stores it at `self.state.cwd`.
- No `git2` dependency exists in `Cargo.toml`; existing git worktree code in `src/tui2/workspace.rs` shells out to `git -C ... rev-parse` and `git worktree list --porcelain`.

## Decided Grouping Key
Use canonical primary worktree path from `git -C <cwd> worktree list --porcelain`, first `worktree <path>` entry, when `cwd` is inside a Git worktree. If not inside Git, use literal/canonical cwd.

Evidence from repo:

```text
$ git -C /Users/magimetal/Dev/magi-code worktree list --porcelain | sed -n '1,12p'
worktree /Users/magimetal/Dev/magi-code
HEAD 3cc486d7feadb92ca12506081973127ad353d9f8
branch refs/heads/main

worktree /Users/magimetal/.herdr/worktrees/magi-code/tui-v2
HEAD 1b911309ed630b5b1fd474065095870418b41ba3
branch refs/heads/tui-v2

$ git -C /Users/magimetal/.herdr/worktrees/magi-code/tui-v2 worktree list --porcelain | sed -n '1,12p'
worktree /Users/magimetal/Dev/magi-code
HEAD 3cc486d7feadb92ca12506081973127ad353d9f8
branch refs/heads/main

worktree /Users/magimetal/.herdr/worktrees/magi-code/tui-v2
HEAD 1b911309ed630b5b1fd474065095870418b41ba3
branch refs/heads/tui-v2
```

Why not `git rev-parse --show-toplevel`: it returns the current linked worktree root, so main checkout and linked worktree would not match. Why not `--absolute-git-dir`: it differs for each linked worktree. `--git-common-dir` is same across linked worktrees, but is a `.git` implementation directory, not the user-facing repo/worktree path requested. First porcelain `worktree` entry is same across linked worktrees and names the primary repo directory.

## Implementation Tasks

### 1. Add session scope path resolver
- What: Add internal resolver for current session grouping path.
- Where: new `src/sessions/scope.rs`, re-export `pub(crate)` from `src/sessions/mod.rs`.
- Why: One tested source for write-time tagging and list-time filtering.
- Design:
  - `pub(crate) fn resolve_session_scope_path(cwd: &Path) -> PathBuf`.
  - Try `git -C cwd rev-parse --is-inside-work-tree`; if stdout is `true`, run `git -C cwd worktree list --porcelain` and parse first `worktree ` line.
  - Canonicalize selected Git worktree path when possible; if canonicalize fails, keep parsed absolute path.
  - Non-Git fallback: keep literal `cwd.to_path_buf()` if already absolute; otherwise join with `std::env::current_dir()` only in tests/callers where needed. Since CLI passes absolute `env::current_dir()`, no extra cwd discovery needed in production.
  - Do not add `git2` dependency.
- Acceptance criteria:
  - Resolver returns same path for main checkout and linked worktree of same repository.
  - Resolver returns cwd for non-Git directory.
  - Git command failure returns cwd, not hard failure.
- Guardrails:
  - No async runtime.
  - No dependency addition.
  - Do not reuse `find_git_dir()` branch helper; it cannot identify primary worktree grouping.
- Verification:
  - `cargo test sessions::scope`

### 2. Add explicit JSONL session scope field
- What: Extend `SessionEvent` with explicit optional session scope path field.
- Where: `src/sessions/event.rs` and event constructors/callers in `src/sessions/write.rs`.
- Why: New sessions carry durable per-session scope in JSONL; old sessions lacking field stay hidden as requested.
- Design:
  - Add field: `pub session_path: Option<PathBuf>`.
  - Serde: `#[serde(default, skip_serializing_if = "Option::is_none")]` so old JSONL deserializes and tests can build legacy events.
  - In `SessionEvent::new(...)`, set `session_path: Some(resolve_session_scope_path(&cwd))`.
  - Keep `cwd` unchanged for existing replay/debug semantics.
- Acceptance criteria:
  - New serialized events contain `session_path`.
  - Existing JSONL without `session_path` deserializes with `None`.
- Guardrails:
  - Do not migrate old JSONL.
  - Do not put path in payload; keep top-level explicit field.
  - Redaction remains unchanged for payload; path is already stored today as `cwd`.
- Verification:
  - Extend `src/sessions/event.rs` tests for new field and legacy missing-field parse.

### 3. Index session scope in metadata sidecar
- What: Store first explicit JSONL `session_path` in metadata summary used by listings.
- Where: `src/sessions/metadata.rs`.
- Why: `/sessions` can filter without scanning every JSONL on each modal open.
- Design:
  - Bump `SESSION_METADATA_SCHEMA_VERSION` from `2` to `3`.
  - Add `session_path: Option<PathBuf>` to `SessionMetadataRecord`.
  - Add `pub(crate) session_path: Option<PathBuf>` to `SessionMetadataSummary`.
  - In `SessionMetadataRecord::empty`, initialize `session_path: None`.
  - In `apply_event`, set `self.session_path = event.session_path.clone()` only when current field is `None` and event has `Some`.
  - In `session_metadata_summary`, pass record field through.
- Acceptance criteria:
  - Metadata records for new sessions include scope path after first append.
  - Metadata rebuild from old JSONL with no field leaves `session_path: None`, so old sessions are hidden by filter.
- Guardrails:
  - Do not derive scope from legacy `event.cwd`; that would violate accepted no-migration behavior.
  - Keep durable writes through existing `atomic_write` path.
- Verification:
  - Add metadata unit tests proving new session metadata carries scope and legacy missing scope remains `None`.

### 4. Filter `/sessions` picker rows by current scope
- What: Resolve current scope once when `/sessions` opens and filter rows to matching summaries.
- Where:
  - `src/tui/controller/app/modals.rs::open_sessions_modal()`
  - `src/tui/sessions/commands.rs::session_picker_rows()`
  - `src/tui/sessions/commands.rs::execute_prune_sessions_command()` open-picker refresh path
- Why: User sees only sessions from same repo/worktree group or same non-Git cwd.
- Design:
  - Change signature to `session_picker_rows(manager: &SessionManager, active_session_id: Option<&str>, current_cwd: &Path) -> anyhow::Result<Vec<SessionPickerRow>>`.
  - Inside, compute `let current_session_path = resolve_session_scope_path(current_cwd);` once.
  - Filter: `summary.session_path.as_deref() == Some(current_session_path.as_path())`.
  - Continue newest-first ordering after filter.
  - Update `open_sessions_modal()` call to pass `&self.state.cwd`.
  - Update `execute_prune_sessions_command()` picker refresh call to pass `&shell_state.cwd` so pruning preserves the same scoped view.
- Acceptance criteria:
  - Sessions from another repo/cwd do not appear.
  - Main worktree and linked worktree sessions for same repo do appear together.
  - Existing sessions without `session_path` do not appear.
- Guardrails:
  - Do not change `--continue`, `--resume`, pruning, or direct session open semantics unless tests prove required; request only targets `/sessions` listing.
  - Do not silently include legacy sessions lacking path.
- Verification:
  - Extend `src/tui/sessions/commands.rs` tests for matching, non-matching, missing `session_path`, and open-picker prune refresh cases.

### 5. Keep current creation behavior, but persist tag on first append
- What: Do not create orphan JSONL at `SessionManager::create()` only to store path.
- Where: `src/sessions/manager.rs`, `src/sessions/write.rs`.
- Why: Existing design intentionally avoids abandoned interactive shells leaving session files.
- Design:
  - Leave `SessionManager::create()` signature/behavior unchanged.
  - First persisted event for a new session writes `session_path`; metadata sidecar captures it.
- Acceptance criteria:
  - New idle shell with no events still creates no JSONL.
  - Once user sends first prompt/diagnostic, session path is persisted.
- Guardrails:
  - No new session header event unless implementation proves necessary; normal event field is enough.
- Verification:
  - Existing append tests remain valid; add assertion that first event has `session_path`.

### 6. Backcompat/deletion behavior
- What: Keep old sessions hidden from `/sessions` if they lack explicit `session_path`.
- Where: `src/sessions/metadata.rs` filter consumers.
- Why: User explicitly accepted no migration and pruning old sessions manually.
- Acceptance criteria:
  - JSONL without `session_path` deserializes and can still be resumed by ID.
  - `/sessions` does not show summaries with `None` scope.
- Guardrails:
  - Do not delete old session files.
  - Do not backfill from `cwd`.

## Test Plan
Run smallest focused checks first, then broad Rust checks:

```bash
cargo test sessions::scope
cargo test sessions::event
cargo test sessions::metadata
cargo test tui::sessions::commands
cargo fmt --check
cargo check
cargo clippy -- -D warnings
```

If test names differ after implementation, use closest module-level commands:

```bash
cargo test sessions::metadata
cargo test tui::sessions::commands
```

## Risks / Assumptions
- Observed: `git worktree list --porcelain` first entry is primary worktree for main checkout and linked worktree in this repo.
- Inferred: Git porcelain order is stable enough for this CLI because existing `src/tui2/workspace.rs` already marks first entry as default.
- Inferred: `session_path` as local path is acceptable because JSONL already stores `cwd` per event.
- Unknown: Behavior for bare repos or unusual separate git-dir layouts. Resolver should fall back to cwd when worktree parsing fails.
- Risk: Running Git during every event append adds small subprocess cost. Acceptable for CLI session events; if later measured problematic, cache scope path in `ShellState`/agent run config.
