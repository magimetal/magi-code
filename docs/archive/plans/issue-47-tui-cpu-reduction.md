# Issue 47 TUI CPU Reduction Plan

## Scope

Implement surgical CPU reductions for issue #47 using current TUI code and pre-fix profiling baseline. Scope includes the full profile-wide CPU pass, not only idle TUI, so compare all JSON scenarios before and after fixes. Preserve blocking runtime, bounded TUI channel, critical-event delivery, provider stream order, tool semantics, session/output formats, and rendering determinism.

## Current facts

- Repo: `/Users/magimetal/.supacode/repos/magi-code/issue-47`, branch issue-47 at `c736ba050206d85a84fd4b4cefa2a9ae44c559c1` before profiling.
- Versions observed in `Cargo.toml`: Rust 2024, `ratatui 0.30`, `crossterm 0.29`, `tachyonfx 0.25`.
- Baseline command already captured: `python3 scripts/profile_cpu.py --repo . --all --min-seconds 10 --json`.
- Baseline artifacts: `target/profiling/issue-48/profile-results.json`, `target/profiling/issue-48/profile-summary.md`, `target/profiling/issue-48/idle-tui-pty-piped.sample.txt`. The default harness path is issue-48; post-fix profiling must use a separate out-dir so these baseline files are not overwritten.
- Baseline metrics:
  - `startup_discovery`: 13,935 iterations / 1,784,599,710 discovered_items.
  - `provider_sse_parser`: 324,234 iterations / 5,511,978 events_parsed.
  - `rendering_heavy_transcript`: 716 iterations / 2,975,696 rendered_units.
  - `tui_streaming_simulation`: 3,309 iterations / 900,048 state_units.
  - `tui_effects`: 1,371 iterations / 34,275 effect_units.
  - `tool_timeout_cleanup`: 475 iterations / 949 cleanup_units.
  - Idle PTY sample: 0.1% CPU before, 0.2% after; mostly blocked in `kevent` under `crossterm::event::poll`.
- Current-code refresh:
  - Assistant delta coalescing already exists in `VisualPacer`; do not reimplement it.
  - TUI loop still has fixed 5ms `LOW_LATENCY_EVENT_POLL_INTERVAL` in `src/tui/mod.rs`.
  - Prompt cursor blink toggles every 500ms even when cursor cannot render.
  - `src/tui/effects.rs` repeatedly computes `layout_for` during effect trigger/sync paths.
  - `src/tui/state/activity_state.rs` invalidates full activity render cache after every activity event.
  - `src/providers/stream.rs` has `semantic_progress`, but still clone-compares full parser semantic state per SSE event.
  - `src/tools/process.rs` probes process groups through repeated `/bin/ps` calls in cleanup loops.
  - `src/hooks/mod.rs` calls process-tree cleanup again after timeout/truncation cleanup already ran.
  - `src/tui/input/autocomplete_sources.rs` canonicalizes each candidate file.
  - `src/skills/mod.rs` uses `WalkDir` for shallow skill discovery.

## Chosen fix candidates

1. TUI loop idle cadence + prompt blink gate + effect redraw cap.
2. Activity state/cache churn and activity-delta coalescing.
3. TachyonFX layout recomputation cuts.
4. Process/hook cleanup subprocess churn.
5. SSE parser semantic-progress clone removal.
6. Startup discovery syscall cuts for file autocomplete and skill discovery.

Not chosen for first pass: broad transcript renderer redesign. Baseline shows heavy transcript rendering cost, but current issue asks surgical CPU reductions without architecture churn. Re-run profile after chosen fixes; open follow-up only if transcript remains dominant.

## Phase 1 — TUI loop cadence fixes

### Task 1.1: Add adaptive input poll timeout

- **What:** Replace unconditional 5ms crossterm poll timeout with a helper that keeps 5ms during active work and uses a longer idle timeout only when UI is static.
- **References:** `src/tui/mod.rs` (`LOW_LATENCY_EVENT_POLL_INTERVAL`, main loop around event drain/draw/poll), `src/tui/effects.rs` (`TuiEffects::needs_redraw`).
- **Acceptance criteria:**
  - Low-latency polling remains active when any of these are true: active run, worker handle present or finishing, model catalog loading, login worker active, compaction worker active, pending `VisualPacer` assistant/activity content, active TachyonFX effects, toast expiry due soon, prompt cursor blink due and visible, running-status animation frame due, or any other explicit near-term UI timer is pending.
  - Static idle TUI uses a longer timeout, initially 50ms, with no extra wakeups from prompt blink when cursor hidden.
  - Worker/provider events remain drained before input polling each loop.
  - Idle PTY profile remains mostly blocked in `kevent`; no visible input lag during active streaming, login/model loading, compaction, or running-status animation.
