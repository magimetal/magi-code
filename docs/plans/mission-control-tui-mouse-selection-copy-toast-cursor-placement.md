# Implementation Plan: Mission Control TUI Mouse Selection Copy, Toasts, and Prompt Click Cursor Placement

## Scope and Grounding

Implement PRD-0014 using ADR-0010's accepted architecture:

- Use existing crossterm mouse events and ratatui rendering/state paths under `src/tui/`.
- Add ephemeral TUI-only selection and toast state; do not persist it and do not send it to providers.
- Use an isolated OSC 52 clipboard adapter with existing `base64`; do not add a clipboard crate initially.
- Keep terminal lifecycle ownership in `src/tui/terminal.rs`; do not add a new async runtime or UI framework.
- User-facing success toast text must say `Copied to clipboard`.
- `handle_mouse_event` must remain pure with respect to clipboard I/O: it may update selection/cursor state and return a typed copy request/action, but the `MissionControlApp::run` loop (or an injected app-loop clipboard adapter) performs the clipboard write and converts the `Result` into toast state.
- Transcript copy text policy: copy the logical user-visible transcript text represented by the selected visible range; preserve real newlines, visible speaker/role labels, and visible separators; do not insert artificial newlines solely because ratatui soft-wrapped a long visual row.

Observed versions: Rust 2021 crate; `ratatui = 0.30`, `crossterm = 0.29`, `base64 = 0.22` in `Cargo.toml`.

## Files Likely Touched

- `src/tui/mod.rs`
- `src/tui/input.rs`
- `src/tui/state.rs`
- `src/tui/selection.rs` (new, if separation stays cleaner than adding all logic to `state.rs`)
- `src/tui/clipboard.rs` (new OSC 52 adapter)
- `src/tui/toast.rs` (new, or equivalent small state type in `state.rs`)
- `src/tui/prompt.rs`
- `src/tui/transcript.rs`
- `src/tui/render.rs`
- `src/tui/render_prompt.rs`
- `src/tui/render_transcript.rs`
- `src/tui/theme.rs`
- `src/tui/keybindings.rs`
- `src/tui/AGENTS.md` for local TUI constraints reference only; do not edit the generated file. Follow its display-only/provider-boundary guidance.
- `Cargo.toml` only if tests or implementation prove an existing dependency is insufficient; ADR-0010 says no new dependency for v1.

## Phase 1 — Establish Text Coordinate Mapping Primitives

### Task 1.1 — Add prompt visual-coordinate to byte-index mapping

**What**
- Add or expose a helper in `src/tui/prompt.rs` that maps a click inside the prompt content area to a canonical UTF-8 byte index in `MissionControlState::input`.
- Reuse existing prompt wrapping and cursor logic (`prompt_byte_index_for_visual_position`, `prompt_cursor_visual_position`, `ensure_cursor_visible`, scroll helpers) rather than creating a second wrapping model.
- Account for prompt content-area offsets, `prompt_scroll`, wrapped rows, explicit newlines, clicks past visual row end, wide glyphs, combining-width behavior as currently modeled by `unicode-width`, and valid char boundaries.

**References**
- `src/tui/prompt.rs`
- `src/tui/state.rs`
- `src/tui/render_prompt.rs`
- PRD-0014 acceptance: prompt click placement works with wrapping/scrolling; clicking beyond row end clamps; prompt text is not corrupted.
- ADR-0010 decision: prompt click-to-cursor reuses existing prompt wrapping and Unicode-width cursor logic.

**Acceptance Criteria**
- Clicking a valid prompt text position can be translated into the nearest byte index.
- Clicking beyond a prompt visual row returns the nearest valid row/end position.
- Returned indices are always valid UTF-8 boundaries.
- The helper does not include the prompt cursor glyph, borders, scroll metadata, or styling artifacts.

**Guardrails**
- Do not mutate prompt text from the mapping helper.
- Do not implement naive byte-column math for Unicode.
- Do not clear autocomplete except where existing cursor movement semantics already require it.

**Verification**
- Add unit tests in `src/tui/prompt.rs` for ASCII, newlines, wrapping, wide emoji, combining marks as currently handled, clicks beyond row end, and scrolled prompt content.

