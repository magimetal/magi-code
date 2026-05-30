# Session Modal Preview Implementation Plan

## Objective

Implement PRD-0053 for Mission Control `/sessions`: expand existing session picker modal into modal-local two-column UI with left session list and right selected-session preview showing first and most recent previewable conversational messages, plus keyboard focus, preview scrolling, mouse wheel routing, docs, and focused tests.

Planning-only work performed here: inspected source/docs and wrote this plan. No production code, tests, README, PRD, ADR, or Cargo artifacts were modified.

## Evidence Snapshot

- **Observed:** PRD source is `docs/prd/0053-two-column-session-switcher-preview-modal.md`; it requires expanded modal, two columns, preview extraction/redaction, modal-local focus/scroll, mouse routing, docs/help updates, automated coverage, and manual real-TTY smoke.
- **Observed:** Prior completed behavior is in `docs/prd/0025-session-switching-modal.md`: `/sessions` opens TUI modal, does not submit to provider, orders sessions newest-first, marks current session, supports `Up`/`Down`/`Enter`/`Esc`, mouse wheel list navigation, empty state, and switch/hydrate behavior.
- **Observed:** Cargo pins `ratatui = 0.30` and `crossterm = 0.29` in `Cargo.toml` and `Cargo.lock`; use current Ratatui 0.30 APIs and existing full-frame render pattern.
- **Observed:** `src/tui/state/modal.rs` has `SessionPickerState { rows, selected, scroll }` plus clamp/up/down/select helpers. It has no modal-local list/preview focus and no preview scroll.
- **Observed:** `src/tui/sessions/commands.rs::session_picker_rows` loads sessions via `SessionManager::list()`, reverses to newest-first, and builds `SessionPickerRow { id, label, is_current }`. Existing switching uses `execute_switch_session_command`, `Session::read_events()`, and `history::hydrate_session_history`.
- **Observed:** `src/tui/sessions/history.rs` treats `user_input` and `assistant_output` as final conversational replay entries, accumulates `assistant_chunk` only as fallback before tool/local events, and ignores local-only events for transcript hydration.
- **Observed:** `src/sessions/mod.rs` exposes `SessionEventKind`, `Session::read_events_tolerant()`, and `Session::read_recent_events_tolerant()`. `SessionEventKind::is_local_only()` covers hook lifecycle/diagnostic, context cache, session title, and diagnostic.
- **Observed:** `src/tui/transcript.rs::sanitize_preview` strips terminal control sequences and calls `output::redact_sensitive_text`; `src/output.rs` redacts API key, bearer, OAuth/JWT-ish, account id, token, password, secret, and related assignment/key shapes.
- **Observed:** `src/tui/render/mod.rs` owns modal geometry (`ModalSpec`, `modal_rect`, `draw_modal_panel`) and current sessions modal rendering. `sessions_modal_list_area()` currently returns one full-width list area based on generic picker modal size.
- **Observed:** `src/tui/input/modal.rs` intercepts modal keys before global prompt/autocomplete routing. Session modal currently handles only `Up`, `Down`, `Enter`, and `Esc`.
- **Observed:** `src/tui/input/mouse.rs` handles sessions modal before normal panes, routes wheel only over `render::sessions_modal_list_area`, and blocks pane fallthrough for sessions modal events.
- **Observed:** `src/tui/mod.rs` computes modal viewport rows from `render::sessions_modal_list_area(last_area)`, opens the modal in `MissionControlApp::open_sessions_modal`, and returns before provider submission for `TuiSubmitCommand::Sessions(None)`.
- **Observed:** User-facing docs for current `/sessions` behavior live in `README.md`, `docs/features/mission-control-tui.md`, `docs/features/commands-and-interfaces.md`, and help text in `src/tui/input/keybindings.rs::help_text`.

## Scope Boundaries

### In Scope

- Extend existing `/sessions` TUI modal only; classic shell remains TUI-only diagnostic.
- Display/input-only session picker state for list/preview focus and preview scroll.
- Preview derived from existing session JSONL reads; no preview persistence, cache, schema, provider request, or session replay semantics change.
- Preview first and most recent previewable conversational messages from `user_input` and finalized `assistant_output`; `assistant_chunk` only if implementation intentionally mirrors history fallback and tests prove no misleading partial preview.
- Redact/sanitize before preview reaches modal state or rendered text.
- Keep modal rendering deterministic/full-frame and render code presentation-only.
- Add focused tests in existing module-test topology and user docs/help updates.