- **Guardrails:**
  - Do not change `send_critical`, `send_best_effort`, channel capacity, event ordering, or critical event loss semantics.
  - Do not introduce async runtime or unbounded channels.
  - Do not lengthen polling while provider/login/model/compaction work is active.
  - Do not classify effect-only frame skipping as idle when active effects still need low-latency input polling.
- **Verification:**
  - Add focused unit tests for poll-timeout helper covering idle, running prompt, pending effects, and hidden cursor cases.
  - Run `cargo test tui::` or narrower matching tests after implementation.

### Task 1.2: Gate prompt cursor blink

- **What:** Only toggle/redraw prompt cursor when prompt pane is focused and input state can render cursor.
- **References:** `src/tui/mod.rs` (`PROMPT_CURSOR_BLINK_INTERVAL` block), `src/tui/state/mod.rs` (`focus_prompt`, `focus_transcript`, `focus_activity_tree`, `focus_activity_detail`, `prompt_cursor_visible`).
- **Acceptance criteria:**
  - Cursor blink does not mark redraw when prompt is unfocused.
  - Cursor remains visible immediately after returning focus to prompt.
  - Prompt editing behavior unchanged.
- **Guardrails:**
  - Do not remove cursor state; only skip invisible blink work.
  - Do not alter key handling or prompt submission semantics.
- **Verification:**
  - Add/adjust state or TUI-loop helper tests for focused vs unfocused blink eligibility.

### Task 1.3: Cap visual effect redraw cadence

- **What:** Add frame pacing so active TachyonFX effects redraw at no more than 60fps while input/event polling remains low latency.
- **References:** `src/tui/mod.rs` draw block, `src/tui/effects.rs` (`begin_frame`, `needs_redraw`, running status frame interval).
- **Acceptance criteria:**
  - Active effects request redraw only when frame interval elapsed or non-effect state changed.
  - Input polling still uses low-latency interval while effects are active.
  - Running status frame changes at existing 180ms cadence.
  - Skipped effect-only frames do not consume TachyonFX elapsed time: `process_after_draw` receives elapsed duration measured since the last actual effect processing, not since the last loop iteration or skipped draw.
  - Non-effect redraws may bypass the effect frame cap, but if effects are processed during that draw their elapsed clock still advances exactly once.
- **Guardrails:**
  - Do not process effects before normal render.
  - Do not serialize effect state.
  - Do not run infinite effects without cancellation.
  - Do not call `effects.begin_frame()` or reset the effect timer on skipped effect-only frames; timing advances only when effects will actually be processed.
- **Verification:**
  - Add tests for frame gate helper: immediate state redraw bypasses cap; pure effect redraw obeys cap; skipped effect-only frames accumulate elapsed until the next `process_after_draw` call instead of dropping time.
  - Run `cargo test tui::effects` and focused TUI loop tests.

## Phase 2 — Activity event/cache churn fixes

### Task 2.1: Coalesce same-id preview activity deltas in VisualPacer

- **What:** Merge adjacent `ActivityEvent::Delta { id, preview }` events for same id inside `VisualPacer`, while flushing before structural/critical activity events.
- **References:** `src/tui/mod.rs` (`VisualPacer`, `drain_tui_events_with_pacer`, `apply_activity_event_to_state`), `src/output` activity event definitions.
- **Acceptance criteria:**
  - Adjacent same-id preview deltas become one state application.
  - Deltas are never coalesced across `Started`, `FinalPreview`, `Finished`, output critical events, errors, `Done`, or run-finished events.
  - Final activity state is identical to uncoalesced application.
- **Guardrails:**
  - Critical TUI events remain non-lossy.
  - Preview deltas may coalesce only within existing best-effort preview path.
  - Do not change activity IDs, status transitions, or transcript activity links.
