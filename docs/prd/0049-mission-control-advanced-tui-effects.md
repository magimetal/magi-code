# PRD-0049: Mission Control Advanced TUI Effects

- **Status:** Completed
- **Date:** 2026-05-27
- **Author:** Magi Metal
- **Related:** [PRD-0048](0048-configurable-mission-control-tui-effects.md), [ADR-0029](../adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md), [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md)
- **Supersedes:** N/A

> Historical status: issue #128 / ADR-0040 removed TachyonFX and active Mission Control effect behavior. This PRD records completed May 2026 advanced effects scope only; it is not current user-facing behavior.

## Problem Statement

Mission Control now has the first configurable TachyonFX slice: `tui.effects` modes, transcript bottom-left running status animation, focus border flash, and prompt submit pulse. That slice proved the settings-gated, display-only effect boundary but intentionally left richer user-facing animation out of scope.

Users now need the next visible effects phase to make long-running agent work easier to scan: activity rows should acknowledge movement and completion, final assistant output should settle into the transcript more smoothly, and explicitly opted-in full mode may add Matrix startup/header flair without making motion mandatory.

## User Stories

- As a Mission Control user, I want completed activity rows to flash subtly so that successful or failed work is visible without reading every detail row.
- As a Mission Control user, I want subtle activity tree movement feedback so that newly added or updated tool activity is easier to locate during dense runs.
- As a Mission Control user, I want assistant/transcript content to appear or settle smoothly after completion so that final answers feel distinct from streaming churn.
- As a user who likes the Matrix theme, I want optional startup/header sweep flair in `full` mode so that Mission Control can feel more alive without changing command behavior.
- As a motion-sensitive or low-power-terminal user, I want `off` and `reduced` modes to preserve readable static behavior and avoid broad or continuous motion.
- As a maintainer, I want all advanced effects to stay display-only so that sessions, provider payloads, tool payloads, hooks, and classic shell behavior remain unchanged.

## Scope

### In Scope

- Add next-phase Mission Control effects under existing `tui.effects` modes: `off`, `reduced`, `standard`, and `full`.
- Activity tree completion flash for visible activity rows when a node changes to success or failure.
- Running-row shimmer or branch sparkle for newly inserted, selected, or updated visible activity rows where target geometry is safe, with rate limits so dense tool bursts stay readable.
- Assistant/transcript completion reveal for final assistant output after streaming reconciliation finishes, using final-answer targeting rather than per-token animation.
- Preserve `standard` as subtle default behavior. Preserve `full` as an accepted settings value; after visual quality rejection, `full` currently matches `standard` for shipped effects.
- Preserve `off` and `reduced` accessibility behavior from PRD-0048.
- Keep all effect state, target rectangles, clocks, keys, and frame-local animation data display-only and non-persistent.
- Use finite, cancellable, keyed effects with small target rectangles and small-terminal guards.
- Add automated coverage for mode gating, effect triggers, display-only boundaries, and small-terminal skip behavior.
- Document any user-visible behavior changes to `tui.effects` modes after implementation.

### Out of Scope

- Changing the existing `tui.effects` settings key or accepted values.
- User-authored animation timelines, per-effect duration settings, theme editor UI, or keybindings to cycle effect modes.
- Adding new provider, session, hook, tool, or subagent semantics for animation state.
- Persisting animation events, effect keys, TachyonFX manager state, frame timing, or target rectangles into JSONL session history.
- Adding startup animation in `standard` or `full` mode without a new approved requirement.
- Changing activity-tree data ordering, provider streaming semantics, transcript copy/selection semantics, or prompt submission/cancellation behavior.
- Adding effects to classic interactive shell or `--print` mode.

## Acceptance Criteria

- [ ] `off` mode creates, ticks, and processes no TachyonFX effects for activity tree movement, activity completion flash, or assistant/transcript reveal.
- [ ] `reduced` mode excludes continuous motion, broad sweeps, activity movement animation, and assistant reveal animation; any allowed feedback is brief, finite, and low-motion.
- [ ] `standard` mode enables subtle finite activity completion flash, rate-limited running-row/branch feedback, and assistant/transcript completion reveal only when target rectangles are visible and large enough.
- [ ] `full` mode currently matches `standard` for shipped effects and does not start header startup animation.
- [ ] Activity completion flash starts only when a visible activity node transitions to success or failure; success and failure are visually distinguishable without changing activity data.
- [ ] Rapid tool/activity completions remain readable: repeated effects use unique keyed replacement or bounded concurrency and do not accumulate stale animations.
- [ ] Activity tree movement feedback is rate-limited and targets only visible activity tree rows, row text, connectors, or branch glyphs, never the whole terminal or unrelated panes.
- [ ] Assistant/transcript reveal starts only after final assistant completion/reconciliation, not on every streamed token or partial delta.
- [ ] Assistant/transcript reveal does not alter transcript text, markdown styling source data, scroll position rules, selection/copy behavior, provider payload order, or replay data.
- [ ] All advanced effects are finite or explicitly cancellable on session reset, `/new`, prompt cancellation, app exit, terminal resize that invalidates target area, or target becoming hidden.
- [ ] Small-terminal and narrow-pane cases skip or simplify effects without panic, wrapping corruption, content loss, or unreadable prompt/input state.
- [ ] Effect state, target rectangles, animation clocks, RNG seeds, frame-local buffers, and mode-local runtime internals are not serialized into JSONL sessions, sent to providers, included in tool payloads, included in hook payloads, or surfaced in subagent summaries.
- [ ] Automated tests cover mode gating for `off`, `reduced`, `standard`, and `full`; activity completion trigger behavior; assistant completion trigger behavior; small-terminal skip behavior; and display-only non-persistence boundaries.
- [ ] Manual real-TTY verification confirms `off`, `reduced`, `standard`, and `full` match documented behavior with no noticeable input lag or readability loss during prompt input, streaming output, activity updates, and terminal resize.

