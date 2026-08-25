# PRD-0079: Full Runtime Theming, Custom Themes, and Reduced Motion

- **Status:** Active
- **Date:** 2026-08-24
- **Author:** Magi Metal
- **Related:** [PRD-0009](0009-mission-control-tui-matrix-theme.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md), [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md), [ADR-0059](../adr/0059-app-owned-runtime-theming-with-opaline.md)
- **Supersedes:** None

## Problem Statement

Mission Control currently has a static Matrix-green palette, while the rich human output path and syntax renderer still contain fixed styling decisions. Users cannot choose a coherent appearance, use a standard terminal theme, or provide a bounded local custom theme. Color depth also varies between truecolor terminals, ANSI-256 terminals, ANSI-16 terminals, and no-color environments, but the current presentation contract does not model those cases as one system.

This feature makes theming a runtime presentation concern shared by Mission Control and every existing classic/rich colored human output. It adds a global theme preference, temporary CLI selection, searchable live preview, bounded `$MC_HOME/themes` discovery, terminal-depth adaptation, and a reduced-motion preference. Plain and machine output remain unstyled. The runtime must keep theme state out of sessions, provider payloads, and execution state.

The feature also closes the architecture gap identified by [PRD-0009](0009-mission-control-tui-matrix-theme.md): runtime theme loading requires an explicit architecture decision. [ADR-0059](../adr/0059-app-owned-runtime-theming-with-opaline.md) governs ownership, the pinned Opaline dependency, validation, and presentation policy.

## User Stories

- As a Mission Control user, I want to choose any supported built-in theme or a local custom theme so that the interface matches my terminal and preferences.
- As a user who works across local terminals, SSH, and tmux, I want the same theme to adapt without terminal queries or fragile capability negotiation.
- As a user who prefers a quick experiment, I want `--theme <id>` to select a theme for one startup without changing my global preference.
- As a keyboard-first user, I want `/theme` to preview themes live, save with Enter, and cancel with Esc without losing my exact previous theme.
- As a user sensitive to motion or color, I want a global reduced-motion setting and a useful no-color presentation that preserves structure and meaning.
- As a maintainer, I want one app-owned semantic theme snapshot used by TUI, rich output, and syntax rendering without leaking presentation state into sessions or providers.

## Scope

### In Scope

- Full runtime theming for:
  - every Mission Control surface, including the header, transcript, activity tree, selected activity detail, prompt, status/help area, overlays, autocomplete, and current tabs or panes;
  - every existing classic/rich colored human output surface, including section headings, status marks, diagnostics, thinking/tool output, and other existing rich SGR presentation;
  - shared Markdown, syntax, and diff presentation roles used by the TUI and rich human output.
- A semantic facade owned by `magi-code` and backed by Opaline pinned to `0.4.1`.
- An app-owned catalog that exposes all Opaline built-in themes and an app-owned embedded `matrix-green` default. Built-in IDs are reserved and stable.
- Bounded direct-child custom theme discovery from `$MC_HOME/themes/*.toml`:
  - custom IDs are `custom:<exact UTF-8 filename.toml>` and are case-sensitive;
  - only direct-child regular files are eligible;
  - links, non-UTF-8 names, non-regular files, oversized files, malformed files, and duplicate IDs are skipped individually;
  - each skip produces only a bounded, sanitized warning budget; one bad file does not prevent other themes from loading;
  - numeric byte, count, and warning limits are implementation constants, but must be bounded and tested.
- Global settings keys:
  - `appearance.theme` for the persisted theme ID;
  - `appearance.reduced_motion`, defaulting to `false`.
  No per-session or per-project theme preference is introduced.
- Theme selection and precedence:
  - explicit `--theme <id>` is resolved at startup, is temporary, and does not write settings;
  - an invalid explicit ID is a startup error;
  - without a CLI override, a valid saved theme is selected, otherwise the app-owned Matrix Green default is selected;
  - `/theme` provides searchable catalog navigation and live preview;
  - Enter requests a worker-backed durable save; Esc restores the exact theme that was active when the picker opened;
  - a save failure leaves the picker open with its preview and leaves the durable preference unchanged, so the user can retry or cancel;
  - a successful explicit picker save may replace the global preference even when the current run began with a temporary CLI override;
  - if a saved theme is missing or malformed, startup selects Matrix Green and emits a bounded warning without rewriting settings;
  - if a custom theme is deleted after it is loaded, its immutable snapshot remains usable during the current run until explicit rediscovery.
- Four presentation states:
  - truecolor;
  - ANSI-256;
  - ANSI-16;
  - no-color.
  Depth selection is query-free: `COLORTERM=truecolor` or `COLORTERM=24bit` selects truecolor; otherwise a `TERM` containing `256color` selects ANSI-256; otherwise ANSI-16. No terminal capability query is used.
