# Plan: Update and Scroll TUI Help Modal

## Objective
Update Mission Control TUI help modal content so it matches current README/source behavior, and make the help overlay scrollable like existing scrollable panes without widening runtime architecture or persisting TUI-only state.

## Context Read
- `AGENTS.md`
- `src/AGENTS.md`
- `src/tui/AGENTS.md`
- `docs/AGENTS.md`
- `.agents/skills/rust-dev/SKILL.md`
- `README.md`
- `src/tui/{state.rs,input.rs,keybindings.rs,render.rs,render_header.rs,layout.rs,mod.rs,transcript.rs}`

## Constraints / Guardrails
- Keep all help visibility/scroll state display-only in `MissionControlState`; do not serialize it to sessions or provider payloads.
- Do not change provider/session/tool runtime behavior.
- Do not add dependencies or public crate exports.
- Do not widen key semantics beyond the help modal and existing TUI input path.
- Keep changes under `src/tui/` unless README needs a user-visible correction.
- Keep help text single-source: do not duplicate the generated/static help body in render tests, state helpers, or a second constant.
- Help scroll direction must be direct like detail/prompt panes, not transcript-style bottom-anchored inverse scrollback:
  - `help_scroll == 0` means top of help.
  - scrolling down increments `help_scroll` toward overflow.
  - scrolling up decrements `help_scroll` toward `0`.
  - render uses the clamped direct offset.
- `/new` reset behavior must be explicit and tested: chosen behavior is to clear `help_scroll` to `0` with other TUI scroll offsets so a new conversation starts help at the top.
- Remove dead imports/code and keep existing Matrix styling conventions.

## Implementation Tasks

### 1. Add minimal compile scaffolding, then behavioral regression tests
**What**
- First add only the smallest scaffolding needed so regression tests compile against the intended API without proving the fix by construction. Examples:
  - add `help_scroll: u16` initialized by `Default`,
  - add helper signatures or temporary direct-clamping stubs that return no overflow until real content accounting is implemented,
  - adjust `draw_help` call signatures only enough for tests to call the render path.
- Then add focused regression tests that fail by behavioral assertion for missing help scrolling, not by missing-symbol compile errors.
- Do not add full wrapped-row accounting, mouse routing, or content updates in this task.

**References**
- `src/tui/state.rs`
- `src/tui/mod.rs`
- `src/tui/render.rs`
- `src/tui/render_header.rs`
- `src/tui/input.rs`

**Acceptance criteria**
- Targeted tests compile before the real fix is implemented.
- At least one initial test fails because overflowing help content does not change the rendered scroll offset / visible content after a help scroll action.
- At least one initial test fails because mouse wheel events over `TuiPane::Help` do not route to help scrolling.
- If keyboard help scrolling is added, a test demonstrates it only applies while `show_help == true` and fails for behavior before implementation.

**Guardrails**
- Do not make tests depend on a real terminal or network.
- Do not couple tests to full ANSI styling; inspect `TestBackend` buffer text or state values.
- Keep scaffolding obviously temporary/minimal; do not mask the regression by returning fake overflow or duplicated help content.

**Verification**
- Run the smallest relevant tests and confirm they fail for the expected behavioral reason, e.g.:
  - `cargo test tui::state::tests::help_scroll_clamps_to_wrapped_overflow`
  - `cargo test tui::tests::mouse_wheel_scrolls_help_overlay`
  - `cargo test tui::render::tests::render_help_uses_scroll_offset`
- Record the actual failing assertions before implementing the fix.

### 2. Add display-only direct help scroll state and single-source content accounting
**What**
- Add `help_scroll: u16` to `MissionControlState`.
- Implement helper methods using direct scroll semantics:
  - `scroll_help_mouse_up(visible_rows, wrap_width, help_text) -> bool`
  - `scroll_help_mouse_down(visible_rows, wrap_width, help_text) -> bool`
  - `scroll_help_up_by(rows, visible_rows, wrap_width, help_text) -> bool`
  - `scroll_help_down_by(rows, visible_rows, wrap_width, help_text) -> bool`
  - `help_render_scroll(visible_rows, wrap_width, help_text) -> u16`
  - `help_scroll_overflow(visible_rows, wrap_width, help_text) -> u16`
- Pass the generated help text into helpers from the input/render path, or centralize help text plus visual-row accounting in a neutral TUI helper module such as `src/tui/help.rs`.
- Reuse `src/tui/transcript.rs` wrapped visual-row helpers (`ratatui_wrapped_visual_rows`, `usize_to_u16_saturating`) rather than introducing a second wrapping model.
- Reset `help_scroll` to `0` when `/new` clears conversation/display scroll state. Opening help should also start at `0` unless the existing toggle path clearly preserves overlay state; whichever code path is used must be covered by tests.

**References**
- `src/tui/state.rs`
- `src/tui/transcript.rs`
- `src/tui/input.rs` or new `src/tui/help.rs` if neutral centralization is chosen
- `src/tui/mod.rs` for `/new` reset path

**Acceptance criteria**
- Help scroll is bounded to content overflow and cannot underflow/overflow.
- `MissionControlState::default()` initializes `help_scroll` to `0`.
- `help_render_scroll` returns a direct, clamped offset: `0` at the top, increasing as the user scrolls down.
- Short/no-overflow help content keeps `help_scroll` and render scroll at `0`.
- `/new` resets `help_scroll` to `0`; the tested behavior is explicit and not accidental.
- Existing reset paths do not persist or leak help scroll outside TUI display state.

