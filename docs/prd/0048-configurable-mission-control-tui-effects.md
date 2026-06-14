# PRD-0048: Configurable Mission Control TUI Effects

- **Status:** Completed
- **Date:** 2026-05-27
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0009](0009-mission-control-tui-matrix-theme.md), [PRD-0031](0031-alt-c-running-prompt-cancellation.md), [PRD-0046](0046-tui-header-and-focus-hotkey-revamp.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0029](../adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md), [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md)
- **Supersedes:** N/A

> Historical status: issue #128 / ADR-0040 removed the TachyonFX dependency, active effect manager, and supported `tui.effects` setting. This PRD records completed May 2026 scope only; it is not current user-facing behavior.

## Problem Statement

Mission Control currently communicates state mostly through static text, borders, and activity rows. That keeps the interface functional, but active prompt state, focus changes, and prompt submission can be hard to perceive quickly during long agent runs or dense terminal output.

Users need a configurable visual-effects layer for Mission Control that makes important TUI state changes easier to notice without making motion mandatory. The first slice now implements settings-controlled animation modes and a small TachyonFX-backed start bundle, while preserving existing provider, session, and tool behavior.

## User Stories

- As a Mission Control user, I want a settings JSON option for TUI effect intensity so that I can choose no motion, reduced motion, standard effects, or fuller animation without changing code.
- As a motion-sensitive user, I want an `off` mode and a conservative `reduced` mode so that Mission Control remains usable without persistent animation.
- As a Mission Control user running a prompt, I want a subtle running indicator in the transcript bottom-left status area so that active work is visible even when transcript output pauses.
- As a Mission Control user switching panes, I want a short focus border flash so that the newly focused pane is obvious.
- As a Mission Control user submitting a prompt, I want a brief prompt submit pulse so that my input action has immediate visual acknowledgement.
- As a maintainer, I want effects to remain display-only TUI state so that sessions, provider payloads, tool payloads, and classic shell behavior stay unchanged.

## Scope

### In Scope

- Add product requirements for a Mission Control effect intensity setting in `~/.mc/settings.json` with allowed modes: `off`, `reduced`, `standard`, and `full`.
- Define `standard` as the default mode.
- Define mode behavior:
  - `off`: disables TachyonFX effect creation, processing, and animation.
  - `reduced`: no continuous motion; a static running indicator in the transcript bottom-left status/title area plus brief non-looping emphasis for direct user actions when safe.
  - `standard`: implemented first bundle with subtle running prompt status animation in the transcript bottom-left status/title area plus short focus and submit effects.
  - `full`: currently equals `standard` for the first implementation slice; reserved for richer explicitly opted-in effects later, while staying bounded and readable.
- Add the initial start bundle of TachyonFX-driven effects:
  - running prompt indicator in the transcript bottom-left status/title area;
  - focus border flash when pane focus changes;
  - prompt submit pulse after prompt submission.
- Keep all effects display-only inside Mission Control TUI rendering/state.
- Preserve classic shell, `--print`, provider request construction, tool execution, hook execution, session JSONL, and replay semantics.
- Skip or degrade effects gracefully on small terminals, narrow panes, missing frame budget, or incompatible terminal behavior.
- Ensure reduced-motion behavior avoids persistent loops and keeps visual changes brief, readable, and non-blocking.
- Update settings documentation and README summary during implementation to describe the effect mode field, default, and behavior boundaries.
- Add tests for settings parsing/defaults, invalid mode diagnostics, mode-specific effect gating, display-only boundaries, and small-terminal graceful skips.
- Manual real-TTY smoke verification for each mode after implementation, including at least one small-terminal run.

### Out of Scope

- Implementing activity completion effects, activity tree movement animation, smoother transcript appearance, or Matrix startup sequence options in the first bundle.
- User-authored animation timelines, per-effect duration tuning, theme editor UI, or keybindings to cycle effect modes.
- Persisting animation frame state, focus-flash state, submit-pulse state, or TachyonFX timeline state into sessions.
- Sending effect mode, animation state, terminal frame timing, or rendered visual state to providers, tools, hooks, subagents, or transcript replay.
- Changing Matrix theme colors beyond what is necessary for effects to render legibly in the existing theme.
- Changing pane layout, focus shortcuts, prompt submission semantics, provider cancellation semantics, or activity-tree data semantics.
- Adding effects to classic interactive shell or `--print` mode.

## Acceptance Criteria