### Out of Scope

- Session creation/deletion/rename/search/filter/tag/archive/import/export/merge from modal.
- Full transcript replay in modal.
- Session JSONL schema changes, durable write changes, atomic write additions, config settings, cache/index creation, or new dependencies.
- New Cargo binary, async runtime, broad TUI modal framework rewrite, global focus system, or provider/tool/session semantic changes.
- Persisting modal focus, selected row, preview text, scroll offsets, dimensions, or layout state.

## PRD Acceptance Mapping

| PRD area | Implementation tasks |
| --- | --- |
| `/sessions` opens expanded modal and no provider submission | Tasks 2, 5, 8 |
| Larger safe modal, two columns, left narrower than right, small terminal safe | Tasks 5, 8 |
| Newest-first, active marker, empty state, switch/Esc behavior preserved | Tasks 1, 2, 4, 6, 8 |
| Keyboard focus: Tab/Shift-Tab, list Up/Down, preview Up/Down/Page keys, Enter/Esc | Tasks 3, 4, 6, 8 |
| Mouse wheel routing and optional click row selection without pane fallthrough | Tasks 5, 7, 8 |
| Preview first/most recent messages, same-event clarity, empty/error states | Tasks 2, 4, 5, 8 |
| Redaction/sanitization and ignore local/tool/hook/cache/title events | Tasks 2, 8 |
| Display-only/non-persistence/no provider payload | Tasks 1, 2, 8 |
| Docs/help/manual smoke | Tasks 9, 10 |
| ADR decision | ADR verdict section |

## Implementation Tasks

### Task 1 — Preflight audit current session modal and test seams

#### What
Reconfirm current behavior and exact edit targets before code changes. Capture where session modal state, rendering, key routing, mouse routing, and command submission tests live so implementation stays surgical and avoids duplicate helpers.

#### References
- `docs/prd/0053-two-column-session-switcher-preview-modal.md`
- `docs/prd/0025-session-switching-modal.md`
- `Cargo.toml`
- `Cargo.lock`
- `src/tui/state/modal.rs`
- `src/tui/sessions/commands.rs`
- `src/tui/input/modal.rs`
- `src/tui/input/mouse.rs`
- `src/tui/render/mod.rs`
- `src/tui/mod.rs`
- `src/tui/input/keybindings.rs`
- `src/sessions/mod.rs`
- `src/tui/transcript.rs`
- `src/output.rs`

#### Acceptance Criteria
- PRD-0053 acceptance criteria are represented in implementation notes/checklist before editing.
- Existing PRD-0025 behavior and tests are identified and preserved.
- Ratatui/crossterm versions are confirmed as `ratatui 0.30.0` and `crossterm 0.29.0`.
- No new dependency or async path is proposed unless later code inspection reveals unavoidable blocker.
- No dead props, unused exports, unused imports, or duplicate modal helpers are introduced.

#### Guardrails
- Do not modify code during audit beyond implementation notes.
- Do not run broad verification before changes unless executing implementation and ready to fix fallout.
- Do not treat `docs/plans` as shipped truth over source, README, PRD, or tests.

#### Verification
```bash
rg -n "SessionPickerState|SessionPickerRow|session_picker|sessions_modal|open_sessions_modal|TuiSubmitCommand::Sessions|sanitize_preview|read_events_tolerant|SessionEventKind" src docs/prd README.md docs/features
rg -n "ratatui|crossterm" Cargo.toml Cargo.lock
```

### Task 2 — Add bounded preview data model and extraction/redaction helper

#### What
Extend session row/modal data with a bounded, lazy selected-session preview path. Do not run unbounded `read_events_tolerant()` or collect whole sessions into `Vec` for every row when `/sessions` opens. Modal open must stay responsive: build session rows from `SessionManager::list()` metadata, then load preview only for the selected row, or at most for a small explicit visible/open budget.

Implement preview extraction in `src/tui/sessions/commands.rs`, a small adjacent module under `src/tui/sessions/`, and/or crate-private bounded helpers in `src/sessions/mod.rs` if direct JSONL access is needed. Required extraction shape:

