# TachyonFX Advanced Mission Control Effects Implementation Plan

## Objective

Implement PRD-0049 next-phase Mission Control TachyonFX effects as shippable, independently verifiable slices:

1. **Phase A:** Activity completion flash hardening plus limited running-row shimmer / branch sparkle.
2. **Phase B:** Assistant final reveal after run-final reconciliation only.

Removed scope note: prior Phase C Matrix/header startup sweep was rejected for visual quality and removed. `tui.effects = "full"` remains accepted and currently matches `standard` for shipped effects.

Scope stays Mission Control TUI only. No toast/modal expansion. Effects remain display-only, finite, cancellable, settings-gated, and small-target.

## Authority and Current Surface

- **Product scope:** `docs/prd/0049-mission-control-advanced-tui-effects.md`
- **Architecture decision:** `docs/adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md`
- **Completed first bundle:** `docs/prd/0048-configurable-mission-control-tui-effects.md`
- **Primary implementation seams:**
  - `src/tui/effects.rs` — `TuiEffects`, `EffectManager`, effect keys, mode gates, target guards, post-render processing.
  - `src/tui/mod.rs` — event drain, run lifecycle, redraw loop, effect trigger calls.
  - `src/tui/render_activity.rs` — visible activity row rendering and row `Rect` discovery.
  - `src/tui/state/activity_state.rs` — activity status transitions and completion trigger metadata.
  - `src/tui/render_transcript.rs` / `src/tui/transcript.rs` / `src/tui/state.rs` — transcript rendering, wrapping, cache, final assistant state.
  - `README.md`, `docs/features/configuration.md` — user-facing mode docs.
- **Observed in current worktree:** `src/tui/effects.rs` already contains display-only TachyonFX plumbing, off/reduced/standard/full mode gates, post-render processing, running status, focus border, prompt submit, and activity completion flash scaffolding with `ActivityCompletion(ActivityId)` keys and bounded active targets. Phase A should harden that baseline before adding movement.

## Mode Matrix

| Mode | Phase A activity | Phase B assistant reveal | Full-mode behavior |
| --- | --- | --- | --- |
| `off` | No activity effects created, ticked, or processed. | No reveal. | No effects. |
| `reduced` | Brief low-motion completion color flash only, if visible and safe. No shimmer/sparkle. | No reveal. | Same as reduced. |
| `standard` | Completion flash plus rate-limited visible-row shimmer/branch sparkle. | Finite final-answer reveal. | Baseline shipped behavior. |
| `full` | Same as standard. | Same as standard. | Currently matches standard; no header startup sweep. |

## Global Guardrails

- Process TachyonFX only after normal Ratatui render via existing post-render path. Widgets own truth; TachyonFX owns polish.
- Do not persist or emit effect state: no effect keys, timers, RNG seeds, `Rect`s, frame state, or fired flags in JSONL sessions, provider payloads, tool payloads, hook payloads, or subagent summaries.
- Trigger effects from TUI event/lifecycle transitions, not pure draw functions.
- Keep every effect finite or explicitly cancellable by unique-key replacement/cancel.
- Prefer smallest valid `Rect`: activity row text/branch glyphs and visible final assistant rows.
- Skip on small terminals or hidden panes. Never compress target into unreadable UI.
- Keep copy/selection state-derived. Do not derive copied text from animated `Buffer` cells.
- Do not add toasts, modals, startup animation, async runtime, raw ANSI output, or provider/session semantics.
- Use fixed RNG seeds for randomized effects, or test trigger/target behavior without asserting random frames.

---

## Phase A — Activity Completion Flash + Limited Running Row Shimmer/Branch Sparkle

### Task A1 — Audit and harden activity completion trigger semantics

- **What:** Confirm current `ActivityCompletionTrigger` emits only on non-terminal → `Success`/`Failed` transitions and covers both `ActivityEvent::Finished` and `ActivityEvent::FinalPreview`. Fill test gaps before adding movement.
- **References:** `src/tui/state/activity_state.rs`, `src/tui/state.rs`, `src/tui/mod.rs`, `src/output.rs`.
- **Acceptance criteria:**
  - Running/writing/queued → success emits one trigger.
  - Running/writing/queued → failed emits one trigger.
  - Success→success, failed→failed, canceled updates, preview deltas, and missing prior node do not emit duplicate completion flash triggers.
  - Parent aggregation does not create false child completion triggers.
  - Activity data ordering, selection, scroll, roots/children, transcript tool summaries unchanged.
- **Guardrails:**
  - No new provider/tool/session events for animation.
  - No animation metadata stored in `ActivityNode`.
- **Verification:**
  - Add/extend focused tests in `src/tui/state/activity_state.rs` and/or `src/tui/state.rs`.
  - Later implementation command: `cargo test tui::state`.

