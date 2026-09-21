# ADR-0029: Use TachyonFX for Configurable Mission Control Effects

- **Status:** Superseded by ADR-0040
- **Date:** 2026-05-27
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0048](../prd/0048-configurable-mission-control-tui-effects.md); [PRD-0049](../prd/0049-mission-control-advanced-tui-effects.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0010](0010-tui-mouse-selection-clipboard-and-toast-state.md); [ADR-0040](0040-remove-tachyonfx-from-mission-control.md); [`Cargo.toml`](../../Cargo.toml); [`src/tui/`](../../src/tui/); [`src/config/`](../../src/config/); [`config/example.settings.json`](../../config/example.settings.json)
- **Supersedes:** None

## Context

Mission Control is an opt-in Ratatui TUI under `src/tui/`. It already renders transcript, activity, details, prompt, modals, status, toast, and display-only state through a blocking crossterm/Ratatui loop in `src/tui/mod.rs`. The current loop renders normal widgets through `render::draw(frame, &state)`, toggles cursor blink on `Instant`, expires toast state, and redraws only when input, output events, resize, toast expiry, or cursor blink require it.

The proposed work adds visual polish for Mission Control: toast entrance, modal open polish, focus border flash, prompt submit pulse, activity completion flash, and assistant completion reveal. This crosses the ADR trigger threshold because it adds an external dependency, changes the non-secret `settings.json` schema, and adds a display-only effects seam to the TUI runtime pipeline.

The implementation must preserve the existing architecture from ADR-0007 and ADR-0010: Mission Control remains optional, provider/tool execution remains blocking, TUI state is display-only, and transient visual artifacts must not enter JSONL sessions, provider payloads, tool results, hook records, or classic CLI output.

## Decision Drivers

- Add terminal visual feedback without writing a custom animation engine.
- Keep effects display-only and isolated from provider, session, tool, auth, and hook semantics.
- Preserve the blocking TUI loop; do not add Tokio or another async runtime for animation.
- Let users control motion through durable non-secret settings.
- Default to small-target, short-duration, finite effects so readability and CPU use stay bounded.
- Provide explicit `off` and `reduced` modes for accessibility, low-power terminals, remote sessions, and user preference.
- Keep TachyonFX version/features compatible with the existing `ratatui = 0.30` dependency.

## Options Considered

### Option A: Use TachyonFX with a settings-controlled display-only EffectManager

- Pros: Uses a focused Ratatui buffer-effects crate; processes final rendered cells after widgets draw; supports finite effects, keyed replacement, filters, dynamic areas, and composition without broad TUI rewrites.
- Cons: Adds a dependency and version/feature compatibility work; introduces redraw ticks while effects run; tests must avoid nondeterministic animation snapshots.

### Option B: Implement custom timers and style transitions directly in render functions

- Pros: No new dependency; direct control over each widget.
- Cons: Spreads animation state through render code; risks mutating render functions into state machines; hard to reuse effects across toast, modal, prompt, activity, and transcript surfaces.

### Option C: Use only static style changes, no animation crate

- Pros: Lowest runtime complexity; easiest to test.
- Cons: Misses the requested effect architecture; visual feedback remains abrupt and inconsistent across surfaces.

### Option D: Add an async animation runtime or independent animation thread

- Pros: Could centralize animation scheduling outside input polling.
- Cons: Conflicts with current blocking architecture; adds synchronization and shutdown risk for display-only polish; not justified.

## Decision

Chosen: **Use TachyonFX with a settings-controlled display-only EffectManager**.

Rationale: TachyonFX fits Ratatui's rendering model: render normal widgets first, then transform the finished `Buffer`. Mission Control should add a small `src/tui/effects.rs` boundary that owns a TachyonFX `EffectManager`, effect keys, constructors, mode gating, target-area helpers, and tick timing. The TUI event loop should process effects after `render::draw(frame, &state)` and before `terminal.draw` returns, using `frame.buffer_mut()` and the relevant target `Rect`s.

Add a non-secret settings field under the existing settings schema, using `tui.effects` unless implementation discovers a materially safer equivalent nesting. The accepted modes are:

| Mode | Meaning |
| --- | --- |
| `off` | Do not create, tick, or process effects. Mission Control renders statically. |
| `reduced` | Permit only short, low-motion feedback such as subtle color fades or border flashes. Avoid slide, dissolve, coalesce, random, or broad reveal effects. |
| `standard` | Default mode. Permit subtle finite effects on small target rectangles: toast, modal, focus border, prompt submit, and activity completion. |
| `full` | Explicit opt-in for broader decorative effects such as assistant reveal or richer modal/toast composition. Still finite, bounded, and display-only. |

`standard` is the default if the field is absent. Default effects must remain small-target, short-duration, and readable. `full` must never mean unbounded full-screen animation by default.

Effect lifecycle rules:

- Store TachyonFX manager/tick state in app-local display code or explicitly display-only TUI state. Never persist it.
- Trigger effects from event/input transitions in `src/tui/mod.rs` or reducer-adjacent helpers, not from pure draw functions.
- Process effects after normal widgets render: `render::draw(frame, &state); effects.process_effects(elapsed, frame.buffer_mut(), frame.area());`.
- Reuse existing low-latency poll/redraw cadence. Do not sleep for animation and do not add async runtime.
- Continue redraws while `effect_manager.is_running()`; stop redraw churn when no effects and no state changes remain.
- Use unique effect keys so repeated focus changes, prompt submits, modal opens, or activity completions replace stale instances.
- Guard small terminal rectangles before constructing or processing target-specific effects.
- Prefer fixed target `Rect`s for stable overlays and `RefRect`/dynamic-area targeting only when target geometry changes during an active effect.
- Use finite durations and explicit cancellation/replacement for modal close, prompt cancel, session reset, or hidden target areas.
- Use seeded randomness or avoid random effects in automated tests.

