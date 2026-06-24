# Issue 186 Windows TUI multi-line paste plan

## Objective
Fix Windows prompt paste so multi-line content is inserted as prompt text instead of submitting first line.

## Documentation decisions
- PRD: skipped. Bugfix restores existing paste behavior; no new product scope.
- RFC: skipped. Custodian approved one implementation path; no open design decision.
- ADR: skipped. Change stays inside existing TUI input architecture; no persistence/config/contract change.

## Observed facts
- `src/tui/input/mod.rs::handle_paste_inner` inserts raw paste text.
- Prompt visual splitting handles `\n`, so CRLF leaves `\r` in prompt lines.
- Windows crossterm 0.29 does not emit `Event::Paste`; paste arrives as rapid `Event::Key` chars plus bare Enter for newlines.
- Existing bare Enter keybinding submits prompt through `InputAction::Submit`.

## Task 1 — Normalize CRLF in bracketed paste path
- What: normalize pasted text before insertion: `text.replace("\r\n", "\n").replace('\r', "\n")`.
- Where: `src/tui/input/mod.rs::handle_paste_inner`.
- Why: bracketed paste must preserve Windows newlines as prompt newlines, not literal carriage returns.
- Acceptance criteria: pasted `a\r\nb`, `a\rb`, and `a\r\n\r\nb` become `a\nb`, `a\nb`, and `a\n\nb` in `MissionControlState.input`.
- Guardrails: do not change paste acceptance rules; do not sanitize other characters; do not add dependencies.
- Verification: add/update unit test in `src/tui/input/mod.rs` using `handle_paste_with_viewport`.

## Task 2 — Track inter-key timing in TUI state
- What: add transient key timestamp field.
- Where: `src/tui/state/mod.rs::MissionControlState` add `pub(crate) last_key_event_at: Option<Instant>` near other focus/input transient fields.
- Why: app loop needs previous key-event timestamp to classify Windows paste bursts.
- Acceptance criteria: default state has `last_key_event_at == None`; field is display/transient state only.
- Guardrails: do not persist field in sessions/settings; do not touch provider/session replay state.
- Verification: `cargo check` proves struct initialization still valid through `Default`.

## Task 3 — Add paste-burst Enter handling in app loop
- What: before `handle_key_with_all_viewports`, detect rapid bare Enter while prompt focused and insert newline instead of submitting.
- Where: `src/tui/controller/app.rs`, `Event::Key(key)` branch.
- Implementation shape:
  - Define `const PASTE_BURST_THRESHOLD_MS: u128 = 10;` near top of `app.rs`.
  - In key branch:
    1. `let now = Instant::now();`
    2. `let in_burst = state.last_key_event_at.map(|last| now.duration_since(last).as_millis() < PASTE_BURST_THRESHOLD_MS).unwrap_or(false);`
    3. `state.last_key_event_at = Some(now);`
    4. Build `viewports` once.
    5. If `in_burst && key.kind != KeyEventKind::Release && key.code == KeyCode::Enter && key.modifiers == KeyModifiers::NONE && state.is_prompt_focused()`, insert `\n` with prompt viewport dimensions, request redraw, and `continue`.
    6. Else run existing `handle_key_with_all_viewports` flow unchanged.
    7. Ensure `app.rs` imports/qualifies `KeyCode`, `KeyModifiers`, and `KeyEventKind` as needed.
- Why: Windows paste emits newline as Enter key; rapid timing differentiates paste from human Enter.
- Acceptance criteria: rapid Enter press/repeat after prior key inserts newline; rapid Enter release remains ignored; normal Enter still submits; Shift-Enter behavior unchanged.
- Guardrails: no `cfg(windows)`; no crossterm upgrade; no channel-depth heuristic; no event-loop model rewrite; keep one-event-at-a-time flow; preserve existing release-event ignore behavior.
- Verification: add focused testable helper if direct app-loop test is too heavy, e.g. `fn should_treat_enter_as_paste_newline(state: &MissionControlState, key: KeyEvent, now: Instant) -> bool`, then unit-test thresholds and focus/modifier checks.

## Task 4 — Add regression tests
- What: cover both root causes.
- Where: prefer existing `#[cfg(test)] mod tests` near changed code.
- Cases:
  1. `handle_paste_inner` normalizes CRLF/lone CR.
  2. Paste-burst bare Enter within 10ms while prompt focused inserts newline / helper returns true.
  3. Bare Enter at or above 10ms is not paste newline.
  4. Rapid bare Enter `KeyEventKind::Release` does not trigger burst workaround.
  5. Shift-Enter remains existing newline path, not burst workaround.
  6. Non-prompt focus does not trigger burst workaround.
- Why: prevent regression for Windows paste and preserve normal submit semantics.
- Acceptance criteria: new tests fail before fix and pass after fix.
- Guardrails: keep tests deterministic with injected `Instant`; no sleeps; no real terminal required.
- Verification: `cargo test --quiet` or targeted `cargo test tui::input` during development, then full suite.

## Task 5 — Final verification
- What: run project checks.
- Where: repo root.
- Commands:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `cargo test --quiet`
- Why: confirm formatting, compile, lint, and regressions.
- Acceptance criteria: all commands pass.
- Guardrails: do not claim Windows manual verification unless actually performed on Windows.

## Success criteria
- Windows-style CRLF paste renders as multi-line prompt text.
- Windows key-event paste newline no longer submits first line during burst.
- Normal bare Enter still submits outside burst threshold.
- Existing Shift-Enter newline behavior remains intact.
- No new dependencies, platform-specific branches, or event-model rewrite.
