# ADR-0059: App-Owned Runtime Theming with Opaline

- **Status:** Accepted
- **Date:** 2026-08-24
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0079](../prd/0079-full-runtime-theming-custom-themes-and-reduced-motion.md); [PRD-0009](../prd/0009-mission-control-tui-matrix-theme.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0009](0009-reusable-terminal-markdown-and-syntax-highlighting.md); [ADR-0040](0040-remove-tachyonfx-from-mission-control.md); [`src/tui/theme.rs`](../../src/tui/theme.rs); [`src/output/events.rs`](../../src/output/events.rs); [`src/output/renderers/rich.rs`](../../src/output/renderers/rich.rs); [`src/rendering/highlight.rs`](../../src/rendering/highlight.rs)
- **Supersedes:** None

## Context

[PRD-0009](../prd/0009-mission-control-tui-matrix-theme.md) delivered a static Matrix-green Mission Control palette and explicitly deferred runtime loading, selection, configuration, and persistence. The current implementation in [`src/tui/theme.rs`](../../src/tui/theme.rs) still owns a fixed palette and a fixed Fast gradient. The rich human output path uses a boolean [`RichStyle`](../../src/output/events.rs) and fixed SGR choices in [`src/output/renderers/rich.rs`](../../src/output/renderers/rich.rs). [`src/rendering/highlight.rs`](../../src/rendering/highlight.rs) initializes `InspiredGitHub` and buckets its RGB foreground values into display roles. Those choices cannot provide one coherent theme across Mission Control, rich human output, terminal color depths, custom themes, and syntax presentation.

This change crosses several ADR boundaries: it adds a runtime dependency and catalog, changes settings and persistence behavior, changes the presentation contract for both TUI and rich output, and introduces an accessibility preference. It must still preserve the display-only architecture in [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md), the reusable rendering boundary in [ADR-0009](0009-reusable-terminal-markdown-and-syntax-highlighting.md), and the static/no-effects constraint in [ADR-0040](0040-remove-tachyonfx-from-mission-control.md). ADR-0040 specifically requires a new ADR for any future motion setting; this record is that decision.

The runtime is blocking and synchronous. Theme loading and persistence must not introduce a second runtime, a global mutable color state, or a first-frame delay. Theme state is presentation state, not provider state, tool state, session history, or machine output.

## Decision Drivers

- Give Mission Control and existing rich human output one semantic theme contract.
- Pin and isolate the external theme dependency so ownership, validation, and cache lifetime remain explicit.
- Expose standard Opaline themes without forcing them into a Matrix/Magi palette.
- Allow useful local customization without arbitrary-path, recursive, symlink, executable, or network loading.
- Resolve the first selected theme before terminal takeover while allowing the rest of the catalog to load later.
- Adapt deterministically to truecolor, ANSI-256, ANSI-16, and no-color environments without terminal queries.
- Preserve existing `--color`, saved `no_color`, and `NO_COLOR` behavior, including explicit `--color always` semantics.
- Keep plain and machine output unstyled and keep all presentation state local to the process.
- Provide reduced motion without recreating TachyonFX or a general effects engine.
- Make syntax roles semantic and independent from a particular syntax color theme.

## Options Considered

### Option A: App-owned semantic facade over pinned Opaline

- Pros: Keeps the dependency behind a narrow contract; allows the app to own immutable snapshots, catalog/discovery, validation, IDs, fallback, color-depth mapping, revisioning, and local-only boundaries; exposes standard themes while supporting app-specific roles.
- Cons: Requires an adapter and explicit mapping from Opaline tokens to application roles; the app must maintain bounded custom-file and fallback policy as Opaline evolves.

### Option B: Use Opaline global state, widgets, and discovery directly

- Pros: Less adapter code and a direct path to library examples.
- Cons: Gives a library global ownership of app presentation state; couples widgets and discovery to runtime behavior; makes custom trust limits, picker previews, cache invalidation, startup ordering, and TUI/rich-output parity harder to control; risks leaking state across runs or tests.

### Option C: Keep a static app palette and add a second ad hoc custom parser

- Pros: Avoids an external runtime theme dependency and can preserve the current Matrix implementation initially.
- Cons: Duplicates built-in theme data and color conversion; cannot expose standard Opaline themes cleanly; encourages fixed RGB bucketing and surface-specific styling; creates two theme contracts and more long-term maintenance.

### Option D: Let arbitrary theme files or a plugin/effects framework provide presentation