- Forward scan from start for first previewable event; stop after first hit, `SESSION_PREVIEW_MAX_FORWARD_EVENTS`, or `SESSION_PREVIEW_MAX_SCAN_BYTES`, whichever comes first.
- Bounded recent/reverse scan for most recent previewable event; prefer existing `read_recent_events_tolerant()` only if it is event-count and byte bounded enough for preview use, otherwise add a focused tail/reverse helper with explicit `max_events`/`max_bytes` bounds.
- Never use whole-file `read_events_tolerant()` in preview extraction or across every session row at modal open.
- Return bounded empty/partial state when scans hit limits before proving absence or finding both sides; render should explain preview is limited rather than blocking to complete full read.
- Malformed payloads produce bounded sanitized diagnostics and do not make other sessions unusable.

Suggested constants:

```rust
const SESSION_PREVIEW_MESSAGE_MAX_CHARS: usize = 2_000;
const SESSION_PREVIEW_MAX_FORWARD_EVENTS: usize = 256;
const SESSION_PREVIEW_MAX_RECENT_EVENTS: usize = 256;
const SESSION_PREVIEW_MAX_SCAN_BYTES: u64 = 256 * 1024;
const SESSION_PREVIEW_OPEN_MAX_SESSIONS: usize = 1;
```

Suggested display model:

```rust
pub(crate) enum SessionPreviewState {
    Ready(SessionPreview),
    Empty,
    Partial(SessionPreviewPartial),
    Error(String),
}

pub(crate) struct SessionPreview {
    pub(crate) first: PreviewMessage,
    pub(crate) most_recent: Option<PreviewMessage>,
}

pub(crate) struct SessionPreviewPartial {
    pub(crate) first: Option<PreviewMessage>,
    pub(crate) most_recent: Option<PreviewMessage>,
    pub(crate) reason: &'static str,
}

pub(crate) struct PreviewMessage {
    pub(crate) role: &'static str,
    pub(crate) text: String,
}
```

Store preview state in `SessionPickerState` keyed by selected id or on rows only after bounded lazy load. Row construction must not require preview IO for every session. On selection change, load the newly selected preview through the same bounded helper before the next render; if bounds are hit, show `Partial`/limited state and keep input responsive.

Previewable baseline: `SessionEventKind::UserInput` with payload `text` role `user`; `SessionEventKind::AssistantOutput` with payload `text` role `assistant`. Ignore `ToolCall`, `ToolResult`, `HookDiagnostic`, `HookLifecycle`, `ContextCache`, `SessionTitle`, `Compaction`, `Diagnostic`, and `ProviderResponseItem`. Treat `AssistantChunk` as non-previewable unless a later decision explicitly needs fallback for sessions missing `assistant_output`; document/test either way.

#### References
- `src/tui/state/modal.rs::SessionPickerRow`
- `src/tui/state/modal.rs::SessionPickerState`
- `src/tui/sessions/commands.rs::session_picker_rows`
- `src/tui/sessions/history.rs::hydrate_session_history`
- `src/sessions/mod.rs::SessionEventKind`
- `src/sessions/mod.rs::Session::read_recent_events_tolerant`
- `src/tui/transcript.rs::sanitize_preview`
- `src/output.rs::redact_sensitive_text`

#### Acceptance Criteria
- Preview extraction returns first and most recent previewable conversational messages in file order when both are found within bounds.
- If first and most recent are same event, model represents one event clearly, not two fake messages.
- Empty sessions or sessions with only local/tool/metadata events return a non-error empty preview state only when bounded scans exhaust known available content.
- Sessions that exceed event/byte bounds before proving absence return bounded `Partial`/limited preview state, not an unbounded scan.
- Modal open does not read every full session; preview IO at open is bounded by explicit event/byte/session constants.
- Malformed/unreadable sessions return a bounded non-secret error/diagnostic preview and do not prevent list rendering or switching other sessions.
- Preview error text never includes absolute session file paths; use session id, short label, or generic `Could not read preview` wording.
- Preview text is sanitized/redacted before stored in UI state or rendered.
- Preview text length is bounded per message with `SESSION_PREVIEW_MESSAGE_MAX_CHARS` or equivalent and appends an ellipsis marker when truncated.
- No raw JSONL bodies, hook payloads, credentials, bearer tokens, API keys, OAuth tokens, account ids, absolute paths, or tool-only payloads appear in preview state/tests.