### Task 1.2 — Add transcript visible-coordinate to plain-text range mapping

**What**
- Add transcript helpers that derive selectable plain text from the same display source used by rendering: `MissionControlState::transcript_visual_text()` / `transcript_visual_text_with_active_assistant()` and ADR-0009 markdown plain projection.
- Map terminal content coordinates to logical positions in the visible transcript text while accounting for current `transcript_scroll`, content-area offsets, wrapping, and multi-line selection order.
- Support forward and reversed drags within the transcript pane.
- Define copied transcript text explicitly as logical visible text: preserve real newlines from transcript content, visible role labels, and visible separators that are part of the rendered transcript model; exclude artificial line breaks introduced only by terminal soft-wrap.

**References**
- `src/tui/transcript.rs`
- `src/tui/render_transcript.rs`
- `src/tui/state.rs`
- PRD-0014 acceptance: transcript selection copies exact selected transcript text, preserves visible order across wrapped lines and transcript rows, excludes ANSI/control/styling artifacts.
- ADR-0010 implementation impact: transcript selection uses `MissionControlState::transcript_visual_text()` or the current ADR-0009 rendered display model.

**Acceptance Criteria**
- A start/end coordinate pair inside transcript content produces the selected plain text in visible order.
- Soft-wrapped rows do not add synthetic `\n` characters to copied text.
- Real transcript newlines, visible labels, and visible separators inside the selected range are preserved.
- Empty or off-content ranges return no selected text.
- Copied text excludes pane borders, style spans, ANSI/control sequences, and toast text.

**Guardrails**
- Do not persist rendered spans or layout rectangles.
- Do not select hidden provider/tool/internal payloads; only use sanitized user-visible transcript text.
- Do not add brittle full-screen snapshot dependence for the mapping itself.
- Do not copy hidden raw provider/tool payloads to recover logical text; use the sanitized visible transcript model.

**Verification**
- Add unit tests in `src/tui/transcript.rs` or `src/tui/state.rs` for wrapping, transcript scroll, multi-line selection, reversed drag, empty selection, and clamping outside content.
- Add a transcript wrap-policy test proving a long soft-wrapped line copies without artificial soft-wrap newlines while preserving a real newline/visible label or separator when present.

## Phase 2 — Add Ephemeral Selection and Toast State

### Task 2.1 — Add typed selection model

**What**
- Add a small typed selection model, preferably in `src/tui/selection.rs`, with pane enum limited to `Prompt` and `Transcript`, anchor/current text positions, and enough render coordinates or text ranges to highlight the active drag.
- Store active selection state on `MissionControlState` as display-only state.
- Add reducer-style helpers for start drag, update drag, finish drag, cancel/clear selection, selected text extraction, and an explicit no-active-drag release path that returns no copy request.
- Define cross-pane behavior for v1 as cancel or clamp to the starting pane; keep it explicit and tested.

**References**
- `src/tui/state.rs`
- `src/tui/selection.rs` (new)
- `src/tui/input.rs`
- `src/tui/layout.rs`
- PRD-0014 acceptance: selection highlight visible while dragging, limited to selected prompt/transcript range; empty/non-selectable clicks do not copy or show misleading success.
- ADR-0010 decision: selection state tracks pane, anchor/current terminal/text positions, and derived ranges only for current rendered content.

**Acceptance Criteria**
- Drag start in prompt or transcript creates active selection state only for that pane.
- Drag updates change the selected range and renderable highlight metadata.
- Release clears selection regardless of copy success/failure.
- Empty selections produce no copy request.
- `Up`/release without a prior matching left-button `Down` produces no copy request and leaves clipboard/toast state unchanged.

**Guardrails**
- Do not add selection support for activity tree, detail pane, header, status/help bars, or toast text in v1.
- Do not serialize selection state, expose it through `OutputEvent`, or include it in provider/session structures.
- Keep public exports private to `src/tui` unless an outside-file import is required.

**Verification**
- Unit tests for start/update/release lifecycle, reversed selection, cross-pane cancel/clamp behavior, empty selection, no-copy-on-`Up`-without-`Down`, and reset clearing state.

