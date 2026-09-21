# TUI Chrome Iteration + `/help` Plan

## Scope
Implement requested Mission Control chrome changes and add `/help` slash command that opens same help modal as F1. Keep Ratatui 0.30 / crossterm 0.29 patterns, blocking runtime, display-only TUI state, deterministic rendering.

## Ordered Tasks

### 1. Remove header row from layout
- What: Delete visible top header band from main layout; body starts at terminal row 0.
- References: `src/tui/layout.rs`, `src/tui/render/mod.rs`, `src/tui/render/header.rs`.
- Acceptance criteria: `layout_for(Rect::new(0,0,100,30), default)` has transcript/right column `y == 0`; prompt and footer still fit; no rendered header text above transcript.
- Guardrails: Do not remove `TuiPane::Header` unless all `pane_at`/tests prove no dead references; do not move provider/session semantics into render.
- Verification: Update layout/render tests that currently expect single header row; run `cargo test tui::layout --lib` or nearest available filter.

### 2. Convert transcript to borderless titled strip
- What: Replace rounded transcript border with a one-line title strip: `Transcript [Alt-1] - 📝Session: <session name>`, no side/bottom borders, content uses normal theme background.
- References: `src/tui/render/transcript.rs`, `src/tui/render/mod.rs`, `src/tui/state/mod.rs`.
- Acceptance criteria: rendered transcript contains title strip and session label; outer transcript pane chrome/perimeter renders no side/bottom border glyphs (`╭`, `╮`, `╰`, `╯`, `│`) from the removed pane border; transcript cards/content may still render their own glyphs; transcript text starts below title strip and still scrolls correctly.
- Guardrails: Keep context-usage and scroll labels visible if still required, likely right-aligned on same strip or bottom-free alternative; do not mutate `MissionControlState` from render; preserve transcript effect target math.
- Verification: Add/adjust `TestBackend` assertions for title and absence of pane-border glyphs only on the outer transcript chrome/perimeter. Do not assert absence of `╭`, `╮`, `╰`, `╯`, or `│` across transcript card/content cells. Include small terminal cases.

### 3. Fix borderless transcript geometry
- What: Introduce transcript-specific content-area helper or branch so title row consumes one row while content/effect hitboxes use remaining area without border assumptions.
- References: `src/tui/render/transcript.rs`, `src/tui/render/mod.rs`, `src/tui/layout.rs`.
- Acceptance criteria: `transcript_card_target_area_for_*` and `assistant_reveal_target_area` use same content rect as draw path; no underflow when transcript height is 0/1; scroll overflow uses visible content rows, not full pane height.
- Guardrails: Do not change activity/detail/prompt/help content-area behavior; no broad layout abstraction.
- Verification: Focused tests for 1-row, 2-row, normal transcript panes; existing TUI tests still pass.

### 4. Move running/status indicator into prompt lower-left border
- What: Stop drawing action/status title on transcript bottom-left; render same running/status/cancel text on prompt bottom-left border.
- References: `src/tui/render/transcript.rs`, `src/tui/render/prompt.rs`.
- Acceptance criteria: prompt bottom-left shows running status, `state.status`, and `[Alt-C] to cancel` when applicable; transcript bottom has no status title; prompt lower-right metadata remains provider/model/thinking.
- Guardrails: Keep status source read-only; do not alter worker/cancellation state; avoid conflicting bottom-left/right titles on narrow prompts.
- Verification: Add prompt render tests for idle status, running cancelable state, and no transcript bottom status.

### 5. Remove prompt submit hint
- What: Remove prompt top-right ` [Enter] Submit - [Shift-Enter] Newline ` title only.
- References: `src/tui/render/prompt.rs`, `src/tui/input/keybindings.rs` if help copy mentions submit behavior.
- Acceptance criteria: prompt still titled with agent controls; render contains no `Enter] Submit` hint in prompt chrome; key behavior unchanged.
- Guardrails: Do not remove actual Enter/Shift-Enter handling or help modal documentation unless obsolete.
- Verification: Update prompt/render test assertion for absence of hint.

