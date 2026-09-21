# TachyonFX Mission Control Effects Implementation Plan

## Objective

Document first shippable slice of configurable TachyonFX effects for Mission Control TUI. Scope is the implemented settings-controlled start bundle: running prompt indicator in the transcript bottom-left status/title area, focus border flash, and prompt submit pulse. Activity completion, transcript reveal, Matrix startup, modal/toast polish are future phases only.

## Implementation Status

First slice is implemented. This plan now records shipped behavior and remaining guardrails instead of describing unstarted work. The user-requested running prompt effect target is the transcript bottom-left status/title area, not the prompt pane.

## Authority

- **Product scope:** [PRD-0048: Configurable Mission Control TUI Effects](../prd/0048-configurable-mission-control-tui-effects.md)
- **Architecture decision:** [ADR-0029: Use TachyonFX for Configurable Mission Control Effects](../adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md)
- **Skill guidance:** `ratatui-tachyonfx-tui-effects`
- **Observed repo state:** Rust 2024, `ratatui = 0.30.0`, blocking crossterm TUI loop in `src/tui/mod.rs`, display-only state in `src/tui/state.rs`, layout/target Rects in `src/tui/layout.rs` and `src/tui/render.rs`, settings schema in `src/config/settings.rs`, example settings in `config/example.settings.json`.

## Settings JSON Contract

Use top-level `tui` namespace with string field `effects`:

```json
{
  "tui": {
    "effects": "standard"
  }
}
```

Allowed values: `off`, `reduced`, `standard`, `full`.

Default: `standard` when `tui` or `tui.effects` is absent.

Mode behavior:

| Mode | Behavior |
| --- | --- |
| `off` | Do not create, tick, or process TachyonFX effects; no effect-owned animation runs. Static Mission Control behavior. |
| `reduced` | No continuous motion. Running prompt indicator remains static in the transcript bottom-left status/title area. Permit only brief direct-action emphasis: focus border flash and prompt submit pulse when target Rect is safe. |
| `standard` | Enable implemented first bundle: animated running prompt indicator in the transcript bottom-left status/title area, focus border flash, and prompt submit pulse. |
| `full` | Same implemented first-slice behavior as `standard` until future flair ships. Reserved for future richer effects; must not enable future/out-of-scope effects by accident. |

Implementation should model this as `Settings { tui: TuiSettings }`, `TuiSettings { effects: TuiEffectMode }`. Add matching resolved field to `EffectiveConfig` or pass settings into `TuiSessionConfig` if that is narrower. No secrets. Preserve unknown top-level fields during settings updates.

## Start Bundle Design

| Effect | Trigger | Target Rect | Mode gate | Lifecycle |
| --- | --- | --- | --- | --- |
| Running prompt indicator | After accepted prompt starts `ui_state.start_running_prompt(...)`; stop on `RunFinished`, `RunCanceled`, cancel, session reset, app exit | Transcript bottom-left status/title area: the bottom status border segment where running/cancel status is already rendered. Use the transcript pane Rect from `layout_for(...).pane_area(TuiPane::Transcript)` and a narrow bottom-row target. | `standard`, `full` animate; `reduced` shows static running status; `off` creates no effect-owned animation | Cancellable unique effect key `RunningStatus` for the finite visual accent plus frame-driven status text while active run exists; explicit cancellation required. |
| Focus border flash | Focus pane changes by keyboard or mouse | Focused pane outer border: Transcript, Activity Tree, Detail, or Prompt mapped from `TuiFocusPane` to `TuiPane` | `reduced`, `standard`, `full` | Short finite unique effect key `FocusBorder`; repeated focus moves replace prior flash. |
| Prompt submit pulse | Prompt accepted for provider run after `SubmitDecision::Accept` and provider readiness checks pass, before worker launch/after `start_running_prompt` | Prompt pane inner/background or border, not transcript/body; skip if prompt Rect too small | `reduced`, `standard`, `full` | Short finite unique effect key `PromptSubmit`; no provider/session mutation. |

Effect processing order: render normal widgets first with `render::draw(frame, &state)`, then process effects against `frame.buffer_mut()` and target refs. Effects are display-only. Do not serialize effect keys, timestamps, Rects, timers, frames, or mode internals into sessions/provider/tool/hook/subagent payloads.

## Implementation Phases (Executed First Slice)

### Phase 1 — Dependency/version validation