**Guardrails**
- Do not expose new public crate API.
- Do not persist `help_scroll` in JSONL sessions or provider messages.
- Do not make `state.rs` depend on duplicated help body strings. If `state.rs` needs content length, pass `&str` in from the caller or use a neutral helper.

**Verification**
- Targeted unit tests for overflow/clamping, including short content/no-overflow and long content/overflow cases.
- Targeted test for `/new` clearing `help_scroll` to `0`.

### 3. Render help using state scroll offset and updated single-source content
**What**
- Change help rendering to accept `&MissionControlState` and render one generated help text value.
- Use that same generated value for both `Paragraph::new(...)` and `state.help_render_scroll(visible_rows, wrap_width, &help_text)` or equivalent neutral-helper API.
- Update help text so it reflects current Mission Control behavior documented in `README.md`, especially:
  - prompt typing and submit/newline controls,
  - `/new` and `/quit` supported in TUI,
  - slash-command autocomplete behavior and note that broader classic-shell slash commands are future work in TUI mode,
  - focus, activity-tree controls, detail scrolling, and mouse-wheel scrolling,
  - help scrolling instructions once implemented.

**References**
- `src/tui/render.rs`
- `src/tui/render_header.rs`
- `src/tui/input.rs`
- `src/tui/keybindings.rs`
- `README.md` lines around Mission Control controls

**Acceptance criteria**
- Help content includes all current keybindings generated from `DEFAULT_KEYBINDINGS` plus concise explanatory sections for autocomplete and supported TUI slash commands.
- Rendered help uses `.scroll((state.help_render_scroll(...), 0))` or equivalent direct clamped offset.
- Existing `help_text_is_generated_from_keymap` passes and is extended for new user-visible claims.
- A constrained-overlay render test confirms top and scrolled help content differ.
- There is one authoritative function/module for help text; tests may assert snippets but must not maintain a second full help body.

**Guardrails**
- Keep help text single-source; avoid duplicating keybinding rows or the static prose body by hand elsewhere.
- Avoid overlong prose that makes small-terminal help harder to use.

**Verification**
- Existing and extended help text tests pass.
- Render test confirms top and scrolled help content differ for a constrained overlay.

### 4. Route mouse and optional keyboard scroll input to the help overlay
**What**
- Extend `handle_mouse_event` to handle `TuiPane::Help` `ScrollUp`/`ScrollDown`, using `content_text_area_for_pane(TuiPane::Help, area)` for visible dimensions.
- Generate the same single-source help text used by rendering and pass it to help scroll helpers for overflow calculation.
- If keyboard support is chosen, add help-specific actions such as `ScrollHelpUp` / `ScrollHelpDown` and intercept them while `show_help == true`, preferably using existing `PageUp`/`PageDown` or `Alt-Up`/`Alt-Down` conventions.
- Ensure `Esc` still closes help/focuses prompt as it does today.

**References**
- `src/tui/mod.rs`
- `src/tui/layout.rs`
- `src/tui/input.rs`
- `src/tui/keybindings.rs`

**Acceptance criteria**
- Mouse wheel over help scrolls help content with direct semantics: wheel down increases `help_scroll`, wheel up decreases it.
- Mouse wheel over panes under the overlay does not scroll those panes while the overlay covers the pointer.
- Existing transcript/activity/detail/prompt mouse scrolling behavior is unchanged when help is hidden.
- Keyboard behavior, if added, is documented in help text and tested.

**Guardrails**
- Do not change channel capacity, provider event flow, or terminal lifecycle.
- Do not make help modal focus a new persisted/session concept.

**Verification**
- Extend existing mouse-wheel tests in `src/tui/mod.rs` for help overlay behavior.
- Run targeted tests for input routing.

### 5. Documentation and final verification
**What**
- Update `README.md` only if the implementation changes user-visible controls not already documented there.
- Re-read modified files and remove dead code/imports.

**References**
- `README.md`
- `src/tui/*.rs` touched above

**Acceptance criteria**
- README and in-app help do not contradict each other.
- No unnecessary public exports or new dependencies are introduced.
- TUI display state remains confined to `src/tui/state.rs` and render/input paths.
- PRD/ADR are intentionally skipped for this polish bugfix.

**Guardrails**
- Do not update PRD/ADR for this polish bugfix.
- Do not modify files outside `src/tui/`, `README.md`, and this plan unless a compile error proves it necessary.

**Verification**
- `cargo fmt --check`
- `cargo check`
- Targeted tests added above, for example:
  - `cargo test tui::state::tests::help_scroll_clamps_to_wrapped_overflow`
  - `cargo test tui::state::tests::new_conversation_resets_help_scroll`
  - `cargo test tui::tests::mouse_wheel_scrolls_help_overlay`
  - `cargo test tui::render::tests::render_help_uses_scroll_offset`
- If targeted names differ, run the exact added tests plus the nearest existing TUI module tests.

## Risks / Unknowns
- **Observed:** Help text currently comes from generated keybinding rows plus short static prose; richer current content may overflow the modal on smaller terminals.
- **Observed:** `TuiPane::Help` exists in layout hit-testing, but mouse scrolling currently has no help branch.
- **Observed:** Transcript scrolling is bottom-anchored/inverse, while detail and prompt scrolling use direct offsets; help should follow direct detail/prompt semantics to avoid confusing modal navigation.
- **Inferred:** Reusing wrapped-row helpers should be enough for plain-text help; exact visual row accounting may need adjustment if help text becomes styled spans later.
- **Unknown:** Whether keyboard scrolling for help is desired beyond mouse-wheel parity; mouse support is the minimum bugfix, keyboard support improves accessibility.
