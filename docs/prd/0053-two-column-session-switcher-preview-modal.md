# PRD-0053: Two-Column Session Switcher Preview Modal

- **Status:** Completed
- **Date:** 2026-05-30
- **Author:** Magi Metal
- **Related:** [PRD-0025](0025-session-switching-modal.md), [PRD-0046](0046-tui-header-and-focus-hotkey-revamp.md)
- **Supersedes:** N/A

## Problem Statement

Mission Control users can open `/sessions` to pick a persisted session, but the current modal is primarily a list. A title or shortened session id is not enough context when many sessions exist, especially when session titles are missing, stale, or similar.

Users need the session switcher to use available terminal space better and show a safe preview for the selected session before switching. The preview should answer two quick questions: where did this session start, and what was said most recently.

## User Stories

- As a Mission Control user, I want the `/sessions` modal to use more of the terminal so that long session lists and previews are easier to read.
- As a returning user, I want a two-column modal with sessions on the left and a preview on the right so that I can identify the correct session before switching.
- As a keyboard user, I want Tab to move focus between the session list and the preview so that I can navigate the list and scroll preview text without closing the modal.
- As a mouse user, I want the wheel to scroll whichever modal column I am hovering so that long lists and long preview text remain usable.
- As a user choosing between similar sessions, I want to see the first conversational message and the most recent conversational message for the selected session so that I can confirm context without loading it.

## Scope

### In Scope

- Expand the existing `/sessions` Mission Control modal to occupy as much of the terminal as sensible while preserving safe margins and small-terminal behavior.
- Replace the current single-list modal body with a two-column layout:
  - left column: narrower session list;
  - right column: wider preview for the currently selected session.
- Preserve the existing newest-first session ordering, current-session marker, empty state, `Enter` switch behavior, and `Esc` close behavior from PRD-0025.
- Keep `/sessions` TUI-only; classic shell behavior remains an unsupported diagnostic.
- Show a preview for the selected session containing:
  - the first conversational message in the session;
  - the most recent conversational message in the session.
- Treat conversational messages as user/assistant conversation events suitable for transcript display; ignore local-only metadata, hook lifecycle/diagnostic events, context cache events, session-title events, and tool-only payloads in the preview.
- Sanitize and redact preview text before rendering. Preview must not expose raw JSONL payloads, credential-like values, OAuth tokens, API keys, bearer headers, account ids, or hook payloads.
- Provide clear preview empty states when a session has no previewable conversational messages or cannot be read.
- Update preview content immediately when keyboard or mouse selection changes in the session list.
- Support keyboard controls while the modal is open:
  - `Up`/`Down` move selected row when session list focus is active;
  - `PageUp`/`PageDown` may page the focused scrollable column if consistent with existing modal conventions;
  - `Tab` moves focus between session list and preview;
  - `Shift-Tab`, if supported by terminal event handling, moves focus backward between session list and preview;
  - `Enter` switches to the selected session regardless of whether list or preview has focus;
  - `Esc` closes the modal without switching.
- Support mouse controls while the modal is open:
  - mouse wheel over the left column scrolls/moves the session list using existing bounded behavior;
  - mouse wheel over the right column scrolls preview text;
  - clicks in the left column select session rows if existing modal hit-testing supports row selection or can add it safely.
- Keep modal focus, preview scroll offset, selected preview state, and layout-only dimensions display/input state only. Do not serialize them into session JSONL, provider payloads, settings, or cache.
- Add focused automated coverage for layout calculation, selection-to-preview updates, preview extraction/redaction, keyboard focus switching, bounded list and preview scrolling, mouse wheel routing, empty/error states, and no provider submission.
- Update README and Mission Control help text to describe the expanded `/sessions` modal, two-column preview, and controls.
- Manual real-TTY smoke verification for large terminal layout, small terminal fallback, Tab/Shift-Tab delivery, mouse wheel routing, and readable preview wrapping.

### Out of Scope

