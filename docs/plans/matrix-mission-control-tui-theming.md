# Matrix Mission Control TUI Theming Implementation Plan

## Objective

Implement a bounded, display-only Matrix-green theme for the existing ratatui Mission Control TUI, based on PRD-0009 and `/Users/magimetal/Dev/matrix-themes/pi/matrix-green.json`, without adding runtime theme loading, configuration, persistence, or layout/input behavior changes.

## Evidence Read

- `src/AGENTS.md`
- `src/tui/AGENTS.md`
- `docs/prd/0009-mission-control-tui-matrix-theme.md`
- `/Users/magimetal/Dev/matrix-themes/pi/matrix-green.json`
- `src/tui/render.rs`
- `src/tui/mod.rs`
- `src/tui/state.rs`
- `Cargo.toml`

Note: `AGENTS_CUSTOM.md` was requested but is not present at repo root; generated `AGENTS.md` files were used instead.

## Constraints

- Keep the theme static, built in, and internal to `src/tui`.
- Do not add JSON loading, theme selection UI, CLI flags, settings, environment variables, file watchers, persistence, or a general plugin/theme framework.
- Do not change provider behavior, session JSONL semantics, classic shell output, `--print`, autocomplete filtering/navigation/acceptance/dismissal, prompt submission, `/quit`, `/new`, or terminal restoration behavior.
- Do not add dependencies; ratatui already provides `Color::Rgb` and `Style`.
- Keep `MissionControlState` display-only and do not add persistent theme state.
- Avoid broad refactors; keep `render.rs` structure recognizable.

## Implementation Tasks

### Task 1 — Add the static Matrix-green theme module

**What**

Create `src/tui/theme.rs` with a small semantic theme API for renderer use. Define a single built-in Matrix-green theme using `ratatui::style::{Color, Modifier, Style}` and RGB values from PRD-0009/source theme.

Suggested shape:

- `pub(crate) struct MissionControlTheme` containing semantic `Color` fields or small role structs.
- `pub(crate) const MATRIX_GREEN: MissionControlTheme = ...` if all fields can be const.
- Helper methods for common styles, for example:
  - `block()` / `block_focused()` / `block_muted()`
  - `text()` / `muted()` / `dim()` / `accent()`
  - `selection()`
  - `status(ActivityStatus)`
  - `kind(&ActivityKind)`
  - `prompt()` / `status_line()` / `help()` / `autocomplete()`

**References**

- Add: `src/tui/theme.rs`
- Update module declaration: `src/tui/mod.rs`
- Source palette: `/Users/magimetal/Dev/matrix-themes/pi/matrix-green.json`
- PRD acceptance: `docs/prd/0009-mission-control-tui-matrix-theme.md`

**Acceptance criteria**

- The module exposes the semantic equivalents of all required PRD palette tokens:
  - `#001005`, `#001a0a`, `#00240d`, `#003d18`, `#2b7a3e`, `#60b875`, `#77c88a`, `#00d15f`, `#00ff66`, `#66ff99`, `#b8ffd0`, `#d9ffe5`, `#00260f`, `#001f0c`, `#061d22`, `#8fffd2`, `#d6ccff`.
- Raw RGB values are centralized in `theme.rs`, not scattered through `render.rs`.
- No new dependency is added to `Cargo.toml`.
- `MissionControlState` does not gain theme/config fields.

**Guardrails**

- Do not parse `/Users/magimetal/Dev/matrix-themes/pi/matrix-green.json` at runtime.
- Do not expose a public API outside the crate unless a call site requires it.
- Do not introduce `serde`, file IO, settings, or persistence for the theme.

**Verification**

- Add focused unit tests in `src/tui/theme.rs` or `src/tui/render.rs` confirming representative required tokens convert to expected `Color::Rgb` values.
- Later run:
  - `cargo fmt --check`
  - `cargo test tui`
  - `cargo check`

### Task 2 — Wire the theme into the TUI module boundary

**What**

Declare the new module in `src/tui/mod.rs` with `mod theme;`. Keep it private to the TUI layer unless tests require `pub(crate)` visibility.

**References**

- `src/tui/mod.rs`
- `src/tui/theme.rs`

**Acceptance criteria**

- `render.rs` can import the theme via `super::theme`.
- No non-TUI module imports the theme.
- No user-facing flags/configuration are introduced.

**Guardrails**

- Do not move app-loop, input, event, or state ownership.
- Do not make the TUI mandatory for shell, print, sessions, tools, or providers.

**Verification**

- Confirm `rg "theme|MATRIX_GREEN" src` shows usage only under `src/tui`.
- Covered by `cargo check`.

### Task 3 — Apply themed blocks, backgrounds, borders, and titles in `render.rs`

**What**

Update existing render functions to use semantic styles from `theme.rs` while preserving layout and text content unless styling requires constructing `Line`/`Span` values.

Apply theme to:

- `draw_header`
- `draw_transcript`
- `draw_tree`
- `draw_detail`
- `draw_prompt`
- status line in `draw`
- `draw_autocomplete`
- `draw_help`

Use dark panel/background colors for pane backgrounds, muted green for secondary borders, brighter green/neon/mint for active titles and affordances, and readable text/muted/dim styles for content.

**References**

- `src/tui/render.rs`
- `src/tui/theme.rs`
- PRD sections: Scope, Acceptance Criteria, UX Notes

**Acceptance criteria**

- Header, transcript, activity tree, selected activity detail, prompt, status line, help overlay, and slash-command autocomplete are visibly themed.
- Pane borders/titles use styled `Block`s instead of terminal defaults.
- Focus/important affordances use brighter accents; secondary affordances use muted/dim colors.
- Transcript and detail text remain readable and preserve current wrapping/scrolling behavior.
- Prompt metadata (`provider · model`), prompt cursor glyph, status line, and help text remain legible.

**Guardrails**

- Do not change `layout_for`, pane percentages, prompt height logic, autocomplete placement, or help rectangle sizing unless a style-only change proves impossible.
- Do not change output strings in ways that break existing behavior tests unless the test is strictly style-related and can be updated without changing user controls.
- Do not inject ANSI escape sequences into text content.

**Verification**

- Extend existing ratatui `TestBackend` tests in `src/tui/render.rs` to inspect buffer cell styles for representative panes/titles/content.
- Later run:
  - `cargo test tui::render`
  - `cargo test tui`

### Task 4 — Add status and kind color differentiation for activity rows

**What**

Replace the current all-or-reversed activity row style with composed spans so status marker, kind marker, label, hierarchy marker, and selected row can receive semantic styles independently.

Suggested mapping:

- Queued/pending: pending background or dim/muted green.
- Running: bright green/neon accent.
- Success: green neon or success foreground/background.
- Failed: lavender cool on error background.
- Canceled: muted/dim treatment distinct from failed.
- Tool: green bright/accent.
- Subagent batch: cyan mint or mint.
- Subagent task: green muted/mint.
- Assistant: green neon/mint.
- Diagnostic: lavender/cyan warning treatment.
- Selected row: explicit `selection` background with readable foreground, not reverse video alone.

**References**

- `src/tui/render.rs`: `draw_tree`, `status_mark`, `kind_mark`
- `src/tui/theme.rs`
- `src/tui/state.rs`: `ActivityNode` fields only for read-only style selection
- `crate::output::{ActivityStatus, ActivityKind}`

**Acceptance criteria**

- Existing symbols and hierarchy are retained.
- Queued, running, success, failed, and canceled rows are visually distinguishable.
- Tool, subagent batch, subagent task, assistant, and diagnostic kind markers are visually distinguishable where practical.
- Selected activity row remains obvious and readable without relying only on `Modifier::REVERSED`.
- Selected activity detail behavior is unchanged when selection moves/scrolls.

**Guardrails**

- Do not modify `ActivityStatus` or `ActivityKind` enums unless required by compiler errors.
- Do not change state reducer semantics, selection behavior, expansion behavior, or scroll behavior.
- Do not use `as any`-style suppressions; Rust compiler warnings/errors are evidence to handle directly.

**Verification**

- Add/extend tests that render representative activities covering each status and kind, then assert expected style foreground/background on marker/selected row cells.
- Preserve existing tests that assert activity scrolling and selected detail content.

### Task 5 — Theme autocomplete, prompt, status, and help affordances without behavior changes

**What**

Apply specific semantic styles to:

- Slash-command popup border/title.
- Candidate command names and descriptions.
- Selected autocomplete row using explicit selected background/foreground.
- Prompt input, prompt block/title, bottom-right provider/model metadata, cursor glyph.
- Status line text and control hints.
- Help overlay block/title/body.

**References**

- `src/tui/render.rs`: `draw_prompt`, `prompt_metadata_title`, `draw_autocomplete`, status line in `draw`, `draw_help`
- `src/tui/input.rs`: help text source; read-only reference only if needed
- `src/tui/state.rs`: autocomplete state fields; read-only reference only

**Acceptance criteria**

- Autocomplete candidate filtering, selected index handling, navigation, acceptance, and dismissal remain unchanged.
- Prompt text and cursor render in the same logical positions as before.
- Status and help text remain terse and truthful.
- Existing prompt cursor, autocomplete visibility, and small-terminal no-panic tests continue to pass.

**Guardrails**

- Do not move autocomplete calculation out of state/input.
- Do not alter key bindings, help semantics, or command execution authority.
- Do not style by embedding control codes into candidate names/descriptions/status strings.

**Verification**

- Extend existing render tests for autocomplete and prompt to inspect selected-row/prompt/title styles.
- Run `cargo test tui::render` and `cargo test tui`.

### Task 6 — Add targeted automated coverage for theme correctness and non-persistence boundary

**What**

Add smallest useful tests for theme/style behavior and boundaries.