- **Verification:**
  - Add unit test using `drain_tui_events_with_pacer` showing same-id deltas merge and `Finished` flushes pending preview before completion.

### Task 2.2: Split activity cache invalidation

- **What:** Replace full `ActivityRenderCache::clear()` on every activity event with targeted invalidation: visible-node cache only when structure/expansion changes; selected-detail cache only when selected activity detail text can change.
- **References:** `src/tui/state/mod.rs` (`ActivityRenderCache`, `invalidate_activity_render_cache`, `cached_visible_nodes`, `selected_activity_display_lines`, `detail_visual_rows`), `src/tui/state/activity_state.rs` (`apply_activity_event`, `attach`, `follow_activity_tail_after_append`).
- **Acceptance criteria:**
  - Existing `ActivityEvent::Delta` for non-selected activity preserves `visible_nodes` and selected-detail cache.
  - Existing `ActivityEvent::Delta` for selected activity invalidates selected-detail cache but preserves `visible_nodes`.
  - `ActivityEvent::Delta` for a missing id is structural because current code creates and attaches a diagnostic root; it must invalidate `visible_nodes`, preserve follow-tail behavior, and still reset selected detail if selection changes.
  - `Started`/new attach invalidates visible-node cache.
  - Status/metadata/final-preview updates invalidate selected detail only when selected id is affected.
  - Follow-tail selection changes still reset detail cache and scroll correctly.
  - Activity tree row rendering still reflects status/metadata changes because rows read current `nodes` values.
- **Guardrails:**
  - Do not cache rendered activity tree lines.
  - Do not skip transcript invalidation when `transcript_activity_links` require it.
  - Do not change activity ordering, selection clamping, follow-tail behavior, or detail scroll semantics.
- **Verification:**
  - Add state tests for existing non-selected delta preserving visible/selected-detail cache, existing selected delta invalidating detail only, missing-id delta invalidating visible nodes and preserving follow-tail, and new child/root invalidating visible nodes.
  - Run `cargo test tui::state` or narrower activity-state tests.

## Phase 3 — Effect layout recomputation cuts

### Task 3.1: Reuse layout during effect processing

- **What:** Compute `layout_for` once per `process_after_draw` call and pass layout pieces into activity, transcript-card, assistant-reveal, and running-status sync helpers.
- **References:** `src/tui/effects.rs` (`process_after_draw`, `sync_activity_targets`, `sync_transcript_card_targets`, `sync_assistant_reveal_target`, `running_status_area`).
- **Acceptance criteria:**
  - `process_after_draw` performs one layout calculation per frame.
  - Existing target cancellation on hidden/mismatched activity/transcript areas still works.
  - Tests for resize/hidden assistant reveal and transcript-card cancellation continue to pass.
- **Guardrails:**
  - Do not move business state into render/effect code.
  - Do not widen effect target areas.
  - Do not change effect mode semantics (`Off`, `Reduced`, `Standard`, `Full`).
- **Verification:**
  - Add a small helper-level test if practical; otherwise rely on existing `tui::effects` tests plus profiling `tui_effects`.

### Task 3.2: Avoid repeated layout in activity trigger bursts

- **What:** Where `src/tui/mod.rs` loops through completion/movement triggers, compute layout once or add `TuiEffects` batch trigger methods that share layout for all activity effects in that drain result.
- **References:** `src/tui/mod.rs` trigger block after `drain_result`, `src/tui/effects.rs` trigger methods.
- **Acceptance criteria:**
  - Multiple activity completions/movements in one drain result do not call `layout_for` once per trigger type per id.
  - Effect keys and max-target eviction behavior unchanged.
- **Guardrails:**
  - Keep public effect API crate-private.
  - Do not batch across separate TUI loop iterations.
- **Verification:**
  - Existing `tui::effects` tests pass; add targeted test if new batch helper exposes observable ordering/eviction behavior.

## Phase 4 — Cleanup subprocess churn fixes

### Task 4.1: Remove duplicate hook cleanup call

- **What:** Delete second `terminate_child_tree_and_wait` after timeout/truncation because loop already terminated and captured `CleanupOutcome`.
- **References:** `src/hooks/mod.rs` hook runner loop around timeout/truncation cleanup.
- **Acceptance criteria:**
  - Hook timeout and output-limit paths terminate once.
  - Existing stdin/pipe reader join handling and cleanup diagnostics remain intact.
  - Hook failure category and sanitized messages unchanged.
