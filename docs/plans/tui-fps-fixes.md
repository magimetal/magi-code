# TUI FPS / Pixel-Visibility Fixes Plan

## Objective

Implement the 7 highest-leverage Mission Control FPS / pixel-visibility fixes while preserving the blocking/synchronous runtime, bounded channel worker pattern, TUI display-only state boundary, public API surface, and full Rust verification.

## Documentation Decisions

- PRD: skipped. Performance/visibility bugfix batch, no new product surface.
- RFC: skipped. Completed research already selected concrete fixes; no open architecture proposal.
- ADR: skipped. Uses existing blocking threads + bounded channels; no async runtime, dependency, public API, protocol, persistence schema, or subsystem boundary change.

## Evidence Snapshot

- **Observed:** `Cargo.toml` uses `ratatui = 0.30`, `crossterm = 0.29`; runtime is blocking/synchronous.
- **Observed:** `run_tui` enters alternate screen before `MissionControlApp::new` and `MissionControlApp::run` perform settings/MCP/profile/session/autocomplete/Git work.
- **Observed:** `drain_tui_events` drains all available channel events before draw.
- **Observed:** assistant deltas rebuild sanitized full accumulated assistant text, and streaming assistant cards still call Markdown rendering.
- **Observed:** session preview/switch and footer Git branch reads do filesystem work on UI thread.
- **Observed:** input bridge polls every 10ms and joins on drop.
- **Observed:** `AssistantComplete` emission waits behind assistant chunk batch flush paths.
- **Inferred:** Best leverage comes from making first pixels and streaming pixels cheap before chasing smaller render micro-optimizations.
- **Unknown:** Exact post-fix top bottleneck; final implementation report must include next-best fix set based on code inspection and any available profiling after this batch.

## Required Preflight

**What:** Before code edits, implementer reads current local guidance and target files.

**Where:**
- `AGENTS_CUSTOM.MD`
- `src/AGENTS.md`
- `src/tui/AGENTS.md`
- `src/tui/controller/AGENTS.md`
- `src/tui/state/AGENTS.md`
- `src/tui/render/AGENTS.md`
- `src/tui/input/AGENTS.md`
- `src/agent/AGENTS.md`
- Target files listed per fix below.

**Why:** These fixes cross TUI event loop, display state, session replay, and agent persistence ordering.

**Acceptance criteria:** Implementer confirms no production code edited before reading target guidance.

**Guardrails:** No async runtime, no new dependency unless explicitly approved, no public API widening, no provider/tool/session policy moved into render/input code.

**Verification:** Not a command; show read evidence in implementation notes.

## Optimal Implementation Order

1. **Fix 7 — Emit `AssistantComplete` before persistence flush.** Small independent correctness/perception win; gives tests for final-pixel ordering before wider TUI changes.
2. **Fix 2 — Add drain budget.** Main-loop fairness primitive; reduces flood starvation and supports later background result events.
3. **Fix 3 — Make assistant delta incremental.** Removes O(n²) stream state updates before render work is optimized.
4. **Fix 4 — Render streaming assistant as cheap plain-text tail.** Depends on streaming assistant state/cache behavior from Fix 3.
5. **Fix 1 — Draw initial frame immediately after alternate screen.** Uses budgeted event loop/background event pattern from Fix 2.
6. **Fix 5 — Move session preview/switch and footer Git branch reads off UI thread.** Reuses background event pattern from Fix 1; highest overlap with app loop and TuiEvent.
7. **Fix 6 — Replace 10ms input poll with blocking read + safe shutdown.** Independent, but run last because it touches terminal lifecycle/drop behavior.
8. **Final verification + next-best fix set report.** Full commands plus recommendation queue.

## Parallelization Plan

| Workstream | Fixes | Parallelizable? | Notes |
|---|---:|---|---|
| Agent completion ordering | 7 | Yes | Touches `src/agent/*`; independent from TUI files. |
| Transcript streaming | 3 -> 4 | Yes as a pair | Fix 4 must follow Fix 3; avoid parallel edits inside `state/output_events.rs` and `transcript_cards/projection.rs`. |
| TUI event loop/background IO | 2 -> 1 -> 5 | Mostly sequential | Same `TuiEvent`, `MissionControlApp::run`, drain loop, modal/session paths. |
| Input bridge | 6 | Yes, merge late | Independent file, but terminal shutdown behavior should be tested after app-loop changes. |