- Creating, deleting, pruning, renaming, pinning, archiving, searching, filtering, tagging, importing, exporting, or merging sessions from the `/sessions` modal.
- Showing full transcript replay in the modal. The preview is limited to first and most recent conversational messages.
- Editing session metadata, session titles, transcript content, or JSONL payloads from the modal.
- Changing session JSONL schema, persisted event formats, session id validation, compaction format, title generation, or durable write behavior.
- Persisting modal focus, modal dimensions, preview scroll offsets, selected row, or other TUI display state.
- Changing provider requests, prompt construction, session replay semantics after switching, tool execution, hooks, auth, model selection, or non-TUI modes.
- Adding configurable keybindings or a new global focus system beyond modal-local focus needed for list/preview control.
- Adding an ADR unless implementation requires a new persistence/indexing architecture, new terminal input abstraction, or broader TUI runtime ownership change.

## Acceptance Criteria

- [ ] Submitting `/sessions` in Mission Control opens an expanded modal and does not send `/sessions` to the provider.
- [ ] The modal uses most available terminal width and height within safe margins, and does not panic or overlap invalid areas on small terminals.
- [ ] The modal renders two columns when space permits: session list on the left and selected-session preview on the right.
- [ ] The left column is visibly narrower than the right column while still showing useful session labels and the current-session marker.
- [ ] Sessions remain ordered newest-first and the active session remains visually marked.
- [ ] Changing the selected session by keyboard updates the right-column preview before switching sessions.
- [ ] Mouse wheel navigation over the left column changes/bounds the session list selection without scrolling transcript, activity, detail, or help panes behind the modal.
- [ ] Mouse wheel navigation over the right column scrolls preview content without changing the selected session or scrolling panes behind the modal.
- [ ] `Tab` moves modal focus between session list and preview without editing prompt text, accepting autocomplete, or changing global pane focus.
- [ ] `Shift-Tab` moves modal focus backward when the terminal backend delivers that key event; if delivery is terminal-limited, behavior is documented.
- [ ] With session-list focus, `Up` and `Down` move selected session rows and keep the selected row visible.
- [ ] With preview focus, `Up` and `Down` scroll preview text and do not move the selected session row.
- [ ] `Enter` switches to the selected session and closes the modal whether focus is on the list or preview.
- [ ] `Esc` closes the modal without switching and leaves the active session unchanged.
- [ ] Preview renders the first previewable conversational message with a clear label such as `First message`.
- [ ] Preview renders the most recent previewable conversational message with a clear label such as `Most recent message`.
- [ ] If the first and most recent previewable messages are the same event, the preview remains clear and does not imply two different messages exist.
- [ ] Sessions with no previewable messages show a clear non-error empty preview state.
- [ ] Sessions that fail to read show a bounded, non-secret error state and keep the session list usable.
- [ ] Preview text is redacted/sanitized before rendering and does not display raw credential-like payload values, OAuth tokens, API keys, bearer headers, account ids, hook payloads, or raw JSONL bodies.
- [ ] Preview extraction ignores local-only/session metadata events and does not treat session-title, context-cache, hook, diagnostic, or tool-only events as the first/most-recent conversational message.
- [ ] Modal-local focus, selected preview text, preview scroll, and modal layout state are not serialized into sessions, provider payloads, settings, cache files, or tool calls.
- [ ] Switching sessions still refreshes visible transcript/activity to the selected session according to existing PRD-0025 behavior.
- [ ] README or equivalent user-facing docs describe `/sessions` layout, preview content, keyboard controls, mouse controls, and TUI-only limitation.
- [ ] Automated tests cover modal rendering/layout, preview extraction, redaction, keyboard focus/scroll behavior, mouse wheel routing, empty/error states, and unchanged provider submission behavior.
- [ ] Manual real-TTY smoke confirms the expanded modal, two-column layout, Tab focus switching, mouse wheel routing, and readable preview scroll behavior.

## Technical Surface