- [ ] `~/.mc/settings.json` supports a non-secret Mission Control effect mode field with exactly `off`, `reduced`, `standard`, and `full` as accepted values.
- [ ] Missing effect mode uses the documented default without requiring users to edit settings.
- [ ] Invalid effect mode values produce a local diagnostic that identifies the bad value and accepted values, without panicking or reading credentials.
- [ ] `off` mode disables TachyonFX effect creation, processing, and animation, including running prompt animation, focus border flash, prompt submit pulse, and any other TachyonFX effect.
- [ ] `reduced` mode avoids continuous animation, keeps the running prompt indicator static in the transcript bottom-left status/title area, and allows only brief non-looping visual emphasis for direct user actions when the terminal has enough space.
- [ ] `standard` mode enables the implemented first bundle: animated transcript bottom-left running prompt indicator, focus border flash, and prompt submit pulse.
- [ ] `full` mode currently equals `standard` for the first implementation slice and leaves room for richer explicitly opted-in effects without enabling out-of-scope future effects by accident.
- [ ] Running prompt indicator appears in the transcript bottom-left status/title area only while a prompt run is active and does not change cancellation, provider streaming, tool execution, or prompt-submission behavior.
- [ ] Focus border flash occurs only in response to Mission Control pane focus changes and does not write session events, transcript entries, provider messages, hook events, or activity rows.
- [ ] Prompt submit pulse occurs after successful local prompt submission and does not alter submitted prompt text, provider payload order, session history, or replay data.
- [ ] Effects are skipped or simplified gracefully when terminal dimensions are too small for safe rendering; no panic, wrapping corruption, or content loss occurs.
- [ ] Effects remain display-only: no animation mode or frame/timeline state is serialized into JSONL sessions, sent to providers, included in tool payloads, included in hook payloads, or surfaced in subagent results.
- [ ] Configuration docs and README summary describe the settings JSON field, allowed values, default, and reduced-motion behavior.
- [ ] Automated tests cover settings parsing/defaults, each mode's effect gating, invalid values, small-terminal skip behavior, and non-persistence/provider-boundary assertions.
- [ ] Manual real-TTY verification confirms `off`, `reduced`, `standard`, and `full` produce the documented visual behavior without making prompt input or streaming output lag noticeably.

## Technical Surface

- **Settings schema (`src/config/`, `config/example.settings.json`, `docs/features/configuration.md`):** Add a non-secret Mission Control effect mode setting with strict string values and documented default. Keep credentials and provider auth out of scope.
- **Mission Control state (`src/tui/state/mod.rs`, `src/tui/state/*`):** Add display-only state needed to gate and tick active effects. Do not persist timeline/frame state or include it in session replay.
- **TUI rendering (`src/tui/render/mod.rs`, `src/tui/render/*`, `src/tui/layout.rs`):** Integrate TachyonFX effects where rendering can degrade safely by terminal size and pane dimensions. The running prompt indicator belongs to the transcript bottom-left status/title area, not the prompt pane.
- **Input and lifecycle (`src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/agent/runner.rs` if needed for TUI-local run lifecycle signals):** Trigger focus and submit effects from local TUI events only. Running prompt animation should follow existing active-run state.
- **Documentation (`docs/features/configuration.md`, `README.md` if settings summary needs a small mention):** Document modes, default, and accessibility behavior after implementation.
- **Tests (`src/config/*`, `src/tui/*`, `tests/foundation.rs` if public behavior needs coverage):** Cover parsing, gating, render safety, and non-persistence boundaries.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md); [ADR-0029: Use TachyonFX for Configurable Mission Control Effects](../adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md). ADR-0029 records the dependency, settings schema, and display-only EffectManager architecture for this PRD.

## UX Notes

- Effects should support Mission Control's existing Matrix-styled visual language: green emphasis, readable contrast, and low-noise terminal motion.
- `off` must feel identical to static Mission Control apart from any unavoidable render timing internals.
- `reduced` should prioritize accessibility over spectacle: static running status is allowed, but no spinner-like continuous loops, no startup sequence, no repeated tree movement, and no transcript reveal animation.
- `standard` should be subtle enough to remain the recommended default for most users.
- `full` is opt-in and currently matches `standard` until future effects ship. It may use stronger visual treatment later, but text readability, input responsiveness, and low terminal churn still win.
- Effects should not emit toasts, transcript messages, activity rows, or status text unless implementation needs a local error diagnostic for invalid configuration.
- Small terminals should prefer skipping effects over squeezing or wrapping visible content.

## Resolved Questions

- Settings key: `tui.effects`.
- Default: `standard`.
- First-slice `full`: same behavior as `standard` until future effects ship.
- Running prompt target: transcript bottom-left status/title area, matching the existing running/cancel status location requested by the user.
- Invalid settings diagnostics follow existing local settings parse behavior and must name `tui.effects` plus accepted values.

## Open Questions

- What frame-rate or tick budget keeps TachyonFX effects smooth without increasing CPU usage or input latency in long-running sessions?

## Revision History

- 2026-06-14: Marked historical after issue #128 / ADR-0040 removed TachyonFX, active Mission Control effects, and supported `tui.effects` settings. Completed scope remains preserved as prior implementation history.
- 2026-05-27: Marked Completed after implementation passed final execution review; delivered settings JSON `tui.effects` modes (`off`, `reduced`, `standard`, `full`), TachyonFX dependency/config foundation, display-only EffectManager, transcript bottom-left running prompt indicator, focus border flash, prompt submit pulse, and docs updates. First slice remains bounded: activity/transcript animation and Matrix startup effects stay future phases.
- 2026-05-27: Documented shipped first-slice behavior while keeping status Active: `off` disables TachyonFX creation/processing/animation, `reduced` keeps a static transcript bottom-left running indicator with finite focus/submit effects, and `standard`/`full` enable the implemented first bundle with `full` equal to `standard` until future flair ships.
- 2026-05-27: Reconciled first-slice scope with implementation and user intent: running prompt indicator targets the transcript bottom-left status/title area, `reduced` uses static running status, and `full` currently matches `standard` until future effects ship.
- 2026-05-27: Status moved from Draft to Active after plan approval; Active status retained for follow-up verification and future scoped effects.
- 2026-05-27: Draft created.
