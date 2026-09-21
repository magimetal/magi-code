# Mission Control TUI Phase 4 Implementation Plan

## Objective

Implement Phase 4 of the visual output roadmap: an opt-in, rich Unicode ratatui Mission Control TUI for interactive terminal sessions, while preserving classic line mode, `--print`, non-TTY behavior, and JSONL/provider semantics.

This plan is grounded in:

- PRD-0004: `docs/prd/0004-opt-in-mission-control-tui.md`
- ADR-0007: `docs/adr/0007-opt-in-ratatui-mission-control-tui.md`
- Roadmap: `docs/plans/visual-output-tui-roadmap.md`
- Existing implementation seams: `src/output.rs`, `src/agent.rs`, `src/subagents/mod.rs`, `src/cli/mod.rs`, `src/shell.rs`, `src/lib.rs`, `Cargo.toml`

## Current Baseline

Observed from repository inspection:

- Phase 1/2 output seams exist in `src/output.rs` with `OutputEvent`, `OutputRenderer`, `PlainOutputRenderer`, `RichTranscriptRenderer`, `CliRenderer`, and `ToolDisplaySummary`.
- `src/agent.rs` accepts an `AgentOutputSink` and emits `OutputEvent::SessionHeader`, `UserPrompt`, `AssistantDelta`, and final `ToolResult` events without changing provider continuation or session recording.
- `src/cli/mod.rs` owns CLI parsing, print-mode routing, interactive-mode routing, TTY checks, renderer selection, provider/tool construction, and `parallel_subagents` tool wiring.
- `src/shell.rs` owns classic REPL behavior and rustyline-based TTY line editing.
- `src/subagents/mod.rs` runs `parallel_subagents` on worker threads with stable child IDs like `g1`, `g2`, etc., but currently returns only final aggregate output to the parent tool result.
- `Cargo.toml` currently includes `rustyline` but not `ratatui`, `crossterm`, or `crossbeam-channel`.

## Non-Negotiable Constraints

- Do not make the TUI the default. It must be explicit: `mc --tui` / `magi-code --tui`.
- Preserve default classic line mode, `--print`, trailing prompt print behavior, non-TTY output, and `NO_COLOR` expectations.
- Preserve JSONL session semantics. TUI-only lifecycle events, box drawing, ANSI, focus markers, expansion state, elapsed labels, progress text, and Unicode status symbols must not be persisted.
- Preserve provider-facing tool results and continuation payloads as raw runtime output.
- Do not introduce Tokio or an async runtime. Use synchronous worker/event boundaries.
- Use bounded channels and define backpressure behavior explicitly.
- Redact or omit secrets from display previews and diagnostics.
- Keep the MVP bounded: no full diff editor, no live cancellation/rerun, no persisted UI state, no full sessions browser, no live bash stdout/stderr streaming in first pass unless it is demonstrably low-risk.
- Explicitly schedule live bash stdout/stderr streaming as the immediate post-MVP follow-up.

## Slice 1 — Dependencies, Module Boundary, and CLI Flag

### What

Add the opt-in launch surface and isolate the TUI subsystem behind a new internal module.

Implementation steps:

1. Add dependencies to `Cargo.toml`:
   - `ratatui` for widgets/layout/rendering.
   - `crossterm` for terminal backend, raw mode, alternate screen, and input events.
   - `crossbeam-channel` for bounded runtime-free event delivery.
2. Before adding dependencies, review current crate versions, license compatibility, MSRV implications, and transitive dependency risk; record the selected versions/rationale in the implementation summary.
3. Add `#[arg(long, help = "Launch the opt-in Mission Control TUI for interactive terminal sessions")] pub tui: bool` to `CliArgs` in `src/cli/mod.rs`.
4. Route `--tui` only when both stdin and stdout are TTYs and no trailing prompt/`--print` path is requested.
5. Fail unsupported `--tui` combinations before session creation, provider setup, tool runtime construction, or alternate-screen/raw-mode initialization:
   - `--tui --print`
   - `--tui <PROMPT...>` for first MVP, unless implementation intentionally supports one-shot TUI prompt entry.
   - `--tui` with non-TTY stdin/stdout.
