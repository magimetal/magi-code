# Fix Shift Key Prompt Input Plan

## Objective

Restore Mission Control prompt typing so Shift produces capital letters and shifted symbols again while preserving existing TUI shortcuts, autocomplete, paste handling, modal text entry, and terminal cleanup behavior.

## Review Gap Closure

- Modal scope is retained and covered by Task 4 with modal integration tests for shifted text and non-text modifier combinations.
- Negative tests for `SHIFT | ALT` and `SHIFT | CONTROL` printable key events are required in Task 2 and Task 4 so shortcuts stay higher priority than text insertion.
- Task 6 requires implementer to re-read modified files after edits and remove dead code before final verification.
- Task 8 defines exact real-TTY smoke reporting, including exact unavailable-environment wording.

## Evidence Snapshot

- **Observed:** Repo guidance read from `AGENTS.md`, `AGENTS_CUSTOM.MD`, `src/AGENTS.md`, `src/tui/AGENTS.md`, `src/cli/AGENTS.md`, and `docs/AGENTS.md`.
- **Observed:** Relevant skills loaded: `ratatui-rust-development`, `rust-dev`, plus Ratatui event-handling reference.
- **Observed:** `Cargo.toml` and `Cargo.lock` pin `crossterm = 0.29.0` and `ratatui = 0.30.0`.
- **Observed:** TUI event loop lives in `src/tui/mod.rs`; it reads `crossterm::event::Event::Key(key)` and passes each key to `src/tui/input.rs::handle_key_with_all_viewports`.
- **Observed:** Terminal setup in `src/tui/terminal.rs` enables `KeyboardEnhancementFlags::DISAMBIGUATE_ESCAPE_CODES | REPORT_ALL_KEYS_AS_ESCAPE_CODES`; tests say this supports standalone Alt detection.
- **Observed:** Prompt text insertion in `src/tui/input.rs` accepts `KeyCode::Char(ch)` only when modifiers are empty or exactly `KeyModifiers::SHIFT`, then inserts `ch` unchanged.
- **Observed:** Modal text entry in `src/tui/input_modal.rs` uses same raw `KeyCode::Char(ch)` + empty/Shift modifier pattern for custom provider setup and login fallback input.
- **Inferred:** With enhanced keyboard reporting, some terminals can deliver shifted printable keys as base character + `SHIFT` modifier. Current code then inserts the base character, making Shift appear ineffective for `a -> A` and `1 -> !`.
- **Unknown:** Exact terminal(s) affected and whether all affected terminals report base ASCII for shifted punctuation. Implementation should confirm with unit tests and at least one real-TTY smoke check when available.

## Root-Cause Hypothesis

Prompt input treats `KeyCode::Char(ch)` as already-normalized text. That assumption breaks when enhanced keyboard mode reports physical/base printable characters plus `KeyModifiers::SHIFT`. Result: Shift modifier is accepted but not applied before insertion.

Preferred fix: normalize printable TUI text input through one helper before insertion. Keep terminal enhancement flags unless investigation proves they are the direct regression and can be removed without losing standalone Alt behavior.

## Implementation Tasks

### 1. Reconfirm event path and scope before editing

- **What:** Re-read the input path and verify the bug belongs to Mission Control TUI prompt entry, not classic shell/print mode.
- **References:** `src/tui/mod.rs`, `src/tui/input.rs`, `src/tui/input_modal.rs`, `src/tui/keybindings.rs`, `src/tui/terminal.rs`, `src/cli/interactive.rs`.
- **Acceptance criteria:**
  - Implementation notes identify `src/tui/input.rs::handle_key_inner_at` as the prompt insertion decision point.
  - Classic interactive mode is classified as out of scope unless reproduced separately, because it uses line-editor/stdin paths rather than crossterm key events.
  - No production code changed before regression test is added.
- **Guardrails:**
  - Do not modify provider/session/agent runner behavior.
  - Do not remove enhanced keyboard flags as first move; they support existing standalone Alt tests.
  - Do not change terminal lifecycle ordering or raw-mode cleanup.