If multiple implementers work in parallel: land Workstream A and B first, then C, then D. Do not concurrently edit `src/tui/controller/app/mod.rs` from multiple branches.

## Fix 7 — Emit `AssistantComplete` Before Persistence Flush

**Risk:** Low/Medium. Ordering-sensitive but narrow.

**Files to modify:**
- `src/agent/mod.rs`
- `src/agent/provider_stream.rs` only if helper placement forces it
- `src/agent/tests/*` or inline `src/agent/mod.rs` tests

**What:** Reorder final assistant display event ahead of assistant chunk batch disk flush in both no-tool and tool-turn paths.

**Approach:**
- In `complete_assistant_turn_without_tools`, compute `assistant_text`, check cancellation, attempt to emit `OutputEvent::AssistantComplete` to sink, then flush `assistant_chunk_batch`, then persist `AssistantOutput`.
- If `AssistantComplete` sink emission fails, still attempt assistant chunk flush and `AssistantOutput` persistence before returning the sink error; display failure must not cause replay data loss.
- In `run_tool_turn_and_maybe_emit_assistant_complete`, make `prepare_tool_turn_assistant_complete` call `turn_state.prepare_tool_turn()` but return text without flushing; emit `AssistantComplete`; then flush chunks before `run_tool_lifecycle` so persistence still precedes tool lifecycle output.
- Keep required user/steering persistence failures fatal; only assistant chunk batch flush warnings remain best-effort as today.

**Why:** Final/recovery pixels should not wait for 4KiB batch flush or disk latency.

**Acceptance criteria:**
- `AssistantComplete` is emitted before assistant chunk batch flush in no-tool completion.
- `AssistantComplete` is emitted before assistant chunk batch flush but before tool lifecycle output in tool-turn completion.
- If the `AssistantComplete` sink send fails, assistant chunk flush and `AssistantOutput` persistence are still attempted before returning error.
- Existing provider-visible ordering remains: assistant text before tool call/result continuation.
- Persistence warning still surfaces if flush fails; UI completion is not blocked behind warning path.

**Guardrails:**
- Do not reorder user input persistence.
- Do not move tool result persistence out of `tool_lifecycle`.
- Do not swallow required persistence failures.
- Do not let display sink failure skip assistant replay persistence.
- Do not alter `AgentOutputSink` public trait shape.

**Verification strategy:**
- Add focused sink-order test proving `AssistantComplete` arrives before a forced/observed flush warning or before tool lifecycle output.
- Add failing-sink test proving assistant text is still flushed/persisted for replay before returning the sink error.
- Run targeted agent tests around streaming/tool continuation.
- Commands:
  - `cargo test agent -- --nocapture` if output stays manageable, else exact new test filters.

## Fix 2 — Add Time/Event-Budgeted TUI Drain

**Risk:** Medium. Main-loop fairness and final-event order sensitive.

**Files to modify:**
- `src/tui/controller/drain.rs`
- `src/tui/controller/app/mod.rs`
- `src/tui/controller/app/submit.rs` only for finished-worker submit-time drain if needed
- `src/tui/events/delivery.rs` tests only if delivery semantics need assertions

**What:** Replace unbounded `while try_recv()` drain with budgeted drain in main loop.

**Approach:**
- Add `DrainBudget { max_events, max_elapsed }`, production constants near drain module, e.g. `128 events` or `2ms`, whichever comes first.
- Add `DrainOutcome { result: DrainResult, processed: usize, exhausted: bool }` or extend `DrainResult` with non-render metadata.
- Keep existing `drain_tui_events` wrapper for call sites that intentionally drain stale events in tests/cleanup; add `drain_tui_events_budgeted` for UI loop.
- In `MissionControlApp::run`:
  - Top-of-loop drain uses budget.
  - Receiver select branch applies the received event, drains only remaining budget, then continues to draw if changed.
  - If budget is exhausted with changed state, draw the pending frame before any next drain; at most one budgeted drain may occur before a pending immediate draw.
  - If budget exhausted and events remain likely pending after draw, continue without blocking on input/timers.