- Preservation of the existing `--color`, saved `no_color`, and `NO_COLOR` contracts. `--color always` forces ANSI emission for the existing rich human output contract but still maps the selected theme to the detected depth; it does not force truecolor. Plain and machine output remain unstyled.
- Balanced semantic hierarchy. Themes retain their own identity; the renderer must not recolor every theme Magi green. Standard Opaline themes work without app extensions. Optional `magi.*` semantic overrides fill app-specific roles and derive from standard tokens when absent.
- Theme-owned Fast gradient colors with the existing app timing of `83 ms`. A new global reduced-motion preference controls only this color-only presentation behavior; reduced motion and no-color stop its timer and use a stable accent. This feature does not create a general effects engine.
- Immutable app-owned theme snapshots (`Arc` or equivalent), app-owned discovery/catalog logic, strict validation, and a presentation revision used to invalidate derived style/highlight caches. Theme selection and presentation state are local-only and never become provider, tool, session, or JSONL data.
- Syntax definitions kept separate from the active syntax style/theme. The current fixed `InspiredGitHub` RGB semantic bucketing is replaced by semantic roles that can be mapped through the selected theme.
- First-selected-theme resolution before terminal takeover. The selected theme must be available for the first interactive frame; loading the remainder of the catalog may be lazy or worker-backed and must not delay that frame.

### Out of Scope

- Per-project, per-session, provider-visible, or tool-visible theme preferences.
- Theme files outside direct `$MC_HOME/themes` children, recursive discovery, symlink following, file watching, network theme loading, includes, imports, executable theme content, or arbitrary paths supplied by a theme file.
- User-defined semantic code or a plugin system for themes.
- A general animation/effects engine, non-color animation, or a replacement for the static Ratatui architecture in [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md).
- Styling plain output, JSON/JSONL or other machine output, session records, provider requests, tool results, hook payloads, or copied raw content.
- Changing transcript content, provider behavior, tool behavior, session event semantics, layout behavior, or color-independent glyph/label choices.
- Terminal capability queries, terminal-specific escape negotiation, or forcing a higher color depth than the environment reports.

## Acceptance Criteria

### Catalog, ownership, and trust boundary

- [ ] Opaline is pinned to `0.4.1` behind an app-owned semantic facade; no Opaline global state, widgets, or discovery APIs own runtime state.
- [ ] The app-owned catalog exposes every Opaline built-in, the app-owned embedded Matrix Green theme under the reserved `matrix-green` ID, and eligible custom themes with stable, case-sensitive IDs.
- [ ] Custom discovery accepts only direct-child regular UTF-8-named `.toml` files under `$MC_HOME/themes`; links, non-regular files, non-UTF-8 names, oversized files, malformed files, and duplicate IDs are skipped independently with bounded sanitized warnings.
- [ ] Custom parsing is strict and bounded. A custom file cannot load paths, imports, network content, executable behavior, or values outside the accepted semantic schema. Exact numeric limits are implementation constants covered by tests.
- [ ] The selected theme is held as an immutable app-owned snapshot and can be used after its source file is removed. Catalog state, selection state, and presentation revision are local-only.

### Selection, persistence, and fallback

- [ ] Startup precedence is explicit CLI theme, then valid saved `appearance.theme`, then Matrix Green. `--theme <id>` is startup-only and an invalid explicit ID returns a bounded user-facing error.
- [ ] `/theme` searches the catalog, previews a candidate live, saves on Enter, and restores the exact pre-open theme on Esc.
- [ ] Theme persistence runs through the worker-backed settings path. A failed save keeps the picker open with the preview, does not change the durable preference, and permits retry; a successful picker save may replace the global preference.
- [ ] A missing, deleted, or malformed saved theme selects Matrix Green and emits a bounded warning without rewriting settings. A custom theme loaded for the current run remains usable until explicit rediscovery.
- [ ] `appearance.reduced_motion` is global, defaults to `false`, and is not written to sessions or provider payloads.

### Surfaces and semantic hierarchy

- [ ] The selected theme styles all Mission Control panes, cards, rows, overlays, prompt controls, status/help affordances, autocomplete, and current detail/tab content without changing layout or interaction behavior.
- [ ] The selected theme styles every existing classic/rich colored human output path, including headings, user/assistant/thinking/tool sections, status marks, diagnostics, metadata, and error presentation.
- [ ] Plain and machine output stays unstyled. No theme names, color values, ANSI escapes, Ratatui spans, or local display state enter JSONL, provider requests, tool results, hook payloads, or copied raw content.
- [ ] Standard Opaline themes preserve their identity. Missing app-specific roles derive from standard Opaline tokens; no fallback forces a non-Matrix theme into Magi green.
- [ ] The frozen `magi.*` role families cover current presentation needs: surfaces, text, borders, statuses/kinds, transcript sections, diffs, syntax roles, and the Fast gradient. Ordinary Opaline themes require none of these extensions.

### Color depth and terminal behavior

- [ ] Truecolor uses the selected semantic colors without quantization when `COLORTERM` is `truecolor` or `24bit`.
- [ ] ANSI-256 maps the selected semantic colors deterministically to the 256-color palette when `TERM` contains `256color` and truecolor is not selected.
- [ ] ANSI-16 maps the selected semantic roles deterministically to readable ANSI-16 colors when neither higher-depth environment signal is present.
- [ ] No-color emits no color styling while retaining glyphs, labels, structure, and semantic modifiers needed for readable human output.
- [ ] Detection is query-free and behaves the same under local terminals, SSH, and tmux; tests cover environment combinations and absence of both variables.
- [ ] Existing `--color`, saved `no_color`, and `NO_COLOR` behavior remains honored. Explicit `--color always` forces ANSI emission at the detected depth without upgrading that depth or styling machine output.