#### Guardrails
- Do not change `SessionEvent`, JSONL schema, redaction-on-append behavior, or provider replay logic.
- Do not add preview cache/index files, settings, async runtime, background worker, or new dependency.
- Do not parse/display raw full payload JSON for errors; use sanitized compact diagnostics without filesystem paths.
- Do not make render code read sessions or mutate modal state.
- Do not hide modal-open latency by increasing TUI channel capacity or blocking the input/render loop on unbounded IO.

#### Verification
```bash
cargo test session_preview
cargo test session_preview_large_session_is_bounded
cargo test session_preview_many_irrelevant_events_is_bounded
cargo test session_preview_malformed_payload_is_sanitized
cargo test session_picker_rows
```

### Task 3 — Extend modal-local state for focus and preview scroll

#### What
Add modal-only focus and scroll fields to `SessionPickerState`, plus helpers for list movement, focus toggle, and preview scrolling. Keep all fields under `MissionControlState.modals.session_picker`, never in session/config/cache/provider structures.

Suggested additions:

```rust
pub(crate) enum SessionPickerFocus { List, Preview }

pub(crate) struct SessionPickerState {
    pub(crate) rows: Vec<SessionPickerRow>,
    pub(crate) selected: usize,
    pub(crate) scroll: usize,
    pub(crate) focus: SessionPickerFocus,
    pub(crate) preview_scroll: u16,
}
```

Add helpers like `session_picker_focus_next`, `session_picker_focus_previous`, `session_picker_preview_up/down_by`, `session_picker_preview_render_scroll`, `session_picker_preview_scroll_overflow`, and reset `preview_scroll` to 0 when selected row changes.

#### References
- `src/tui/state/modal.rs::SessionPickerState`
- `src/tui/state/modal.rs::clamp_picker_window`
- `src/tui/state/modal.rs::session_picker_up/down`
- `src/tui/transcript.rs::ratatui_wrapped_visual_rows`
- `src/tui/state/mod.rs` only if constants need export near `MOUSE_WHEEL_SCROLL_ROWS`

#### Acceptance Criteria
- Modal opens focused on list, selected at first row, preview scroll 0.
- Changing selected session by keyboard or mouse resets preview scroll to 0 and updates selected preview immediately because preview is attached to selected row/state.
- List focus `Up`/`Down` preserves current list movement and clamps selected/scroll.
- Preview focus `Up`/`Down` changes preview scroll only and never selected row.
- Preview scroll clamps based on rendered/wrapped row count and visible preview area.
- `Tab` and `Shift-Tab`/`BackTab` cycle focus within session modal only.
- Display/input state remains non-persistent and is not sent to provider.

#### Guardrails
- Do not add global focus enum variants unless modal-local focus cannot satisfy acceptance criteria.
- Do not serialize modal focus/scroll/preview anywhere.
- Do not let selection index become invalid after pruning/refresh.

#### Verification
```bash
cargo test session_picker
cargo test modal
```

### Task 4 — Wire keyboard routing for list/preview focus

#### What
Update session modal key handling so modal keys are consumed before autocomplete/global prompt routing. Use new viewports that include both list rows and preview text dimensions; update `KeyViewports` and `ModalKeyViewports` as needed.

Recommended shape: replace session `PickerViewport` with a dedicated `SessionPickerViewport { list_rows: u16, preview_rows: u16, preview_width: u16 }` while keeping generic picker viewports for login/model/skills. Compute from render helper areas in `src/tui/mod.rs`.

Key behavior:
- `Tab`: focus list ↔ preview.
- `BackTab` with `KeyModifiers::SHIFT` and possibly `KeyCode::BackTab` with empty modifiers if crossterm variant requires: focus backward.
- `Up`/`Down`: list movement when list focused; preview scroll when preview focused.
- `PageUp`/`PageDown`: page focused column; for list, move by visible rows or keep existing no-op if project conventions reject paging; for preview, scroll by preview visible rows.
- `Enter`: select current session from either focus.
- `Esc`: close modal.