- Preserve FIFO event order; do not prioritize by event type unless tests prove required.

**Why:** A 1024-event stream flood should not monopolize UI thread before next frame.

**Acceptance criteria:**
- A full channel of best-effort deltas processes in chunks, drawing between chunks.
- App-loop structure cannot perform repeated budget drains while an immediate draw is pending.
- `RunFinished`, `Done`, `AssistantComplete`, tool results, and errors remain ordered and eventually applied.
- Git refresh coalescing still merges reasons across each drain chunk.
- No busy loop when channel is empty.

**Guardrails:**
- Do not drop critical events.
- Do not make `send_critical` best-effort.
- Do not mutate state from render.
- Avoid sleeps in UI loop.

**Verification strategy:**
- Unit tests in `drain.rs` for:
  - stops at event count budget,
  - stops at elapsed budget via test-injected deadline if practical,
  - later drain resumes and applies `RunFinished`,
  - git refresh strongest reason still merges.
- Mandatory app-loop test seam or reducer-level simulation proving draw opportunity occurs between chunks under a full receiver.
- Existing TUI event delivery tests pass.

## Fix 3 — Make Assistant Delta Incremental

**Risk:** Medium. Redaction/control-sequence safety and transcript cache invalidation are critical.

**Files to modify:**
- `src/tui/state/mod.rs`
- `src/tui/state/output_events.rs`
- `src/tui/transcript.rs`
- `src/output/redaction.rs` only if existing `StreamingRedactor` needs tiny helper visibility
- `src/tui/state/tests/*` or inline output event tests

**What:** Stop re-sanitizing/reconciling full accumulated assistant text on every delta.

**Approach:**
- Keep raw `active_assistant_text` accumulation for final reconciliation.
- Add/reset a streaming display redactor/sanitizer for active assistant text. Prefer existing `crate::output::StreamingRedactor`; pass emitted chunks through transcript control-sequence sanitizing before appending visible text.
- Store that redactor in `MissionControlState` and reset it on hard stream boundary, `AssistantComplete`, cancellation/error completion, and `reset_for_new_session`.
- Document expected holdback: `StreamingRedactor` may withhold a short tail for secret safety, so first pixels for very short/sensitive-looking streams can wait until delimiter or completion.
- Add helper like `append_assistant_visible_delta(&mut self, visible_delta: &str)`:
  - creates `assistant: ` row if active index missing,
  - appends only sanitized incremental visible delta to existing active row,
  - invalidates only changed transcript entry cache.
- On `AssistantComplete`, flush/reset streaming redactor, then call existing full `reconcile_assistant_text(text)` for authoritative final sanitization/redaction.
- On hard stream boundaries, clear raw text, reset redactor, and clear active index as today.

**Why:** Per-token work becomes roughly O(delta) instead of O(total_so_far), while final event remains authoritative and safe.

**Acceptance criteria:**
- `AssistantDelta` append path does not call full `transcript::reconcile_assistant_text` for every token.
- Active assistant row updates incrementally and keeps cache invalidation entry-local.
- Final `AssistantComplete` still fully sanitizes/redacts whole assistant message.
- Split credential-like text across deltas does not render raw secret; streaming redactor tail holdback is acceptable and final completion reconciles it.
- Very short assistant responses either show safe visible text promptly when redactor emits or show existing running-state placeholder until `AssistantComplete`; do not claim every token is visible immediately.
- Dropped best-effort deltas still recover via `AssistantComplete`.

**Guardrails:**
- Do not display raw escape/control sequences.
- Do not remove final reconciliation.
- Do not treat streaming display as session truth.
- Do not make transcript cache global-cleared on every delta unless drained/truncated.

**Verification strategy:**
- Add tests for:
  - many small `AssistantDelta` events update one transcript row,
  - final `AssistantComplete` corrects/replaces streamed partial text,
  - split `api_key=`/token or bearer token across deltas is not exposed,
  - control sequences remain stripped,
  - redactor state resets on completion/cancel/session reset,
  - short-response placeholder/visibility behavior is intentional and covered.
- Existing `tui::transcript` sanitizer tests pass.

## Fix 4 — Render Streaming Assistant as Cheap Plain-Text Tail