### Task 2.2 — Add transient toast state

**What**
- Add small toast state with message, severity (`success`/`error`), creation/expiry time or deadline, and helpers to show, replace, expire, and clear.
- Add an app-loop helper such as `expire_toast(now) -> bool` that returns whether state changed so the event loop can set `needs_redraw`.
- Store toast state on `MissionControlState` as display-only state.
- Clear toast state on `/new` / `reset_for_new_session()`.

**References**
- `src/tui/state.rs`
- `src/tui/toast.rs` (new, if useful)
- PRD-0014 acceptance: success toast says copied; failure toast appears on clipboard error; toast is short-lived.
- ADR-0010 decision: toast expires from app loop using `Instant`/duration or equivalent tick mechanism and is not sent through output/session/provider/tool paths.

**Acceptance Criteria**
- Successful copy can set `Copied to clipboard`.
- Clipboard failure can set a short error toast.
- Later toast replaces or refreshes earlier toast.
- Expired toast is not rendered.
- Expiry is checked from the app loop on every event poll and cursor-blink/tick wakeup; when a toast expires, the app clears it and sets `needs_redraw = true`.
- Session reset clears toast.

**Guardrails**
- Do not persist toast history or clipboard contents.
- Do not use logs/stdout/stderr for user-facing toast feedback inside alternate screen.

**Verification**
- Unit tests for success/error toast creation, replacement, expiry, and reset clearing.
- App-loop test or focused state-loop test proving expiry during an otherwise idle poll/blink tick triggers redraw.

## Phase 3 — Clipboard Adapter and App-Loop Copy Routing Using OSC 52

### Task 3.1 — Implement isolated OSC 52 clipboard adapter

**What**
- Add `src/tui/clipboard.rs` with a narrow adapter function/trait that writes OSC 52 copy sequences using existing `base64`.
- Keep the adapter injectable or trait-backed enough for tests to simulate success/failure without writing to the real terminal.
- Route clipboard calls from the app loop (`MissionControlApp::run` or a small method it owns), not from render functions and not directly from `handle_mouse_event`.

**References**
- `src/tui/clipboard.rs` (new)
- `src/tui/mod.rs`
- `src/tui/terminal.rs`
- `Cargo.toml`
- PRD-0014 acceptance: successful non-empty selection copies text; failure does not crash and shows failure toast.
- ADR-0010 decision: OSC 52 first, no new clipboard crate, controlled adapter path.

**Acceptance Criteria**
- Non-empty selected text is encoded and emitted as OSC 52 through one controlled adapter.
- Adapter returns `Result<()>` so the UI can distinguish local write errors.
- Tests can inject success/failure without touching a real clipboard.
- The adapter is owned/injected at the app-loop boundary so mouse-event tests can assert typed copy requests independently from terminal clipboard I/O.

**Guardrails**
- Do not add `arboard` or another clipboard crate in v1.
- Do not call `println!`, `eprintln!`, or `dbg!` inside the alternate-screen TUI.
- Do not perform clipboard IO from render code.
- Do not log clipboard contents.

**Verification**
- Unit tests for OSC 52 payload construction using known input, including newline text and non-ASCII text.
- Unit tests for copy success/failure paths through injected adapter.

### Task 3.2 — Add typed copy request/result routing in the app loop

**What**
- Introduce a small typed action/result boundary, for example `MouseAction::CopySelection(String)` or `MouseHandlingResult { copy: Option<CopyRequest>, changed: bool }`, returned from `handle_mouse_event`.
- Ensure `handle_mouse_event` may update selection/cursor state and compute selected text, but must not call the clipboard adapter or write OSC 52 directly.
- In `MissionControlApp::run`, when a copy request is returned, call the injected/owned clipboard adapter and update toast state from `Result`: success shows `Copied to clipboard`; failure shows an error toast; empty requests are ignored.
- Clear selection on release before/after result handling as specified by state helpers, but keep prompt/transcript data unchanged.

**References**
- `src/tui/mod.rs`
- `src/tui/input.rs`
- `src/tui/state.rs`
- `src/tui/clipboard.rs` (new)
- `src/tui/AGENTS.md` display-only/provider-boundary constraints
- ADR-0010 decision: copy through controlled adapter path; no render/provider/session copy side effects.