- **Session modal state (`src/tui/state/modal.rs`):** Extend `SessionPickerState` or adjacent modal state with modal-local focus (`list` vs `preview`), preview scroll offset, and selected-session preview data. Keep this state display/input-only and non-persistent.
- **Session command rows/previews (`src/tui/sessions/commands.rs`, `src/sessions/mod.rs`):** Extend session picker row construction or add a focused preview loader that reads persisted session events, derives first/most-recent conversational preview strings, handles read diagnostics, and keeps ordering/current marker behavior from PRD-0025.
- **Preview extraction/redaction (`src/tui/sessions/commands.rs`, `src/tui/transcript.rs`, `src/rendering/*` if reused):** Reuse existing transcript-safe sanitization/redaction helpers where possible. Bound preview text length and rendered rows so large sessions do not make modal open sluggish or leak raw payloads.
- **Modal layout/rendering (`src/tui/render/mod.rs`):** Add an expanded sessions modal spec and two-column body. Preserve overlay styling, help text, active focus styling, small-terminal fallback, and deterministic rendering tests.
- **Keyboard input (`src/tui/input/modal.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`):** Route modal-local `Tab`, `Shift-Tab`, `Up`, `Down`, `PageUp`, `PageDown`, `Enter`, and `Esc` without affecting prompt/autocomplete/global pane focus while the sessions modal is open.
- **Mouse input (`src/tui/input/mouse.rs`):** Add hit testing for left list and right preview areas. Route wheel events to the hovered modal column and block fallthrough to transcript/activity/detail/help panes.
- **Session switching (`src/tui/mod.rs`, `src/tui/sessions/history.rs`):** Preserve existing switch behavior: selected session becomes active, visible transcript/activity refreshes, stale selections are revalidated, and provider/tool/session semantics remain unchanged.
- **Docs/help (`README.md`, `docs/features/mission-control-tui.md` if present, `src/tui/input/keybindings.rs` help text):** Document expanded layout, preview semantics, controls, TUI-only behavior, and any terminal caveats for `Shift-Tab`.
- **Tests (`src/tui/*`, `src/sessions/*` module tests):** Add focused coverage for state transitions, preview derivation, redaction, layout, rendering, keyboard/mouse routing, and non-persistence boundaries. Prefer existing module-test topology.
- **Related ADRs:** None expected. Create one only if implementation introduces a new session-preview index/cache, persistent preview storage, new terminal input architecture, or a broader TUI modal framework decision.

## UX Notes

- Suggested title: `Sessions` or `Sessions — Preview`.
- Suggested modal size: near full-screen with small margins, for example 90% width and 80–90% height, clamped to terminal bounds and existing minimums.
- Suggested column split: left list about 30–40% of modal width; right preview about 60–70%.
- Suggested help line: `Tab focus • Up/Down move/scroll • Mouse wheel scroll • Enter switch • Esc close`.
- Left column should keep current conventions: selection marker, active-session marker, newest-first order, title/short id label.
- Right column should label sections clearly:
  - `First message`
  - `Most recent message`
- Preview entries should include role labels when available, such as `user` or `assistant`, and should wrap within the preview column.
- Preview should remain useful when messages are long: wrap text, allow vertical scroll, and avoid horizontal scrolling if current rendering conventions favor wrapping.
- Active modal focus should be visible. Exactly one of the list or preview should appear focused at a time.
- Focus changes should be quiet: no toast, transcript entry, session write, provider event, or activity row.

## Open Questions

- Should `assistant_chunk` events ever be previewable, or should preview only use finalized `assistant_output` plus `user_input` events?
- What maximum character or visual-row limit should each preview message use before truncation?
- Should clicking a session row select only, or select and switch on double-click if terminal support is reliable?
- Should the preview show timestamps for first and most recent messages if available?

## Revision History

- 2026-05-30: Status changed from Active to Completed after implementation review PASS; delivered expanded two-column `/sessions` modal, bounded first/recent conversational preview extraction with redaction/sanitization, modal-local list/preview focus and scroll controls, small-terminal fallback, docs/help updates, and automated verification (`fmt`, `check`, `test`, `clippy`). Manual real-TTY smoke was not run in the API harness.
- 2026-05-30: Status reverted to Active after execution review requested closure fixes before marking the feature completed.
- 2026-05-30: Status changed from Active to Completed after implementation delivered expanded two-column modal, bounded selected-session preview extraction, modal-local focus/scroll controls, docs, and automated verification.
- 2026-05-30: Status changed from Draft to Active; implementation authorized by passed plan and scope unchanged.
- 2026-05-30: Draft created for expanded two-column `/sessions` modal with selected-session preview and modal-local scrolling/focus controls.