- **What:** Validate current TachyonFX crate version/features against `ratatui = 0.30.0` before editing dependencies.
- **References:** `Cargo.toml`, `Cargo.lock`, TachyonFX docs/source, ADR-0029 dependency rules.
- **Acceptance criteria:**
  - Selected TachyonFX version is compatible with Ratatui 0.30.
  - Feature flags are justified in code review notes: no DSL/runtime strings unless used; no sendable unless cross-thread ownership is needed; add `ratatui-next-cell` only if current TachyonFX requires it for Ratatui 0.30 behavior.
  - `Cargo.toml` gains exactly one needed dependency and `Cargo.lock` updates accordingly.
- **Guardrails:**
  - Do not add async runtime.
  - Do not enable broad default features without checking impact.
  - Do not alter existing crossterm/Ratatui ownership.
- **Verification:**
  - `cargo check`
  - `cargo tree -i tachyonfx`
  - `cargo tree -i ratatui`

### Phase 2 — Config schema and docs field

- **What:** Add typed settings support for `tui.effects` mode with strict enum parsing and default `standard`.
- **References:** `src/config/settings.rs`, `src/config/mod.rs`, `config/example.settings.json`, `docs/features/configuration.md`, `README.md` if summary needs mention. Effective config construction paths to audit/update: `EffectiveConfig::load`, `from_loaded_settings`, `load_effective_provider_selection`, and test literals/fixtures constructing effective settings.
- **Acceptance criteria:**
  - Missing `tui` or `tui.effects` deserializes to `TuiEffectMode::Standard`.
  - Values `off`, `reduced`, `standard`, `full` parse and serialize exactly as lowercase strings.
  - Invalid value diagnostic names bad value path (`tui.effects`) and accepted values; no panic and no credential read/leak.
  - All `EffectiveConfig` construction paths preserve/default `tui.effects`: `EffectiveConfig::load`, `from_loaded_settings`, `load_effective_provider_selection`, and test literals/fixtures either carry the parsed setting or intentionally rely on the `standard` default.
  - Settings update helpers preserve unknown top-level fields and must not discard future nested `tui` fields when writing `tui.effects`; if existing helper shape makes nested preservation impossible, document that limitation in the plan implementation notes before coding.
  - `config/example.settings.json` includes non-secret example:
    ```json
    "tui": { "effects": "standard" }
    ```
  - Feature docs state default and mode behavior, including reduced-motion and `off` boundaries.
- **Guardrails:**
  - Do not store credentials or auth-like fields under `tui`.
  - Do not add env var override unless separately requested.
  - Do not use `tui.effects.mode`; contract is `tui.effects` string unless implementation finds hard schema conflict.
- **Verification:**
  - `cargo test config::tests::tui_effect`
  - `python3 -m json.tool config/example.settings.json >/dev/null`

### Phase 3 — Display-only effect boundary

- **What:** Add private TUI effects module that owns TachyonFX manager, keys, mode gates, target refs, effect constructors, small-Rect guards, and tick timing.
- **References:** `src/tui/mod.rs`, `src/tui/effects.rs` (new), `src/tui/layout.rs`, `src/tui/render.rs`, `src/tui/theme.rs`.
- **Acceptance criteria:**
  - `src/tui/effects.rs` is crate-private to TUI and not exported from `src/lib.rs`.
  - Effect keys cover only first slice: `RunningPrompt`, `FocusBorder`, `PromptSubmit`.
  - `EffectManager` and `last_fx_tick: Instant` live in `MissionControlApp` or another app-local display controller, not session/provider state.
  - `effects.process_effects(elapsed, frame.buffer_mut(), frame.area())` runs after `render::draw` inside `terminal.draw`.
  - `needs_redraw` remains true while effects are running and stops when no state changes/effects remain.
  - `off` avoids manager ticking/processing and effect creation entirely.
  - All constructors guard target width/height before creating effects.
- **Guardrails:**
  - Do not mutate provider/session/tool state from render code.
  - Do not print ANSI/control sequences, `println!`, `eprintln!`, or `dbg!` from effects.
  - Do not persist effect manager, keys, target Rects, tick times, or animation state.
  - Do not apply broad fullscreen effects by default.
- **Verification:**
  - `cargo test tui::effects`
  - `cargo test tui::tests::input_poll_interval_keeps_output_latency_bounded`
  - `cargo check`

### Phase 4 — Target Rect registry

- **What:** Compute/update small effect targets from existing layout each frame without making pure render functions own effect state.
- **References:** `src/tui/render.rs`, `src/tui/layout.rs`, `src/tui/render_prompt.rs`, `src/tui/mod.rs`, `src/tui/effects.rs`.
- **Acceptance criteria:**
  - Target registry maps `TuiFocusPane` to pane Rects: `Prompt -> TuiPane::Prompt`, `Transcript -> TuiPane::Transcript`, `ActivityTree -> TuiPane::ActivityTree`, `ActivityDetail -> TuiPane::Detail`.
  - Focus flash uses border-only/outer filter against current focused pane Rect.
  - Prompt submit pulse targets prompt pane only; prefer inner/prompt-content area or border, never whole terminal.
  - Running prompt indicator targets the transcript bottom-left status/title area, matching the existing running/cancel status location requested by the user; it must not target the prompt pane.
  - Dynamic targets use `RefRect` or equivalent so resizing/layout mode changes do not panic while effects are active.
  - Small terminals skip effects instead of wrapping/corrupting content.