- **Verification:**
  - `rg -n 'KeyCode::Char|KeyModifiers::SHIFT|REPORT_ALL_KEYS_AS_ESCAPE_CODES|handle_key_with_all_viewports' src/tui src/cli`

### 2. Add failing regression tests for shifted printable prompt input and non-text modifier combinations

- **What:** Add focused unit coverage in `src/tui/input.rs` before the fix. Test the exact failure: shifted printable keys must insert shifted text, not base text, while Control/Alt combinations remain non-text input.
- **References:** `src/tui/input.rs` test module; existing helpers `key`, `modified_key`, `handle_key_with_viewport`, `MissionControlState`.
- **Acceptance criteria:**
  - New prompt-focused test starts with `focus_pane: TuiFocusPane::Prompt`.
  - `KeyEvent::new(KeyCode::Char('a'), KeyModifiers::SHIFT)` inserts `A`.
  - `KeyEvent::new(KeyCode::Char('z'), KeyModifiers::SHIFT)` inserts `Z`.
  - Shifted number/punctuation examples insert shifted symbols, at minimum `1 -> !`, `/ -> ?`, `- -> _`, and `= -> +`.
  - Already-shifted chars from terminals that report text directly do not double-transform: `A` remains `A`, `!` remains `!`.
  - Non-ASCII printable chars stay as delivered; no ASCII keyboard mapping applied to `é`, emoji, or other Unicode input.
  - `KeyEvent::new(KeyCode::Char('a'), KeyModifiers::SHIFT | KeyModifiers::ALT)` does not insert text into prompt.
  - `KeyEvent::new(KeyCode::Char('a'), KeyModifiers::SHIFT | KeyModifiers::CONTROL)` does not insert text into prompt.
  - Existing tests for Shift-Enter, Shift-Tab, Ctrl-C, Alt shortcuts, autocomplete accept, and prompt cursor movement remain intact.
- **Guardrails:**
  - Do not add ignored tests or weaken existing assertions.
  - Do not add tests requiring real TTY for unit coverage.
  - Do not loosen `KeyEventKind::Release` filtering.
  - Do not make `SHIFT | ALT` or `SHIFT | CONTROL` printable keys fall through to text insertion.
- **Verification:**
  - Run targeted test before fixing and confirm failure for expected inserted-text mismatch: `cargo test tui::input::tests::shifted_printable_prompt_characters_insert_shifted_text`
  - Run negative modifier test after adding it and confirm pre-fix behavior either already passes or fails for expected text-insertion mismatch: `cargo test tui::input::tests::shift_alt_and_shift_control_printable_keys_do_not_insert_prompt_text`

### 3. Add small printable-key normalization helper