#### References
- `src/tui/input/mod.rs::KeyViewports`
- `src/tui/input/modal.rs::ModalKeyViewports`
- `src/tui/input/modal.rs::handle_session_picker_key`
- `src/tui/mod.rs` viewport construction in event loop
- `src/tui/input/keybindings.rs::help_text`

#### Acceptance Criteria
- Modal consumes `Tab`; prompt text/autocomplete/global pane focus does not change while session picker visible.
- Modal consumes `Shift-Tab` where crossterm delivers `KeyCode::BackTab` with `KeyModifiers::SHIFT`, `KeyCode::BackTab` with empty modifiers, or project-observed equivalent; global primary-agent cycle does not run while session picker visible.
- `Up`/`Down` behavior depends on modal-local focus exactly as PRD says.
- `Enter` selects/dispatches `InputAction::SelectSession` with selected id from either focus.
- `Esc` closes without switching.
- Key release events remain ignored via existing outer input handling.

#### Guardrails
- Do not bypass shared `handle_key_with_all_viewports` ordering.
- Do not change key semantics for other modals.
- Do not add configurable keybindings.

#### Verification
```bash
cargo test session_picker_key
cargo test handle_key
```

### Task 5 — Replace sessions modal geometry/render with expanded two-column layout

#### What
Add sessions-specific expanded modal spec and layout helpers in `src/tui/render/mod.rs`. Render left list and right preview using deterministic Ratatui widgets, no state mutation. Expose helper areas for input/mouse tests.

Recommended helpers:
- `sessions_modal_areas(area) -> Option<SessionModalAreas>` with `text`, `help`, `list`, `preview`, maybe `two_column: bool`.
- `sessions_modal_list_area(area)` delegates to new helper.
- `sessions_modal_preview_area(area)` returns preview content rect.

Suggested modal spec: width ratio 9/10, height ratio 4/5 or 9/10, min 12x5. Use two columns when modal text area is wide enough (for example `>= 50`) and height enough for help + content. On tiny terminals, fall back safely to list-only or vertically stacked minimal view; no panic/invalid rects.

Render details:
- Title `Sessions — Preview` or `Sessions`.
- Help: `Tab focus • Up/Down move/scroll • Mouse wheel scroll • Enter switch • Esc close`.
- Left block/list visibly narrower (`30–40%`) than right preview (`60–70%`) when two columns fit.
- Current marker and selection marker preserved.
- Active focus styling shows exactly list or preview focused.
- Preview labels: `First message`, `Most recent message`; if same event, show one labeled section such as `Only previewable message` or `First / most recent message`.
- Empty preview: `No previewable conversational messages`.
- Error preview: bounded sanitized message such as `Could not read preview: ...`.
- Wrap preview text and apply `Paragraph::scroll((scroll, 0))` using state-render-scroll helper.

#### References
- `src/tui/render/mod.rs::ModalSpec`
- `src/tui/render/mod.rs::draw_sessions_modal`
- `src/tui/render/mod.rs::sessions_modal_list_area`
- `src/tui/render/mod.rs::draw_system_prompt_modal` for scrollable paragraph pattern
- `src/tui/theme.rs` for focus/selection styles
- `src/tui/transcript.rs` render helpers if label/body formatting is reused

#### Acceptance Criteria
- Large terminals render expanded modal using most width/height within safe margins.
- Two columns render when space permits; left list narrower than right preview.
- Small terminals do not panic and do not create invalid overlapping rects.
- List content preserves current marker, selection marker, newest-first order from data, and empty list state.
- Preview content updates when selected row changes because render reads current selected row.
- Preview area scrolls according to clamped preview scroll.
- Render code performs no session file reads and no state mutation.

#### Guardrails
- Keep full-frame deterministic render pattern.
- Do not add snapshot-unstable timestamps or filesystem reads in render.
- Do not hide redaction by relying only on render; sanitize before render too.

#### Verification
```bash
cargo test sessions_modal
cargo test modal_helpers_preserve_existing_centered_geometry
```

### Task 6 — Preserve command submission and session switching semantics

#### What
Update open/refresh paths to build preview-bearing rows and use new viewport rows. Keep `/sessions` command routing provider-safe and switching behavior unchanged.

