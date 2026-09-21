# src/tui Audit Repairs Implementation Plan

## Objective
Repair the previously reported `src/tui` quality issues with minimal synchronous Rust changes, while preserving the user's ability to inspect complete assistant activity detail.

## Source Evidence Read
- `src/AGENTS.md`
- `src/tui/AGENTS.md`
- `docs/AGENTS.md`
- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/render.rs`
- `src/tui/terminal.rs`
- `src/output.rs`
- `src/tool_display.rs`
- `Cargo.toml`

## Expected Changed Files
- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/render.rs`
- `src/tui/terminal.rs`
- `src/output.rs` only if a shared redaction helper must be reused or exposed to TUI code
- `Cargo.toml` only if Unicode display width support is added via a small crate such as `unicode-width`
- `README.md` only if slash command or TUI-visible behavior text changes materially
- `tests/foundation.rs` only if README/user-facing command expectations are changed

## Non-Goals / Constraints
- Do not convert TUI to async.
- Do not rewrite provider/session/shell execution paths.
- Do not change CLI or shell behavior except preserving consistency where TUI displays the same data.
- Do not increase event channel capacity as a substitute for backpressure correctness.
- Do not persist TUI display-only state.
- Do not remove the ability to view complete assistant activity detail.

## Ordered Tasks

### 1. Make TUI worker shutdown bounded and observable; avoid detached finished workers
**What**
- Replace `MissionControlApp::cancel_active_worker`'s current "cancel then leave thread behind if not finished" behavior with explicit bounded shutdown semantics:
  - set the cooperative cancellation flag;
  - if `JoinHandle::is_finished()` is already true, join immediately and clear `worker`/`active_run`;
  - if the worker is still running, do not block the UI indefinitely waiting for provider/tool code that may ignore cancellation.
- For still-running cancellation, choose one implementation-ready path:
  1. introduce provider/tool-level cancellation support that gives `cancel_active_worker` a bounded join guarantee; or
  2. explicitly surface a status/diagnostic limitation that the provider worker is still running and cannot be safely joined without hang risk, while keeping the UI responsive and making the remaining worker state observable.
- Do not claim a guarantee that a live provider worker is joined unless the implementation adds a real bounded cancellation mechanism beneath it.
- Preserve the existing non-blocking path for normal completed workers via `join_completed_worker`.

**References**
- `src/tui/mod.rs`: `WorkerState`, `MissionControlApp::run`, `join_completed_worker`, `cancel_active_worker`, worker spawn body, app-loop status handling for cancellation diagnostics.
- Provider/tool execution call sites reached by the worker spawn body only if implementing provider-level cancellation support.

**Acceptance Criteria**
- Already-finished cancellation: when `cancel_active_worker` is called and `JoinHandle::is_finished()` is true, the worker handle is joined exactly once, `worker` is cleared, and `active_run = false` without waiting on UI events.
- Still-running cancellation: when cancellation is requested while the worker is not finished, `cancel_active_worker` sets the cancellation flag and returns without indefinite blocking.
- If still-running workers remain unjoined because provider/tool code lacks bounded cancellation, the UI surfaces an explicit limitation/status instead of pretending shutdown fully joined the worker.
- If provider/tool-level cancellation is added, tests prove the live worker exits and joins within a bounded timeout controlled by the test; no production path waits forever.
- Normal run completion still sets `active_run = false` after `RunFinished` is drained, and the app loop still opportunistically joins already finished workers.

**Guardrails**
- Do not block forever on `JoinHandle::join`, channel send, provider call, or tool execution while attempting shutdown.
- Do not replace a detached-worker risk with an indefinite UI/process hang.
- Do not claim impossible shutdown guarantees for provider calls that do not support cancellation.
- Do not use `JoinHandle::detach`-style behavior or silently drop an already finished `WorkerState` without joining it.
- Do not introduce broad provider cancellation redesign unless required to meet bounded live-worker join semantics.

**Verification**
- Add/update unit tests in `src/tui/mod.rs` for:
  - already-finished cancellation joins exactly once, clears `worker`, and clears `active_run`;
  - still-running cancellation sets cancellation and returns promptly without joining/hanging when the worker has not finished;
  - if provider-level cancellation is implemented, a still-running test worker observes cancellation and joins within a bounded test timeout;
  - limitation/status reporting is emitted when a still-running worker cannot be safely joined.
- Run: `cargo test tui::tests:: --lib`.
- Run: `cargo test --lib`.