- **What:** Implement a narrow helper for text-entry code, then use it instead of inserting raw `ch`.
- **References:** `src/tui/input.rs`, `src/tui/input_modal.rs`.
- **Acceptance criteria:**
  - Helper accepts `KeyCode::Char(ch)` with no modifiers and returns `ch` unchanged.
  - Helper accepts `KeyCode::Char(ch)` with exactly `KeyModifiers::SHIFT` and returns a shifted printable char.
  - ASCII letters map lowercase to uppercase when Shift is present.
  - ASCII US-keyboard base punctuation maps when terminal reports base chars: `` `~ 1! 2@ 3# 4$ 5% 6^ 7& 8* 9( 0) -_ =+ [{ ]} \\| ;: '\" ,< .> /? ``.
  - Already-shifted ASCII (`A`, `!`, `?`, etc.) returns unchanged.
  - Non-ASCII returns unchanged.
  - Modified printable keys with Control, Alt, Super, Hyper, or Meta remain non-text input so existing shortcuts keep priority.
- **Guardrails:**
  - Keep helper private or `pub(super)` only if `input_modal.rs` needs it; no public crate export.
  - Do not introduce dependencies.
  - Do not turn render code into state mutation; this is input-only.
  - Do not broaden modifier acceptance beyond current behavior without test evidence.
- **Verification:**
  - Targeted unit tests from Task 2 pass after implementation.
  - Existing `keybindings_have_no_duplicate_keys_in_same_context` still passes.

### 4. Apply helper to prompt insertion and text-entry modals with integration coverage

- **What:** Replace raw `KeyCode::Char(ch)` branches with the helper in prompt insertion and matching modal input code, then add coverage proving modal text entry uses same semantics.
- **References:** `src/tui/input.rs::handle_key_inner_at`, `src/tui/input_modal.rs::handle_custom_provider_setup_key`, `src/tui/input_modal.rs::handle_active_login_key`.
- **Acceptance criteria:**
  - Prompt focused typing inserts shifted letters/symbols through the helper.
  - Custom provider setup text entry inserts shifted letters/symbols through the helper.
  - Active-login fallback text entry inserts shifted letters/symbols through the helper.
  - Modal tests cover at least `SHIFT + a -> A` and `SHIFT + 1 -> !` for one custom-provider input field and one active-login fallback field.
  - Modal tests cover `SHIFT | ALT` and `SHIFT | CONTROL` printable key events as non-text input for those same modal paths.
  - Autocomplete refresh still runs after prompt text insertion only.
  - Modal text entry still returns `InputAction::None` after staging input.
- **Guardrails:**
  - Do not change picker navigation, system prompt modal scrolling, login/model/session selection, or logout confirmation key handling.
  - Do not make text input consume Alt/Ctrl shortcuts.
  - Remove any duplicated/dead raw Shift matching if helper makes it unused.
- **Verification:**
  - Add or adjust modal unit tests that exercise `handle_custom_provider_setup_key` and `handle_active_login_key` through existing public/test-visible entry points.
  - `cargo test tui::input::tests::active_login_plain_characters_still_stage_manual_fallback`
  - New modal shifted-text test command, using actual test name after implementation: `cargo test tui::input::tests::<modal_shifted_text_test_name>`
  - New modal negative-modifier test command, using actual test name after implementation: `cargo test tui::input::tests::<modal_shift_alt_control_non_text_test_name>`

### 5. Verify shortcut and terminal-enhancement regressions

- **What:** Keep existing enhanced-keyboard behavior and prove shortcuts still work.
- **References:** `src/tui/keybindings.rs`, `src/tui/terminal.rs`, `src/tui/input.rs`.
- **Acceptance criteria:**
  - Shift-Enter still inserts newline.
  - Shift-Tab still cycles primary agent selection.
  - Ctrl-Shift-Left/Right still switch layouts.
  - Alt shortcuts still navigate/focus/scroll and do not insert text.
  - Terminal guard still pushes and pops enhancement flags exactly once on supported platforms.
- **Guardrails:**
  - Do not delete `REPORT_ALL_KEYS_AS_ESCAPE_CODES` unless targeted tests and manual evidence show helper cannot fix the regression.
  - If flags must change, update `src/tui/terminal.rs` tests to prove standalone Alt remains supported or explicitly document lost behavior.
- **Verification:**
  - `cargo test tui::input::tests::shift_enter_inserts_newline_at_cursor_and_plain_enter_submits_multiline_prompt`
  - `cargo test tui::input::tests::shifted_enter_with_extra_modifier_bits_inserts_newline_without_submitting`
  - `cargo test tui::input::tests::ctrl_shift_left_right_keybindings_are_global_layout_shortcuts`
  - `cargo test tui::input::tests::double_alt_accepts_crossterm_standalone_left_and_right_alt_modifier_keys`
  - `cargo test tui::terminal::tests::enhanced_keyboard_flags_request_all_keys_as_escape_codes_for_standalone_alt`

### 6. Re-read modified files and remove dead code before broad verification

- **What:** Re-read source and test edits after implementation, then remove unused imports, unused helper exports, duplicated branches, or dead Shift handling before running broad checks.
- **References:** `src/tui/input.rs`, `src/tui/input_modal.rs`, any touched test modules.
- **Acceptance criteria:**
  - Implementer re-reads every modified file after edits.
  - Helper visibility is still the narrowest working visibility.
  - No unused imports, unused functions, unused exports, or duplicated raw Shift insertion branches remain.
  - Prompt and modal call sites use the same printable-key helper instead of divergent copies.
- **Guardrails:**
  - Do not perform unrelated cleanup outside touched files.
  - Do not broaden public API only to satisfy tests.
  - Do not hide dead code with `#[allow(dead_code)]`.