### Accessibility, syntax, and caches

- [ ] Fast gradient colors come from the selected theme and retain the current `83 ms` application timing. Reduced motion and no-color stop the color-only timer and use a stable accent; no general effects engine is introduced.
- [ ] Syntax definitions remain independent from the active syntax style/theme. Syntax scopes/tokens map to semantic roles rather than the current fixed `InspiredGitHub` RGB buckets, with readable fallback for unknown or unavailable syntax.
- [ ] Theme, depth, color policy, and reduced-motion changes advance or replace a presentation revision so cached styles, syntax spans, and derived display colors cannot remain stale.
- [ ] Switching themes while a run is active changes display presentation only and does not alter provider/tool execution, session replay, or persisted execution state.

### Documentation, tests, packaging, and manual verification

- [ ] User and maintainer documentation describes IDs, precedence, custom-file limits/trust boundary, settings keys, color-depth detection, no-color behavior, reduced motion, and picker failure/revert behavior; the PRD and ADR indexes link this scope.
- [ ] Automated tests cover catalog completeness, reserved/custom IDs, strict custom discovery and bounded warnings, malformed/missing saved-theme fallback without rewrite, CLI/picker precedence, live preview/save failure/Esc restore, immutable snapshots, presentation revisions, all four depth states, query-free environment detection, no-color structure, reduced-motion timer suppression, semantic syntax mapping, and local-only boundaries.
- [ ] Packaging tests or a clean packaged build prove Opaline `0.4.1` and the embedded Matrix Green default are present without packaging user-local custom themes or secrets.
- [ ] Manual checks cover a real local TTY, an SSH session, and a tmux session; each checks first-frame startup, theme selection/preview/save/cancel, truecolor/ANSI fallback where available, no-color, reduced motion, rich output, Mission Control, and terminal restoration. Plain/machine output is checked for absent styling.

## Technical Surface

- **Dependency and facade:** `Cargo.toml`/`Cargo.lock` pin Opaline `0.4.1`; an app-owned semantic facade normalizes standard and `magi.*` roles, depth mapping, and immutable snapshots.
- **Catalog and settings:** `src/config/` owns the global `appearance.theme` and `appearance.reduced_motion` settings path and worker-backed persistence; app code owns built-in/custom catalog discovery and bounded diagnostics.
- **Mission Control:** `src/tui/theme.rs` and `src/tui/` replace the static-only palette wiring with a presentation snapshot, picker preview state, revision-aware caches, and depth-aware styles while retaining the display-only architecture of [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md).
- **Classic/rich output:** `src/output/events.rs` and `src/output/renderers/rich.rs` replace boolean/fixed SGR styling with the same semantic presentation policy without styling plain or machine modes.
- **Markdown, syntax, and diff rendering:** `src/rendering/` consumes semantic roles and keeps syntax definitions separate from the active theme, extending [ADR-0009](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md).
- **Persistence boundary:** Theme names, custom paths, color values, revisions, picker state, and motion state remain outside JSONL sessions and provider/tool payloads.
- **Related ADRs:** [ADR-0059](../adr/0059-app-owned-runtime-theming-with-opaline.md) is the governing architecture decision; [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0009](../adr/0009-reusable-terminal-markdown-and-syntax-highlighting.md), and [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md) remain applicable.

## UX Notes

- The picker is a presentation preview, not an execution-state modal. Preview changes are immediate and local; only a successful Enter save changes the global durable preference. Esc restores the exact snapshot active before opening, including a temporary CLI-selected theme.
- The catalog should be searchable by display name and ID while preserving reserved ID spelling and case-sensitive custom IDs. Invalid candidates should be omitted with bounded diagnostics rather than making the picker unusable.
- Color depth changes color representation, not semantic hierarchy. A theme should still look like itself in truecolor, ANSI-256, and ANSI-16; no-color keeps status glyphs, labels, layout, and semantic modifiers.
- Reduced motion is an accessibility preference, not a visual theme. It disables the color-only Fast gradient timer and uses a stable accent while leaving content, timing-independent layout, and interaction unchanged.
- The interface should use balanced contrast and restrained emphasis. Bright colors, boldness, dimming, backgrounds, and status marks should support scanning rather than turn every theme into a neon Magi palette.
- Custom files are local configuration inputs, not plugins. A malformed or unsafe file is isolated, bounded in diagnostics, and never allowed to expand discovery outside the direct themes directory.

## Open Questions

No product-scope questions remain. Exact byte, file-count, warning-count, and palette-size limits are implementation constants; their values must be bounded, documented for maintainers, and covered by tests.

## Revision History

- 2026-08-24: Active PRD created for full runtime theming, Opaline ownership, custom themes, color depth, and reduced motion.