- **Guardrails:**
  - Do not change pane layout dimensions to make animation easier.
  - Do not expose target Rects through sessions/provider payloads.
  - Do not apply effects to help/modal/autocomplete unless explicitly scoped later.
- **Verification:**
  - `cargo test tui::effects::tests::small_rects_skip_effects`
  - `cargo test tui::render::tests::modal_helpers_preserve_existing_centered_geometry`
  - `cargo test tui::layout`

### Phase 5 — Event triggers and cancellation

- **What:** Start/cancel effects from app/input transitions, not from pure draw functions.
- **References:** `src/tui/mod.rs`, `src/tui/input.rs`, `src/tui/mouse.rs`, `src/tui/state.rs`, `src/tui/effects.rs`.
- **Acceptance criteria:**
  - Focus flash starts only when focused pane actually changes after keyboard or mouse input.
  - Submit pulse starts only for accepted provider prompts; slash commands, empty prompts, active-run rejects, provider-not-ready rejects, and `/quit` do not pulse.
  - Running prompt indicator starts when active run starts and cancels/replaces on `RunFinished`, `RunCanceled`, `cancel_active_worker`, session reset/new session, app exit.
  - `reduced` never starts continuous running prompt animation.
  - Repeated triggers use unique keyed replacement; no duplicate stale effects accumulate.
  - Trigger tests prove effect events are display-only and do not change submitted prompt text, provider payload order, JSONL events, or activity rows.
- **Guardrails:**
  - Do not emit `OutputEvent`, `ActivityEvent`, session event, hook event, or provider message just for visual effects.
  - Do not widen event-channel capacity, event-drain loops, worker semantics, or cancellation semantics.
  - Do not make effect mode observable to providers/tools/subagents.
- **Verification:**
  - `cargo test tui::effects::tests::mode_gates_start_bundle`
  - `cargo test tui::tests::drain_tui_events_applies_all_pending_events`
  - `cargo test tui::tests::drain_tui_events_reports_run_finished_without_overwriting_status`
  - focused test proving prompt text submitted through `submit` is unchanged with effects enabled.

### Phase 6 — Mode-specific effect constructors

- **What:** Implement subtle TachyonFX constructors using Matrix theme colors and short bounded durations.
- **References:** `src/tui/effects.rs`, `src/tui/theme.rs`.
- **Acceptance criteria:**
  - Focus border flash: finite 80–180ms color flash/ping-pong on border glyphs only, using green/neon theme colors.
  - Prompt submit pulse: finite 100–220ms subtle success/background or border pulse on prompt pane only.
  - Running prompt indicator: transcript bottom-left status/title text animates only in `standard` and `full`; `reduced` keeps the status static and `off` disables effect-owned status animation.
  - `full` remains behaviorally identical to `standard` for the first slice and does not enable activity/transcript/Matrix future effects.
  - Any randomness is avoided or seeded deterministically.
- **Guardrails:**
  - No Bounce/Elastic/large overshoot effects for first slice.
  - No slide/dissolve/coalesce in `reduced`.
  - No fullscreen sweep/glitch/explode effects.
  - Text must remain readable throughout.
- **Verification:**
  - `cargo test tui::effects`
  - `cargo test tui::render::tests::render_applies_matrix_styles_to_primary_surfaces`

### Phase 7 — Automated regression coverage

- **What:** Add focused tests for config, effect gating, render safety, and non-persistence/provider boundaries.
- **References:** `src/config/mod.rs`, `src/config/settings.rs`, `src/tui/effects.rs`, `src/tui/mod.rs`, `src/tui/render.rs`, `src/sessions/`, `tests/foundation.rs` if public behavior needs coverage.
- **Acceptance criteria:**
  - Config tests cover default, each valid mode, invalid value, serialization, and unknown-field preservation.
  - TUI tests cover `off` creates/processes no effects; `reduced` excludes continuous running animation; `standard`/`full` allow start bundle.
  - Small-terminal tests prove effect targets skip safely.
  - Render-loop test or equivalent proves process-after-render order and redraw while running.
  - Non-persistence tests prove effect state/keys/Rects/ticks are absent from JSONL sessions and provider payload construction.