### Task A2 — Finalize visible activity row `Rect` discovery

- **What:** Treat activity row targeting as high-risk. Make `ActivityId` → current visible row `Rect` mapping authoritative and tested. Use `cached_visible_nodes()`, `activity_tree_render_scroll(text_area.height)`, `pane_text_area`, and activity tree layout. Collapsed descendants may target deterministic visible ancestor only if identity mapping is explicit; otherwise skip.
- **References:** `src/tui/render_activity.rs`, `src/tui/render.rs`, `src/tui/layout.rs`, `src/tui/effects.rs`.
- **Acceptance criteria:**
  - Returns `Some(Rect)` only for visible rows inside activity tree text area.
  - Target height is exactly one row.
  - Target width is text area width, not activity pane border, detail pane, or full terminal.
  - Tiny panes skip: width below minimum or height zero returns `None`.
  - Scrolled rows map to correct y coordinate.
  - Hidden modal/help states cancel or skip activity row effects through `activity_tree_effects_visible` or equivalent.
- **Guardrails:**
  - Do not change activity tree layout, row ordering, wrapping, or selection to simplify targeting.
  - Do not fallback to whole activity pane.
- **Verification:**
  - Add/extend tests in `src/tui/render_activity.rs` and `src/tui/effects.rs` for first row, scrolled row, hidden row, collapsed child decision, tiny terminal, and modal/help visibility.
  - Later implementation commands: `cargo test tui::render_activity`, `cargo test tui::effects`.

### Task A3 — Harden completion flash lifecycle and mode gates

- **What:** Ensure completion flash remains finite, bounded, dynamically re-targeted, and mode-correct. Existing `ActivityCompletion(ActivityId)` keys and cap should be kept or tightened.
- **References:** `src/tui/effects.rs`, `src/tui/theme.rs`, `src/config/settings.rs`, `src/tui/mod.rs`.
- **Acceptance criteria:**
  - `off`: no completion flash, no row targets retained.
  - `reduced`: completion color fade only, no shimmer/sparkle/motion.
  - `standard`/`full`: success and failure completion flashes are visually distinguishable via existing theme colors.
  - Duplicate completion for same `ActivityId` replaces old effect.
  - Rapid completions bounded by explicit max active target count; eviction cancels stale keyed effect.
  - `RefRect` or equivalent revalidates row target before processing; target hidden/scrolled away/resized invalid cancels or skips.
  - `/new`, session switch, app exit, and target pane hidden clear display-only targets.
- **Guardrails:**
  - No long-running repeat effects.
  - No full-pane flash.
- **Verification:**
  - Add tests in `src/tui/effects.rs` for mode gates, duplicate replacement, bounded eviction, resize retarget, hidden target cancellation, and small terminal skip.
  - Later implementation command: `cargo test tui::effects`.

### Task A4 — Add limited running row shimmer / branch sparkle

- **What:** Add subtle movement feedback for dense activity updates. Prefer branch/connector/text sparkle or a one-row sweep over geometric row translation. Trigger only on this explicit set: `ActivityEvent::Started` for a newly visible row; a non-terminal status transition among `Queued`/`Running`/`Writing`; or selected-row metadata/status refresh. `ActivityEvent::Delta` and preview-only `ActivityEvent::FinalPreview` must not trigger movement. Rate-limit bursts.
- **References:** `src/tui/mod.rs`, `src/tui/effects.rs`, `src/tui/render_activity.rs`, `src/tui/state/activity_state.rs`, `src/output.rs`.
- **Acceptance criteria:**
  - `off`/`reduced`: no shimmer/sparkle.
  - `standard`/`full`: shimmer/sparkle only for visible activity tree row/branch glyphs.
  - Trigger set is limited to `ActivityEvent::Started` for newly visible rows, non-terminal status transitions among `Queued`/`Running`/`Writing`, and selected-row metadata/status refresh.
  - `ActivityEvent::Delta` and preview-only `ActivityEvent::FinalPreview` never trigger movement.
  - Trigger excludes every preview byte/delta; rate limit high-frequency updates by `ActivityId` and global window.
  - Duration short, roughly 80–160ms.
  - Effect uses `CellFilter::Text`, `NonEmpty`, or cheap row/branch predicate; no whole terminal/pane.
  - No row movement that changes perceived ordering, selection, scroll, or copy behavior.
  - Repeated trigger for same row replaces previous key; stale targets cancel when hidden or resized.
- **Guardrails:**
  - Do not use `translate`, `explode`, or glitch for row movement.
  - Do not mutate activity tree data to create visual motion.
