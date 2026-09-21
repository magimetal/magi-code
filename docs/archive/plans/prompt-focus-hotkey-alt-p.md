# Implementation Plan: Mission Control Prompt Focus Hotkey Alt-P

## Scope and Grounding

Observed:
- Crate is Rust 2024 with `ratatui = 0.30` and `crossterm = 0.29` in `Cargo.toml`.
- Prompt focus binding lives in `src/tui/input/keybindings.rs` as `KeyCode::Char('p')` + `KeyModifiers::CONTROL`, label `Ctrl-P`.
- Help text and tests in `src/tui/input/keybindings.rs` hard-code `[Ctrl-P] Prompt`.
- Prompt pane title renders `[Ctrl-P]` in `src/tui/render/prompt.rs`; render tests in `src/tui/render/mod.rs` assert it.
- User docs list `Ctrl-P` in `docs/features/mission-control-tui.md`.
- Historical release docs mention `Ctrl-P`; keep those historical entries unchanged unless release owner asks.

Goal: replace Mission Control Prompt focus shortcut from `Ctrl-P` to `Alt-P`, preserving `Esc` prompt-focus alias and existing prompt-focus behavior.

Out of scope:
- No new focus model, no pane rewrite, no input-loop refactor.
- No new keybinding config system.
- No PRD/ADR/RFC.

## Documentation / Governance Decision

- PRD: skipped. Narrow hotkey adjustment to existing Mission Control behavior; no new product domain or ambiguous scope.
- ADR: skipped. No architecture or persistence/config/interface boundary change.
- RFC: skipped. Single obvious implementation path; no unresolved design tradeoff.
- User docs: update feature doc and changelog only where current user-facing shortcut is documented.

## Task 1 — Replace global prompt-focus keybinding

What:
- In `src/tui/input/keybindings.rs`, change `TuiAction::FocusPrompt` binding from `KeyModifiers::CONTROL` to `KeyModifiers::ALT` for `KeyCode::Char('p')`.
- Change binding label from `Ctrl-P` to `Alt-P`.
- Keep existing `Esc` binding unchanged.

Where:
- `src/tui/input/keybindings.rs`, `DEFAULT_KEYBINDINGS` prompt-focus entry.

Why:
- Aligns Prompt focus with existing pane focus shortcuts (`Alt-1`, `Alt-2`) and user request.

Acceptance criteria:
- `Alt-P` from any non-prompt pane returns `Some(TuiAction::FocusPrompt)`.
- `Esc` still returns `Some(TuiAction::FocusPrompt)` and closes help through existing action handling.
- `Ctrl-P` no longer appears as active Prompt focus shortcut.

Guardrails:
- Do not add `Ctrl-P` compatibility alias unless user explicitly asks.
- Do not change `Ctrl-T`, `Alt-1`, `Alt-2`, layout, autocomplete, or prompt editing bindings.

Verification:
- Update and run `cargo test tui::input::keybindings::tests::prompt_focus_keybindings_match_reachable_focus_panes`.

## Task 2 — Update keybinding help text and keybinding tests

What:
- Change help line from `[Ctrl-P] Prompt` to `[Alt-P] Prompt`.
- Change expected labels in `help_text_brackets_visible_key_labels` from `[Ctrl-P]` to `[Alt-P]`.
- Add/keep assertion that stale `[Ctrl-P] Prompt` does not appear if test style allows.

Where:
- `src/tui/input/keybindings.rs`, `help_text()` and tests.

Why:
- Help overlay is user-visible contract; stale shortcut would teach wrong key.

Acceptance criteria:
- Help overlay includes `[Alt-P] Prompt`.
- Help overlay no longer advertises `[Ctrl-P] Prompt`.
- Existing visible key label coverage still passes.

Guardrails:
- Do not regenerate or restructure whole help overlay.
- Do not touch unrelated help sections except necessary shortcut text.

Verification:
- `cargo test tui::input::keybindings::tests::help_text_brackets_visible_key_labels`
- Optionally `cargo test tui::input::keybindings`

## Task 3 — Update prompt pane title and render assertions

What:
- Change prompt title hotkey span from `[Ctrl-P]` to `[Alt-P]`.
- Update render tests that assert prompt title text.

Where:
- `src/tui/render/prompt.rs`, `prompt_agent_title()`.
- `src/tui/render/mod.rs` tests:
  - `render_pane_borders_use_rounded_corners_and_padded_titles`
  - `render_prompt_shows_agent_none_by_default`
  - `render_prompt_shows_selected_primary_agent_name`

Why:
- Prompt border title is persistent shortcut hint; must match actual binding.

Acceptance criteria:
- Prompt pane renders `Prompt [Alt-P] • [Shift-Tab] Agent: ...`.
- Tests no longer expect `Prompt [Ctrl-P]`.

Guardrails:
- Do not alter styles, borders, title layout, agent selection text, or Bash Mode logic.

Verification:
- `cargo test tui::render::tests::render_pane_borders_use_rounded_corners_and_padded_titles`
- `cargo test tui::render::tests::render_prompt_shows_agent_none_by_default`
- `cargo test tui::render::tests::render_prompt_shows_selected_primary_agent_name`
- Optionally `cargo test tui::render::tests::render_prompt_agent_label_uses_muted_non_bold_style` if nearby title styling changed.

## Task 4 — Update user docs and changelog

What:
- Update Mission Control controls table from `Ctrl-P` to `Alt-P`.
- Add `CHANGELOG.md` Unreleased `Changed` entry: Prompt focus shortcut changed from `Ctrl-P` to `Alt-P`; `Esc` remains prompt-focus alias.
- Leave historical `docs/release.md` and released `CHANGELOG` entries intact; they describe past releases.

Where:
- `docs/features/mission-control-tui.md`
- `CHANGELOG.md`

Why:
- User-facing docs and release notes must match current shortcut without rewriting history.

Acceptance criteria:
- Current feature docs list `Alt-P` for Prompt focus.
- Unreleased changelog records behavior change.
- Historical release text stays historically accurate.

Guardrails:
- Do not edit PRD/ADR/RFC docs.
- Do not change unrelated controls table rows.

Verification:
- `rg -n "Ctrl-P|Alt-P" src/tui docs/features CHANGELOG.md docs/release.md`
- Confirm only expected historical `Ctrl-P` references remain in released changelog/release notes, if any.

## Task 5 — Final verification sweep

What:
- Run focused tests, format check, and text search.

Where:
- Repository root.

Why:
- Proves binding, help text, prompt title, and docs all moved together.

Acceptance criteria:
- Focused keybinding tests pass.
- Focused render tests pass.
- `cargo fmt --check` passes.
- Search shows no stale current user-facing `Ctrl-P` prompt-focus references in `src/tui` or `docs/features`.

Guardrails:
- Do not run broad rewrites or accept snapshot changes unrelated to this shortcut.
- If broader `cargo test` fails outside touched scope, record failure and evidence instead of hiding it.

Verification commands:
```bash
cargo fmt --check
cargo test tui::input::keybindings
cargo test tui::render::tests::render_pane_borders_use_rounded_corners_and_padded_titles
cargo test tui::render::tests::render_prompt_shows_agent_none_by_default
cargo test tui::render::tests::render_prompt_shows_selected_primary_agent_name
rg -n "Ctrl-P|Alt-P" src/tui docs/features CHANGELOG.md docs/release.md
```