**Risk:** Low/Medium. Visual output changes while streaming; final Markdown must remain unchanged.

**Files to modify:**
- `src/tui/transcript_cards/projection.rs`
- `src/tui/transcript_cards/mod.rs` constants
- `src/tui/transcript_cards_tests.rs`

**What:** Avoid Markdown rendering large in-progress assistant bodies every frame.

**Approach:**
- In `assistant_card`, branch on `streaming`:
  - streaming: build bounded recent plain-text tail and render with `RenderInputKind::Plain`,
  - complete: render full body with `RenderInputKind::Markdown` as today.
- Replace current streaming Markdown preview constants with explicit plain-tail constants, e.g. bytes + lines.
- Keep existing truncation marker or a clearer streaming marker at top of tail.
- Do not alter copy behavior for final completed assistant cards.

**Why:** Markdown parser/highlighter cost should not repeat for every token while text is volatile.

**Acceptance criteria:**
- Streaming assistant card uses plain renderer, not Markdown renderer.
- Large streaming body shows only recent tail plus marker.
- Streaming copy/selection is tail-only while body is in-progress.
- Completed assistant message renders full Markdown, including code fences and styling.
- Completed assistant copy/selection remains full and decoration-free.
- Existing transcript visual line copy tests still pass.

**Guardrails:**
- Do not remove final Markdown rendering.
- Do not show stale cached assistant lines when streaming body changes.
- Do not leak truncation marker into full-copy output for completed messages.

**Verification strategy:**
- Update/add tests:
  - streaming `**bold**` remains plain during stream,
  - completion renders Markdown projection,
  - large streaming assistant bounded to recent lines,
  - streaming wide/compact copy paths copy tail only,
  - completed wide/compact copy paths copy full decoration-free assistant text.

## Fix 1 — Draw Initial Frame Immediately After Alternate Screen

**Risk:** High. Startup state currently built across `run_tui`, `MissionControlApp::new`, and `MissionControlApp::run`.

**Files to modify:**
- `src/tui/mod.rs`
- `src/tui/controller/app/mod.rs`
- `src/tui/controller/drain.rs` for startup event application if centralized there
- `src/tui/input/autocomplete_sources.rs`
- `src/tui/screens/primary_agent_startup.rs`
- `src/tui/sessions/commands.rs` for footer/session title helpers if split
- `src/tui/state/primary_agent_state.rs` only if startup loading state needs display support

**What:** Make alternate-screen entry produce a visible loading frame before settings, MCP, file autocomplete, profile discovery, session listing, and Git branch reads.

**Approach:**
- Split `MissionControlApp::new` into cheap construction and deferred startup loading:
  - cheap: clone config/session manager/cwd, build `ShellState`, set defaults,
  - deferred: settings read, MCP manager construction, disabled tool/subagent sets, subagent profile discovery, primary agent discovery/persisted selection, active session latest title lookup, file autocomplete walk, footer Git branch.
- Acceptance-critical rule: `MissionControlApp::new` must perform no filesystem/settings/profile/MCP/autocomplete/session/Git IO after this fix.
- Move terminal creation to earliest possible point in `MissionControlApp::run`; initialize minimal `MissionControlState` with provider/model/auth/prompt focus/status `starting Mission Control…`; call `terminal.draw(...)` before spawning/awaiting heavy startup work.
- Add startup result event(s), e.g. `TuiEvent::StartupLoaded { request_id, result }`, or granular events if simpler:
  - `StartupSettingsLoaded`,
  - `StartupAutocompleteLoaded`,
  - `StartupPrimaryAgentsLoaded`,
  - `StartupFooterLoaded`.
- Start with slash/context autocomplete candidates only; merge file/skill candidates when background result arrives.
- Gate prompt submission and tool/MCP-dependent execution until safety-critical startup policy is loaded: settings, disabled tool/subagent sets, and MCP manager state.
- User can still type/edit prompt, move focus, and see loading status while policy loads.
- Startup result application must not overwrite prompt input, cursor, focus, modal state, or active run state created while loading.
- If `McpManager` is not `Send`, return settings from worker and construct `McpManager` on UI thread after first frame; first pixel still fixed.
- Keep startup worker fire-and-forget with stale request id guard.