- Pros: Maximum apparent flexibility and room for user-defined behavior.
- Cons: Violates the bounded local configuration requirement; introduces path traversal, symlink, resource, execution, and determinism risks; expands scope into a plugin or effects engine; is unnecessary for semantic color selection.

## Decision

Chosen: **An app-owned immutable semantic theme facade backed by Opaline `0.4.1`, with app-owned catalog/discovery and a bounded presentation policy.**

### Dependency, ownership, and startup

- Pin Opaline to exactly `0.4.1`. Use only the release features needed for parsing and token conversion; do not enable or rely on Opaline global state, widgets, process-wide discovery, or hidden mutable theme state. Feature selection and the resolved package/license data are checked as part of packaging verification.
- `magi-code` owns the semantic facade, catalog, IDs, discovery, validation, fallback, color-depth conversion, presentation revision, and immutable selected snapshot. Store/share the snapshot through `Arc` or an equivalent immutable ownership mechanism. TUI, rich output, and syntax rendering receive a snapshot or presentation handle rather than reaching into a global.
- Matrix Green is an app-owned embedded default under the reserved `matrix-green` ID. It is the fallback and must ship with the application; it is not a requirement that every other theme inherit its colors.
- The full Opaline built-in catalog is exposed through stable reserved IDs. Custom IDs use `custom:<exact UTF-8 filename.toml>` and compare case-sensitively. Built-in IDs, including `matrix-green`, cannot be shadowed by custom files.
- Resolve the first selected theme before terminal takeover. Loading the remainder of the catalog may be lazy or worker-backed, but it must not delay the first interactive frame. No file watcher is required; explicit rediscovery is the boundary that changes the discovered catalog during a run.
- Theme snapshots, catalog diagnostics, picker state, depth, and presentation revisions are local-only. They are never session JSONL events, provider messages, tool results, hook payloads, or machine-output fields.

### Semantic contract and fallback

The facade exposes standard Opaline tokens plus optional app-owned semantic overrides. The following extension families and role names are frozen for the initial contract:

| Extension family | Concrete roles |
| --- | --- |
| `magi.surface.*` | `background`, `panel`, `panel_alt`, `overlay`, `selection`, `code`, `success`, `pending`, `error` |
| `magi.text.*` | `primary`, `muted`, `dim`, `accent`, `title`, `prompt`, `status`, `help`, `metadata`, `command`, `command_active` |
| `magi.border.*` | `default`, `active`, `alternate`, `command`, `command_active`, `error` |
| `magi.status.*` | `queued`, `running`, `writing`, `success`, `failed`, `canceled`, `tool`, `subagent`, `assistant`, `diagnostic` |
| `magi.transcript.*` | `user`, `assistant`, `thinking`, `tool`, `session`, `diagnostic`, `heading`, `section`, `error_label`, `error_body` |
| `magi.diff.*` | `inserted`, `removed`, `changed`, `context`, `hunk_header`, `file_header`, `metadata` |
| `magi.syntax.*` | `plain`, `keyword`, `string`, `comment`, `number`, `function`, `type`, `operator`, `punctuation`, `code_fence`, `language_label`, `gutter`, `fallback` |
| `magi.gradient.fast` | An ordered, bounded palette of colors for the existing Fast gradient |

The role names are semantic presentation roles, not provider or session fields. A standard Opaline theme must work without any `magi.*` section. When an app-specific role is absent, the facade derives it deterministically from suitable standard Opaline tokens while retaining the selected theme's identity. Known role values are strictly validated for type, color representation, and bounds; malformed custom data is rejected rather than partially becoming runtime state. The facade does not turn missing roles into a forced Matrix-green fallback.

Syntax definitions and syntax style are separate inputs. Syntax definitions identify language/scopes; the selected theme maps semantic syntax roles to colors. The implementation must replace the fixed `InspiredGitHub` RGB semantic bucketing with semantic role mapping and retain a readable fallback for unknown languages, unavailable definitions, or bounded input.

### Custom discovery and trust boundary

Discovery examines only direct children of `$MC_HOME/themes` whose names are valid UTF-8 and end in `.toml`. It opens only regular files and does not follow links. It does not recurse, accept arbitrary paths, evaluate code, follow includes/imports, fetch network content, interpolate environment values, or allow a theme to select another file. Filename-derived custom IDs preserve the exact UTF-8 filename and case. Built-in ID collisions and duplicate custom IDs are skipped individually.

