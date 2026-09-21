# Deferred Risky Source Splits Plan

## Objective
Execute the remaining risky source splits one phase at a time, preserving behavior and public API. After each phase, stop. The assistant reports what changed and waits while the user runs tests and performs manual verification before approving the next phase.

## Context Read Before Planning
- `src/AGENTS.md`: synchronous Rust runtime, flat modules unless a boundary already owns a directory, preserve public API, no generated `AGENTS.md` hand-edits.
- `src/tui/AGENTS.md`: TUI state is display-only, provider/session semantics stay out of TUI, input/render/state must remain unit-testable.
- `docs/AGENTS.md`: plans are execution aids; current source and docs win.
- `docs/plans/source-structure-recommendations.md`: prior plan explicitly deferred `src/agent.rs` and broader TUI state/input/render splits.
- Current large targets observed: `src/agent.rs`, `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/render.rs`; `src/tui/layout.rs` already exists.

## Global Rules
- Behavior-preserving mechanical extraction only: move cohesive types/functions, fix imports/visibility, keep tests equivalent.
- No speculative abstractions, new trait layers, async/runtime migration, feature changes, keybinding changes, pane redesigns, provider semantics changes, or public API narrowing.
- Preserve public API by default. New exports need an existing external import or integration-test reason.
- Do not hand-edit generated `AGENTS.md` files.
- Keep each phase independently reviewable and commit-ready.
- If tests fail after a phase: stop, classify as baseline/environment/refactor regression, fix only the current phase if clearly caused by it, otherwise ask user for direction. Do not start the next phase.

## Phase Gate Protocol
For every implementation phase:
1. Assistant implements only that phase.
2. Assistant re-reads modified files and runs the smallest relevant local checks it can.
3. Assistant stops and gives the user:
   - changed files,
   - commands for the user to run,
   - manual verification checklist,
   - rollback signal,
   - explicit request for approval before the next phase.
4. User runs tests/manual verification.
5. Do not begin the next phase until the user explicitly confirms that their automated checks and manual verification passed and approves continuing.
6. If approved, user/assistant commits the phase before continuing. Recommended commit style: `Refactor <area> source split phase N`.

## Phase 0 — Baseline and Approval Gate

### Scope
Confirm clean starting point and establish user-owned verification baseline before risky moves.

### Files
- `src/AGENTS.md`
- `src/tui/AGENTS.md`
- `src/agent.rs`
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/render.rs`
- `src/tui/layout.rs`

### Exact Mechanical Extraction Target
None. Planning/baseline only.

### Stop Conditions
- Working tree contains unrelated dirty files the user does not approve carrying forward.
- Baseline tests fail and failure is not already known/accepted by the user.
- User has not explicitly approved Phase 1.

### User-Run Automated Commands
```bash
git status --short
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

### Manual Verification
- Confirm current CLI/TUI behavior is acceptable before refactor begins.
- Confirm there is a recent commit checkpoint for the completed safe source structure refactor.

### Acceptance Criteria
- Baseline status and command results are known.
- User explicitly approves Phase 1.

### Rollback Signal
Any unexplained baseline failure. Do not refactor until resolved or accepted.

## Phase 1 — Split `src/agent.rs` Prompt Assembly Only

### Scope
Extract prompt/context assembly helpers from `src/agent.rs` while keeping `AgentSession` and run flow in place.

### Files
- `src/agent.rs`
- New likely file: `src/agent/prompt.rs` or `src/agent_prompt.rs` depending on the least disruptive module path
- `src/lib.rs` only if module declaration mechanics require it; no API narrowing

### Exact Mechanical Extraction Target
Move only prompt-building and context-formatting items, such as:
- `build_system_prompt`
- instruction/skill prompt section formatting helpers if present near that function
- tests directly tied to prompt assembly

Keep in `src/agent.rs`:
- `AgentSession`
- provider request/turn orchestration
- tool execution and continuation logic
- persistence/session event writes