Specific points:
- `MissionControlApp::open_sessions_modal` should call updated `session_picker_rows` for metadata rows, then load only the selected row preview through bounded helper (`SESSION_PREVIEW_OPEN_MAX_SESSIONS` or equivalent).
- `session_picker_visible_rows` should use new list area helper.
- Selection-change paths should refresh selected preview lazily with explicit event/byte bounds and set `Partial` when limits are hit.
- `execute_prune_sessions_command` refresh should rebuild metadata rows, refresh selected preview only, and clamp selected/scroll/focus/preview scroll.
- `execute_switch_session_command` should stay behavior-preserving: close modal (already closed by input), validate target exists, if active close/unchanged, else open session, read events, drain stale TUI events, reset UI, hydrate history, update footer.

#### References
- `src/tui/mod.rs::open_sessions_modal`
- `src/tui/mod.rs::session_picker_visible_rows`
- `src/tui/mod.rs::submit` branch for `TuiSubmitCommand::Sessions`
- `src/tui/sessions/commands.rs::execute_prune_sessions_command`
- `src/tui/sessions/commands.rs::execute_switch_session_command`
- `src/tui/input/submit_command.rs`

#### Acceptance Criteria
- Submitting `/sessions` returns before provider submission as current code does.
- `/sessions arg` still reports `usage: /sessions`.
- Sessions remain newest-first and active session remains marked.
- Switching selected session still refreshes visible transcript/activity per PRD-0025.
- Switching active session still leaves session history unmutated.
- Prune refresh does not leave stale selection or preview scroll out of bounds.
- Open/refresh paths do not perform unbounded preview reads over every session row.

#### Guardrails
- Do not change classic shell `/sessions` diagnostic.
- Do not change `SessionManager::list()` ordering contract; keep reverse at UI layer.
- Do not change provider worker, event channel capacity, or critical event delivery.

#### Verification
```bash
cargo test selecting_session_switches_current_session_and_hydrates_display
cargo test selecting_active_session_closes_modal_without_mutating_history
cargo test execute_prune_sessions_command_refreshes_picker_and_preserves_display_state
cargo test tui_submit_command
```

### Task 7 — Route mouse wheel and optional list clicks by modal column

#### What
Update `src/tui/input/mouse.rs` sessions-modal branch to hit-test list vs preview content areas before normal pane routing. Mouse wheel over left list moves/clamps selection using visible list height. Mouse wheel over right preview scrolls preview by `MOUSE_WHEEL_SCROLL_ROWS` using preview area height/width. Optionally support left-click on list rows if it is a simple extension of current visible row math; select only, do not switch on click/double-click unless explicitly requested later.

#### References
- `src/tui/input/mouse.rs::handle_mouse_event`
- `src/tui/input/mouse.rs::point_in_rect`
- `src/tui/render/mod.rs::sessions_modal_list_area`
- `src/tui/render/mod.rs::sessions_modal_preview_area` or new `sessions_modal_areas`
- `src/tui/state/modal.rs` list movement and preview scroll helpers

#### Acceptance Criteria
- Wheel over list changes/bounds session selection and keeps row visible.
- Wheel over preview changes preview scroll only; selected row, transcript scroll, activity scroll, detail scroll, prompt scroll, and help scroll remain unchanged.
- Wheel anywhere inside sessions modal blocks pane fallthrough even when it cannot scroll.
- Wheel outside sessions modal while modal visible also blocks pane fallthrough, consistent with current modal-first behavior.
- Optional list click selects visible row and resets preview scroll without switching.

#### Guardrails
- Do not add mouse-only required workflows.
- Do not route modal mouse events to normal pane selection/copy.
- Do not create double-click switch behavior without separate product decision.

#### Verification
```bash
cargo test session_picker_mouse_wheel_scrolls_list_and_blocks_fallthrough
cargo test session_picker_mouse_wheel_at_bounds_is_bounded
cargo test session_picker_preview_mouse_wheel_scrolls_preview_and_blocks_fallthrough
```

### Task 8 — Add focused automated coverage

#### What
Add/update tests across existing modules. Prefer module tests already present in `src/tui/state/modal.rs`, `src/tui/sessions/commands.rs`, `src/tui/input/modal.rs`/`src/tui/input/mod.rs`, `src/tui/input/mouse.rs`, `src/tui/render/mod.rs`, and `src/tui/mod.rs`. Do not create new test topology for one feature.