**Acceptance Criteria**
- `handle_mouse_event` returns a typed copy request/action for non-empty release selections and performs no clipboard I/O.
- `MissionControlApp::run` or an app-loop-owned method is the only production path that invokes the clipboard adapter.
- Success, failure, and empty/no-request paths are distinguishable in tests.
- Clipboard errors never panic and result in a failure toast while preserving TUI usability.

**Guardrails**
- Do not write OSC 52 from render code, transcript/prompt mapping helpers, or raw mouse handlers.
- Do not log clipboard contents or include selected text in error/status diagnostics.
- Do not route copy requests through provider/session/output channels.

**Verification**
- Add unit tests where `handle_mouse_event` returns a typed copy action for a non-empty selection but does not touch a fake clipboard.
- Add app-loop or method-level tests injecting a fake clipboard adapter for success and failure, asserting toast state is updated from `Result`.
- Add empty-selection and `Up`-without-`Down` tests asserting no adapter call and no misleading success toast.

## Phase 4 — Wire Mouse Input and Prompt Click Placement

### Task 4.1 — Extend mouse routing for down/drag/up

**What**
- Extend `handle_mouse_event` in `src/tui/mod.rs` beyond wheel events to handle `MouseEventKind::Down`, `Drag`, and `Up` for left button interactions in prompt/transcript text areas.
- Shape the handler to return the typed action/result from Task 3.2; it must not perform clipboard writes directly.
- Use `render::layout_for` and `render::content_text_area_for_pane` for pane hit-testing and coordinate normalization.
- Preserve existing wheel behavior for transcript, activity tree, detail, prompt, and help panes.
- Ignore right/middle/unsupported mouse events safely.

**References**
- `src/tui/mod.rs`
- `src/tui/input.rs`
- `src/tui/layout.rs`
- `src/tui/render.rs`
- `src/tui/state.rs`
- PRD-0014 acceptance: non-selectable chrome ignored; no regressions to existing scrolling and keyboard behavior.
- ADR-0010 implementation impact: extend `handle_mouse_event` beyond wheel routing.

**Acceptance Criteria**
- Left-button down in prompt/transcript text content starts candidate selection state.
- Drag updates active selection/highlight.
- Release on a non-empty selection returns a typed copy request, clears highlight, and lets the app loop show the appropriate toast after adapter `Result`.
- Mouse events on chrome or unsupported panes do not overwrite clipboard.
- `MouseEventKind::Up` without a prior matching left-button `Down` is a no-op for copy/toast.
- Existing wheel scrolling tests continue passing.

**Guardrails**
- Do not make mouse required for any core workflow.
- Do not route selection events through provider/session output channels.
- Do not block provider worker/event drains with long clipboard work.
- Do not call the clipboard adapter from `handle_mouse_event`; keep I/O at the app-loop adapter boundary.

**Verification**
- Add/extend unit tests near existing mouse tests in `src/tui/mod.rs` for prompt/transcript drag lifecycle, non-selectable panes, empty clicks, no-copy-on-`Up`-without-`Down`, typed copy action returned for non-empty release, and wheel behavior regression.

### Task 4.2 — Implement prompt click-to-cursor placement

**What**
- Treat left-button down/up without an active non-empty drag inside prompt content as cursor placement.
- Move `MissionControlState::prompt_cursor` to the mapped byte index, set focus to input, clear prompt target column as needed, make cursor visible, and call existing auto-reveal behavior.
- Do not submit, edit, or clear prompt text.

**References**
- `src/tui/mod.rs`
- `src/tui/input.rs`
- `src/tui/state.rs`
- `src/tui/prompt.rs`
- PRD-0014 acceptance: clicking valid prompt text moves cursor; clicking beyond row end clamps; wrapping/scrolling works; no submit/text mutation/provider change.
- ADR-0010 decision: clicking inside prompt focuses prompt, moves `prompt_cursor`, makes cursor visible, and does not submit or mutate prompt text.