## Technical Surface

- **Mission Control effects boundary (`src/tui/effects.rs`, `src/tui/mod.rs`):** Extend existing display-only EffectManager/keying/tick flow from PRD-0048. Process effects after normal widget rendering; keep redraw active only while finite effects run.
- **Activity tree (`src/tui/activity.rs`, `src/tui/render/activity.rs`, `src/tui/state/mod.rs`):** Trigger completion flashes from activity status transitions and target visible rows or row text only. Running-row shimmer and branch sparkle must be rate-limited, finite, and derived from visible-row state, not activity data mutation.
- **Transcript/assistant rendering (`src/tui/render/transcript.rs`, `src/tui/state/mod.rs`, `src/rendering/`):** Trigger assistant reveal after completion/reconciliation and target final assistant visible rows without changing markdown rendering, scroll rules, or selection/copy data.
- **Settings/config (`src/config/`, `config/example.settings.json`, `docs/features/configuration.md`, `README.md` if needed):** Preserve existing `tui.effects` schema and document any new mode-specific behavior. No secrets.
- **Tests (`src/tui/*`, `src/config/*`, `tests/foundation.rs` if public behavior needs coverage):** Cover triggers, gating, target guards, no persistence/provider leakage, and deterministic effect behavior without brittle full-frame animation snapshots.
- **Related ADRs:** [ADR-0029: Use TachyonFX for Configurable Mission Control Effects](../adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md) is historical and superseded by [ADR-0040: Remove TachyonFX from Mission Control](../adr/0040-remove-tachyonfx-from-mission-control.md), which is the current architecture decision for removing TachyonFX, retiring active `tui.effects` behavior, and preserving provider/session/tool/hook semantics unchanged.
- **Related PRDs:** [PRD-0048: Configurable Mission Control TUI Effects](0048-configurable-mission-control-tui-effects.md) completed the first slice and left activity completion and transcript reveal as future phases.

## UX Notes

- Effects should read as Mission Control feedback, not decoration competing with transcript content.
- Success and failure completion flashes should use existing theme semantics and remain legible on monochrome or limited-color terminals.
- Activity movement should be subtle: no row jumping that changes perceived ordering or makes selection/copy unstable.
- Assistant reveal should help final-answer recognition after streaming, but text must remain readable throughout and never obscure copyable content.
- `off` should remain visually static. `reduced` should stay conservative for motion sensitivity and remote/slow terminals.
- When terminal geometry is too small, skip the effect rather than compressing or wrapping content.

## Resolved Questions

- Effect durations and interpolation curves were tuned during implementation and covered by automated checks; manual real-TTY visual smoke was not exercised in the API harness.
- Activity movement targets visible activity tree rows only; selected-detail fallback was removed, and completion flashes are scoped to success/failed terminal transitions.
- Assistant reveal targets current-run final assistant transcript rows after `Done`/worker final reconciliation, not partial token deltas.
- Header startup sweep was removed after visual quality rejection; `full` now matches `standard` for PRD-0049 shipped effects while preserving the accepted settings value.

## Revision History

- 2026-06-14: Marked historical after issue #128 / ADR-0040 removed TachyonFX, active Mission Control effects, and supported `tui.effects` settings. Completed advanced effects scope remains preserved as prior implementation history.

- 2026-05-27: Removed the full-mode Matrix/header startup sweep after visual quality rejection. The `tui.effects = "full"` value remains accepted and currently behaves like `standard` for shipped effects; TachyonFX architecture, activity effects, and assistant reveal remain unchanged.

- 2026-05-27: Marked Completed after Phase A/B/C implementation passed final execution review and automated verification; delivered activity completion flash for success/failure, rate-limited visible activity row movement/branch shimmer, current-run-only final assistant reveal, and a full-mode one-shot header startup sweep that was later removed. Manual real-TTY visual smoke was not exercised in the API harness and remains noted as unverified, not a blocker for closure.

- 2026-05-27: Phase C implemented a full-mode header startup sweep as a one-shot finite effect after the first valid Mission Control draw, scoped to the `MAGI-CODE` header title span only; this effect was later removed after visual quality rejection.

- 2026-05-27: Phase B implemented final assistant reveal for `standard`/`full`, triggered after `Done`/worker final reconciliation and targeted to visible final assistant transcript rows only.
- 2026-05-27: Phase A review fixes narrowed activity effects to visible activity tree rows only, removed selected-detail fallback, and kept completion flashes scoped to success/failed terminal transitions; canceled activity remains non-flashing unless PRD scope changes.
- 2026-05-27: Status changed from Draft to Active; implementation beginning after plan review PASS.
- 2026-05-27: Draft updated with next-phase scope details for activity completion flash, rate-limited activity tree shimmer/branch sparkle, assistant final reveal, then-planned header sweep gating, accessibility modes, and no provider/session/tool persistence.
- 2026-05-27: Draft created.