### Stop Conditions
- Extraction requires changing provider request semantics.
- Extraction requires making internal prompt helpers public beyond the agent module.
- Prompt-related tests need assertion changes beyond path/import updates.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo test agent::
cargo test --test foundation
cargo check
```
If `cargo test agent::` matches no useful tests, run:
```bash
cargo test
```

### Manual Verification
- Run a simple print-mode prompt and confirm normal assistant response.
- Confirm instruction/skill loading still appears to work for a prompt that uses project instructions or a known skill.
- Confirm no user-facing prompt text or diagnostics changed unexpectedly.

### Acceptance Criteria
- `src/agent.rs` no longer owns prompt assembly internals.
- Agent behavior and public API compile unchanged.
- No provider/tool continuation code moved in this phase.

### Rollback Signal
Different provider input construction, missing system instructions/skills, or any failure in `cargo test --test foundation`.

## Phase 2 — Split `src/agent.rs` Tool Continuation Helpers

### Scope
Extract tool-call serialization, fingerprints, activity metadata, and continuation item helpers without changing tool execution order.

### Files
- `src/agent.rs`
- New likely file: `src/agent/tool_continuation.rs` or adjacent private module
- Existing tool/session/provider files only for import path fixes, not behavior edits

### Exact Mechanical Extraction Target
Move cohesive helper items such as:
- `ToolCallFingerprint`
- `has_function_call_item`
- `function_call_item`
- `function_call_output_item`
- `arguments_json_text`
- `activity_id_for_call`
- `tool_activity_metadata`
- directly related tests

Keep in `src/agent.rs`:
- actual loop sequencing
- `execute_tool_call` unless extraction is trivial and private
- append/session persistence behavior unless separately approved

### Stop Conditions
- Any provider message JSON shape would change.
- Tool call ordering, IDs, or continuation loop logic must be edited semantically.
- Helper visibility must become crate-public for convenience.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo test agent::
cargo test tools::
cargo check
cargo test
```

### Manual Verification
- Run a prompt that invokes a safe read-only tool, such as reading a small file, and confirm tool call/result continuation completes.
- Run a prompt that invokes multiple tool calls if practical and confirm ordering/display remains sane.
- Confirm no raw or malformed tool JSON appears in normal output.

### Acceptance Criteria
- Tool continuation helper code is outside the main agent run file.
- Provider-facing JSON, activity metadata, and tool ordering are unchanged.
- Full tests pass for the user.

### Rollback Signal
Tool calls hang, repeat, appear out of order, lose results, or produce changed continuation payloads.

## Phase 3 — Split Remaining `src/agent.rs` Runtime Utilities Conservatively

### Scope
Only if Phases 1-2 are stable, extract low-risk utility code from `src/agent.rs`. Stop instead of forcing splits across tightly coupled run logic.

### Files
- `src/agent.rs`
- New likely file: `src/agent/util.rs` or adjacent private module

### Exact Mechanical Extraction Target
Candidate moves only if mechanically isolated:
- `normalize_agent_identifier`
- `safe_error_message`
- `estimate_provider_request_input_tokens`
- `AssistantOnlySink`
- `AssistantChunkBatch`

Do not split `AgentSession::run*` orchestration in this phase unless it is pure movement with no behavior edits.

### Stop Conditions
- Extraction crosses provider streaming, cancellation, persistence, or session boundaries.
- The move requires broad public visibility or rewrites large methods.
- Diff becomes hard to review as a mechanical move.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo test agent::
cargo check
cargo test
cargo clippy -- -D warnings
```

### Manual Verification
- Run one normal assistant prompt.
- Run one prompt that triggers an error path if easy/safe, and confirm error text is still user-safe and useful.
- Confirm session persistence/history still behaves as before for a normal turn.

### Acceptance Criteria
- Remaining `src/agent.rs` is smaller but still owns high-level orchestration.
- No public API changes.
- No semantic edits to streaming/session/tool continuation behavior.

### Rollback Signal
Changed error wording in important paths, broken streaming/final output, or session history regressions.

## Phase 4 — TUI State: Prompt and Autocomplete Extraction

### Scope
Extract prompt editor and slash autocomplete state from `src/tui/state.rs` while keeping `MissionControlState` as the display-state facade.

### Files
- `src/tui/state.rs`
- New likely files: `src/tui/prompt.rs`, `src/tui/autocomplete.rs`
- `src/tui/input.rs`
- `src/tui/render.rs`

### Exact Mechanical Extraction Target
Move cohesive items such as:
- prompt text/cursor insert/delete/backspace/clear/take helpers
- prompt scroll and visual row helpers
- `AutocompleteCandidate` / autocomplete state operations if visibility remains contained
- directly related tests

### Stop Conditions
- Keybindings or command execution behavior would change.
- Prompt/autocomplete state would need persistence or serialization.
- `input.rs`/`render.rs` require broad public access to internals.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo test tui::state
cargo test tui::input
cargo test tui::render
cargo check
```
If filters are insufficient:
```bash
cargo test tui::
cargo test
```