File size, number of files, parsed data, color entries, and warning count are bounded by implementation constants. A malformed, oversized, unsafe, or duplicate candidate cannot abort discovery of valid siblings. Diagnostics are sanitized and bounded so filenames and parser details cannot become an unbounded output channel. Exact numeric limits belong to implementation constants and tests, not to a silently unbounded library default.

### Selection, settings, fallback, and precedence

The startup precedence is:

1. An explicit `--theme <id>` selects a catalog ID for this run only. An unknown or invalid explicit ID is an error; it is never silently replaced by Matrix Green.
2. If no CLI override exists, a valid saved `appearance.theme` selects the catalog ID.
3. If the saved ID is missing, deleted, malformed, or otherwise invalid, select app-owned Matrix Green and emit one bounded warning without rewriting settings.

`appearance.reduced_motion` is a global boolean defaulting to `false`. Theme selection is global preference only: there is no per-project or per-session theme key. The existing saved `no_color` setting remains governed by its existing contract rather than being migrated into the theme setting.

`/theme` works against the app-owned catalog. Opening it records the exact current immutable theme snapshot. Search and navigation update a local preview. Esc discards the preview and restores that snapshot. Enter sends the selected global preference through the worker-backed settings path. A successful durable write commits the global preference and selected presentation; a failed write leaves the picker open with the preview, leaves the durable preference unchanged, and permits retry. An explicit picker save may replace the global preference even when a temporary CLI override selected the theme at startup.

A loaded custom snapshot stays usable if its source file is later deleted. The current run does not implicitly rediscover or invalidate it. Explicit rediscovery may update the catalog and then apply the normal missing-theme fallback rules.

### Presentation and color-depth policy

The selected semantic theme is rendered through one of four presentation states:

- **Truecolor:** `COLORTERM` has the value `truecolor` or `24bit`; use the selected colors directly.
- **ANSI-256:** otherwise, `TERM` contains `256color`; map each semantic color deterministically to the 256-color palette.
- **ANSI-16:** otherwise; map semantic roles deterministically to readable ANSI-16 colors.
- **No-color:** color emission is disabled by the existing color policy; retain glyphs, labels, layout/structure, and semantic modifiers without color styling.

No terminal capability query is performed. The policy uses only process environment and the existing TTY/color decision. Existing `--color`, saved `no_color`, and `NO_COLOR` contracts remain authoritative. Explicit `--color always` forces ANSI emission for the existing rich human output contract, but it still uses the detected truecolor/ANSI-256/ANSI-16 mapping and never upgrades the depth. Plain and machine output remains unstyled even when a theme is selected; an explicit rich-color override does not convert machine output into a styled format.

All Mission Control surfaces and all existing classic/rich colored human output use the same semantic snapshot and depth policy. The renderer may choose different styles for layout contexts, but it may not reintroduce hard-coded palette ownership or a second output-only theme.

### Motion and presentation revision

The theme owns the Fast gradient color palette; the app retains the current `83 ms` timing. `appearance.reduced_motion=true` and no-color both disable the color-only timer and render a stable accent. No general effects manager, animation framework, redraw loop, or non-color motion is added. This keeps the decision aligned with ADR-0040 while satisfying the new accessibility setting.

Every presentation snapshot carries or participates in a monotonically changing presentation revision. Changing the selected theme, depth, color policy, or reduced-motion state replaces/advances the revision and invalidates cached styles, semantic syntax spans, derived colors, and other display-only artifacts. A cache may reuse data only when its revision and relevant content inputs still match.

## Consequences

- **Positive:** Mission Control, rich human output, Markdown/diff roles, and syntax presentation can share one semantic theme without making provider or session code aware of colors.
- **Positive:** Users get all Opaline built-ins, a Matrix fallback, temporary CLI selection, live picker preview, durable global preference, deterministic depth handling, and bounded local custom themes.
- **Positive:** Immutable snapshots and presentation revisions make active-run switching and cache invalidation explicit and testable.
- **Positive:** Reduced motion is small and understandable: it stops a color-only timer and uses a stable accent instead of reviving a general effects engine.
- **Negative:** The app owns an adapter, a catalog, custom-file validation, color quantization, and a semantic role contract that must be maintained when Opaline changes.
- **Negative:** ANSI-256 and ANSI-16 cannot reproduce every truecolor identity; deterministic nearest/semantic mappings must favor readability over exact color fidelity.
- **Negative:** Lazy catalog loading, worker-backed persistence, preview rollback, and bounded warnings add state-machine and test surface.
- **Follow-on constraints:** No renderer may call Opaline global state, perform its own discovery, or introduce fixed RGB buckets that bypass the facade.
- **Follow-on constraints:** Plain/machine output, provider payloads, tool results, hooks, and session replay remain presentation-free. New persistent theme or motion behavior requires an explicit settings and governance update.
- **Follow-on constraints:** New animation, timing, or effects behavior requires a new ADR; this decision does not authorize TachyonFX or a general effects engine.