Dependency rules:

- Inspect the current TachyonFX release, `Cargo.lock`, and Ratatui compatibility at implementation time before editing `Cargo.toml`.
- Match TachyonFX features to `ratatui = 0.30`; if the current crate requires a compatibility feature such as `ratatui-next-cell`, document and test that choice.
- Do not enable TachyonFX DSL/runtime string features unless implementation uses them.
- Do not enable sendable/cross-thread features unless effects cross threads. The expected owner is the single TUI render loop.

## Consequences

- **Positive:** Mission Control gets a dedicated, composable effects boundary instead of ad hoc render-state mutations.
- **Positive:** Users can disable or reduce motion through durable non-secret settings.
- **Positive:** Provider/session/tool behavior stays unchanged because effects transform only the final terminal buffer.
- **Positive:** Effect rollout can be phased: dependency and manager first, then toast/focus, then modal/prompt/activity, then assistant reveal.
- **Negative:** Dependency surface grows and must be monitored for Ratatui compatibility.
- **Negative:** Active effects require redraw ticks, so long or broad effects can increase CPU use if not bounded.
- **Negative:** Visual behavior needs real-TTY smoke checks; automated tests should validate state/config/targeting rather than brittle full-frame animation snapshots.
- **Follow-on constraints:** Effect state, tick timestamps, target rectangles, animation clocks, and mode-local runtime state must not be serialized into sessions, provider requests, hook envelopes, or parent subagent summaries.
- **Follow-on constraints:** Effects must not print ANSI/control sequences directly with `println!`, `eprintln!`, or `dbg!`; terminal output remains owned by the Ratatui/crossterm path.
- **Follow-on constraints:** `off` and `reduced` modes are user-facing accessibility controls and must not be bypassed by individual features.

## Implementation Impact

- **Dependencies (`Cargo.toml`, `Cargo.lock`):** Add TachyonFX only after compatibility and feature review against Ratatui 0.30. Record selected version/features in the implementation diff and keep dependency scope narrow.
- **Settings (`src/config/`, `config/example.settings.json`, docs):** Add a typed `tui.effects` mode with default `standard`, enum validation for `off|reduced|standard|full`, unknown top-level preservation, deserialization defaults for existing settings, and example/documentation updates. Store no secrets.
- **TUI effects boundary (`src/tui/effects.rs` or equivalent):** Add effect keys, mode gates, constructors, target guards, and manager/tick ownership. Keep it private to the TUI subsystem.
- **Event loop (`src/tui/mod.rs`):** Create the effect manager from effective config, track elapsed tick time, trigger effects from input/output state transitions, process after `render::draw`, and keep `needs_redraw` true while effects run.
- **Rendering/targeting (`src/tui/render/mod.rs`, `src/tui/layout.rs`, `src/tui/toast.rs`, `src/tui/render/*`):** Expose or reuse target rectangles for toast, modals, panes, prompt, activity rows, and transcript rows without making pure draw functions own animation state.
- **Display state (`src/tui/state/mod.rs` and child modules):** Keep any effect trigger metadata ephemeral and display-only. Do not add effect fields to session persistence or provider-facing structures.
- **Feature docs:** Update Mission Control/configuration docs when implementation ships so users can discover `tui.effects` behavior and accessibility modes.

## Verification

- **Automated:** Config tests proving `tui.effects` defaults to `standard`, accepts only `off`, `reduced`, `standard`, and `full`, preserves existing settings files, and preserves unknown top-level fields during writes.
- **Automated:** TUI unit tests proving `off` creates no effects and `reduced` excludes motion-heavy effects.
- **Automated:** Effect-manager tests or focused render-loop tests proving processing happens after normal render and redraw continues only while effects are running.
- **Automated:** Small-rectangle tests proving effect creation skips safely without underflow or panic.
- **Automated:** Session/provider isolation tests proving effect state, effect keys, target rectangles, animation clocks, and display-only mode internals do not enter JSONL session events or provider payloads.
- **Automated:** Determinism tests for any randomized effect using fixed seeds, or tests that avoid asserting random frame contents.
- **Manual:** In a real TTY, run Mission Control with `tui.effects` set to `off`, `reduced`, `standard`, and `full`; verify mode differences, keyboard/input responsiveness, terminal restore, small terminal behavior, and no readability loss.
- **Manual:** Exercise toast, modal open, focus movement, prompt submit, activity completion, and assistant completion flows; confirm effects remain bounded and provider/tool/session behavior is unchanged.

## Notes

This ADR approves the architecture and dependency direction, not a guarantee that every possible TachyonFX effect becomes part of Mission Control. Start with the smallest useful bundle and keep each effect independently gated by mode, target size, duration, and active UI context.

The practical rule: widgets own truth, TachyonFX owns polish, settings own motion tolerance. Do not let the sparkles fly the ship.

## Status History

- 2026-06-14: Superseded by ADR-0040 after issue #128 removed TachyonFX dependency/usages and retired active `tui.effects` behavior.
- 2026-05-27: Phase A implementation review narrowed activity effects to visible tree-row targets only and kept completion flash semantics to success/failure, leaving canceled activity non-flashing unless product scope changes.
- 2026-05-27: Accepted