### 6. Rewrite footer left and right text
- What: Footer left becomes `📂cwd: <cwd> - branch: <branch-name>`; omit session. Footer right becomes `MAGI-CODE vX.Y.Z` with no update, or `Update available! run \`--update\`` when `state.update_notice.is_some()`.
- References: `src/tui/render/header.rs`, `src/tui/state/mod.rs`, `src/tui/sessions/commands.rs`, `src/update_check.rs`.
- Acceptance criteria: default footer right equals package/current version; update footer right equals exact requested copy; footer left includes cwd and branch when present; no `Sess:` in footer.
- Guardrails: Preserve update toast behavior unless explicitly touched; do not change update-check networking or `--update` semantics.
- Verification: Replace existing header/status tests with footer tests for no-update, update-available, branch present, branch absent.

### 7. Add `/help` slash command opening help modal
- What: Register `help` built-in command; parse in TUI submit path; set `ui_state.show_help = true`, reset/keep help scroll intentionally, status optional concise message. Preserve F1 keybind.
- References: `src/commands/mod.rs`, `src/tui/input/submit_command.rs`, `src/tui/mod.rs`, `src/tui/input/autocomplete_sources.rs`, `src/tui/input/mod.rs`.
- Acceptance criteria: `/help` appears in command registry/autocomplete; `tui_submit_command("/help")` maps to help command; submitting `/help` opens same modal as F1 and does not start provider run; F1 behavior unchanged.
- Guardrails: Do not add second help modal; do not make `/help` require idle unless current modal policy demands it; keep classic shell behavior consistent with `CommandRegistry` if shared command dispatch exists.
- Verification: Add command registry test, submit-command test, and TUI app submit test that asserts `show_help == true` and no worker/event run started.

### 8. Update user docs
- What: Document `/help` slash command and preserve F1 help mention where TUI docs cover keybinds.
- References: `README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/mission-control-tui.md` if keybind table exists.
- Acceptance criteria: README slash-command table includes `/help`; docs do not claim footer right shows `[F1] help`; no mention of removed header row as shipped UI if present.
- Guardrails: User-visible slash command requires docs; keep wording minimal.
- Verification: `rg -n "\\[F1\\] help|/help|MAGI-CODE v|Update available" README.md docs/features` confirms docs align.

### 9. Remove dead code/imports and verify
- What: After implementation, remove unused imports/functions/fields created by header removal and transcript status move.
- References: all touched files above.
- Acceptance criteria: no unused imports; no dead helper left solely for removed header/status chrome; public exports unchanged unless proven used.
- Guardrails: Do not delete session footer fields unless all non-render call sites and tests show safe; fields may remain if used for transcript title/session updates.
- Verification: Run `cargo fmt --check`; `cargo test tui --lib` or smallest stable filters covering changed TUI modules; `cargo check` because command enum/docs path affects compile-wide matches.

## Geometry Risks
- Borderless transcript removes one-cell border inset. Effects, scroll math, and mouse hit-testing currently call `content_text_area_for_pane(TuiPane::Transcript, area)` which assumes borders. Draw path and target path must share one transcript-specific rect.
- Title strip consumes row 0. Heights 0/1 must not underflow; content should be empty at height 1, not panic.
- Prompt bottom-left status can collide with bottom-right metadata on narrow terminals. Prefer Ratatui title alignment behavior plus tests at narrow widths.
- Removing header row increases body height by one. Existing tests expecting transcript y=1 must change to y=0; modal overlay centering unaffected.

## Final Verification List
1. `cargo fmt --check`
2. `cargo test tui::layout --lib`
3. `cargo test tui::render --lib`
4. `cargo test tui::input --lib`
5. `cargo test commands --lib`
6. `cargo check`

## Assumptions
- `state.update_notice.is_some()` is sufficient for footer update state; exact tag/version remains toast-only.
- Transcript title should use `state.footer_session`, because current session title updates already maintain it.
- Header module may remain as footer/help renderer if renaming would expand scope too much.