### 2. Align TUI preview redaction with CLI/tool display redaction
**What**
- Replace TUI-local weak token redaction in `src/tui/state.rs` with the shared redaction behavior from `src/output.rs` (`redact_sensitive_text`) after stripping terminal control sequences.
- Keep control-sequence stripping TUI-local because it is display hygiene.
- Ensure tool-result previews, transcript text, assistant deltas, and activity deltas all go through the same sanitize path used today, but backed by the stronger shared redactor.

**References**
- `src/tui/state.rs`: `sanitize_preview`, `redact`, `push_redacted_token`, tests around `preview_is_sanitized_and_bounded`.
- `src/output.rs`: `redact_sensitive_text`, existing redaction tests.
- `src/tool_display.rs`: existing CLI/tool rendering redaction behavior for comparison.

**Acceptance Criteria**
- TUI display sanitization redacts bearer tokens, API keys, password/secret/token key-value pairs, and existing long mixed tokens at least as well as `redact_sensitive_text`.
- ANSI/control sequences are still stripped before display.
- Token/count-like non-secret fields such as `input_tokens=42` remain visible consistently with `src/output.rs` tests.

**Guardrails**
- Do not duplicate the full regex redaction logic in `src/tui/state.rs`.
- Do not redact benign numeric status fields into useless output.
- Do not alter raw session/provider payloads; this is display-only.

**Verification**
- Add/update `src/tui/state.rs` tests proving TUI redacts the same common secret shapes covered in `src/output.rs` and strips ANSI.
- Run: `cargo test tui::state::tests:: --lib`.
- Run: `cargo test output::tests::redact_sensitive_text_handles_common_secret_shapes_without_counts --lib`.

### 3. Guarantee final run completion/status delivery under channel saturation
**What**
- Treat `TuiEvent::RunFinished`, `TuiEvent::Done`, and final error/status events as critical completion events that cannot be silently lost.
- Repair the worker completion sequence so a saturated channel cannot leave `active_run = true` indefinitely.
- Prefer a small helper for completion sending that reports failure and still attempts `RunFinished`; if channel saturation makes delivery impossible, ensure the UI can observe worker completion via `JoinHandle::is_finished()` in the app loop before accepting/rejecting future prompts.

**References**
- `src/tui/mod.rs`: `TuiEvent`, `send_critical`, `drain_tui_events`, `MissionControlApp::run`, `MissionControlApp::submit`, worker completion branches.
- `src/tui/events.rs`: current critical vs best-effort event classifications.

**Acceptance Criteria**
- If `Done` or final error cannot be sent because the channel is full, `RunFinished` handling cannot be permanently lost as the only path to clear `active_run`.
- App loop opportunistically joins an already finished worker even when no `RunFinished` event is drained.
- Existing best-effort assistant/activity deltas can still drop under pressure.
- Critical event failures are surfaced as status errors when possible.

**Guardrails**
- Do not make high-volume deltas blocking.
- Do not increase channel capacity to hide the bug.
- Do not deadlock provider/tool progress waiting forever for the UI channel.

**Verification**
- Add/update unit tests in `src/tui/mod.rs` for:
  - saturated channel returns an error for critical sends;
  - a finished worker is joined/cleared even without receiving `RunFinished`;
  - final `AssistantComplete`/`ToolResult` remain critical through `TuiOutputSink`.
- Run: `cargo test tui::tests::critical_reports_saturation_without_deadlock --lib`.
- Run: `cargo test tui::tests:: --lib`.

### 4. Restrict slash autocomplete to commands actually supported by TUI submit handling
**What**
- Stop building autocomplete candidates from every `CommandRegistry::list()` entry unless TUI can execute that command.
- Include `/new` and `/quit` as supported TUI commands.
- For unsupported shell built-ins such as `/model`, `/login`, `/logout`, `/session`, `/compact`, `/resume`, either exclude them from TUI autocomplete or add explicit TUI handling. Minimal repair should exclude unsupported commands.
- Preserve skill command suggestions only if TUI submit actually supports them; otherwise exclude them too.

**References**
- `src/tui/mod.rs`: construction of `autocomplete_candidates`, `is_new_session_command`, submit handling, `/quit` exit handled through input.
- `src/tui/input.rs`: autocomplete application and `/quit` key handling.
- `src/commands/mod.rs`: command registry list includes more commands than TUI executes.
- `src/tui/render.rs`: autocomplete popup rendering.