Recommended tests:

1. Pure theme token test: verifies required Matrix token values map to expected `Color::Rgb` constants.
2. Render style test: header/transcript/prompt blocks have themed border/title/content style.
3. Activity style test: statuses/kinds and selected row use expected foreground/background roles.
4. Autocomplete style test: selected candidate row uses selection background; command name/description use distinct semantic styles.
5. Boundary test by inspection/unit assertion if practical: `MissionControlState` remains free of theme fields, and rendering styles are not part of transcript/detail text strings. Prefer simple tests over brittle structural checks.

**References**

- `src/tui/theme.rs`
- `src/tui/render.rs`
- Existing `#[cfg(test)] mod tests` in `src/tui/render.rs`
- `src/tui/state.rs`

**Acceptance criteria**

- Tests cover representative panes and interactive overlays named in PRD-0009.
- Tests avoid brittle full-screen snapshots; inspect specific cells/text locations and style fields.
- Existing behavior tests continue to pass.
- No session JSONL/provider tests need changes because theme is render-only.

**Guardrails**

- Do not create broad golden snapshots that fail for harmless layout text shifts.
- Do not add integration-test complexity unless unit tests cannot observe the style.
- Do not test private implementation by making unnecessary public exports.

**Verification**

- `cargo test tui::theme` if a separate theme test module exists.
- `cargo test tui::render`
- `cargo test tui`

### Task 7 — Run implementation verification and manual TTY check

**What**

After implementation, run formatting, targeted tests, broader Rust checks, and a manual terminal inspection.

**References**

- `Cargo.toml`
- `src/tui/**`
- TUI launch path documented in project CLI usage, if available

**Acceptance criteria**

- Rust format check passes.
- TUI-related tests pass.
- Full cargo check passes.
- Manual TTY verification confirms the theme is tasteful, readable, and usable during at least one active run with transcript, activities, details, prompt, status line, help overlay, and autocomplete popup visible.

**Guardrails**

- Do not skip failed verification; fix or report exact blocker output.
- Do not claim manual readability without actually launching the TUI in a real terminal.
- Do not run destructive commands, commit, branch, stash, or modify unrelated files.

**Verification commands**

```bash
cargo fmt --check
cargo test tui::theme
cargo test tui::render
cargo test tui
cargo check
```

If `cargo test tui::theme` has no matching tests because theme tests live under `tui::render`, record that and rely on `cargo test tui::render` plus `cargo test tui`.

Manual check:

- Launch Mission Control TUI in a real terminal.
- Start one run that produces assistant transcript and activity tree/detail content.
- Toggle help with `F1`.
- Type `/` or `/n` to show slash-command autocomplete.
- Confirm selection/focus/prompt/status colors are readable against the dark Matrix-green background.

## Acceptance Mapping

| PRD-0009 acceptance area | Planned coverage |
| --- | --- |
| Coherent Matrix-green theme across all TUI surfaces | Tasks 1, 3, 5 |
| Required source palette semantic tokens | Task 1, Task 6 token tests |
| Styled pane borders/titles and focused/secondary affordances | Task 3 render styling/tests |
| Transcript readability and scrolling | Task 3, preserve existing transcript tests |
| Activity status/kind differentiation | Task 4, Task 6 activity style tests |
| Selected activity row readability | Task 4 selected-background tests |
| Detail pane readability and content behavior preservation | Task 3, preserve selected-detail tests |
| Prompt/status/help readability | Task 5, existing plus new style tests |
| Autocomplete theming without behavior changes | Task 5, existing plus new style tests |
| No theme/style persistence/provider leakage | Constraints, Task 6 boundary check |
| Classic shell/print/non-TTY/input behavior not regressed | Guardrails; cargo check/test; no non-TUI changes |
| Automated tests | Tasks 1, 3, 4, 5, 6 |
| Manual TTY verification | Task 7 |

## Risks and Mitigations

- **Risk:** Style assertions against ratatui buffers can be brittle.  
  **Mitigation:** Assert specific known cells near found text, foreground/background roles, and semantic markers rather than full snapshots.

- **Risk:** Bright green overuse reduces readability.  
  **Mitigation:** Use neon/bright colors sparingly for active/focused/selected affordances; use mint/text/muted greens for body content.

- **Risk:** Selected row style could obscure status/kind colors.  
  **Mitigation:** Define selected variants or apply a selection background while preserving readable marker foregrounds.

- **Risk:** Theming work expands into a configurable framework.  
  **Mitigation:** Keep one static module, no dependencies, no runtime loading, no state fields.

## Open Questions for Implementation

- Treat failed as lavender on error background; treat canceled as dim/muted with no error background unless manual readability suggests otherwise.
- Prefer status line text-only with accent styling first; only add a subtle background if readability is poor.
- Keep transcript body mostly uniform for first pass, with optional muted/accent prefixes only if current transcript strings make that practical without parsing content deeply.