### Manual Verification
In Mission Control TUI:
- Type, edit, backspace/delete, move cursor, and submit a prompt.
- Test multiline or long prompt wrapping.
- Type `/` and verify autocomplete appears, moves selection, accepts/dismisses as before.
- Confirm `/new` behavior still clears display state without provider submission.

### Acceptance Criteria
- Prompt/autocomplete logic is separated from general state reducer code.
- TUI behavior remains display-only and unit-testable.
- No keybinding or slash-command semantic changes.

### Rollback Signal
Cursor position, wrapping, autocomplete selection, prompt submission, or `/new` behavior changes.

## Phase 5 — TUI State: Activity and Transcript Extraction

### Scope
Extract activity tree, transcript reconciliation, preview/detail formatting helpers from `src/tui/state.rs` without changing event semantics.

### Files
- `src/tui/state.rs`
- New likely files: `src/tui/activity.rs`, `src/tui/transcript.rs`
- `src/tui/events.rs`
- `src/output.rs` only for import fixes if needed

### Exact Mechanical Extraction Target
Move cohesive items such as:
- `ActivityNode` helpers, status/kind label helpers, visible-node helpers
- transcript push/reconciliation helpers
- preview sanitization/truncation/detail formatting helpers
- directly related tests

Keep `MissionControlState` event application facade stable.

### Stop Conditions
- Critical event classification or channel/backpressure behavior would change.
- Assistant final/tool result reconciliation would need semantic edits.
- Preview redaction/control-sequence stripping becomes less clear or less tested.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo test tui::state
cargo test tui::events
cargo check
cargo test
```

### Manual Verification
In Mission Control TUI:
- Run a prompt with assistant streaming and confirm final transcript is readable.
- Run a safe tool action and inspect activity tree/detail pane.
- Confirm failed/running activity selection and detail scrolling still work if practical.
- Confirm no credentials/control garbage appear in previews.

### Acceptance Criteria
- Activity/transcript logic is separated but final reconciliation remains unchanged.
- Preview/detail output remains sanitized.
- TUI state remains display-only.

### Rollback Signal
Missing final assistant text, duplicated transcript entries, incorrect activity statuses, broken detail pane, or leaked unsanitized output.

## Phase 6 — TUI Render Component Extraction

### Scope
Split `src/tui/render.rs` by existing render concerns while preserving `render::draw()` and visible output.

### Files
- `src/tui/render.rs`
- Existing `src/tui/layout.rs`
- New likely files only as justified: `src/tui/render_header.rs`, `src/tui/render_transcript.rs`, `src/tui/render_activity.rs`, `src/tui/render_prompt.rs`
- `src/tui/theme.rs` if present, imports only

### Exact Mechanical Extraction Target
Move cohesive render helpers such as:
- header/status/help rendering
- transcript line rendering
- activity tree/detail rendering
- prompt/autocomplete rendering

Do not move layout already owned by `src/tui/layout.rs` except for small geometry helpers still in `render.rs` that clearly belong there.

### Stop Conditions
- Visible strings, styles, pane proportions, or help text would change.
- Widget redesign is needed.
- Extraction scatters tightly coupled code into too many files.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo test tui::render
cargo test tui::input
cargo test tui::
cargo check
```

### Manual Verification
In Mission Control TUI:
- Confirm panes render in expected positions and proportions.
- Confirm header/status/help overlay text appears as before.
- Confirm transcript, activity tree, detail pane, prompt, and autocomplete render correctly.
- Use mouse/keyboard pane interactions if available and confirm hit testing still works.

### Acceptance Criteria
- `render::draw()` remains the high-level facade.
- Render helper code is organized by component without style/layout changes.
- Tests and manual visual smoke checks pass.