- **Verification:**
  - Include implementation-summary note: `Re-read modified files: src/tui/input.rs, src/tui/input_modal.rs` plus any additional touched files.
  - `rg -n 'KeyModifiers::SHIFT|printable|insert_char|stage|push' src/tui/input.rs src/tui/input_modal.rs`

### 7. Run full relevant Rust verification

- **What:** Run focused checks first, then project checks because TUI input is central user-facing behavior.
- **References:** `src/tui/input.rs`, `src/tui/input_modal.rs`, `src/tui/keybindings.rs`, `src/tui/terminal.rs`, `Cargo.toml`.
- **Acceptance criteria:**
  - New regression test fails before fix and passes after fix.
  - Negative tests for `SHIFT | ALT` and `SHIFT | CONTROL` pass after fix.
  - Modal integration tests pass after fix.
  - `cargo fmt --check` passes.
  - `cargo check` passes.
  - `cargo test` passes, or any failure is unrelated and documented with exact output.
  - No unused imports/functions remain after helper extraction.
- **Guardrails:**
  - Do not suppress warnings or weaken tests.
  - Do not run destructive commands.
  - Do not add broad refactors to chase unrelated warnings.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`

### 8. Manual real-TTY smoke check

- **What:** Validate behavior in a real terminal when available because Shift handling depends on terminal protocol reporting.
- **References:** `src/tui/mod.rs`, `src/tui/terminal.rs`, `src/tui/input.rs`.
- **Acceptance criteria:**
  - Launch Mission Control with `cargo run --bin magi-code -- --tui` in a real terminal if available.
  - In prompt, type: `az AZ 19 !? _+ {} [] () " : ; / ?`.
  - Confirm displayed prompt contains capital letters and shifted symbols as typed.
  - Confirm Shift-Enter inserts newline and Enter submits or exits according to existing behavior.
  - Confirm Alt-1/Alt-2/Alt-3 and double-Alt focus behavior still work where terminal supports them.
  - If a real TTY is unavailable, implementation summary must include exactly: `Real-TTY smoke: NOT RUN — unavailable in this execution environment.`
- **Guardrails:**
  - Do not require provider auth to validate typing; avoid submitting a live prompt if auth is unavailable.
  - Exit with `/quit` or existing TUI exit shortcut.
  - Do not record secrets or terminal escape output in logs/docs.
- **Verification:**
  - If run, implementation summary includes terminal app/name if known, command run, typed sample, observed result.
  - If unavailable, implementation summary includes exactly: `Real-TTY smoke: NOT RUN — unavailable in this execution environment.`

## Risks / Unknowns

- **Unknown:** Non-US keyboard layouts may not match ASCII fallback punctuation. Helper should only map common ASCII base chars when terminal reports those base chars; actual Unicode text from terminal must pass through unchanged.
- **Unknown:** Some terminals may report shifted chars directly (`A`, `!`) and some may report base chars + `SHIFT` (`a`, `1`). Tests must cover both.
- **Unknown:** Real-TTY validation may be unavailable in headless CI or agent execution environments. If unavailable, report the exact required summary line from Task 8.
- **Inferred:** Removing `REPORT_ALL_KEYS_AS_ESCAPE_CODES` could restore terminal-native text but break standalone Alt detection. Treat as fallback, not first-line fix.
- **Observed:** `input_modal.rs` duplicates prompt printable-char logic. Reusing one helper reduces dead/duplicated Shift handling.

## Completion Checklist

- Regression test added and shown failing before fix.
- Prompt input inserts shifted letters and symbols after fix.
- Modal text entry uses same shifted printable semantics and has integration test coverage.
- `SHIFT | ALT` and `SHIFT | CONTROL` printable key events remain non-text input in prompt and modal paths.
- Existing shortcuts and modal behavior preserved.
- Modified files re-read after edits, with dead imports/exports/branches removed.
- No unused imports, unused helper exports, or dead branches remain.
- `cargo fmt --check`, `cargo check`, and `cargo test` run with results recorded.
- Real-TTY smoke check recorded, or exact unavailable line recorded: `Real-TTY smoke: NOT RUN — unavailable in this execution environment.`
