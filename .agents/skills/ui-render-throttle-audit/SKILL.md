---
name: ui-render-throttle-audit
description: Use when asked to audit UI responsiveness, find fps/render/pixel throttles, diagnose slow or delayed frames, or identify work that blocks the UI thread and should move to workers. On-demand codebase audit producing a prioritized findings report.
---

<UI-Render-Throttle-Audit>
  <Overview>
    On-demand audit of the TUI render/event pipeline to find anything that throttles frame rate,
    delays visible output, or blocks the UI thread. Output is a prioritized findings report with
    file:line evidence and a concrete off-thread or caching fix for each finding.
    The UI thread budget: one frame of drain + state mutation + draw should stay well under 16ms;
    anything on the main loop that can take longer under load is a finding.
  </Overview>

  <Trigger-Conditions>
    - User asks to audit UI/TUI performance, fps, rendering latency, or responsiveness.
    - User reports laggy typing, delayed streaming output, frozen frames, or slow scroll.
    - User asks what should be moved off the UI thread / to a worker thread.
    - User asks why output is not visible immediately after an event.
  </Trigger-Conditions>

  <Hot-Path-Map>
    Everything reachable from these runs on the UI thread and is in scope:
    - `src/tui/controller/app/mod.rs::run()` — main loop: select, drain, dispatch, draw.
    - `src/tui/controller/drain.rs` — production event application (`drain_tui_events_budgeted`
      and `drain_tui_events_budgeted_from`) mutates display state; `drain_tui_events` is test-only.
    - `src/tui/controller/pacing.rs` — `RedrawIntent`, timers, mouse scroll coalescing.
    - `src/tui/render/` — everything called from `render::draw(frame, state)`.
    - `src/tui/state/` — reducers and selectors invoked during drain and draw.
    - `src/tui/input/` — key/mouse/paste handlers dispatched from the loop.
    Off-thread seams already established (extend these, do not bypass them):
    - Worker threads via `thread::spawn` + `Sender<TuiEvent>` (see `controller/app/submit.rs`,
      `controller/app/auth.rs`, `controller/app/compaction.rs`, `controller/app/startup.rs`,
      `controller/app_support.rs`; paths here are relative to `src/tui/`).
    - `controller/input_bridge.rs` — dedicated crossterm reader thread, including the Windows
      key-burst paste fallback.
  </Hot-Path-Map>

  <Audit-Checklist>
    Walk each category against the hot-path map. Every hit needs evidence (file:line) or explicit clearance.

    1. Blocking I/O on the UI thread
       - Filesystem: `std::fs::*`, `read_to_string`, `File::open`, dir walks in drain/draw/input paths.
       - Subprocesses: `Command::new(...).output()/.status()/.wait()` without a worker thread.
       - Network / provider calls: any request not routed through the blocking-worker + channel seam.
       - Channel misuse: `recv()` (blocking) where `try_recv()`/`recv_timeout()` is required;
         unbounded `send` loops that starve the draw.
       - Locks: `Mutex`/`RwLock` acquired on the UI thread that a worker can hold across slow work.
       - Worker joins: `handle.join()` on the main loop instead of `is_finished()` poll / timeout detach.

    2. Per-frame recomputation (fps throttles)
       - Work in `render::draw` that is O(transcript) or O(events) every frame without a cache:
         re-wrapping, re-sanitizing, re-parsing, re-highlighting, re-measuring unicode width.
       - Cache invalidation that clears more than it must (e.g. whole-cache clear on one-entry change);
         reference: `state/activity_state.rs` targeted invalidation.
       - Allocation churn: building `Vec<Line>`/`String` from scratch per frame for unchanged content.
       - Layout solves or regex compiles inside the draw closure instead of hoisted/lazy-static.

    3. Visibility latency (things not appearing immediately)
       - Drain budget: does `DrainLoopBudgetState` still guarantee a draw between exhausted drains?
         Any new loop that applies unbounded events before allowing a frame is a finding.
       - `RedrawIntent` misses: state mutations that change visible output but never call
         `request_immediate()`/`request_scroll()` — output changes invisibly until the next timer tick.
       - Timer math in `pacing.rs::next_ui_timer_timeout`: a new animated/expiring UI element that is
         not folded into `next_due` will not repaint until an unrelated event arrives.
       - Coalescing that drops rather than defers: preview deltas may drop, but final/critical events
         must always force reconstruction and a frame.
       - Startup: anything added to the pre-first-frame path (`draw_initial_frame` must run before
         slow loading; `controller/app/startup.rs` splits worker results into
         `TuiEvent::StartupCriticalLoaded` and `TuiEvent::StartupDecorativeLoaded`).

    4. Event backpressure and floods
       - Paste bursts, streaming token floods, mouse scroll storms: confirm coalescing paths still
         batch (scroll coalescing in `pacing.rs`, Windows key-burst paste fallback in
         `controller/input_bridge.rs`, not the UI loop).
       - `send_critical` vs `send_best_effort`: hot producers using critical sends can stall workers;
         critical-path consumers relying on best-effort can lose required repaints.

    5. Draw-side output cost
       - Full-buffer redraw where ratatui diffing was defeated (recreating `Terminal`, forced clears,
         `terminal.clear()` in a loop path).
       - Writing to stdout/stderr directly from UI-thread code outside the terminal guard
         (breaks the alternate screen and forces expensive repaints).
  </Audit-Checklist>

  <Search-Recipes>
    Run these scoped to `src/tui`, then manually classify each hit as
    UI-thread (finding) or worker-thread (clear):
    - grep: `std::fs::|read_to_string|File::open` — sync fs in hot paths.
    - grep: `Command::new` — subprocess spawns; verify each is on a worker thread.
    - ast_grep: `$H.join()` — blocking joins on the main loop.
    - ast_grep: `$RX.recv()` — blocking channel receives (vs `try_recv`/`recv_timeout`).
    - ast_grep: `thread::sleep($D)` — sleeps on the UI thread.
    - ast_grep: `$M.lock()` / `$M.write()` — lock acquisition reachable from drain/draw.
    - grep: `request_immediate|request_scroll` — cross-check every state mutation site that
      changes visible output has a matching redraw intent.
    - ast_grep: `Regex::new($P)` — regex compilation inside render/drain functions.
    For each `thread::spawn` found in `src/tui`, confirm results return via `Sender<TuiEvent>`
    and completion is detected by poll, not join.
  </Search-Recipes>

  <Measurement>
    Back findings with numbers where possible; do not report guesses as measurements.
    - `MC_TUI_PERF=1` (or `MAGI_TUI_PERF=1`) enables `src/tui/perf.rs` counters only in
      test/debug-assertion builds (`cfg(any(test, debug_assertions))`), not normal release builds:
      drain us, draw us, projected cards, backlog before/after drain — cites real frame costs.
    - Profile harness: `src/test_support/profile_harness.rs` has ignored `profile_tui_render_pipeline*`
      scenarios (including idle, streaming, heavy_transcript, scroll). Run the aggregate with
      `cargo test --quiet --lib test_support::profile_harness::profile_tui_render_pipeline -- --exact --ignored --nocapture`.
      For one scenario, append its suffix (e.g. `_streaming`) to the test name; keep `--exact`
      to avoid also running every matching scenario. Use the same command for before/after numbers.
    - When a finding is fixed, re-run the same scenario and report the delta.
  </Measurement>

  <Report-Format>
    Produce the audit as a single report, ordered by severity:
    1. **Blocking** — UI thread can stall >16ms under realistic load (blocking I/O, joins, floods).
    2. **Throttling** — per-frame recompute or allocation churn that scales with content size.
    3. **Latency** — output exists in state but is not drawn immediately (missing intent/timer/coalesce bug).
    4. **Cleared** — categories checked with no findings (state this explicitly).
    Each finding: `file:line` evidence, why it blocks/throttles, measured or estimated cost,
    and the fix — named seam to move work onto (worker thread + `TuiEvent`, cache + targeted
    invalidation, coalescing, redraw intent) rather than a vague "optimize".
  </Report-Format>

  <Hard-Rules>
    - Audit only; do not modify code unless the user explicitly asks for fixes.
    - Classify by thread before reporting: code inside a `thread::spawn` closure is not a UI-thread finding.
    - Respect existing architecture: fixes must route work through the worker + `Sender<TuiEvent>` seam,
      never an async side-channel in the UI (see `src/tui/AGENTS.md` conventions).
    - Test-only and `#[cfg(test)]` code is out of scope.
    - `TestBackend` timings prove projection cost only, not terminal write/flush cost — label them as such.
    - Never recommend removing event coalescing or the drain budget to "show more frames".
  </Hard-Rules>
</UI-Render-Throttle-Audit>