**Acceptance Criteria**
- Click in prompt moves cursor to nearest canonical character position.
- Click beyond visual row end clamps to nearest valid row/end.
- Prompt text remains unchanged.
- Typing after click inserts at the clicked position.

**Guardrails**
- Do not reuse drag release code in a way that copies on empty clicks.
- Do not alter `/new`, `/quit`, keyboard navigation, or prompt submission semantics.

**Verification**
- Unit tests for click placement at beginning/middle/end, wrapped row, scrolled row, beyond row end, and Unicode cases.

## Phase 5 — Render Selection Highlight and Toast

### Task 5.1 — Render active selection highlight in prompt and transcript

**What**
- Update `render_prompt.rs` and `render_transcript.rs` to apply highlight style only to selected text ranges while dragging.
- Keep cursor glyph styling separate from prompt selected text; selected copy must never include the cursor glyph.
- Add theme styling in `theme.rs` if no suitable existing style exists.

**References**
- `src/tui/render_prompt.rs`
- `src/tui/render_transcript.rs`
- `src/tui/theme.rs`
- `src/tui/state.rs`
- PRD-0014 acceptance: highlight visible while dragging and limited to selected prompt/transcript text range.
- ADR-0010 decision: render selected text with inverted/highlight style while dragging.

**Acceptance Criteria**
- Active prompt selection is visibly highlighted only over selected prompt text.
- Active transcript selection is visibly highlighted only over selected transcript text.
- Highlight disappears immediately after release/copy attempt.
- Existing Markdown/code styles remain readable outside selected range.

**Guardrails**
- Do not include borders, titles, cursor glyphs, scroll labels, or status text in selection highlight.
- Do not perform mapping-heavy work in render if it can be derived during state update.
- Keep small terminal areas guarded.

**Verification**
- Add focused ratatui `TestBackend` render tests that assert highlight style appears on selected cells and is absent after clear, without broad fragile full-screen snapshots.

### Task 5.2 — Render toast overlay/widget

**What**
- Add toast rendering in `render.rs` or a small `render_toast.rs`, after base panes and before/after autocomplete/help according to z-order.
- Place toast near bottom/status or prompt/status region without permanently covering prompt editing; use `Clear` if overlaying existing cells.
- Render success text exactly `Copied to clipboard`.

**References**
- `src/tui/render.rs`
- `src/tui/render_prompt.rs`
- `src/tui/render_header.rs`
- `src/tui/theme.rs`
- PRD-0014 acceptance: success/failure toast visible and short-lived.
- ADR-0010 decision: small display-layer widget or overlay anchored unobtrusively.

**Acceptance Criteria**
- Success toast with `Copied to clipboard` renders after successful non-empty copy.
- Failure toast renders after adapter error.
- Expired/cleared toast does not render.
- The app loop clears expired toast on poll/blink tick and requests redraw so stale toast cells disappear promptly.
- Toast does not become selectable text.

**Guardrails**
- Do not obscure help/modal semantics unpredictably; define z-order explicitly.
- Do not render toast by writing directly to stdout/stderr.

**Verification**
- Add `TestBackend` render tests for toast present/absent and small terminal tolerance.
- Add/apply a focused event-loop expiry test proving stale toast removal sets redraw; do not rely only on render absence helpers.

## Phase 6 — State Isolation and Regression Coverage

### Task 6.1 — Confirm display-only boundaries

**What**
- Audit implementation to ensure selection, toast, clipboard contents, and layout-derived state remain inside `src/tui` display state only.
- Confirm no changes to session JSONL schemas, provider request bodies, `OutputEvent`, `ActivityEvent`, tool payloads, or classic print/shell behavior.

**References**
- `src/tui/state.rs`
- `src/tui/AGENTS.md`
- `src/output.rs`
- `src/agent_runner.rs`
- `src/sessions/`
- PRD-0014 acceptance: JSONL/provider payloads contain no TUI artifacts.
- ADR-0010 follow-on constraints: no persistence/provider payload changes.

**Acceptance Criteria**
- No TUI selection/toast/clipboard types are referenced from provider/session/tool payload paths.
- `/new` and normal reset paths clear TUI-only state without changing durable session contents.

**Guardrails**
- Do not expand this task into provider/session refactors.
- Do not add public crate exports for internal TUI types unless an outside-file import exists.

