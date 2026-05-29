# PRD-0009: Mission Control TUI Matrix Theme

- **Status:** Completed
- **Date:** 2026-05-16
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-for-assistant-and-tool-events.md), [PRD-0007](0007-mission-control-tui-slash-command-autocomplete.md), [PRD-0008](0008-mission-control-tui-new-command-execution.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control TUI is functional, but its visual treatment is still mostly the terminal default. The existing panes, transcript, activity tree, detail view, prompt, status line, help overlay, and autocomplete popup need a tasteful Matrix-inspired visual identity so the interface feels intentional while preserving readability during long coding-agent runs.

This PRD defines the first display-only theming pass for Mission Control TUI. It should apply a built-in Matrix-green semantic palette derived from `/Users/magimetal/Dev/matrix-themes/pi/matrix-green.json` without introducing user configuration, persistence, or a general theme-loading system.

## User Stories

- As a Mission Control TUI user, I want the interface to use a coherent Matrix-inspired green theme so that the TUI feels polished and visually purposeful.
- As a developer monitoring a live run, I want activity states and kinds to use distinct readable colors so that running, successful, failed, queued, and canceled work is easier to scan.
- As a keyboard-first user, I want prompt, help, autocomplete, selection, and status feedback to remain legible and predictable so that styling does not interfere with interaction.
- As a maintainer, I want the first theming pass to be display-only and statically defined so that it does not expand configuration, session persistence, or provider behavior.

## Scope

### In Scope

- Add a built-in semantic Mission Control theme based on the Matrix-green palette from `/Users/magimetal/Dev/matrix-themes/pi/matrix-green.json`.
- Apply theme colors to the existing ratatui Mission Control surfaces:
  - header;
  - transcript pane;
  - activity tree;
  - selected activity detail pane;
  - prompt pane;
  - status line;
  - help overlay;
  - slash-command autocomplete popup.
- Style pane borders, titles, selected rows, normal text, dim/muted text, prompt metadata, and status/help affordances consistently.
- Add distinct semantic styling for activity statuses: queued/pending, running, success, failed, and canceled.
- Add distinct semantic styling for activity kinds where useful: tool, subagent batch, subagent task, assistant, and diagnostic.
- Keep the theme implementation static and display-only for the first pass.
- Preserve current TUI layout, input behavior, session behavior, provider behavior, transcript content, activity state reduction, and autocomplete behavior.
- Add focused automated rendering/style coverage where practical using ratatui test backend or pure theme conversion tests.

### Out of Scope

- Loading themes from arbitrary JSON files at runtime.
- Adding theme selection UI, CLI flags, environment variables, settings files, or persistence.
- Serializing theme names, colors, styling spans, ANSI sequences, or TUI display state into JSONL sessions.
- Changing classic shell output, `--print` output, provider payloads, tool result content, or session event semantics.
- Redesigning the Mission Control layout, pane sizing, keyboard model, autocomplete behavior, or slash-command execution behavior.
- Adding new dependencies solely for theme loading or color parsing unless implementation proves existing ratatui APIs are insufficient.
- Implementing a broad plugin/theme framework. The hull does not need a gift shop yet.

## Acceptance Criteria

- [x] Mission Control TUI renders with a coherent Matrix-green built-in theme across header, transcript, activity tree, detail pane, prompt, status line, help overlay, and slash-command autocomplete popup.
- [x] The palette includes semantic equivalents of the source theme tokens: background `#001005`, panel `#001a0a`, alternate panel `#00240d`, selection `#003d18`, border `#2b7a3e`, dim green `#60b875`, muted green `#77c88a`, green `#00d15f`, bright green `#00ff66`, neon green `#66ff99`, mint `#b8ffd0`, text `#d9ffe5`, success background `#00260f`, pending background `#001f0c`, error background `#061d22`, cyan mint `#8fffd2`, and cool lavender `#d6ccff`.
- [x] Pane borders and titles are visibly styled, with the focused/important affordances using brighter accent colors and secondary affordances using muted/dim colors.
- [x] Transcript content remains readable, including user prompts, assistant deltas, empty-state text, and wrapped/scrolling content.
- [x] Activity tree rows retain existing symbols and hierarchy while adding readable status/kind color differentiation for queued, running, success, failed, canceled, tool, subagent batch, subagent task, assistant, and diagnostic nodes.
- [x] The selected activity row remains obvious without obscuring its status/kind/text in common terminal color settings.
- [x] Selected activity detail text, metadata, preview output, and truncation notices remain readable and do not introduce new redaction or content behavior.
- [x] Prompt text, cursor glyph, prompt border/title, provider/model metadata, status line, and help text remain legible and preserve existing controls.
- [x] Slash-command autocomplete renders themed popup border/title, candidate names, descriptions, and selected candidate state without changing candidate filtering, navigation, acceptance, or dismissal behavior.
- [x] No TUI-only styling data, ANSI escape sequences, theme names, colors, selection styling, or display-only theme state are written to JSONL session files or sent to providers.
- [x] Classic interactive shell, `--print`, non-TTY behavior, prompt submission, `/quit`, `/new`, autocomplete, scrolling, activity navigation, help overlay, and terminal restoration are not regressed.
- [x] Automated tests cover theme color conversion and/or representative ratatui rendering for themed panes, selected activity rows, status/kind styling, prompt/status/help, and autocomplete.
- [ ] Manual TTY verification confirms the theme is tasteful, readable, and usable in a real terminal, including at least one active run with transcript, activities, details, prompt, status line, help overlay, and autocomplete popup visible. Manual real-TTY visual validation was not run in the API environment; this caveat is preserved for the next interactive terminal pass.

## Technical Surface

- **TUI theme module (`src/tui/theme.rs`):** Add a static built-in Matrix-green semantic theme and helper functions for ratatui `Color`/`Style` construction. Keep it internal to the TUI layer.
- **TUI renderer (`src/tui/render/mod.rs`):** Apply theme styles to blocks, titles, text spans, selected rows, activity status/kind marks, prompt/status/help, and autocomplete rendering. Existing layout and rendering structure should remain recognizable.
- **TUI state (`src/tui/state/mod.rs`):** No persistence or business-state change expected. Only reference state fields needed to select display styles.
- **TUI input/app loop (`src/tui/input/mod.rs`, `src/tui/mod.rs`):** No behavior change expected; only update if a render call needs a theme reference or default theme construction.
- **Dependencies (`Cargo.toml`):** No new dependency expected. Ratatui already supports RGB colors through its styling APIs.
- **Documentation:** Update user-facing TUI documentation only if implementation changes visible help text or needs a brief note that Mission Control ships with a built-in Matrix theme.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not required unless implementation introduces runtime theme loading, persisted theme configuration, or a broader theming architecture.

## UX Notes

- The target mood is Matrix-inspired Mission Control: dark green panels, restrained neon accents, readable mint text, and purposeful contrast. Avoid novelty effects that reduce scan speed.
- Prefer semantic color roles over sprinkling raw hex values through the renderer.
- Use bright accents sparingly for active/focused/selected states; too much neon turns the cockpit into a fish tank.
- Error/failure styling may use the source palette's cool lavender/error background pairing rather than introducing red, preserving the palette while making failures distinct.
- Selected rows should remain readable under common terminal backgrounds and should not rely on reverse video alone if explicit foreground/background styling is available.
- The first pass should be static: one built-in theme, no theme picker, no config keys, no file watcher, no JSON loader.

## Open Questions

- Manual real-TTY visual validation remains the only preserved caveat because this API environment cannot exercise an interactive terminal.

## Post-Implementation Verification

- 2026-05-16 execution review verdict: PASS, with no required changes.
- Verified commands reported by implementation/review: `cargo fmt --check`; `cargo test tui::theme` (1 passed); `cargo test tui::render` (21 passed); `cargo test tui` (111 passed); `cargo check`.
- Delivered scope: static Matrix-green semantic theme in `src/tui/theme.rs`; private TUI theme module wiring in `src/tui/mod.rs`; semantic styling in `src/tui/render/mod.rs` for panes, header, transcript, activity tree, detail pane, prompt, status line, help overlay, autocomplete, and multiline prompt-safe styling/tests.
- Manual caveat: real-TTY visual validation was unavailable in the API environment and should be performed in the next interactive terminal pass.

## Revision History

- 2026-05-16: Completed after implementation and execution review PASS; delivered static Matrix-green semantic theming across Mission Control TUI surfaces with automated verification passing (`cargo fmt --check`, `cargo test tui::theme`, `cargo test tui::render`, `cargo test tui`, `cargo check`). Caveat preserved: manual real-TTY visual validation was not possible in the API environment.
- 2026-05-16: Marked Active after implementation plan review PASS; implementation scope committed
- 2026-05-16: Draft created