6. Add `mod tui;` to `src/lib.rs` as crate-private.
7. Create initial files:
   - `src/tui/mod.rs`
   - `src/tui/events.rs`
   - `src/tui/state.rs`
   - `src/tui/render.rs`
   - `src/tui/input.rs`
   - `src/tui/terminal.rs`
8. Add a narrow launch function, for example `crate::tui::run_tui(...)`, called from `src/cli/mod.rs` only after unsupported `--tui` combinations have already failed plainly.

### References

- `Cargo.toml`
- `src/cli/mod.rs`
- `src/lib.rs`
- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/tui/render.rs`
- `src/tui/input.rs`
- `src/tui/terminal.rs`
- PRD-0004 acceptance criteria for opt-in TUI and classic/print preservation.
- ADR-0007 dependency and channel decisions.

### Acceptance Criteria

- `mc --tui` and `magi-code --tui` enter the new TUI launch path only in interactive TTY sessions.
- `mc`, `magi-code`, `mc --print "..."`, and `mc "..."` keep the existing behavior and output shape.
- `--tui --print`, `--tui <prompt>`, and non-TTY `--tui` fail before session creation/provider setup with plain, actionable errors and no terminal control sequences.
- New dependencies are used only by the TUI subsystem or TUI launch boundary.
- Dependency version and license choices for `ratatui`, `crossterm`, and `crossbeam-channel` are reviewed and documented in the implementation summary.

### Guardrails

- Do not alter provider selection/auth rules.
- Do not move classic shell behavior out of `src/shell.rs`.
- Do not make TUI code part of print-mode rendering.
- Do not hide dependency warnings or type issues.

### Verification

- `cargo test cli::tests`
- `cargo test shell::tests`
- `cargo test output::tests`
- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- Manual: `mc --tui` in a real TTY launches or reaches a controlled placeholder screen during early implementation.
- Manual: `printf 'hello\n' | mc --tui` fails plainly without alternate-screen artifacts or session files created for the rejected invocation.

## Slice 2 — Activity Node Event Model and Pure Reducer Tests

### What

Extend display-only events for Mission Control activity without changing persisted/provider events.

Implementation steps:

1. Add TUI activity event types in `src/tui/events.rs` or display-domain types in `src/output.rs` if they need to be emitted by agent/subagent code:
   - Stable `ActivityId` newtype/string.
   - Optional `parent_id`.
   - `ActivityKind`: tool, subagent_batch, subagent_task, assistant, diagnostic.
   - `ActivityStatus`: queued, running, success, failed, canceled.
   - Lifecycle events: started, progress, output_preview_delta, finished, canceled.
2. If events live in `src/output.rs`, keep them explicitly display-only and document that they must not be recorded to JSONL or provider payloads.
3. Implement `MissionControlState` in `src/tui/state.rs`:
   - transcript buffer from existing output events.
   - activity node map keyed by stable IDs.
   - ordered roots and children.
   - focus/selection state.
   - expansion state that survives updates for the same node.
   - bounded recent preview lines/bytes per node.
   - status aggregation for parent nodes.
4. Implement a reducer API, for example `apply_output_event` and `apply_activity_event`, with no terminal dependencies.
5. Define out-of-order handling:
   - Unknown parent creates an unattached pending node or attaches under a synthetic diagnostics root.
   - Finish without start creates a minimal node with final status.
   - Duplicate start updates metadata without duplicating rows.
6. Add redaction/truncation helpers for detail previews before any event reaches render state.
7. Strip terminal control sequences from all display previews/details before reducer insertion; keep raw provider/session payloads unchanged.

### References

- `src/output.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/agent.rs`
- `src/subagents/mod.rs`
- PRD-0004 automated reducer acceptance criteria.
- ADR-0007 display-only event model with stable IDs and parent IDs.

### Acceptance Criteria

- Reducer state is testable without a terminal.
- Tool and subagent nodes retain stable focus and expansion state across progress/finish updates.
- Parent/child relationships render deterministically from IDs and parent IDs.
- Unknown IDs and out-of-order updates do not panic.
- Parent status aggregation reflects child failures where applicable.
- Preview buffers are bounded, redacted, and stripped of terminal control sequences before rendering.

### Guardrails

- Do not persist `ActivityEvent` to sessions.
- Do not send activity text to providers as tool results.
- Do not use `as any`-style type erasure patterns; keep Rust types explicit.
- Do not create unbounded vectors of process/subagent output.

### Verification

- `cargo test tui::state`
- `cargo test output::tests`
- `cargo test agent::tests::streaming_tool_turn_preserves_session_event_order`
- Add reducer tests for:
  - start/progress/finish lifecycle.
  - duplicate starts.
  - finish-before-start.
  - unknown parent.
  - expansion persistence.
  - focus after node removal is not needed because nodes are append-only in MVP.
  - bounded preview truncation.
  - redaction helper behavior.
  - terminal control sequence stripping from preview/detail text without altering raw tool results.

## Slice 3 — Top-Level Tool Lifecycle Events

### What

Emit display-only lifecycle events around top-level tool execution.

Implementation steps:

1. In `src/agent.rs`, assign stable display IDs to provider tool calls before dispatch. Prefer provider tool call ID if available; otherwise derive deterministic per-turn IDs such as `turn-{n}/tool-{i}`.
2. Emit `tool started` before blocking dispatch.
3. Execute the existing tool dispatch exactly once.
4. Emit `tool finished` immediately after dispatch completes, with success/failure status and safe summary metadata from `tool_display_summary`.
5. After `tool finished`, emit the existing final `OutputEvent::ToolResult` for transcript compatibility and existing renderer/session behavior.
6. Treat this lifecycle ordering as mandatory and stable: `tool started` → dispatch → `tool finished` → `OutputEvent::ToolResult`.
7. Thread an optional activity sender through `AgentOutputSink` or a new adjacent display sink without forcing classic sinks to implement TUI specifics.
8. Add tests with a fake provider/tool runtime proving exact event order:
   - user prompt.
   - assistant deltas.
   - `tool started`.
   - dispatch completes.
   - `tool finished`.
   - final `OutputEvent::ToolResult`.
9. Add compatibility assertions that session JSONL and provider continuation payloads are unchanged by lifecycle events.
10. Ensure failures emit final status and do not swallow original tool result content.

### References

- `src/agent.rs`
- `src/output.rs`
- `src/tool_display.rs`
- `src/tools/*` if dispatch hook is required.
- `src/tui/events.rs`
- ADR-0007 output events and provider/session constraints.

### Acceptance Criteria

- Top-level tool calls appear in the activity tree as running while dispatch is active and success/failed after completion.
- Classic renderers ignore lifecycle events or never receive them.
- Session JSONL remains unchanged except for existing recorded events.
- Provider continuation receives the same raw `ProviderToolResult.output` as before.
- Tool lifecycle IDs are stable for the duration of a run and safe to use as parent IDs later.
- Exact lifecycle order is `tool started` before dispatch, `tool finished` immediately after dispatch completes, then existing `OutputEvent::ToolResult`.

### Guardrails

- Do not change `ToolRuntime::dispatch` semantics unless a narrow hook is necessary.
- Do not parse full tool output for secrets; use safe metadata and bounded previews only.
- Do not introduce live stdout/stderr streaming in this slice.

### Verification

- `cargo test agent::tests`
- `cargo test output::tests`
- `cargo test tui::state`
- Add/adjust tests for exact lifecycle event order and session event order, including JSONL/provider unchanged assertions.
- `cargo test sessions`

## Slice 4 — Subagent Live Event Bridge and Child Sink

### What

Make `parallel_subagents` visible as an expandable parent with nested live child task nodes.

Implementation steps:

1. Define an explicit display dispatch context that carries the current parent tool `ActivityId` plus the optional display activity sender.
2. Add a narrow seam through `ToolRuntime` / `run_provider_once_streaming` / `dispatch_parallel_subagents` so the `parallel_subagents` handler receives the current parent tool `ActivityId` at dispatch time.
3. Do not rely on a prebuilt `SubagentRunConfig` alone for parent linkage; the parent ID must come from the active top-level tool lifecycle event created in Slice 3.
4. Extend `SubagentRunConfig` in `src/subagents/mod.rs` only as the final carrier into `SubagentScheduler`, after the dispatch context has supplied the exact parent activity ID.
5. Attach every child task lifecycle event to that exact parent node via `parent_id`; never synthesize a second parent for the same `parallel_subagents` call.
6. In `SubagentScheduler`, emit child task lifecycle events:
   - queued/prepared for each task under the parent batch/tool node.
   - running when worker starts a task.
   - success/failed/canceled when `run_one_subagent` returns.
7. Create a child output sink for subagent agent runs that forwards safe assistant/tool summaries as nested display events where possible, but does not alter child sessions or output aggregation.
8. Preserve `MAX_SUBAGENT_DEPTH`, child cwd resolution, child session creation, and final JSON aggregate output.
9. Maintain bounded channel behavior when many subagents emit at once; prefer coalescing/dropping progress previews over blocking tool completion indefinitely.

### References

- `src/subagents/mod.rs`
- `src/cli/mod.rs`
- `src/agent.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- PRD-0004 nested `parallel_subagents` acceptance criteria.
- ADR-0007 subagent parent/child lifecycle constraints.

### Acceptance Criteria

- A `parallel_subagents` tool call appears as exactly one expandable parent node using the top-level tool `ActivityId` from Slice 3.
- Each child task appears as a nested row with independent running/success/failed/canceled status attached to that exact parent ID.
- No child task is orphaned or attached to a synthetic/duplicate parent when a parent tool `ActivityId` exists.
- Final parent status reflects child failures/cancellations.
- Child display events do not increase allowed subagent nesting depth.
- Child session files and final parent tool result content remain unchanged.

### Guardrails

- Do not make subagents async/Tokio-based.
- Do not change child safety boundaries, cwd validation, or session semantics.
- Do not persist nested UI state.
- Do not allow bounded channel pressure to deadlock worker threads.

### Verification

- `cargo test subagents::tests`
- `cargo test tui::state`
- Add tests for child lifecycle event emission using fake scheduler/provider seams where practical.
- Add tests proving the dispatch context passes the active parent tool `ActivityId` through `ToolRuntime` / `run_provider_once_streaming` / `dispatch_parallel_subagents` into `SubagentRunConfig`.
- Add reducer tests for nested parent/child status aggregation and exact parent ID attachment.

## Slice 5 — Ratatui Terminal Lifecycle Guard

### What

Implement safe terminal initialization, teardown, panic/error cleanup, and bounded event loop plumbing.

Implementation steps:

1. Implement `TerminalGuard` in `src/tui/terminal.rs`:
   - enter alternate screen.
   - enable raw mode.
   - optionally hide cursor.
   - restore cursor, raw mode, and alternate screen on `Drop`.
2. Ensure initialization is staged so partial failures restore earlier changes.
3. Implement a TUI event loop in `src/tui/mod.rs` using `crossbeam_channel::bounded(...)` for runtime events.
4. Poll crossterm input with a small tick interval; drain bounded display events on each tick.
5. Define channel capacity and pressure behavior in code comments. Recommended first pass: capacity 1024 display events; use `try_send` for non-critical progress events and blocking or best-effort send for lifecycle start/finish events with timeout/diagnostic fallback.
6. Add tests for channel saturation behavior proving progress previews can be dropped/coalesced without deadlocking and lifecycle start/finish events either arrive or produce a bounded diagnostic fallback.
7. Add error paths that leave the terminal usable if provider/tool errors occur.
8. Add Ctrl-D, Ctrl-C, `q`, and `/quit` exit handling according to prompt/focus context.

### References

- `src/tui/terminal.rs`
- `src/tui/mod.rs`
- `src/tui/input.rs`
- `src/cli/mod.rs`
- ADR-0007 terminal lifecycle risk.

### Acceptance Criteria

- Terminal is restored after normal exit, `/quit`, Ctrl-D, Ctrl-C, provider error, tool error, and TUI initialization failure.
- TUI event loop does not busy-spin.
- Bounded channel behavior is documented and tested, including saturation/drop/coalescing behavior for preview events.
- Non-TUI modes never enter alternate screen or raw mode.

### Guardrails

- Do not use `unsafe`.
- Do not block forever on display event send from a worker thread.
- Do not swallow underlying provider/tool errors.
- Do not claim terminal restoration solely from unit tests; manual TTY checks are required.

### Verification

- `cargo test tui::terminal` where unit-testable.
- `cargo test tui::input`
- `cargo test cli::tests`
- Add/run channel saturation tests for the TUI event bridge/reducer boundary.
- Manual TTY checks:
  - launch and quit with `q`.
  - launch and quit with Ctrl-D.
  - launch and interrupt with Ctrl-C.
  - trigger provider/config error and confirm shell prompt remains usable after exit.
  - resize terminal and confirm no panic.

## Slice 6 — Mission Control Layout, Rendering, and Keybindings

### What

Build the MVP Mission Control split view.

Implementation steps:

1. Implement layout in `src/tui/render.rs` using ratatui:
   - header: app name, session ID, model, cwd, live status.
   - transcript pane: user/assistant/tool result narrative from existing output events.
   - run tree pane: activity nodes with Unicode status marks and expand/collapse glyphs.
   - details pane: focused node status, elapsed time if available, metadata, bounded recent safe output/summary.
   - prompt/status/help area.
2. Implement key handling in `src/tui/input.rs`:
   - `Tab` / `Shift-Tab`: cycle panes if multiple focus regions exist.
   - `Up`/`Down` or `j`/`k`: move selection.
   - `Left`/`Right` or `h`/`l`: collapse/expand.
   - `Enter`: expand/collapse focused tree node or submit prompt when prompt focused.
   - `?`: help overlay.
   - `Esc`: close overlay or leave prompt focus.
   - `q`: clean exit when prompt is not actively editing.
   - Ctrl-D: clean exit.
   - Ctrl-C: interrupt current prompt/editing or clean exit if no prompt editing is active.
3. Use Unicode in TUI mode by default: `●`, `✓`, `✗`, `◌`, `⊘`, `▸`, `▾`.
4. Provide ASCII fallback or launch refusal for constrained terminals; choose the smallest safe behavior during implementation and document it.
5. Keep Diff/Sessions tabs omitted or visibly disabled; do not implement them in MVP.
6. Implement prompt submission by reusing existing provider/session setup paths from `src/cli/mod.rs` as much as possible.
7. Ensure `--print` and classic shell do not import or depend on ratatui rendering behavior at runtime.

### References

- `src/tui/render.rs`
- `src/tui/input.rs`
- `src/tui/state.rs`
- `src/tui/mod.rs`
- `src/cli/mod.rs`
- `src/shell.rs`
- PRD-0004 UX notes and keyboard acceptance criteria.
- ADR-0007 Mission Control split view decision.

### Acceptance Criteria

- TUI displays header, transcript pane, run tree, details pane, prompt/status/help area.
- Tool nodes and subagent nodes display stable status and can be expanded/collapsed.
- Details pane follows focused node.
- Help is discoverable with `?`.
- MVP does not expose broken Diff/Sessions functionality.
- Prompt entry can run at least one agent turn in TUI mode, displaying assistant deltas and tool lifecycle state live.

### Guardrails

- Avoid brittle golden terminal snapshots as the primary test strategy.
- Do not implement a full diff editor.
- Do not persist focus, scroll, expansion, or style state.
- Do not render secrets or unbounded output in details.

### Verification

- `cargo test tui::render`
- `cargo test tui::input`
- `cargo test tui::state`
- Manual TTY:
  - `mc --tui`
  - enter a prompt that causes a simple tool call.
  - verify transcript, run tree, details pane, expand/collapse, help, and clean exit.
  - run a nested `parallel_subagents` scenario and verify child rows update.

## Slice 7 — Integration Tests, Compatibility Tests, and Documentation Update

### What

Prove MVP compatibility and document user-facing behavior.

Implementation steps:

1. Add CLI tests for routing/gating:
   - default interactive remains non-TUI.
   - print/trailing prompt remains print path.
   - non-TTY `--tui` fails plainly.
   - unsupported flag combinations fail plainly.
2. Add session/provider compatibility tests:
   - TUI lifecycle events are not recorded into JSONL.
   - provider tool results remain raw.
   - final `ToolResult` content unchanged.
3. Add README or CLI usage documentation only after implementation is functional:
   - `mc --tui` usage.
   - interactive TTY requirement.
   - classic/print preservation.
   - immediate post-MVP live bash stdout/stderr follow-up.
4. Run full verification suite.

### References

- `src/cli/mod.rs`
- `src/output.rs`
- `src/agent.rs`
- `src/sessions/mod.rs`
- `README.md` or existing user-facing documentation if present.
- `docs/prd/0004-opt-in-mission-control-tui.md`
- `docs/adr/0007-opt-in-ratatui-mission-control-tui.md`

### Acceptance Criteria

- Automated tests cover pure reducer behavior and CLI launch gating.
- Manual TTY verification covers launch, prompt, rendering, keybindings, nested subagents, clean exit, and terminal restoration.
- Documentation describes TUI as opt-in and preserves classic/print expectations.
- Documentation explicitly calls out live bash stdout/stderr streaming as the immediate next phase.

### Guardrails

- Do not update PRD/ADR status in this implementation plan phase unless separately requested.
- Do not weaken existing tests to fit the TUI.
- Do not accept unreviewed terminal control sequences in classic or print output.

### Verification

- `cargo fmt --check`
- `cargo clippy --all-targets -- -D warnings`
- `cargo test`
- Manual TTY matrix:
  - `mc`
  - `mc --print "say hello"`
  - `mc "say hello"`
  - `mc --tui`
  - `NO_COLOR=1 mc`
  - redirected stdout/stderr cases.

## Immediate Post-MVP Follow-Up — Live Bash stdout/stderr Streaming

### What

Implement live bash stdout/stderr streaming immediately after the bounded TUI MVP lands, unless the MVP implementation discovers a very low-risk way to include it without delaying terminal lifecycle and core tree functionality.

Implementation steps for follow-up:

1. Inspect bash tool implementation under `src/tools/*` and `src/cli/mod.rs` tool runtime wiring.
2. Add process-output streaming hooks to the bash tool runtime so stdout and stderr lines/chunks can be forwarded as display-only progress/output-preview events while preserving the final captured `ToolResult` exactly.
3. Include stream source metadata (`stdout` vs `stderr`), line counts, byte counts, truncation status, and exit code once complete.
4. Redact secrets before display preview events.
5. Bound per-tool preview memory in `MissionControlState` and avoid blocking the child process if the TUI channel is saturated.
6. Ensure classic mode can either ignore live chunks or continue final-result-only behavior unless explicitly enhanced later.

### References

- `src/tools/*` bash implementation.
- `src/shell.rs`
- `src/cli/mod.rs`
- `src/output.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- PRD-0004 user story and acceptance criterion for follow-up streaming.
- ADR-0007 note that process-output streaming belongs in bash runtime rather than renderer.

### Acceptance Criteria

- Running bash tools stream stdout/stderr into the focused details/output preview promptly in TUI mode.
- Final provider-facing bash tool result remains unchanged and complete according to existing semantics.
- Session JSONL remains free of TUI preview/control text.
- Large output is bounded and marked truncated.
- stderr is visually distinguishable from stdout without leaking terminal control sequences into persisted outputs.

### Guardrails

- Do not replace final captured tool output with preview fragments.
- Do not block child process pipes because the UI channel is full.
- Do not log environment variables, credentials, or secrets in previews.
- Do not make live bash streaming a prerequisite for accepting the initial TUI MVP.

### Verification

- Add bash streaming tests with a command that emits interleaved stdout/stderr and sleeps between lines.
- `cargo test tools`
- `cargo test tui::state`
- `cargo test agent::tests`
- Manual TTY:
  - run `mc --tui`.
  - ask it to execute a bash command that emits stdout/stderr over time.
  - verify prompt live preview, final result preservation, truncation behavior, and terminal restoration.

## Recommended Implementation Order

1. Slice 1: dependencies, module boundary, `--tui` CLI gating.
2. Slice 2: activity event model and reducer tests.
3. Slice 3: top-level tool lifecycle events.
4. Slice 5: terminal lifecycle guard and event loop skeleton.
5. Slice 6: layout/keybindings against reducer state.
6. Slice 4: nested subagent live event bridge.
7. Slice 7: integration/compatibility/documentation.
8. Immediate follow-up: live bash stdout/stderr streaming.

Reasoning: build the compatibility boundary and pure state first, then establish top-level tool visibility, then terminal safety, then rendering/input, then nested subagent live updates. Subagent live updates depend on stable parent IDs from top-level tool lifecycle events. Live bash stdout/stderr is intentionally next, not a blocker for MVP acceptance.

## Cross-Cutting Risk Controls

- Terminal cleanup: RAII guard with partial-init cleanup, manual TTY tests for normal/error exits, and no alternate-screen entry outside `--tui`.
- Channel backpressure: bounded channel, documented capacity, lifecycle events prioritized over progress previews, no indefinite worker blocking.
- Session/provider safety: lifecycle events are display-only; tests prove JSONL/provider outputs are unchanged.
- Secret handling: redact preview content and avoid displaying raw env/config secrets.
- Scope containment: omit full diff editor, sessions browser, live cancellation/rerun, persisted layout state, and async runtime.
- Test strategy: pure reducer/input tests plus CLI compatibility tests; avoid fragile terminal snapshots.

## Definition of Done for Phase 4 MVP

- `mc --tui` / `magi-code --tui` launches only in interactive TTY sessions.
- Default classic interactive mode, `--print`, trailing prompt mode, non-TTY output, and `NO_COLOR` expectations remain compatible.
- Mission Control displays header, transcript, run tree, details, prompt/status/help.
- Tool calls are visible as stable expandable/collapsible nodes with running/success/failure status.
- `parallel_subagents` appears as a parent with nested child task nodes and live status where lifecycle data exists.
- Terminal state is restored after normal exit, initialization failure, provider/tool error, `/quit`, Ctrl-D, and Ctrl-C.
- Reducer, input, CLI gating, session/provider compatibility, and subagent lifecycle tests exist.
- `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo test` pass.
- Manual TTY verification is recorded in the implementation summary.
- Live bash stdout/stderr streaming is explicitly queued as the immediate next implementation follow-up.