### Rollback Signal
Changed layout, missing panes, broken help/autocomplete overlay, unreadable styles, or mouse hit-test regressions.

## Phase 7 — TUI Input Split Only If Still Obviously Safe

### Scope
Reassess `src/tui/input.rs` after state/render extraction. Split only keybinding metadata/action mapping if the boundary is obvious.

### Files
- `src/tui/input.rs`
- New possible file: `src/tui/keybindings.rs`
- `src/tui/state.rs`
- `src/tui/render.rs`

### Exact Mechanical Extraction Target
Candidate moves:
- `KeyPattern`
- keybinding/help metadata
- action lookup tables or `action_for_key` support helpers

Keep input facade behavior in place:
- `handle_key`
- `handle_key_with_viewport`
- command execution remains outside input; autocomplete is advisory only

### Stop Conditions
- Split requires keybinding behavior or help text changes.
- Split requires moving command execution authority into input.
- Visibility widening outweighs readability gain.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo test tui::input
cargo test tui::render
cargo test tui::state
cargo check
cargo test
```

### Manual Verification
In Mission Control TUI:
- Exercise navigation keys, prompt editing keys, submit/cancel behavior, autocomplete keys, tree/detail scrolling, and help display.
- Confirm documented help text still matches actual keys.

### Acceptance Criteria
- Either a safe input split is completed, or the phase completion summary explicitly records why input remains unsplit; no separate repo documentation is required.
- No keybinding, help text, or command authority changes.

### Rollback Signal
Any changed key behavior, stale help text, lost prompt input, or broken tree/detail navigation.

## Phase 8 — Final Visibility, Dead-Code, and Commit-Ready Review

### Scope
Clean up refactor-only visibility/import leftovers and verify all phases as a behavior-preserving sequence.

### Files
- All files modified in Phases 1-7
- `src/lib.rs`
- `tests/` only if tests were mechanically moved/updated

### Exact Mechanical Extraction Target
None beyond cleanup of imports, module declarations, and visibility created by the splits.

### Stop Conditions
- Any cleanup would remove or narrow public API without proof.
- Any warning suppression is proposed to make the refactor pass.
- Full verification fails.

### User-Run Automated Commands
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
git diff --check
git diff --stat
```

### Manual Verification
- Review final diff for mechanical moves/imports/tests only.
- Confirm each phase has its own commit or can be cleanly reviewed as a phase.
- Run one final CLI print-mode prompt and one final Mission Control TUI smoke test.

### Acceptance Criteria
- No new unnecessary `pub`/`pub(crate)` exposure remains.
- No new `#[allow(dead_code)]` / `#[allow(unused_imports)]` is introduced.
- Public API remains stable.
- Final verification passes for the user.

### Rollback Signal
Full-suite failure, broad semantic diff, public API drift, or warning suppressions introduced by the refactor.

## Handling User-Run Test Failures After a Phase
- Stop immediately; do not start the next phase.
- Capture exact failing command and output.
- Compare against Phase 0 baseline.
- If clearly caused by the current phase, fix within current phase and ask user to rerun the same commands/manual checks.
- If unrelated, environment-dependent, or ambiguous, ask the user whether to pause, revert the phase, or proceed with a documented known failure.
- Commit only after the user confirms the phase is acceptable.

## Recommended Phase Commit Sequence
1. `Refactor agent prompt assembly split`
2. `Refactor agent tool continuation split`
3. `Refactor agent runtime utility split`
4. `Refactor TUI prompt autocomplete state split`
5. `Refactor TUI activity transcript state split`
6. `Refactor TUI render components split`
7. `Refactor TUI input keybinding split` or `Document TUI input split deferral`
8. `Review split visibility and verification`

## Explicit Out of Scope
- Starting implementation before user approval of Phase 1.
- Combining multiple risky phases into one broad diff.
- Feature changes, TUI redesign, keybinding changes, provider/session/tool semantic changes.
- PRD/ADR creation.
- Generated `AGENTS.md` hand edits.

## Self-Review
PASS — The plan is phase-gated, behavior-preserving, includes exact extraction targets, user-run commands, manual verification, stop conditions, acceptance criteria, rollback signals, and commit strategy for each phase.