- **Guardrails:**
  - Avoid brittle full-frame animation snapshots.
  - Use deterministic seeds if any random effect is unavoidable.
  - Do not hide failures with cfg hacks or ignored tests.
- **Verification:**
  - `cargo test config::tests::tui_effect`
  - `cargo test tui::effects`
  - `cargo test tui::render`
  - `cargo test sessions`
  - `cargo test --test foundation`

### Phase 8 — User docs and rollout notes

- **What:** Document first-slice behavior and keep future phases explicit.
- **References:** `docs/features/configuration.md`, `README.md`, `config/example.settings.json`, PRD/ADR index only if status changes during implementation.
- **Acceptance criteria:**
  - Configuration docs list `tui.effects` as non-secret, default `standard`, accepted values, and mode behavior.
  - Configuration docs and README summary describe `tui.effects`, running prompt indicator, focus flash, submit pulse, and reduced/off accessibility behavior.
  - README configuration summary mentions settings only if needed; use `magi-code`, not `mc` as in-repo binary.
  - Future effects are named as future: activity completion, transcript reveal, modal/toast polish, Matrix startup.
  - PRD-0048 status moves to Active when implementation starts and Completed only after acceptance criteria ship; indexes match body status if changed.
- **Guardrails:**
  - Do not document future phases as shipped.
  - Do not include real credentials or secret-shaped fixtures.
  - Do not claim visual behavior verified until real-TTY smoke happens.
- **Verification:**
  - Re-read changed docs.
  - `python3 -m json.tool config/example.settings.json >/dev/null`

## Final Implementation Verification Commands

Run after implementation, in this order:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
python3 -m json.tool config/example.settings.json >/dev/null
```

Manual real-TTY smoke after automated checks:

```sh
MC_HOME=/tmp/magi-code-effects-off magi-code --tui
MC_HOME=/tmp/magi-code-effects-reduced magi-code --tui
MC_HOME=/tmp/magi-code-effects-standard magi-code --tui
MC_HOME=/tmp/magi-code-effects-full magi-code --tui
```

For each profile, set `~/.mc/settings.json` equivalent to:

```json
{ "tui": { "effects": "off" } }
{ "tui": { "effects": "reduced" } }
{ "tui": { "effects": "standard" } }
{ "tui": { "effects": "full" } }
```

Smoke checklist:

- `off`: static UI, no focus flash, no submit pulse, no running prompt animation.
- `reduced`: brief focus/submit emphasis only, plus static `run` status in transcript bottom-left; no continuous running prompt motion.
- `standard`: animated running prompt status in transcript bottom-left, focus border flash, submit pulse.
- `full`: currently equals `standard` until future flair ships; no activity/transcript/Matrix future effects.
- Resize to small terminal; no panic, wrapping corruption, or unreadable prompt.
- Submit/cancel prompt; provider/session behavior unchanged.
- Exit restores terminal.

## Required Regression Checklist

- `tui.effects` default is `standard`.
- `off|reduced|standard|full` accepted exactly.
- Invalid `tui.effects` reports accepted values and redacts/no credential reads.
- `off` creates no TachyonFX effects and does not process manager ticks.
- `reduced` never starts continuous running animation; it keeps a static running indicator plus finite focus/submit effects.
- `standard` and `full` enable the implemented first bundle; `full` currently equals `standard` until future flair ships.
- Focus changes replace prior focus flash by unique key.
- Prompt submit pulse does not alter submitted prompt text or provider payload order.
- Running prompt indicator cancels on finish/cancel/reset/exit.
- Target Rect guards skip too-small panes.
- No effect state appears in JSONL sessions, provider payloads, tool payloads, hook payloads, subagent summaries, or classic shell/`--print` output.
- PRD-0048 and ADR-0029 remain cross-linked and implementation status is consistent with indexes if statuses change.

## Future Phases Reserved, Not Implemented Here

1. Toast/modal polish after start bundle proves stable.
2. Activity completion flash with row targeting and rate control.
3. Assistant/transcript reveal with deterministic tests.
4. Matrix startup/theme sequence as explicit opt-in under `full` or a future setting.
5. Per-effect tuning only if user demand appears; do not add duration knobs without concrete demand.

## Remaining Risks and Open Questions

- **Observed:** First slice is implemented; keep future activity completion, transcript reveal, Matrix startup, modal/toast polish out of current shipped behavior until explicitly scoped.
- **Observed:** Prompt submit pulse targets the prompt pane/border only and must not target transcript/body content.
- **Inferred:** `tui.effects` top-level namespace remains safe because it keeps Mission Control settings grouped and stores no credentials.
- **Unknown:** Real terminal smoothness/CPU budget until manual TTY smoke evidence across modes is captured.