- **Verification:**
  - Add effect tests for mode gate, rate limiting, target size guard, duplicate replacement, and branch-only/text-only filter behavior where inspectable.
  - Add reducer/loop tests proving movement trigger not emitted for every `ActivityEvent::Delta`.
  - Later implementation commands: `cargo test tui::effects`, `cargo test tui::state`.

---

## Phase B — Assistant Final Reveal

### Task B1 — Define final assistant reveal trigger

- **What:** Start reveal only after final run reconciliation, not on streamed deltas or early `AssistantComplete` if later tool/output events can still mutate transcript. Preferred trigger: after `TuiEvent::Done`/worker final fallback calls `finish_assistant_streaming()` and transcript has latest completed assistant entry.
- **References:** `src/tui/mod.rs`, `src/tui/worker.rs`, `src/tui/state.rs`, `src/output.rs`, `src/tui/transcript.rs`.
- **Acceptance criteria:**
  - `OutputEvent::AssistantDelta` never starts reveal.
  - `OutputEvent::AssistantComplete` alone does not start reveal unless implementation proves run-final state.
  - `TuiEvent::Done` after final reconciliation starts reveal at most once per run.
  - Worker final fallback starts reveal only if `Done` did not already trigger it and latest assistant entry exists.
  - Cancel/error paths do not reveal unless an actual final assistant answer exists and run completed normally.
  - New prompt/run replaces stale reveal identity.
- **Guardrails:**
  - Do not change provider event order, replay, or transcript reconciliation semantics.
  - Do not add provider-visible reveal acknowledgements.
- **Verification:**
  - Add tests for delta-only, AssistantComplete-before-Done no reveal, Done-after-final reveal, fallback reveal, cancel no reveal, error no reveal.
  - Later implementation commands: `cargo test tui::state`, focused `cargo test tui` lifecycle tests.

### Task B2 — Discover visible final assistant row targets

- **What:** Treat transcript visible-row targeting as high-risk. Compute `Rect` for visible rows of latest completed assistant entry inside transcript text area after markdown rendering, wrapping, separators, scrollback, and streaming label removal. Target visible body rows first; include label only if body not visible and label is visible.
- **References:** `src/tui/render_transcript.rs`, `src/tui/transcript.rs`, `src/tui/state.rs`, `src/tui/render.rs`, `src/tui/layout.rs`, `src/rendering/`.
- **Acceptance criteria:**
  - Target limited to visible rows for the selected final assistant entry, never whole transcript pane by default.
  - User scroll position unchanged.
  - Partially visible final answer reveals only visible rows.
  - Scrolled-away final answer skips/cancels.
  - Tiny transcript area skips.
  - Target identity includes transcript entry index plus stable content/version marker so stale rows do not animate a later entry.
- **Guardrails:**
  - Do not alter markdown source, wrapped output, indentation, separators, scroll rules, cache semantics, selection, or copy text.
  - Do not render transcript twice in production just for effects if avoidable; share existing line mapping helper where practical.
- **Verification:**
  - Add TestBackend/line-mapping tests for bottom-pinned final answer, user scrolled away, long wrapped markdown, multiline markdown, and tiny transcript area.
  - Later implementation commands: `cargo test tui::render_transcript`, `cargo test tui::render`.

### Phase B Deferral Checkpoint — Prove target mapping before reveal

- Complete Task B2 visible-row target-mapping tests before starting Task B3.
- If visible final assistant row mapping requires broad transcript renderer rewrites or production double-rendering, stop and split target mapping into its own plan before implementing reveal effects.
- Do not hide mapping uncertainty by falling back to full transcript pane animation.

### Task B3 — Add assistant reveal effect and lifecycle

- **What:** Add `AssistantReveal` key/constructor and dynamic target sync in `src/tui/effects.rs`. Use subtle finite reveal: `coalesce`, left-to-right sweep, and/or `fade_from_fg` with `CellFilter::Text`. Use seeded RNG if randomness enters.
- **References:** `src/tui/effects.rs`, `src/tui/theme.rs`, `src/tui/render_transcript.rs`, `src/config/settings.rs`.
- **Acceptance criteria:**
  - `off` and `reduced`: no assistant reveal.
  - `standard` and `full`: finite reveal roughly 220–420ms, readable throughout.
  - Reveal starts after final reconciliation only.
  - Same run cannot enqueue duplicate reveal for same final entry.
  - New final answer replaces/cancels stale reveal.
  - Resize/scroll/hidden/mismatched entry updates dynamic `RefRect` or cancels before processing.
  - `needs_redraw` continues only while effect running.
- **Guardrails:**
  - No infinite shimmer.
  - No full-transcript/full-screen reveal.
  - No random unseeded snapshots.