**Why:** Users should never stare at blank alternate screen while startup IO runs.

**Acceptance criteria:**
- First draw happens immediately after terminal initialization using minimal state.
- `MissionControlApp::new` performs no filesystem/settings/profile/MCP/autocomplete/session/Git IO.
- Heavy startup filesystem/settings/profile/autocomplete/session-list/Git work no longer runs before first draw.
- UI remains responsive while startup data loads; prompt execution/tool-dependent actions remain blocked until policy-critical startup data is applied.
- Startup result does not clobber prompt input, focus, modal state, or active run state.
- Startup errors surface as sanitized status/transcript diagnostics, not panics.
- No provider/session execution starts from startup worker.

**Guardrails:**
- Do not read config/session files from render code.
- Do not mutate `MissionControlState` from worker thread; send `TuiEvent` results.
- Do not allow prompt/tool execution with unloaded disabled-tool or MCP policy.
- Do not serialize startup UI state into sessions.
- Do not make MCP/tool settings public API.

**Verification strategy:**
- Add unit tests for startup event application and stale request ignoring.
- Add mandatory test seam for startup loader so a synthetic slow loader proves initial state can draw before loaded data is applied.
- Add regression test that initial draw happens before slow startup loader completes and before startup-loaded event is applied.
- Add test that user edits prompt before startup result arrives and result application preserves input/focus/modal state.
- Manual smoke after implementation: launch TUI and confirm loading/status frame appears before full startup data on a large repo.

## Fix 5 — Move Session Preview/Switch and Footer Git Branch Reads Off UI Thread

**Risk:** High. This is the broadest fix. Full session-switch hydration is the only item that may need a separate pass if private snapshot extraction grows too large.

**Files to modify:**
- `src/tui/mod.rs`
- `src/tui/controller/app/mod.rs`
- `src/tui/controller/app/modals.rs`
- `src/tui/controller/app/reducer.rs`
- `src/tui/controller/app/submit.rs` for blocking prompt submit, `/new`, `/prune-sessions`, and second switch while async switch is pending
- `src/tui/controller/app/git.rs` if footer Git branch event shares coordinator concepts
- `src/tui/sessions/commands.rs`
- `src/tui/sessions/history.rs`
- `src/tui/state/modal.rs`
- `src/tui/state/git_state.rs` only if branch display state needs pending/error state
- session/history tests near existing `src/tui/sessions/commands.rs` tests

**What:** Remove synchronous session preview IO, session switch read/hydration, and footer Git branch file reads from UI loop.

**Approach:**

### 5A — Session preview worker
- Add `TuiEvent::SessionPreviewLoaded { request_id, session_id, preview }`.
- Add app request counter/pending selected-preview request.
- Coalesce rapid navigation: allow at most one active preview worker plus latest queued selected row, or otherwise guard so repeated row movement cannot spawn unbounded file-reader threads.
- On opening session picker or changing selected row, spawn worker with cloned `SessionManager` and `session_id`; set status or leave row `None` as existing `Preview not loaded yet` text.
- Apply result only if request id matches and picker still contains the row; ignore stale results.
- Prevent duplicate preview workers for same selected row/request.

### 5B — Session switch worker
- Add `TuiEvent::SessionSwitchLoaded { request_id, session_id, result }`.
- On `InputAction::SelectSession`, do not call current synchronous `execute_switch_session_command` directly. Start worker, set `pending_session_switch`, and set status `loading session…`.
- While `pending_session_switch` is active, explicitly block or cancel conflicting actions: prompt submit, `/new`, `/prune-sessions`, second switch, and any active-run start. Prefer blocking with status over cancellation unless UX already has cancel affordance.
- Worker performs:
  - target metadata lookup,
  - `SessionManager::open`,
  - bounded tolerant read (`20_000` events / `16MiB`),
  - injected content settings read,
  - durable payload assembly.
- Extract session history hydration into a worker-safe snapshot path:
  - preferred: `hydrate_session_history_snapshot(events, settings) -> SessionHydrationSnapshot`, then UI applies snapshot after `reset_for_new_session`,
  - acceptable fallback: build a temporary `MissionControlState`, hydrate it in worker, then copy explicit display fields into a `SessionHydrationSnapshot`; do not send `RefCell` caches directly.