## Implementation Impact

- **Dependency/package:** Add Opaline `0.4.1` with minimal appropriate release features, review the resolved dependency/license data, and package the embedded Matrix Green data. User-local custom themes are never bundled.
- **Theme facade/catalog:** Add an app-owned semantic model, immutable snapshot, built-in catalog, direct-child custom discovery, strict validation, ID collision handling, bounded diagnostics, color-depth mapping, and presentation revisioning.
- **Settings/persistence:** Add global `appearance.theme` and `appearance.reduced_motion` fields through the existing worker-backed settings path. Do not rewrite settings during invalid-saved-theme fallback. Preserve the existing `no_color` contract.
- **Mission Control:** Replace static `src/tui/theme.rs` ownership with the snapshot/role adapter and picker preview state. Keep TUI lifecycle, reducer, layout, and display-only boundaries from ADR-0007.
- **Rich output:** Replace boolean/fixed SGR choices in `src/output/events.rs` and `src/output/renderers/rich.rs` with semantic styles and detected-depth emission for rich human output. Plain and machine renderers remain unstyled.
- **Rendering/syntax:** Keep syntax definitions separate from the active style/theme and map syntax scopes to `magi.syntax.*` roles. Preserve bounded plain fallback for unsupported/high-volume input and extend the shared rendering boundary from ADR-0009.
- **Fast gradient:** Move gradient colors into the selected theme facade while retaining the existing `83 ms` app timing. Skip the color-only timer and use a stable accent for reduced motion or no-color.
- **Local-only boundary:** Do not add theme fields to sessions, provider replay, tool schemas/results, hook envelopes, activity events, or machine output.

## Verification

- **Automated:** Check the exact Opaline `0.4.1` dependency resolution, minimal feature selection, package contents, and embedded Matrix fallback without credentials or network theme input.
- **Automated:** Test built-in catalog completeness, reserved IDs, exact/case-sensitive custom IDs, regular-file and UTF-8 filtering, symlink/non-regular rejection, size/count/warning bounds, malformed/duplicate isolation, strict role validation, and sanitized diagnostics.
- **Automated:** Test startup precedence, invalid explicit CLI errors, missing/malformed saved-theme fallback without settings rewrite, immutable loaded custom snapshots, explicit rediscovery behavior, picker live preview, Enter persistence, save failure/retry, and exact Esc restoration.
- **Automated:** Test truecolor, ANSI-256, ANSI-16, and no-color mapping; `COLORTERM`/`TERM` precedence; no terminal queries; `--color`, saved `no_color`, `NO_COLOR`, and `--color always` behavior; and preservation of no-color glyphs/labels/structure/modifiers.
- **Automated:** Test semantic syntax role mapping independent of `InspiredGitHub` RGB values, syntax-definition/style separation, unknown-language fallback, presentation revision invalidation, and Fast gradient/reduced-motion timer policy.
- **Automated:** Test that theme names, colors, custom paths, revisions, and picker/motion state never enter sessions, provider payloads, tool results, hooks, or plain/machine output.
- **Manual:** In a real local TTY, verify first-frame startup, all Mission Control surfaces, rich output, `/theme` search/preview/save/cancel, temporary `--theme`, no-color, reduced motion, and terminal restoration.
- **Manual:** Repeat representative checks over SSH and inside tmux, including environment-based depth fallback and the absence of terminal capability queries.

## Notes

This ADR is the runtime-loading decision requested by PRD-0009. It does not supersede the static Matrix product record; it expands the active architecture while preserving Matrix Green as the app-owned default. ADR-0040 remains the authority that TachyonFX and the old `tui.effects` setting are not active. The exact numeric custom limits may change as implementation constants, but they must remain bounded, documented for maintainers, and regression-tested.

Changes to the frozen `magi.*` role families, selection precedence, custom trust boundary, color-depth rules, or reduced-motion behavior are architectural changes and require an ADR revision or superseding ADR. Ordinary Opaline themes must continue to work without app extensions.

## Status History

- 2026-08-24: Accepted as the governing architecture for PRD-0079.