**Acceptance Criteria**
- TUI autocomplete does not suggest commands that will be submitted as ordinary provider prompts or otherwise fail due to absent TUI handling.
- `/new` remains suggested and executable.
- `/quit` remains discoverable if it is considered a TUI-supported command.
- Existing shell/CLI command registry behavior is unchanged outside TUI.

**Guardrails**
- Do not move shell command execution authority into autocomplete.
- Do not remove commands from `CommandRegistry` globally.
- Do not change skill invocation semantics unless TUI already supports them.

**Verification**
- Add/update tests in `src/tui/mod.rs` or `src/tui/input.rs` proving unsupported registry commands are absent from TUI autocomplete candidates while `/new` and `/quit` remain available.
- Run: `cargo test tui::input::tests:: --lib`.
- Run: `cargo test tui::tests:: --lib`.
- If README changes: run `cargo test --test foundation`.

### 5. Replace char-count width math with Unicode display width calculations
**What**
- Use display width, not `.chars().count()`, for transcript/detail/prompt visual row calculations and prompt cursor movement over wide or zero-width Unicode.
- Add a small dependency such as `unicode-width` only if no existing dependency exposes the needed width calculation.
- Keep byte-index safety by continuing to use char boundaries for string mutation.

**References**
- `Cargo.toml`: dependency addition if needed.
- `src/tui/state.rs`: `wrapped_visual_rows`, `prompt_cursor_visual_position`, `prompt_byte_index_for_visual_position`, `prompt_visual_row_ranges`, `push_prompt_line_rows`, prompt movement tests.
- `src/tui/render.rs`: wrapping assumptions via `Paragraph::wrap`.

**Acceptance Criteria**
- Wide characters such as `🙂` or CJK count as two columns for wrapping/cursor row calculations.
- Combining marks / zero-width code points do not inflate visual width as normal printable columns.
- Cursor byte positions remain valid UTF-8 boundaries.
- Existing ASCII prompt navigation behavior remains unchanged.

**Guardrails**
- Do not rewrite rendering widgets or introduce custom text layout engine beyond the existing helper functions.
- Do not use byte length as display width.
- Do not break prompt editing for multi-byte characters.

**Verification**
- Add tests in `src/tui/state.rs` for:
  - wrapped rows with wide emoji/CJK;
  - prompt cursor movement across wide characters;
  - combining mark/zero-width behavior if supported by chosen width helper;
  - existing ASCII tests remain passing.
- Run: `cargo test tui::state::tests::prompt --lib`.
- Run: `cargo test tui::state::tests::transcript --lib`.
- Run: `cargo test --lib`.

### 6. Preserve complete assistant activity detail while bounding only expensive transient render paths
**What**
- Do not truncate the stored raw assistant activity `preview` in `ActivityNode` for `ActivityKind::Assistant`; keep the current user-visible capability to inspect the full assistant activity detail.
- If performance repair is needed, add a separate render-only/detail-text slicing path that limits the string handed to `ratatui::Paragraph` during ordinary rendering while retaining full raw text in state and providing a deterministic way to scroll/access the full detail.
- Preferred minimal implementation: keep no storage truncation for assistant activity detail, add tests documenting this as intentional, and only optimize if profiling or tests expose render-path cost. Existing code already skips `MAX_PREVIEW_CHARS` truncation for assistant activity in `append_preview`.
- If adding render-only slicing, expose an indicator such as `render window: use detail scroll to inspect full output`; slicing must be based on scroll position and must not remove underlying content.

**References**
- `src/tui/state.rs`: `ActivityNode.preview`, `append_preview`, `selected_activity_text`, `detail_visual_rows`, `detail_render_scroll`, current test `assistant_activity_preview_is_not_truncated_in_detail_panel`.
- `src/tui/render.rs`: `draw_detail`, `Paragraph::new(state.selected_activity_text())`, `.scroll(...)`.

**Acceptance Criteria**
- Full assistant activity preview remains stored in `MissionControlState.nodes[id].preview`.
- `selected_activity_text()` for assistant activity can still include the complete detail, unless a separate render-only API is introduced; in that case, a full-detail accessor remains tested and available.
- No `preview truncated` warning appears for assistant activity solely because of length.
- Tool and shell previews remain bounded as they are today.