- UI applies successful result only if:
  - request id matches `pending_session_switch`,
  - no active run is in progress,
  - current session generation/id still matches the pre-switch snapshot,
  - selected/intended session id still matches result.
- Before reset/apply, preserve existing `drain_stale_tui_events` critical-event semantics: critical queued events must be applied or requeued consistently so final reconciliation is not lost.
- UI applies successful result by setting `shell_state.current_session`, resetting display state, applying snapshot, diagnostics, footer context, closing picker, clearing `pending_session_switch`, and requesting Git refresh.
- Preserve deleted/oversized/malformed-session behavior from existing tests.

### 5C — Footer Git branch worker
- Replace `refresh_footer_git_branch(&mut state, &cwd)` interval call with request/result event, e.g. `TuiEvent::FooterGitBranchLoaded { request_id, branch }` or merge with startup footer event.
- Split `src/tui/sessions/commands.rs::apply_footer_context`: it should set session id/label and cwd only; no `.git` read remains in this helper.
- Move all `current_git_branch` usage behind startup/footer Git branch worker result application.
- Keep `.git` discovery/read in worker using existing `current_git_branch` logic made callable for worker.
- Ignore stale request ids; do not spawn a new branch worker if one is pending for same cwd unless interval elapsed and prior completed.

**Why:** UI input and drawing should not wait on JSONL scans, bounded session hydration, or `.git/HEAD` filesystem reads.

**Acceptance criteria:**
- Session preview selection never performs file IO on UI thread.
- Session preview navigation cannot spawn unbounded preview-reader threads.
- Session switch selection never parses/hydrates JSONL on UI thread.
- Pending session switch blocks or safely cancels conflicting submit/new/prune/switch actions.
- Footer context application never reads `.git`; branch read only happens in worker.
- Footer branch refresh interval never reads `.git` files on UI thread.
- Stale preview/switch/branch results are ignored by request id/generation.
- Existing session picker and switch behaviors remain visible-equivalent.
- Oversized/malformed/deleted session tests still pass.

**Guardrails:**
- Do not mutate `MissionControlState` from worker.
- Do not move durable session truth into TUI state.
- Do not weaken JSONL byte/event caps.
- Do not expose malformed JSONL contents in diagnostics.
- Do not lose critical final events during async switch reset.
- Do not allow session switch during active prompt or pending switch unless explicitly rejected/canceled.

**Verification strategy:**
- Add tests for:
  - preview worker applies selected row result and ignores stale row/request,
  - rapid preview navigation coalesces/bounds workers,
  - selecting session sets loading state and applies async result,
  - pending session switch blocks submit/new/prune/second switch,
  - session switch result is ignored after current-session generation changes,
  - critical stale events are preserved/applied before reset,
  - deleted/oversized session errors preserve active state,
  - malformed diagnostics remain capped/sanitized,
  - footer branch event updates branch and ignores stale id,
  - `apply_footer_context` does not read `.git`.
- Run existing `src/tui/sessions/commands.rs` tests.

**Split callout:** If 5B snapshot extraction becomes a broad rewrite, split Fix 5 into two passes: land 5A preview + 5C footer branch in this batch, then land 5B session switch worker as its own follow-up. Do not partially move switch read to a worker while leaving large hydration CPU work synchronously hidden in UI loop without documenting remaining risk.

## Fix 6 — Replace 10ms Input Poll With Blocking Read + Safe Shutdown

**Risk:** Medium/High. Terminal lifecycle and crossterm API constraints.

**Files to modify:**
- `src/tui/controller/input_bridge.rs`
- `src/tui/controller/app/mod.rs` only if drop ordering needs explicit scope
- `src/tui/terminal.rs` only if terminal restore/drop ordering needs a tiny helper

**What:** Remove 10ms polling loop and use blocking crossterm event reads without causing TUI shutdown hangs.