- **Verification:**
  - Add `src/tui/effects.rs` tests for mode gates, trigger lifecycle, retarget/cancel, and small terminal skip.
  - Add non-persistence checks where existing session/provider fixtures support it.
  - Later implementation commands: `cargo test tui::effects`, `cargo test sessions`, `cargo test --test foundation`.

---

## Removed Phase C — Header Startup Sweep

The Matrix/header startup sweep was implemented, then removed after visual quality rejection. Do not re-add the one-shot startup/header trigger, `HeaderStartupSweep` key, header target calculation, or header sweep constructor as part of this plan. `tui.effects = "full"` remains an accepted settings value and currently behaves like `standard` for shipped effects.

---

## Documentation Task

- **What:** Update docs after each shipped slice so `tui.effects` behavior is truthful by mode.
- **References:** `docs/features/configuration.md`, `README.md`, `config/example.settings.json` only if examples require wording/comment updates.
- **Acceptance criteria:**
  - Documents `off`, `reduced`, `standard`, and `full` behavior for shipped Phase A/B effects.
  - States `full` currently matches `standard` and no header startup animation is shipped.
  - Does not claim toasts, modals, or full-screen Matrix default are part of PRD-0049.
  - Uses `magi-code`, not in-repo `mc`, for command examples.
- **Guardrails:**
  - No secrets or credential-shaped examples.
  - Do not mark PRD-0049 complete until acceptance criteria and smoke checks pass.
- **Verification:**
  - Re-read changed docs.
  - If JSON example changes: `python3 -m json.tool config/example.settings.json >/dev/null`.

## Implementation Verification Plan

Run after implementation slices. For a narrow PR, run phase-specific tests first, then broader checks before merge.

```sh
cargo fmt --check
cargo check
cargo test tui::effects
cargo test tui::render_activity
cargo test tui::render_transcript
cargo test tui::state
cargo test sessions
cargo test --test foundation
cargo clippy -- -D warnings
```

Manual real-TTY smoke after automated checks:

```sh
MC_HOME=/tmp/magi-code-effects-off magi-code --tui
MC_HOME=/tmp/magi-code-effects-reduced magi-code --tui
MC_HOME=/tmp/magi-code-effects-standard magi-code --tui
MC_HOME=/tmp/magi-code-effects-full magi-code --tui
```

Smoke checklist:

- `off`: no activity, assistant reveal, or effect-owned redraw churn.
- `reduced`: completion color flash only; no shimmer/sparkle or assistant reveal.
- `standard`: activity completion flash, rate-limited row/branch feedback, assistant final reveal.
- `full`: same shipped behavior as `standard`; no header startup animation.
- Activity: rapid completions readable; visible row targeting correct; collapsed/hidden rows skip or deterministic ancestor target only.
- Assistant: reveal fires after final answer only; streaming tokens do not reveal; scroll/copy/selection unchanged.
- Small terminals/resizes: effects skip or cancel without panic, wrapping corruption, or unreadable prompt.
- Boundaries: no effect state in sessions, provider requests, tool payloads, hook payloads, subagent summaries, classic shell, or `--print` output.
- Responsiveness: no noticeable lag during typing, streaming, activity bursts, cancellation, resize, or exit.

## Rollback and Stop Criteria

- Roll back or mode-disable any phase causing input lag, redraw churn after completion, terminal restore issues, provider/session payload changes, or nondeterministic brittle tests.
- If Phase B visible-row mapping requires broad transcript renderer rewrites, stop and split a target-mapping plan before implementing reveal.
- If Phase A movement harms readability, ship completion flash only and defer shimmer/sparkle.
- If visual behavior cannot be real-TTY smoke-tested before merge, document it as unverified and keep default exposure conservative.

## Recommended Shipping Order

1. **Phase A hardening:** verify completion flash baseline, target discovery, bounds, cancellation.
2. **Phase A movement:** add rate-limited shimmer/branch sparkle only after flash target tests pass.
3. **Phase B:** assistant final reveal after transcript target mapping tests pass; stop for separate target-mapping plan if B2 needs broad renderer rewrites or production double-rendering.
4. **Removed Phase C:** Matrix/header startup sweep stays out unless a future plan redefines a higher-quality effect.

## Open Risks and Unknowns

- **Observed:** Current `TuiEffects` already processes after render and should be extended, not replaced.
- **Observed:** Activity row targeting exists but remains high-risk during scroll, collapse, resize, and modal/help visibility changes.
- **Observed:** Transcript rendering uses caches, markdown rendering, wrapping, and scrollback; visible final-row targeting is highest-risk Phase B work.
- **Unknown:** Exact durations/interpolation need real-TTY tuning across local terminals, remote shells, and small panes.
- **Unknown:** Best activity movement cue may be color/sweep/branch sparkle rather than spatial movement; choose readability over spectacle.
