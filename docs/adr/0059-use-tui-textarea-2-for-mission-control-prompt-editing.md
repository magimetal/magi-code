# ADR-0059: Use `tui-textarea-2` for Mission Control Prompt Editing

- **Status:** Accepted
- **Date:** 2026-08-24
- **Decision Maker:** magimetal
- **Related:** [Mission Control TUI feature](../features/mission-control-tui.md)

## Context

Mission Control's prompt editor had accumulated custom behavior for text storage, cursor movement, wrapping, viewport scrolling, selection, and undo history. Adding word movement and deletion, selection, redo, collapsed large-paste labels with full-payload expansion, stronger paste handling, and a hard prompt-size limit would make that custom surface harder to maintain and easier to split into inconsistent sources of truth.

The replacement must improve editing without moving application policy into a widget. Mission Control still needs to own Crossterm event routing, autocomplete and modal precedence, submission and steering, startup readiness, the startup paint fence, clipboard behavior, and prompt-input safety rules.

## Decision Drivers

- Remove duplicated editor state and reduce maintenance of cursor, selection, viewport, wrapping, and history behavior.
- Provide the editing and screen-position APIs needed by the current Mission Control prompt, including measurement, cursor hit-testing, and native cursor control.
- Keep current `ratatui`/`crossterm` compatibility and pin the selected dependency to a reviewed version.
- Preserve application-owned event/action routing, modal and autocomplete precedence, startup queue behavior, steering, rejected-submit restoration, explicit paste handling, and expanded prompt submission/copy behavior.
- Keep collapsed paste labels compact and payload-independent while making movement, deletion, selection, and undo treat each collapsed paste as one atom.
- Enforce normalization and the 1 MiB UTF-8 prompt limit atomically at the application boundary, using expanded payload bytes rather than visible label bytes.

## Options Considered

### Option A: Retain the custom editor

- **Pros:** No new dependency and complete local control over behavior.
- **Cons:** Mission Control would continue maintaining the full editor state machine, screen mapping, history, selection, wrapping, and each requested editing feature itself.

### Option B: Use linked `tui-textarea` 0.7.0

- **Pros:** Provides an existing textarea abstraction rather than another bespoke editor.
- **Cons:** Rejected because its Ratatui 0.29/Crossterm 0.28 dependency combination is incompatible with the current Ratatui 0.30/Crossterm 0.29 stack.

### Option C: Use `ratatui-textarea` 0.9.2

- **Pros:** Compatible with the current terminal UI dependency stack.
- **Cons:** Does not provide the selected API set needed by this integration, including the measurement, terminal-position mapping, and native cursor APIs used by the prompt adapter.

### Option D: Use `tui-textarea-2` 0.13.2

- **Pros:** Compatible with the current stack and provides `measure()`, `cursor_at_position()`, and native cursor APIs. It can hold the visible prompt projection, cursor, selection, viewport/screen mapping, and native edit state in one `TextArea`; a small adapter sidecar can retain collapsed paste payloads.
- **Cons:** Mission Control still needs an adapter for its application policy, explicit Crossterm routing, paste normalization and collapse thresholds, expanded-payload size checks, atomic paste behavior, and OSC52 clipboard path. Movement is character-based according to the selected crate and is not claimed to be grapheme-cluster-safe.

Neither candidate textarea library handles `Crossterm Event::Paste`, so Mission Control must continue to route that event explicitly. The Windows text-burst fallback likewise remains an application-level path, and both paths must feed the same paste reducer.

## Decision

Chosen: **Use `tui-textarea-2` 0.13.2 as the canonical Mission Control prompt editor, imported as `tui-textarea`.**

The dependency is pinned exactly as follows:

```toml
tui-textarea = { package = "tui-textarea-2", version = "=0.13.2", default-features = false, features = ["no-backend", "search"] }
```

`PromptEditor` owns one canonical `TextArea` for the visible prompt projection, cursor, selection, private viewport/screen mapping, and native edit state. A private sidecar tracks collapsed paste atoms and their normalized payloads; the payload is never rendered as part of a label or exposed in editor debug output. Mission Control retains application-owned event/action routing and never calls `TextArea::input`; it translates events into the actions and adapter operations needed by the application.

The pinned widget retains its native bounded default of 50 history entries for ordinary drafts. When a collapsed atom is introduced, the adapter uses a bounded semantic history with the same 50-edit limit so the atom payload and visible projection are restored by one undo/redo edit; it does not expose a second mirrored history index to the rest of the application.

The pinned release has an upstream viewport-size limitation. The canonical logical payload, cursor, selection, and history remain lossless, but `tui-textarea-2` 0.13.2 stores measured screen rows and private viewport coordinates as `u16`. When the rendered cursor row exceeds `u16::MAX`, the visible window, native cursor position, or mouse hit-testing can be wrong even though the logical prompt is intact. A reviewed upstream release with a lossless viewport-row fix is required before this diagnostic can be enabled; keep the exact pin while that fix is unavailable.

Prompt mouse-wheel events are intentionally ignored. The public textarea scrolling API changes cursor/selection state, and the crate exposes no independent private-viewport API, so using it would turn viewport navigation into an edit-state mutation. Cursor keys remain the navigation path for long prompts.