**Approach:**
- Replace `poll(Duration::from_millis(10))` loop with blocking `crossterm::event::read()` only if implementation proves a public crossterm 0.29 wake/interrupt path exists that lets `Drop` stop the reader thread.
- Add a tiny test seam, e.g. `TerminalEventReader` trait or `spawn_with_reader`, so shutdown behavior can be tested without real TTY.
- After each `read`, check shutdown flag before forwarding; drop events on full channel as today.
- If no public wake exists in crossterm 0.29 without async/EventStream migration, do **not** detach a blocked reader thread. Split/defer true blocking-read implementation and use the safest smaller improvement instead, e.g. adaptive/bounded poll with a longer idle timeout and immediate read on input.
- `Drop` must stop the thread and join cleanly; no input reader thread may survive TUI exit.

**Why:** Polling every 10ms burns wakeups and still delays input up to the poll quantum; blocking read gives immediate input delivery.

**Acceptance criteria:**
- No 10ms `poll` loop remains if public wake-backed blocking read is implemented; otherwise the fix is split/deferred with documented safer poll fallback.
- Input events forward immediately after `read()` returns in the blocking implementation.
- Dropping `TerminalInputBridge` stops and joins the reader thread; no detached reader survives.
- No second thread/API concurrently calls crossterm `read`/`poll`/`EventStream`.

**Guardrails:**
- Do not add Tokio/async/EventStream migration.
- Do not call crossterm event APIs from multiple threads.
- Do not detach a blocked terminal reader that can steal shell input after exit.
- Do not leave terminal cleanup dependent on a blocked input reader join.
- Do not print to stdout/stderr from alternate screen except existing timeout warning paths if retained.

**Verification strategy:**
- Unit test with fake blocking reader proving `Drop` wakes/stops reader and joins.
- Unit test with fake reader proving events forward and full channel drops best-effort.
- Manual TTY smoke after implementation: keypress response, paste, mouse scroll, exit cleanup, then type in shell after exit and confirm no TUI reader consumes input.

## Overall Acceptance Criteria

- Initial alternate-screen frame is visible before heavy startup work.
- Event floods no longer starve drawing; drain budget yields frames between chunks.
- Assistant streaming state update is incremental, not full accumulated sanitize/reconcile per token.
- Streaming assistant render uses bounded plain-text tail; completed assistant render keeps full Markdown.
- Session preview/switch and footer Git branch filesystem work run off UI thread with request-id/generation stale guards and pending-switch conflict handling.
- Input bridge no longer uses a 10ms poll loop only if a wake-backed blocking read can stop cleanly; otherwise this fix is explicitly split/deferred rather than detaching a stuck reader.
- `AssistantComplete` reaches UI before assistant chunk persistence flush waits.
- Public API surface unchanged.
- Runtime remains blocking/synchronous; no async migration.
- No dead imports, unused helpers, unused exports, or broad `#[allow]` band-aids remain.
- Existing behavior for session replay, redaction, critical event delivery, and terminal cleanup remains covered by tests.

## Required Verification Commands

Run focused tests after each fix, then full checks:

```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test
```

Repo note: if plain `cargo test` hits harness output broken-pipe while listing many tests, rerun `cargo test --quiet` and report both the failure mode and quiet-suite result.

## Final Implementation Report Requirements

After code lands, final handoff must include:

- Files changed by fix number.
- Focused tests added/updated by fix number.
- Full verification command results.
- Any split/deferred part, especially Fix 5B if separated.
- Next-best fix set recommendation after these 7 land.

## Next-Best Fix Set to Recommend After This Batch

Do not implement these in this batch unless user asks. Reassess after the 7 fixes land; likely next set:

1. **Transcript cache marker optimization:** avoid folding all transcript entries in `transcript_cards_marker` for every visible-lines lookup; maintain generation markers in state.
2. **Chunked session switch apply:** if Fix 5B still applies a large snapshot in one UI event, chunk apply over multiple frames.
3. **Git diff render offload/windowing:** render very large diffs outside UI thread or window visible diff lines only.
4. **Activity detail preview windowing:** avoid cloning/rendering long selected activity detail bodies per frame.
5. **Frame-rate coalescing for non-critical deltas:** cap redraws from best-effort deltas to a measured cadence while preserving immediate input and final events.
6. **On-demand file autocomplete search:** after startup deferral, replace full upfront candidate list with prefix-scoped lookup if file autocomplete remains costly.
7. **TUI perf counters:** add debug-only counters for drain time, render time, projected cards, markdown/plain render calls, and channel backlog to make later choices evidence-backed.