**Guardrails**
- Do not apply `MAX_PREVIEW_CHARS` to `ActivityKind::Assistant` stored preview.
- Do not replace full detail with a summary-only view.
- Do not persist assistant preview display state.
- Do not hide the full text behind an external file or CLI-only path.

**Verification**
- Keep/update `src/tui/state.rs::assistant_activity_preview_is_not_truncated_in_detail_panel`.
- Add a regression test that a long assistant preview remains fully present after multiple deltas and after detail scroll calculations.
- If render-only slicing is implemented, add a `src/tui/render.rs` or `src/tui/state.rs` test proving the underlying full detail remains accessible while the rendered string is bounded.
- Run: `cargo test tui::state::tests::assistant_activity_preview --lib`.
- Run: `cargo test tui::render::tests:: --lib` if render code changes.

### 7. Add terminal lifecycle coverage without changing terminal behavior
**What**
- Refactor `TerminalGuard` just enough to unit-test lifecycle sequencing through injectable operations or a small internal trait/function table.
- Cover successful enter/drop and failed alternate-screen/mouse setup cleanup.
- Preserve current raw mode, alternate screen, and mouse capture behavior.

**References**
- `src/tui/terminal.rs`: `TerminalGuard::enter`, `Drop`.
- `src/tui/mod.rs`: `run_tui` guard ownership.

**Acceptance Criteria**
- On successful enter, drop attempts `DisableMouseCapture`, `LeaveAlternateScreen`, and `disable_raw_mode`.
- If alternate-screen/mouse setup fails after raw mode is enabled, cleanup attempts to restore terminal state before returning error.
- `run_tui` still owns the guard for the full app lifetime.

**Guardrails**
- Do not make terminal lifecycle global mutable state in production.
- Do not panic on cleanup failures.
- Do not change crossterm command order unless a test documents why.

**Verification**
- Add unit tests in `src/tui/terminal.rs` using injected fake terminal operations.
- Run: `cargo test tui::terminal::tests:: --lib`.
- Run: `cargo test --lib`.

### 8. Optionally tighten `pub(crate)` TUI state surface after repairs
**What**
- After functional repairs, review `MissionControlState`, `ActivityNode`, and helper visibility for fields/functions that no longer need direct crate-wide mutation.
- Prefer narrow methods over public crate fields only where call sites are already local and tests remain clear.

**References**
- `src/tui/state.rs`: `MissionControlState`, `ActivityNode`, helper functions.
- `src/tui/input.rs`, `src/tui/render.rs`, `src/tui/mod.rs`: direct field access call sites.

**Acceptance Criteria**
- Any visibility reduction compiles without broad call-site churn.
- Tests still exercise behavior through stable methods where practical.
- No production behavior changes.

**Guardrails**
- Do not turn this into a broad state encapsulation rewrite.
- Do not obscure tests with excessive boilerplate.
- Skip this task if it causes more churn than value.

**Verification**
- Run: `cargo test tui::state::tests:: --lib`.
- Run: `cargo test tui::input::tests:: --lib`.
- Run: `cargo test tui::render::tests:: --lib`.

## Final Verification Sequence
1. `cargo fmt --check`
2. `cargo test tui::state::tests:: --lib`
3. `cargo test tui::input::tests:: --lib`
4. `cargo test tui::render::tests:: --lib`
5. `cargo test tui::terminal::tests:: --lib`
6. `cargo test tui::tests:: --lib`
7. `cargo test output::tests::redact_sensitive_text_handles_common_secret_shapes_without_counts --lib`
8. `cargo test --lib`
9. `cargo test --test foundation` only if README or user-facing command documentation changes

## Item 6 Preservation Strategy
The implementation should preserve complete assistant activity detail by treating full assistant text as state data, not as a disposable preview. Only expensive transient rendering may be bounded, and only if the full raw assistant detail remains in memory and accessible through the detail view/scroll model. Current source already documents the intended behavior via `assistant_activity_preview_is_not_truncated_in_detail_panel`; the repair should strengthen that guarantee rather than reverse it.

## Risks / Unknowns
- `unicode-width` may be needed because current dependencies do not visibly expose display-width helpers.
- Joining a live provider worker on exit can block if the provider call ignores cancellation; implement only bounded join semantics. If bounded live-worker join cannot be guaranteed without provider/tool cancellation support, surface that limitation explicitly instead of blocking indefinitely or claiming full shutdown.
- Slash command support in TUI is intentionally narrower than `CommandRegistry`; if product intent is to execute all built-ins in TUI, that is a separate feature expansion.