#### References
- Existing tests in `src/tui/sessions/commands.rs`
- Existing tests in `src/tui/render/mod.rs`
- Existing tests in `src/tui/input/mouse.rs`
- Existing tests in `src/tui/input/mod.rs`
- Existing tests in `src/tui/mod.rs`

#### Acceptance Criteria
Coverage includes:
- Preview extraction: first/most recent user/assistant output, same-event clarity, ignores session title/context cache/hook/tool/diagnostic/provider items, empty state, partial state when event/byte bounds are reached, tolerant read diagnostic/error state.
- Bounded IO: large session with previewable event beyond bounds returns partial/limited state quickly; many irrelevant events do not trigger full-file reads; modal-open test proves only selected/open-budget previews load.
- Malformed payload handling: malformed JSON/payload lines produce sanitized bounded diagnostics or skip behavior per helper contract; no panic and no absolute file paths in preview errors.
- Redaction: API keys, bearer headers, JWT-ish tokens, OAuth/account id/key assignment strings do not appear in preview.
- State: selection clamp, selection change resets preview scroll, focus next/back, preview scroll clamps by wrapped rows, preview focus arrows do not move list.
- Render/layout: expanded modal geometry, two columns, left narrower than right, focus styling/text, labels, empty/error preview, small terminal no panic.
- Keyboard: Tab consumed by modal; BackTab variants (`KeyCode::BackTab` with `SHIFT`, empty modifiers, and any existing project-observed Shift-Tab event shape) consumed by modal; Enter selects from both focus states; Esc closes; list vs preview Up/Down behavior.
- Mouse: left/right wheel routing, no pane fallthrough, list click selection if implemented.
- Provider safety: `/sessions` command opens modal/returns false and does not submit provider prompt; existing no-provider-submission tests remain valid.
- Non-persistence boundary: no modal state fields are added to session/config/cache structs; test through source/type boundaries where practical.

#### Guardrails
- Do not fixture live secrets; use sentinel fake values and assert absence.
- Do not snapshot volatile timestamps or local paths.
- Do not weaken existing tests to make new layout pass.

#### Verification
```bash
cargo test session_preview
cargo test session_preview_large_session_is_bounded
cargo test session_preview_many_irrelevant_events_is_bounded
cargo test session_preview_malformed_payload_is_sanitized
cargo test session_picker
cargo test sessions_modal
cargo test session_picker_mouse
cargo test tui_submit_command
cargo test
```

### Task 9 — Update user-facing docs and help text

#### What
Update shipped docs to describe expanded `/sessions` modal layout, preview semantics, controls, and TUI-only behavior. Keep README concise; add detail in Mission Control docs. Update help text so in-app F1 explains `/sessions` controls.

#### References
- `README.md` supported slash commands table
- `README.md` feature/configuration docs references if needed
- `docs/features/mission-control-tui.md`
- `docs/features/commands-and-interfaces.md`
- `src/tui/input/keybindings.rs::help_text`

#### Acceptance Criteria
- README mentions `/sessions` opens two-column Mission Control switcher with preview and remains TUI-only.
- Mission Control docs describe first/most recent preview content, Tab/Shift-Tab focus, list vs preview Up/Down, mouse wheel column routing, Enter/Esc.
- Commands docs preserve classic shell TUI-only limitation and describe preview modal behavior.
- Help text includes concise sessions modal controls and Shift-Tab terminal caveat if needed.
- Docs do not mention an `mc` binary target.

#### Guardrails
- Do not over-document implementation internals in user docs.
- Do not claim Shift-Tab works universally; note terminal-dependent delivery if needed.
- Do not document raw session payload/event names as user-facing preview content.

#### Verification
```bash
rg -n "/sessions|session switcher|Sessions" README.md docs/features src/tui/input/keybindings.rs
```

### Task 10 — Final implementation verification and manual smoke

#### What
After code/docs changes, run focused tests first, then standard project gates. Perform manual real-TTY smoke for terminal behaviors that automated tests cannot prove reliably.

#### References
- All changed files
- `docs/prd/0053-two-column-session-switcher-preview-modal.md` acceptance criteria
- `README.md`
- `docs/features/mission-control-tui.md`

#### Acceptance Criteria
- Formatting/check/test/clippy pass.
- Focused tests for new behavior pass.
- Manual TTY confirms large modal, small terminal fallback, Tab focus switching, Shift-Tab behavior or documented limitation, mouse wheel routing, preview wrapping/scrolling, Enter switch, Esc close.
- `git diff --check` passes.
- No dead imports/exports/props or unused helpers remain.

