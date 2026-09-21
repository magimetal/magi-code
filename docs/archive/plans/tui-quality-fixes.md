# TUI Quality Fixes — Implementation Plan

**Created:** 2026-06-15
**Scope:** `src/tui/` verified audit findings
**Branch:** `worktree/clear-valley-21ba`

## Phases

### Phase 1: Correctness — State & Session Hydration
1. **H1 — Activity duplicate-Started stale topology** (`src/tui/state/activity_state.rs`)
   - On `Started` for existing node, compare old vs new parent. If changed, detach from old parent's children/roots, attach to new, set `invalidate_visible_nodes = true`.
   - Acceptance: focused state test — start node as root, re-start under parent, assert root no longer contains id, parent children contains id once.
   - Verify: `cargo test --lib tui::state`

2. **M2 — Silent tool-result schema drop** (`src/tui/sessions/history.rs`)
   - Replace silent `None`/`continue` on parse failure with sanitized warning diagnostic appended to transcript.
   - Acceptance: malformed tool_result event produces visible warning, not silent drop.
   - Verify: `cargo test --lib tui::sessions`

3. **M3 — Session switch blind drain** (`src/tui/sessions/commands.rs`)
   - `drain_stale_tui_events()` must preserve critical events (`RunFinished`, `RunCanceled`, `Error`). Only discard session-bound output deltas.
   - Acceptance: critical events queued at switch time survive drain.
   - Verify: `cargo test --lib tui::sessions`

### Phase 2: Shutdown & Thread Lifecycle
4. **H2 — Worker thread detached on exit** (`src/tui/controller/app.rs`)
   - On exit/`run()` return, attempt bounded join of worker thread. If still running after grace period, detach with warning.
   - Acceptance: worker thread joined or explicit detach warning logged.
   - Verify: `cargo test`

5. **M5 — Helper threads fire-and-forget** (`src/tui/controller/app.rs`, `app_support.rs`)
   - Add `// fire-and-forget: ...` comment documenting intentional detach for update-check, git-refresh, model-catalog, browser-opener threads. No handle tracking needed for ephemeral threads.
   - Acceptance: each spawn site has documented contract.
   - Verify: `cargo clippy -- -D warnings`

6. **M6 — Channel delays worker completion ~500ms** (`src/tui/worker.rs`)
   - Consolidate final-event + `RunFinished` into single composite critical send.
   - Acceptance: worker completion sends at most one critical event.
   - Verify: `cargo test`

7. **L2 — Mutex poisoning drops final-event** (`src/tui/worker.rs`)
   - Replace `if let Ok(...)` with `.unwrap_or_else(|p| p.into_inner())` for poisoned lock recovery.
   - Acceptance: poisoned lock still recovers final event.
   - Verify: `cargo test`

### Phase 3: Performance — Hot Path Clones & Projections
8. **H6 — Selection render full projection** (`src/tui/state/mod.rs`, `src/tui/render/transcript.rs`)
   - Windowed projection for selection path: apply highlight to visible window + overscan only, not entire transcript.
   - Acceptance: selection mode no longer projects entire transcript per frame.
   - Verify: `cargo test`

9. **H7 — Mouse click double projection** (`src/tui/input/mouse.rs`)
   - Single combined hit-test pass returning both button and text position from one projection.
   - Acceptance: one projection per click event, not two.
   - Verify: `cargo test`

10. **M7 — Git diff clones all lines per render** (`src/tui/render/git.rs`)
    - Render only visible slice from `diff_render_scroll` + pane height.
    - Acceptance: large diff no longer clones/converts full line set per frame.
    - Verify: `cargo test`

11. **M8 — Activity detail clones cached vectors** (`src/tui/state/mod.rs`, `src/tui/render/activity.rs`)
    - Return borrowed refs or render visible slice only.
    - Acceptance: no full-vector clone per frame.
    - Verify: `cargo test`

### Phase 4: Parsing & Cleanup Correctness
12. **M1 — Git porcelain v1 parser** (`src/tui/git.rs`)
    - Switch to `git status --porcelain=v1 -z`, parse NUL-delimited records.
    - Acceptance: filenames with special characters parsed correctly.
    - Verify: `cargo test --lib tui::git`

13. **M4 — Git cleanup ignores kill failures** (`src/tui/git.rs`)
    - Capture kill command statuses, propagate as warning.
    - Acceptance: cleanup failures surfaced, not silently dropped.
    - Verify: `cargo test`

### Phase 5: Quick Wins
14. **L4 — No panic hook before raw mode** (`src/tui/mod.rs`)
    - Install panic hook before `TerminalGuard::enter()` that restores terminal state.
    - Acceptance: panic during TUI restores terminal.
    - Verify: `cargo test`

15. **L5 — Help text rebuilt per wheel event** (`src/tui/input/keybindings.rs`)
    - `std::sync::LazyLock<String>` for cached help text.
    - Acceptance: help_text() called once, not per event.
    - Verify: `cargo test`

16. **L8 — CI missing --locked** (`.github/workflows/ci.yml`)
    - Add `--locked` to cargo fmt/check/test/clippy commands.
    - Acceptance: CI runs reproducible builds.
    - Verify: visual inspection.

### Deferred (separate efforts)
- H3: cancellation latency (downstream audit)
- H4/H5: oversized module splits (large refactor)
- M9/M10/M11: clone/micro-perf (profiling needed)
- M12: ratatui feature unification (dep policy)
- M13: semantic action boundary (architecture)
- M14: proc-macro review policy
- L1/L6/L7/L9/L10/L11: low-priority/style/cosmetic

## Final Verification
```bash
cargo fmt --check && cargo check && cargo test && cargo clippy -- -D warnings
```
