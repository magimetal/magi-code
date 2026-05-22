# Mission Control TUI Layout Shortcuts Implementation Plan

## Feasibility Verdict

Feasible with a small, display-only TUI change. The current Mission Control body layout is centralized in `src/tui/layout.rs` as a fixed `60%` transcript / `40%` activity split, and keyboard routing is already centralized through `src/tui/keybindings.rs` and `src/tui/input.rs`. No provider, tool, session, or non-TUI architecture change is required.

Observed versions: `ratatui = 0.30`, `crossterm = 0.29` in `Cargo.toml`.

## Key Assumptions

- `Ctrl-Shift-Right` and `Ctrl-Shift-Left` should be primary global Mission Control shortcuts, with `Alt-Right` and `Alt-Left` retained as secondary aliases for the normal prompt/activity surface, while active modal-specific key handling should continue to take precedence and ignore unrelated keys.
- The default transcript-focused split remains the current `60%` transcript / `40%` activity column.
- The activity-focused split can use the inverse `40%` transcript / `60%` activity column unless implementation testing shows a terminal-size issue.
- The existing activity tree/detail vertical split remains `55%` tree / `45%` detail.
- README update is required because PRD-0037 lists help/status documentation and README as a technical surface for discoverability.

## Scope Guardrails

- Do not persist layout mode to JSONL sessions, settings, provider payloads, tool payloads, or non-TUI modes.
- Do not add drag resizing, configurable percentages/keybindings, mouse resizing, extra presets, or layout persistence.
- Do not change prompt height behavior, modal geometry, provider/session/tool execution, transcript rendering semantics, or activity tree/detail vertical proportions unless a narrow test failure requires it.
- Keep all state and behavior under `src/tui/` except for README discoverability text.

## Implementation Tasks

### Task 1: Add display-only layout mode state

**What**
- Add a small enum such as `TuiLayoutMode` or `LayoutMode` in `src/tui/state.rs` with variants similar to `TranscriptFocused` and `ActivityFocused`.
- Add a `layout_mode` field to `MissionControlState` with default `TranscriptFocused`.
- Add methods such as `focus_activity_layout()` and `focus_transcript_layout()` or `set_layout_mode(...)` that are idempotent no-ops when already in the target mode.

**References**
- `src/tui/state.rs` (`MissionControlState`, existing display-only state fields)
- `src/tui/AGENTS.md` (display-only state convention)
- `docs/prd/0037-mission-control-tui-layout-shortcuts.md` acceptance criteria for startup default, stable repeated presses, and state preservation

**Acceptance Criteria**
- `MissionControlState::default().layout_mode` is transcript-focused.
- Setting activity-focused twice leaves the same state after the first set.
- Setting transcript-focused twice leaves the same state after the first set.
- Existing prompt text, cursor, focus, selected activity, expansion set, transcript/detail scroll, running prompt, and modal fields are not modified by layout-mode setters.

**Guardrails**
- Do not derive or implement `Serialize`/`Deserialize` for this state as part of the feature.
- Do not thread this field into session, provider, or tool data structures.

**Verification**
- Add focused unit tests in `src/tui/state.rs` or existing TUI test module verifying default mode, idempotence, and preservation of representative state fields.

### Task 2: Make body layout mode-aware

**What**
- Update `src/tui/layout.rs::layout_for` to choose horizontal body constraints from `state.layout_mode`.
- Keep transcript-focused constraints as `[Constraint::Percentage(60), Constraint::Percentage(40)]`.
- Use activity-focused constraints such as `[Constraint::Percentage(40), Constraint::Percentage(60)]`.
- Keep the existing vertical root layout and activity tree/detail split unchanged.

**References**
- `src/tui/layout.rs` (`layout_for` fixed body split)
- `src/tui/render.rs` tests around geometry, especially `render_places_activity_tree_above_detail_with_wider_transcript`
- PRD-0037 acceptance criteria for majority widths and narrow terminal stability

**Acceptance Criteria**
- Transcript-focused layout gives `layout.transcript.width > layout.activity_tree.width` at a representative size such as `100x30`.
- Activity-focused layout gives `layout.activity_tree.width > layout.transcript.width` and `layout.detail.width == layout.activity_tree.width` at the same size.
- Activity tree remains above detail in both modes.
- Rendering does not panic on existing small-terminal test sizes.

**Guardrails**
- Do not mutate state from render/layout functions.
- Do not change the prompt/status/header/help/modal rectangles except as a consequence of existing body-width split.

**Verification**
- Add or update tests in `src/tui/render.rs` or a `src/tui/layout.rs` test module to assert geometry for both modes.
- Update the existing `render_places_activity_tree_above_detail_with_wider_transcript` expectation to explicitly cover transcript-focused default rather than assuming only one layout.

### Task 3: Add keybinding actions and routing

**What**
- Add two `TuiAction` variants in `src/tui/keybindings.rs`, e.g. `FocusActivityLayout` and `FocusTranscriptLayout`.
- Add primary `Ctrl-Shift-Right` and `Ctrl-Shift-Left` bindings, plus secondary `Alt-Right` and `Alt-Left` aliases in `DEFAULT_KEYBINDINGS` as `KeyContext::Global` so they work from prompt and activity focus.
- In `src/tui/input.rs::apply_action`, map these actions to the layout-mode setters without changing focus, prompt state, activity selection, scrolling, running prompt state, or autocomplete state.
- Preserve active modal precedence: current modal branches return before `action_for_key`, so unrelated layout shortcuts should remain ignored while modals are active unless deliberately handled later.