- **Guardrails:**
  - Do not expose hook diagnostics in provider-visible tool results.
  - Do not change hook payload, policy, or redaction semantics.
- **Verification:**
  - Add/adjust hook runner test to assert timeout/truncation reports same diagnostics without duplicate cleanup side effects where observable.
  - Run `cargo test hooks`.

### Task 4.2: Reduce `/bin/ps` process-group probe frequency

- **What:** Keep `kill -0` as cheap liveness probe, but throttle `/bin/ps` zombie/live-member checks inside `poll_process_group_exit`; always perform a final `/bin/ps` check before declaring group still present.
- **References:** `src/tools/process.rs` (`poll_process_group_exit`, `probe_process_group`, `process_group_has_live_members`, `process_statuses_have_live_member`).
- **Acceptance criteria:**
  - Normal cleanup success path uses fewer `/bin/ps` invocations during grace period.
  - Zombie-only process groups still count as exited.
  - Descendant process cleanup remains preserved.
- **Guardrails:**
  - Do not remove process-group signaling.
  - Do not treat zombies as live.
  - Do not reduce `TERM_GRACE`, `KILL_GRACE`, or bounded pipe reader join behavior unless profiling proves need.
- **Verification:**
  - Add unit tests around `process_statuses_have_live_member` if missing and helper tests for probe throttle logic using injectable timestamps/counters if practical.
  - Run `cargo test process`.

## Phase 5 — SSE parser semantic-progress clone removal

### Task 5.1: Return explicit semantic-progress from parser mutation helpers

- **What:** Remove `ParserSemanticState` clone/compare in `push_chunk_outcome`; make parse helpers report whether they mutated semantic parser state or emitted events.
- **References:** `src/providers/stream.rs` (`StreamParseOutcome`, `StreamParser::push_chunk_outcome`, `parse_data_event`, `collect_response_item`, `parse_tool_calls`, `collect_tool_call`, `done_event`, reasoning summary reconciliation).
- **Acceptance criteria:**
  - `semantic_progress` remains true when parser accumulates tool-call argument deltas, reasoning summary state, response-item keys, terminal completion, or done state even if no provider event emitted.
  - `semantic_progress` remains false for incomplete buffered SSE chunks that do not reach an event boundary.
  - No full clone of tool-call maps/argument buffers per event remains.
  - Provider events and ordering unchanged.
- **Guardrails:**
  - Do not change `ProviderEvent` variants or stream finish error semantics.
  - Do not emit duplicate tool calls, response items, reasoning summary completions, or done events.
- **Verification:**
  - Add provider parser tests for semantic progress on partial tool-call argument deltas and no progress on incomplete chunks.
  - Run `cargo test provider`.

## Phase 6 — Startup discovery syscall cuts

### Task 6.1: Remove per-file canonicalize from TUI autocomplete collection

- **What:** Use walker-provided paths and `strip_prefix(root)` for file autocomplete candidates instead of `canonicalize()` per file. Keep root canonicalization once.
- **References:** `src/tui/input/autocomplete_sources.rs` (`tui_file_autocomplete_candidates_with_limits`, `collect_file_autocomplete_path`).
- **Acceptance criteria:**
  - Candidate names remain relative slash-normalized regular files.
  - Gitignore behavior unchanged.
  - Symlinked files remain excluded under current walker settings.
  - Paths escaping root are not accepted.
- **Guardrails:**
  - Do not follow symlinks.
  - Do not include directories.
  - Do not increase candidate/visited limits.
- **Verification:**
  - Existing autocomplete tests pass; add explicit `..`/absolute escape test if helper becomes more permissive.
  - Run `cargo test autocomplete_sources` or `cargo test tui_file_autocomplete_candidates`.

### Task 6.2: Replace WalkDir skill scan with explicit shallow read_dir traversal

- **What:** Preserve supported direct and one-category nested skill layouts using deterministic `read_dir` traversal instead of generic `WalkDir`.
- **References:** `src/skills/mod.rs` (`discover_root`, nested skill tests).
- **Acceptance criteria:**
  - Direct `root/skill/SKILL.md` and nested `root/category/skill/SKILL.md` are discovered.
  - Deeper `root/a/b/too_deep/SKILL.md` remains ignored.
  - Discovery order remains deterministic; priority collision behavior unchanged.
  - Diagnostics for invalid/non-regular/oversized skill files remain non-fatal.