The migration preserves Enter submission, Shift-Enter newlines, autocomplete/modal precedence, the startup queue and paint fence, active-run steering, rejected-submit restoration, OSC52 selected-copy behavior, dynamic 1–5-row rendering, focus/blink behavior, explicit `Crossterm Event::Paste`, and the Windows burst fallback. Input and paste normalize CRLF and lone CR to newlines, preserve tabs and newlines, strip other C0 controls plus `ESC` and `DEL`, and reject—not truncate—any edit that would make the complete normalized prompt exceed 1 MiB UTF-8 bytes. A normalized paste with at least 3 logical lines or more than 800 UTF-8 bytes is shown as `[Pasted #N · X lines]`, except slash-leading text after optional leading whitespace and bang-leading text; labels contain no payload preview. The expanded payload is used for submission, selected copy, history restoration, and agent/provider input. Autocomplete uses only the visible prompt projection and visible offsets; it never reads or expands hidden atom content. Collapsed atoms are indivisible for movement, deletion, and selection, and rejected submission restores the visible label and sidecar payload together. The rejected edit reports a visible status.

Collapse thresholds are fixed application policy; no setting controls them.

## Consequences

- **Positive:** The visible prompt projection, cursor, selection, viewport/screen mapping, and native edit state have one canonical widget owner; collapsed payloads are kept in one private adapter sidecar.
- **Positive:** Native measurement, cursor-at-position mapping, and cursor rendering APIs support dynamic prompt rows and textarea-based mouse selection.
- **Positive:** Requested undo/redo, word movement/deletion, directional selection, select-all, selected-copy, collapsed-paste expansion, and bounded paste behavior are available without moving application policy into the widget.
- **Negative:** The adapter and application routing remain necessary because the library does not define Mission Control's submission, modal, autocomplete, paste, clipboard, collapsed-label, or size-limit policy.
- **Negative:** The selected crate's movement is character-based, not a grapheme-cluster-safe editing guarantee.
- **Follow-on constraints:** Keep the exact version pin deliberate, keep `Event::Paste` and Windows burst handling explicit and unified, keep payloads out of labels/debug display, and do not describe movement as grapheme-cluster-safe without a separate decision and implementation.

## Implementation Impact

- **Dependency:** Add the exact `tui-textarea-2` package pin shown above under the `tui-textarea` dependency name, with `default-features = false` and the `no-backend` and `search` features. Search is internal movement fallback only; its temporary empty-boundary pattern is cleared immediately and does not claim grapheme safety.
- **Editor boundary:** `src/tui/prompt_editor.rs` provides the `PromptEditor` adapter around the canonical visible `TextArea`, including measurement, cursor mapping, selection, native/semantic history, row limits, normalization, collapsed-paste sidecar ranges, and expanded atomic size checks.
- **Input/controller:** `src/tui/input/` and Mission Control's controller keep Crossterm-to-action routing, modal/autocomplete precedence, Enter/Shift-Enter semantics, Ctrl-Z/Y, word movement/deletion, Shift-arrow selection, Ctrl-A, and Ctrl-C's expanded selected-copy versus clear-or-exit behavior. Startup queue/paint-fence, steering, and rejected-submit restoration remain controller behavior.
- **Rendering/mouse:** Prompt rendering uses only the visible textarea projection and its screen map/native cursor position; it never expands sidecar payloads. Mouse prompt hit-testing and selection map atom boundaries through `cursor_at_position()`. Prompt height remains dynamic from 1 through 5 visual rows, with existing focus/blink behavior.
- **Paste and clipboard:** Explicit `Crossterm Event::Paste` and the Windows burst fallback use the same normalization, collapse, atomic-edit, and 1 MiB expanded-payload policy. Selected non-empty prompt text continues through the existing OSC52 copy path.
- **Documentation:** The current contract is recorded in [Mission Control TUI](../features/mission-control-tui.md) and this ADR.

## Verification

- **Automated:** Prompt-editor, input, mouse, rendering, and controller tests cover editing operations, active-selection wheel no-ops, native two-step replacement undo/redo, bounded 50-entry history, collapsed-paste labels and payload expansion, atomic movement/deletion/selection, cursor mapping, zero-width scalar movement beyond `u16`, paste normalization, atomic size rejection using expanded bytes, startup queue behavior, and rejected-submit restoration.
- **Static:** Confirm the exact dependency pin in `Cargo.toml`, confirm no `TextArea::input` call is introduced, confirm payloads do not appear in editor debug/label output, and inspect the feature contract and ADR index together.
- **Repository:** Run `git diff --check` and the repository's Markdown/text sanity checks.
- **Manual:** In Mission Control, exercise Enter submission, Shift-Enter, autocomplete and modal precedence, startup queue/paint-fence behavior, steering and rejected-submit restoration, OSC52 selected copy, dynamic 1–5-row rendering, focus/blink, explicit paste, Windows burst fallback, collapsed labels and atomic editing, all new editing controls, and the visible 1 MiB rejection status.

## Notes

The selected crate's character-based cursor and movement model is an accepted limitation. This ADR records the dependency and boundary decision; it does not imply grapheme-cluster-safe editing.

## Status History

- 2026-08-24: Accepted; selected the exact `tui-textarea-2` 0.13.2 pin for the Mission Control prompt editor while retaining application-owned routing and paste policy. Added the `search` feature as an internal fallback for zero-width scalar cursor boundaries; no grapheme-safety claim is made.