#### Guardrails
- Do not skip failed verification; fix or report exact blocker.
- Do not run live provider smoke unless explicitly requested and credentials/network are intended.
- Do not commit unless separately requested.

#### Verification
```bash
cargo fmt --check
cargo check
cargo test session_preview
cargo test session_preview_large_session_is_bounded
cargo test session_preview_many_irrelevant_events_is_bounded
cargo test session_preview_malformed_payload_is_sanitized
cargo test session_picker
cargo test sessions_modal
cargo test session_picker_mouse
cargo test tui_submit_command
cargo test
cargo clippy -- -D warnings
git diff --check
cargo run --bin magi-code -- --help
```

Manual real-TTY smoke:

```bash
cargo run --bin magi-code -- --tui
```

Then create/use several sessions, submit `/sessions`, verify:
- large terminal: modal occupies most available area and shows two columns;
- small terminal: no panic/invalid overlap; fallback remains usable;
- Tab/Shift-Tab focus list/preview as terminal supports;
- list focus `Up`/`Down` changes selected session and preview updates;
- preview focus `Up`/`Down`/wheel scroll preview only;
- list wheel changes selection only;
- `Enter` switches from either focus;
- `Esc` closes without switch.

## ADR Need Verdict

**Verdict: ADR not required for expected implementation.** Work stays inside existing TUI modal state/input/render paths and existing session JSONL read APIs. No new persistence/indexing architecture, config format, external dependency, terminal input abstraction, provider payload path, or broader TUI ownership boundary is planned.

Create or request ADR only if implementation discovers need for any of these:
- persistent session-preview cache/index;
- session JSONL schema/event-format changes;
- new global modal/focus framework replacing local modal handling;
- async/background session preview loader;
- new dependency or terminal input abstraction;
- provider/session replay semantic changes.

## Risks and Mitigations

- **Risk:** Preview IO blocks modal open or key navigation with many/large sessions. **Mitigation:** Do not eager-read all rows; load selected/open-budget previews only, scan first/recent messages with explicit event/byte bounds, and return `Partial` instead of completing unbounded reads.
- **Risk:** `assistant_chunk` preview could show partial/deduplicated text incorrectly. **Mitigation:** Prefer finalized `assistant_output` only; document/test any fallback if needed.
- **Risk:** Mouse wheel could leak through to panes behind modal. **Mitigation:** Keep modal-first branch returning immediately for all sessions-modal mouse events; add regression tests for transcript/activity/detail/help/prompt scroll unchanged.
- **Risk:** Shift-Tab terminal delivery differs. **Mitigation:** Handle crossterm `BackTab` pattern and document terminal-dependent behavior.
- **Risk:** Preview rendering could leak raw payload/secret text. **Mitigation:** Extract only text fields from previewable event types, sanitize/redact before state/render, add sentinel secret absence tests.
- **Risk:** Small terminal layout invalid rect arithmetic. **Mitigation:** Build all rects with saturating math and `Option<Rect>` helpers; test 10x4, 12x5, narrow/wide cases.

## Open Questions / Decisions for Implementer

- Treat `assistant_chunk` as non-previewable unless there are real sessions without `assistant_output` where preview value outweighs partial-output risk.
- Choose final preview truncation and scan limits; suggested starting values: 2,000 chars per message, 256 events per direction, 256 KiB per scan, and one selected-session preview at modal open.
- Decide whether single click on list rows is worth implementing now; if added, select only, no double-click switch.
- Timestamps are out of PRD acceptance and should not be added unless product asks.

## Plan Self-Review

- Contains one executable plan only, written at `docs/plans/session-modal-preview-plan.md`.
- Each task has What, References, Acceptance Criteria, Guardrails, and Verification.
- Plan maps PRD-0053 acceptance criteria to implementation tasks and focused tests.
- Plan preserves repository constraints: no new Cargo binary, no async/dependencies, TUI state display-only, bounded preview extraction, deterministic render, modal events no critical-event loss, no session persistence format changes.
- Planning verification used read/rg-style inspection and git status/diff only; no build/test/lint commands were run during plan creation.