- **Guardrails:**
  - Do not change skill root priority.
  - Do not make additional paths relative.
  - Do not let skill discovery become arbitrary path read beyond configured roots.
- **Verification:**
  - Existing `skills::tests` pass; add deterministic ordering test if traversal sort changes.
  - Run `cargo test skill`.

## Verification gates

### Focused checks during implementation

Run after relevant phases, not necessarily all after every edit:

```sh
cargo test tui::effects
cargo test tui::state
cargo test hooks
cargo test process
cargo test provider
cargo test skill
cargo test autocomplete_sources
```

If exact module filters do not match Cargo test names, use nearest narrow equivalents shown by `cargo test -- --list`.

### Required final correctness gate

```sh
cargo fmt --check
cargo check
cargo test
```

### Required post-fix performance comparison

Run post-fix profile into a separate out-dir so the pre-fix baseline under `target/profiling/issue-48` stays intact:

```sh
python3 scripts/profile_cpu.py --repo . --all --min-seconds 10 --out-dir target/profiling/issue-47-postfix --json
```

Compare `target/profiling/issue-47-postfix/profile-results.json` against `target/profiling/issue-48/profile-results.json` and review both summaries/samples. Minimum useful success: no scenario regresses by more than 5% throughput, and at least one targeted scenario improves:

- `tui_streaming_simulation` should improve from reduced activity cache/delta churn.
- `tui_effects` should improve from layout reuse/frame pacing.
- `tool_timeout_cleanup` should improve from fewer duplicate/probe subprocesses.
- `provider_sse_parser` should improve or stay flat after removing clone-compare.
- `startup_discovery` should improve from fewer canonicalize/WalkDir syscalls.
- Idle PTY CPU should remain low and blocked in `kevent`; if unchanged, document that baseline was already low.

## Risks and mitigations

- **Risk:** Adaptive poll delays background UI events. **Mitigation:** Only lengthen poll when no active run, worker, model catalog load, login, compaction, VisualPacer content, active effects, toast expiry, cursor blink, running-status animation, or other near-term UI timer is pending; keep receiver drain before poll.
- **Risk:** Targeted cache invalidation leaves stale selected detail. **Mitigation:** Tests for selected/non-selected delta and selection/follow-tail transitions.
- **Risk:** Effect frame cap makes animation choppy. **Mitigation:** Start with 60fps cap; input polling stays 5ms while effects active.
- **Risk:** Process cleanup misses descendants or zombies. **Mitigation:** Keep process-group signals, keep final `/bin/ps`, and retain zombie parsing tests.
- **Risk:** SSE semantic-progress refactor changes event ordering. **Mitigation:** Keep parser event tests and add semantic-progress-only tests before removing clone compare.
- **Risk:** Skill discovery behavior changes. **Mitigation:** Preserve direct + one-category nested layouts and existing priority tests.

## Implementation order

1. Phase 2 activity churn first: highest TUI streaming impact, least user-visible behavior risk with tests.
2. Phase 3 effects layout reuse and Phase 1 frame cap: measured `tui_effects` hotspot, display-only state.
3. Phase 4 cleanup churn: isolated process/hook path.
4. Phase 5 SSE semantic-progress clone removal: provider parser-sensitive, test heavily.
5. Phase 6 startup discovery syscall cuts: isolated startup helpers.
6. Phase 1 adaptive idle poll/blink gate last if earlier fixes are stable; baseline idle CPU is already low, so avoid letting idle optimization risk event latency before higher-impact fixes land.

## Self-review checklist

- Plan writes only this file under `docs/plans/`.
- No source edits required by planning task.
- Each task has what, references, acceptance criteria, guardrails, and verification.
- Stale issue reference handled: assistant delta coalescing is not planned because `VisualPacer` already exists.
- Critical event delivery preserved; only preview deltas may coalesce.
- Post-fix verification uses separate out-dir `target/profiling/issue-47-postfix` and compares JSON against `target/profiling/issue-48/profile-results.json`.
- Performance gate treats any scenario with >5% throughput regression as requiring investigation before completion.