**Verification**
- Add targeted tests if current test seams allow proving reset clears state.
- Manually inspect diffs for absence of provider/session schema or payload changes.

### Task 6.2 — Update help copy only if needed

**What**
- If the implementation changes discoverable mouse behavior text, update `src/tui/keybindings.rs` help/status copy to mention drag-copy and prompt click placement tersely.

**References**
- `src/tui/keybindings.rs`
- PRD-0014 acceptance: mouse selection does not regress keyboard workflows.

**Acceptance Criteria**
- Help text remains terse and truthful.
- It does not imply clipboard success is guaranteed in unsupported terminals.

**Guardrails**
- Do not document an in-repo `mc` binary; per `AGENTS_CUSTOM.MD`, the crate ships `magi-code` only.
- Do not add README updates unless user-visible CLI flags or shipped command contracts change; this is TUI behavior under existing mode.

**Verification**
- Existing help render tests continue to pass; add a focused assertion only if help text changes.

## Verification Plan

Run after implementation, in this order:

1. Targeted unit tests for new helpers first, for example:
   - `cargo test tui::prompt`
   - `cargo test tui::transcript`
   - `cargo test tui::selection` if a new module is added
   - `cargo test tui::clipboard` if a new module is added
   - targeted mouse routing/app-loop copy tests for typed copy requests, injected clipboard success/failure, empty selection, and `Up` without `Down`
2. Full repository checks requested by caller:
   - `cargo fmt --check`
   - `cargo check`
   - `cargo test`
3. Manual real-TTY validation with the actual `magi-code` TUI path:
   - Drag-select transcript text; release; confirm clipboard content, highlight clears, and `Copied to clipboard` toast appears.
   - Drag-select prompt text; release; confirm exact clipboard content excludes cursor glyph/borders/wrap artifacts.
   - Attempt empty click and non-selectable chrome drag; confirm clipboard is not overwritten and no misleading success toast appears.
   - Simulate or inject clipboard failure where practical; confirm TUI remains usable and failure toast appears.
   - Confirm a soft-wrapped transcript selection copies logical visible text without artificial wrap newlines while preserving real newlines/labels/separators.
   - Click prompt positions across wrapped text, scrolled prompt viewport, beyond row end, and Unicode text; confirm cursor placement and subsequent typing location.
   - Verify keyboard prompt navigation/editing, transcript wheel scroll, `/new`, and `/quit` still work.
   - Verify exit restores terminal mouse behavior.
4. Boundary validation:
   - Inspect any changed files under `src/sessions`, `src/providers`, `src/output.rs`, and provider request paths; expected change is none.
   - Inspect generated JSONL/provider payloads only if an implementation path unexpectedly touches those boundaries.

## Risks and Blockers

- OSC 52 success detection is terminal-dependent; local writes may succeed while the terminal refuses clipboard update. Mitigation: adapter reports local write errors, manual real-TTY validation is required, and failures show a truthful error toast when detectable.
- Coordinate mapping around ratatui word wrapping, prompt cursor glyph insertion, wide glyphs, and markdown-rendered transcript text is the highest correctness risk. Mitigation: reuse existing wrapping helpers, define transcript soft-wrap copy policy as logical visible text with no artificial wrap newlines, and add focused mapping tests before rendering polish.
- Mouse drag events can conflict with terminal-native selection expectations. Mitigation: keep behavior limited to prompt/transcript selectable text and preserve keyboard-only workflows.
- Rendering highlight over styled markdown can become brittle if it tries to reconstruct styles after wrapping. Mitigation: derive selection over plain visible text and keep render tests focused on essential selected-cell behavior.
- Very small terminal panes may have zero usable content area. Mitigation: guard all coordinate mapping/render overlay code with existing `content_text_area_for_pane` dimensions and no-op safely.

## Explicit Non-Goals

- No new clipboard crate for v1.
- No persistence or provider payload changes.
- No activity/detail/header/status/help/toast selection.
- No keyboard selection shortcuts, paste changes, clipboard history, or rich-text clipboard formats.
- No new async runtime, component framework, or broad TUI refactor.
