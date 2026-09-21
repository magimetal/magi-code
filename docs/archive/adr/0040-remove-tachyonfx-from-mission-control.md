# ADR-0040: Remove TachyonFX from Mission Control

- **Status:** Accepted
- **Date:** 2026-06-14
- **Decision Maker:** Magi Metal
- **Related:** issue #128; [PRD-0048](../prd/0048-configurable-mission-control-tui-effects.md); [PRD-0049](../prd/0049-mission-control-advanced-tui-effects.md); [PRD-0058](../prd/0058-mission-control-transcript-card-timeline.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0029](0029-use-tachyonfx-for-configurable-mission-control-effects.md); [`Cargo.toml`](../../Cargo.toml); [`src/tui/`](../../src/tui/); [`src/config/`](../../src/config/)
- **Supersedes:** ADR-0029

## Context

Mission Control previously used TachyonFX for settings-controlled visual effects. ADR-0029 accepted that dependency, `tui.effects` setting, and display-only effect pipeline for prompt status, focus feedback, activity feedback, and assistant reveal polish.

Issue #128 removes the current TachyonFX implementation and usages. The dependency, active effect manager, effect triggers, and typed `tui.effects` config are no longer part of shipped behavior. Keeping ADR-0029 active would make governance and user docs claim an animation subsystem that the runtime no longer has.

Mission Control remains the opt-in Ratatui TUI governed by ADR-0007. Transcript cards from ADR-0032 remain display-only, but they no longer have a TachyonFX polish layer.

## Decision Drivers

- Keep governance and user-facing docs aligned with shipped code.
- Remove an external dependency and its redraw/tick/targeting surface from the TUI path.
- Reduce CPU and maintenance cost from display-only animation infrastructure.
- Preserve Mission Control readability, transcript ordering, copy behavior, provider payloads, session JSONL, tool output, hook payloads, and subagent summaries.
- Keep any future visual polish decision explicit instead of relying on removed `tui.effects` semantics.

## Options Considered

### Option A: Keep TachyonFX and repair current effects

- Pros: Preserves ADR-0029 product direction and existing effect modes.
- Cons: Keeps dependency and runtime complexity for display-only polish; leaves docs tied to code that issue #128 removed.

### Option B: Remove TachyonFX and retire active effect settings

- Pros: Governance matches shipped code; removes dependency/tick/targeting overhead; keeps Mission Control static, deterministic, and simpler to maintain.
- Cons: Users lose configurable motion/polish from PRD-0048/0049; existing `tui.effects` examples become historical only.

### Option C: Replace TachyonFX with custom in-house effects now

- Pros: Avoids external dependency while retaining animation behavior.
- Cons: Reintroduces an animation subsystem during a removal issue; duplicates complexity ADR-0029 avoided; needs fresh product and architecture scope.

## Decision

Chosen: **Remove TachyonFX and retire active effect settings**.

The current Mission Control runtime does not provide TachyonFX-backed effects and does not expose `tui.effects` as an active supported setting. Historical PRDs and changelog entries may still describe the completed May 2026 effects work, but active governance must treat TachyonFX as removed by issue #128.

Current contract:

- No TachyonFX dependency in the active dependency graph.
- No active `src/tui/effects.rs` effect manager or TachyonFX processing step in the Mission Control render loop.
- No documented active `tui.effects` modes or accessibility setting.
- Transcript cards, activity rows, prompt status, and selection/copy remain static display-only Ratatui rendering.
- Existing sessions and provider conversations are unaffected because effect state was display-only and non-persistent.
- Future animation or motion settings require a new ADR and fresh user-facing documentation.

## Consequences

- **Positive:** Mission Control docs, ADR index, Cargo dependency state, and shipped TUI behavior agree.
- **Positive:** TUI redraw/runtime surface is simpler because there is no effect tick loop or target synchronization.
- **Positive:** CPU profiling no longer treats TachyonFX as an active optimization target.
- **Negative:** Users no longer have the `off`/`reduced`/`standard`/`full` effect modes from PRD-0048/0049.
- **Negative:** The completed effects PRDs become historical records rather than current feature docs.
- **Follow-on constraints:** Do not document `tui.effects` or TachyonFX as active behavior unless a future ADR reintroduces an effects subsystem.
- **Follow-on constraints:** Keep historical references clearly labeled as historical, removed, or superseded by this ADR.

## Implementation Impact

- **Dependencies (`Cargo.toml`, `Cargo.lock`):** TachyonFX is absent from the active dependency graph.
- **Settings (`src/config/`, docs):** `tui.effects` is no longer an active supported setting. Existing unknown nested `tui` data may be preserved by settings round-trips but has no documented runtime effect.
- **Mission Control TUI (`src/tui/`):** Static Ratatui rendering remains. No effect manager, effect triggers, TachyonFX tick loop, or effect processing step is active.
- **Documentation:** ADR-0029 is superseded; PRD-0048/0049/0058 and feature docs must identify TachyonFX effects/settings as removed or historical.
- **Migration/ops:** No session migration is required because effect state was not persisted.

## Verification

- **Automated:** `cargo check`; targeted search for active TachyonFX/`tui.effects` claims in user-facing docs.
- **Manual:** Compare `Cargo.toml`, `src/tui/`, `src/config/`, ADR index, PRD index, and feature docs before release.

## Notes

ADR-0029 remains preserved as history for the prior TachyonFX architecture. It no longer governs current Mission Control behavior.

## Status History

- 2026-06-14: Accepted; supersedes ADR-0029 after issue #128 removed TachyonFX dependency/usages and retired active `tui.effects` behavior.