**References**
- `src/tui/keybindings.rs` (`TuiAction`, `DEFAULT_KEYBINDINGS`, `action_for_key`, `help_text`)
- `src/tui/input.rs` (`handle_key_inner`, `apply_action`, existing Alt-Up/Alt-Down routing tests)
- PRD-0037 acceptance criteria for Ctrl-Shift-Left/Ctrl-Shift-Right plus retained Alt aliases, no duplicate keybindings, and preserving plain Left/Right behavior

**Acceptance Criteria**
- `Ctrl-Shift-Right` maps to the activity-focused layout action in both prompt and activity context.
- `Ctrl-Shift-Left` maps to the transcript-focused/default layout action in both prompt and activity context.
- `Alt-Right` and `Alt-Left` remain secondary aliases for the same actions.
- Existing plain `Left`/`Right` prompt cursor movement and activity collapse/expand tests continue to pass.
- Existing `Alt-Up`/`Alt-Down` prompt/activity scroll behavior remains unchanged.
- `keybindings_have_no_duplicate_keys_in_same_context` continues to pass.

**Guardrails**
- Do not overload plain arrow keys.
- Do not make `Ctrl-Shift-Left` or `Alt-Left` close activity focus, collapse nodes, alter prompt text, or dismiss autocomplete unless existing modal/autocomplete precedence requires ignoring it.
- Do not create duplicate bindings in the same context.

**Verification**
- Add keybinding tests near `alt_up_down_keybindings_are_context_specific` asserting `Ctrl-Shift-Left`/`Ctrl-Shift-Right` behavior and retained `Alt-Left`/`Alt-Right` alias behavior in prompt and activity contexts.
- Add input tests asserting shortcut presses mutate only layout mode and return `InputAction::None`.

### Task 4: Update discoverability text

**What**
- Update `src/tui/keybindings.rs::help_text` summary copy and binding descriptions to include `Ctrl-Shift-Right` for activity-focused layout and `Ctrl-Shift-Left` for transcript-focused/default layout, with `Alt-Right`/`Alt-Left` noted as aliases.
- Update the README Mission Control `Useful controls` table with the new shortcuts.

**References**
- `src/tui/keybindings.rs::help_text`
- `README.md` Mission Control TUI section
- PRD-0037 acceptance criterion for help text or equivalent discoverability

**Acceptance Criteria**
- F1 help includes both layout shortcuts with clear labels/descriptions.
- README documents both shortcuts under Mission Control controls.
- No command examples refer to an in-repo `mc` binary; use `magi-code` where needed.

**Guardrails**
- Keep documentation terse and avoid implying configurable or persistent layout preferences.

**Verification**
- Existing render/help tests should still pass.
- If practical, add an assertion to an existing help-text test or render help test that the rendered help contains `Ctrl-Shift-Right`, `Ctrl-Shift-Left`, and the Alt alias note.

### Task 5: Regression and display-only verification

**What**
- Run the smallest relevant automated checks after implementation.
- Manually smoke the TUI in a real terminal because terminal delivery of modified arrow keys can vary by emulator.
- Inspect that layout mode is not referenced outside TUI display/input/layout modules except tests and README.

**References**
- `src/tui/`
- `README.md`
- `docs/prd/0037-mission-control-tui-layout-shortcuts.md`

**Acceptance Criteria**
- Automated tests cover layout geometry, keybinding routing, reducer/input state preservation, and duplicate-key prevention.
- Manual TTY smoke confirms `magi-code --tui` receives `Ctrl-Shift-Right` and `Ctrl-Shift-Left` in the target terminal and visually resizes columns.
- `rg "layout_mode|TuiLayoutMode|LayoutMode"` shows only TUI/display/test/docs references, not session/provider/tool payload paths.

**Guardrails**
- Do not broaden test topology unless existing module tests cannot cover the behavior.
- Do not add credentials/network-dependent checks.

**Verification Commands**

```bash
cargo fmt --check
cargo test tui::input::tests::keybindings_have_no_duplicate_keys_in_same_context
cargo test tui::input::tests::alt_up_down_keybindings_are_context_specific
cargo test tui::input::tests::left_and_right_collapse_and_expand_selected_activity
cargo test tui::input::tests::prompt_arrows_move_cursor_not_activity_selection_when_prompt_focused
cargo test tui::render::tests::render_places_activity_tree_above_detail_with_wider_transcript
cargo test
cargo clippy -- -D warnings
rg "layout_mode|TuiLayoutMode|LayoutMode" src README.md
```

Manual TTY smoke:

```bash
cargo run --bin magi-code -- --tui
```

Then verify:
- Startup is transcript-focused.
- `Ctrl-Shift-Right` makes the activity tree/detail column the majority width.
- Repeated `Ctrl-Shift-Right` does not drift sizes.
- `Ctrl-Shift-Left` restores transcript-focused layout.
- Repeated `Ctrl-Shift-Left` does not drift sizes.
- Prompt draft, cursor, focus, activity selection, expansion, transcript/detail scroll, running/cancel state, and visible modal state are preserved or modal-specific key handling intentionally ignores the shortcut.

## Risks and Mitigations

- **Terminal delivery variance for modified arrow keys:** automate behavior at the crossterm `KeyEvent` level and require manual real-TTY smoke before completing PRD-0037.
- **Modal precedence ambiguity:** keep current modal-first input handling and document/verify that layout shortcuts affect the normal TUI surface, not active modal internals.
- **Accidental state persistence:** keep layout mode only in `MissionControlState` and search for references before finalizing.
- **Width-sensitive rendering regressions:** assert representative geometry and rely on existing TestBackend small-terminal render coverage.

## Open Questions

- Should activity-focused mode be indicated persistently in status/help text beyond the help shortcut listing? Not required for v1 unless user testing shows confusion.
- Should layout shortcuts work while modal/help overlays are active? Current safest plan preserves modal precedence; help overlay is not modal-blocking in input today, while picker/login/system modals are.
