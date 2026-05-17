# Source Structure Recommendations Implementation Plan

## Objective
Implement the approved Rust source/workspace structure recommendations with bounded, behavior-preserving changes: confirm the crate public API intent, add local boundary documentation where useful, mechanically split oversized source modules only where boundaries are already evident, reassess dead code after moves, and preserve all observable CLI/TUI/tool behavior.

## Evidence Read Before Planning
- `src/AGENTS.md`: synchronous runtime, flat modules unless a directory boundary already owns the concern, new public exports need an external import or integration-test reason.
- `src/tui/AGENTS.md`: TUI is display-only, blocking worker/channel path stays intact, render/input/state should remain unit-testable.
- `docs/AGENTS.md`: plans are historical execution aids; source and current docs win.
- `src/lib.rs`: public API already comments intentional surface and exports `commands`, `config`, `context`, `instructions`, `sessions`, `skills`, plus `ChatMessage`, `MessageRole`, `Usage`, and `run_from_env()`.
- `tests/foundation.rs`: integration tests import public modules and `ChatMessage`/`Usage`, proving part of public API intent.
- Current large-file evidence: `src/tools/mod.rs` 1355 lines, `src/tui/state.rs` 2355 lines, `src/tui/render.rs` 1635 lines, `src/tui/input.rs` 1249 lines, `src/agent.rs` 2401 lines.
- Existing module boundaries: `src/tools/args.rs`, `src/tools/capability.rs`, `src/tools/process.rs`; `src/rendering/`; `src/cli/`; `src/tui/`.

## Global Guardrails
- Preserve observable behavior. This is a source-structure/refactor/docs pass, not a feature pass.
- Keep public API stable unless a later implementation explicitly proves a symbol is not externally needed and updates tests accordingly. Default: no public narrowing.
- Respect local instructions: read `src/AGENTS.md` before source edits and `src/tui/AGENTS.md` before TUI edits.
- Prefer mechanical extraction: move cohesive functions/types with minimal logic edits, then fix imports/visibility.
- Do not combine semantic changes with file moves. If behavior improvement is discovered, defer it to a separate bug-fix plan.
- Keep modules flat unless the directory boundary already exists or the moved concern is clearly owned by an existing directory.
- Do not delete files or dead-code allowances without reference verification.
- No speculative abstractions, trait layers, async migration, new runtime paths, or TUI persistence.
- Maintain current tests. Add or relocate tests only to preserve coverage after extraction.

## Verification Ladder
Use the smallest relevant verification after each stage, then run the full suite at the end.

Baseline and final verification commands:
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

Stage-local checks may use narrower commands first, such as:
```bash
cargo fmt --check
cargo test tools::
cargo test tui::
cargo test --test foundation
cargo check
```
If a narrow module test filter does not match due to Rust test naming/module privacy, run `cargo test` instead and record that the narrow filter was not applicable.

## Phase 0 — Baseline and Instruction Refresh

### Task 0.1 — Re-read local instructions immediately before implementation
- What: Confirm the active source-edit rules before any source changes.
- References: `src/AGENTS.md`, `src/tui/AGENTS.md`.
- Acceptance criteria:
  - Implementer has current source/TUI constraints in context.
  - No edits performed before instruction refresh.
- Guardrails:
  - Do not edit generated `AGENTS.md` files.
  - Do not infer provider/TUI rules from stale plan files.
- Verification:
  - Manual: note the instruction files read in implementation summary.

### Task 0.2 — Capture clean baseline
- What: Confirm working tree and required test baseline before refactors.
- References: repository root, `Cargo.toml`.
- Acceptance criteria:
  - Current `git status --short` is recorded.
  - Baseline command results are recorded before source moves.
  - `cargo test` is run before any source moves. If it cannot be run, stop and ask the caller whether to proceed without a full baseline; do not start mechanical moves on an unverified baseline.
- Guardrails:
  - Do not proceed if unrelated dirty changes would make mechanical moves ambiguous without caller approval.
  - Do not fix baseline failures as part of a move; classify them first and stop for caller direction if failures are unrelated or ambiguous.
- Verification:
  - `git status --short`
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`

## Phase 1 — Confirm and Protect Public API Intent

### Task 1.1 — Audit crate-level public API uses
- What: Confirm whether `src/lib.rs` exports are intentionally public and externally exercised.
- References: `src/lib.rs`, `tests/foundation.rs`, `src/bin/magi-code.rs`, `src/bin/mc.rs`, `Cargo.toml`.
- Acceptance criteria:
  - `run_from_env()` remains available for both binaries.
  - Existing integration-test imports from `commands`, `config`, `context`, `instructions`, `sessions`, `skills`, `ChatMessage`, and `Usage` still compile.
  - No new public exports are introduced unless an integration test or external import requires them.
- Guardrails:
  - Do not narrow public modules in this pass by default.
  - Do not expose tool/TUI/provider internals to make refactoring easier.
- Verification:
  - `cargo test --test foundation`
  - `cargo check`

### Task 1.2 — Keep or minimally clarify the `src/lib.rs` API comment
- What: If the audit confirms the current intent, leave `src/lib.rs` unchanged or make only a comment clarification; no behavior change.
- References: `src/lib.rs`, `tests/foundation.rs`.
- Acceptance criteria:
  - Public API rationale remains explicit in `src/lib.rs`.
  - Foundation test names continue to explain why API remains public.
- Guardrails:
  - Do not add public re-exports for implementation convenience.
  - Do not remove `MessageRole`/`Usage`/`ChatMessage` exports unless tests are deliberately revised with a documented justification.
- Verification:
  - `cargo fmt --check`
  - `cargo test --test foundation`

## Phase 2 — Discover Boundary Documentation Workflow, Then Add Existing-Directory Guidance

### Task 2.0 — Discover AGENTS generation/custom-file workflow
- What: Before adding boundary docs, determine the repo convention for generated `AGENTS.md` files and custom source files.
- References: repository root, `AGENTS.md`, `src/AGENTS.md`, existing `**/AGENTS_CUSTOM.MD` files if present, scripts/configuration that mention `AGENTS_CUSTOM` or `AGENTS.md` generation.
- Acceptance criteria:
  - Implementer records whether `AGENTS.md` is generated, the expected custom-file casing (`AGENTS_CUSTOM.MD`), and the command/workflow if one exists.
  - If a generator/workflow exists, boundary documentation changes follow that workflow.
  - If no generator/workflow is discoverable, add only the appropriate `AGENTS_CUSTOM.MD` source files and do not hand-edit generated `AGENTS.md` outputs.
- Guardrails:
  - Do not create a lowercase custom-file variant; preserve the repo convention casing `AGENTS_CUSTOM.MD`.
  - Do not hand-edit generated `AGENTS.md` unless the discovered workflow explicitly requires it.
  - Do not modify source code in this discovery task.
- Verification:
  - Search/read evidence for the convention, for example `find .. -name 'AGENTS_CUSTOM*' -o -name 'AGENTS.md'` and `grep -R "AGENTS_CUSTOM\|generate.*AGENTS\|AGENTS.md" -n .` with suitable excludes.
  - Manual: record the discovered workflow and files checked in the implementation summary.

### Task 2.1 — Add `src/tools/AGENTS_CUSTOM.MD` if tool boundary guidance is missing
- What: Document local rules for tool runtime safety and module ownership, then let the repo’s generation process update generated docs only if that is the established workflow. If no generation command is available, add the custom source file and do not hand-edit generated output.
- References: `src/tools/mod.rs`, `src/tools/args.rs`, `src/tools/capability.rs`, `src/tools/process.rs`, `src/AGENTS.md`.
- Acceptance criteria:
  - Tool boundary docs cover cwd/root containment, mutation locks, exact edit/write behavior, bash timeout/process-tree handling, ffgrep limits, subagent dispatch safety, and redaction expectations.
  - Docs state that `mod.rs` is the facade/dispatch owner after splits.
  - No source behavior changes are made in this documentation task.
- Guardrails:
  - Do not duplicate secrets or fixture real credentials.
  - Do not widen tool permissions or describe aspirational behavior not in source.
  - Do not hand-edit generated `src/tools/AGENTS.md` if project convention says generated files come from `AGENTS_CUSTOM.MD`.
- Verification:
  - Re-read written doc.
  - `git diff -- src/tools/AGENTS_CUSTOM.MD src/tools/AGENTS.md`

### Task 2.2 — Add `src/rendering/AGENTS_CUSTOM.MD` if rendering boundary guidance is missing
- What: Document local rendering module rules before any future rendering changes.
- References: `src/rendering/mod.rs`, `src/rendering/diff.rs`, `src/rendering/highlight.rs`, `src/rendering/markup.rs`, `src/AGENTS.md`.
- Acceptance criteria:
  - Docs clarify that rendering is presentation-only, must not leak hidden reasoning/secrets, and should keep syntax/diff/markup behavior testable.
  - No rendering code changes are bundled with docs.
- Guardrails:
  - Do not prescribe new rendering architecture beyond existing module boundaries.
  - Do not duplicate README-level CLI guidance.
- Verification:
  - Re-read written doc.
  - `git diff -- src/rendering/AGENTS_CUSTOM.MD src/rendering/AGENTS.md`

### Task 2.3 — Add `src/cli/AGENTS_CUSTOM.MD` if CLI boundary guidance is missing
- What: Document CLI ownership of Clap/env/settings/auth/session mode selection and diagnostic behavior.
- References: `src/cli/mod.rs`, `src/cli/diagnostics.rs`, `src/cli/interactive.rs`, `src/cli/print.rs`, `src/shell.rs`, `src/AGENTS.md`.
- Acceptance criteria:
  - Docs clarify CLI mode selection, recoverable diagnostics, no panics for user config errors, and README/foundation-test updates for user-visible flags.
  - No CLI code changes are bundled with docs.
- Guardrails:
  - Do not move shell/provider/session logic into CLI docs as ownership changes.
  - Do not change PRD/ADR/RFC docs in this pass.
- Verification:
  - Re-read written doc.
  - `git diff -- src/cli/AGENTS_CUSTOM.MD src/cli/AGENTS.md`

## Phase 3 — Mechanically Split `src/tools/mod.rs`

### Task 3.1 — Extract filesystem path/mutation helpers
- What: Move filesystem containment and mutation helpers from `src/tools/mod.rs` into a private child module, keeping `ToolRuntime` dispatch behavior unchanged.
- References: `src/tools/mod.rs`, new `src/tools/fs.rs`, `src/tools/args.rs`, `src/tools/process.rs`.
- Candidate moved items:
  - `resolve_existing`, `resolve_for_write`, `join_user_path`, `ensure_inside`, `file_lock`, `nearest_existing_ancestor`, `lexical_normalize`.
  - `read`, `write_file`, and `edit` may move with helpers if borrow/visibility boundaries stay cleaner.
- Acceptance criteria:
  - `src/tools/mod.rs` remains the facade declaring `mod args; mod capability; mod process; mod fs;` and dispatching capabilities.
  - Path escape protections, symlink handling, exact edit semantics, and mutation lock behavior are unchanged.
  - Existing filesystem tool tests still cover the moved code.
- Guardrails:
  - Do not make helper functions `pub` outside `tools` unless required by call sites; prefer `pub(super)`/private.
  - Do not weaken canonicalization or lexical-normalization checks.
  - Do not change JSON metadata shapes.
- Verification:
  - `cargo fmt --check`
  - `cargo test tools::`
  - If narrow filter is insufficient: `cargo test`
  - `cargo check`

### Task 3.2 — Extract bash execution/preflight
- What: Move bash/shell execution and cwd-scope preflight logic into a private child module.
- References: `src/tools/mod.rs`, new `src/tools/bash.rs`, `src/tools/args.rs`, `src/tools/process.rs`.
- Candidate moved items:
  - `bash`, `preflight_bash_cwd_scope`, `shell_like_tokens`, and any bash-only helper imports.
- Acceptance criteria:
  - `ToolCapability::Bash` and `shell` alias behavior remain unchanged.
  - Timeout, process-tree termination, stdout/stderr capture, and metadata remain unchanged.
  - Bash tests remain present and passing after move.
- Guardrails:
  - Do not alter command parsing semantics while extracting.
  - Do not bypass `terminate_child_tree` or bounded pipe reads.
  - Do not add async runtime or shell streaming.
- Verification:
  - `cargo fmt --check`
  - `cargo test tools::`
  - `cargo check`

### Task 3.3 — Extract ffgrep implementation
- What: Move ripgrep-backed and fallback grep logic into a private child module.
- References: `src/tools/mod.rs`, new `src/tools/grep.rs`, `src/tools/args.rs`.
- Candidate moved items:
  - `ffgrep`, `ffgrep_rg`, `ffgrep_rg_with_bin`, `ffgrep_fallback`, `ffgrep_fallback_with_limits`, `process_ffgrep_fallback_file`, `push_ffgrep_match`.
- Acceptance criteria:
  - Provider-facing ffgrep result content and metadata remain unchanged.
  - Fallback limits, binary/unreadable-file behavior, context output, and truncation semantics remain unchanged.
  - Existing ffgrep tests move or keep compiling without coverage loss.
- Guardrails:
  - Do not change regex matching, context-window ordering, or elapsed/byte metadata just to simplify move.
  - Do not scan outside cwd.
- Verification:
  - `cargo fmt --check`
  - `cargo test tools::`
  - `cargo check`

### Task 3.4 — Rebalance tool tests after extraction
- What: Keep tests with the modules they exercise where practical; otherwise leave integration-style module tests in `mod.rs` if they cover dispatch facade behavior.
- References: `src/tools/mod.rs`, `src/tools/fs.rs`, `src/tools/bash.rs`, `src/tools/grep.rs`.
- Acceptance criteria:
  - Tests for private helpers can still access those helpers without broadening production visibility.
  - Dispatch/API tests stay near `ToolRuntime` facade.
  - No test assertions are removed to make refactor pass.
- Guardrails:
  - Do not use `#[allow(dead_code)]`, `#[allow(unused_imports)]`, or public visibility to silence extraction mistakes.
  - Do not delete tests unless replaced by equivalent coverage.
- Verification:
  - `cargo test tools::`
  - `cargo test`

### Task 3.5 — Batch checkpoint after docs and tools
- What: Review the first implementation batch after boundary docs and tools extraction before starting TUI moves.
- References: `src/tools`, `src/rendering`, `src/cli`, generated/custom AGENTS docs touched by the discovered workflow.
- Acceptance criteria:
  - Docs/tool changes are independently verified and summarized.
  - Any generator workflow output is present only if produced or required by the discovered workflow.
  - Caller has enough evidence to stop, review, or continue before higher-risk TUI refactors.
- Guardrails:
  - Do not start TUI state/render/input moves if docs/tools verification is failing.
  - Do not mix fixes for docs/tools with TUI extraction in the same unreviewed batch if failures are ambiguous.
- Verification:
  - `cargo fmt --check`
  - `cargo test tools::` or `cargo test` if the narrow filter is insufficient
  - `cargo check`
  - `git diff --check`
  - `git diff --stat`

## Phase 4 — Split TUI State by Existing Concerns

### Task 4.1 — Extract prompt editor and autocomplete helpers from `src/tui/state.rs`
- What: Move prompt cursor/editing/wrapping and autocomplete state operations into private child modules while keeping `MissionControlState` as the facade type.
- References: `src/tui/state.rs`, new `src/tui/prompt.rs`, new `src/tui/autocomplete.rs`, `src/tui/input.rs`, `src/tui/render.rs`, `src/tui/AGENTS.md`.
- Candidate moved items:
  - Prompt methods: `prompt_text`, cursor movement, insert/backspace/delete/clear/take, prompt scrolling, visual row helpers.
  - Autocomplete types/methods if cleaner: `AutocompleteCandidate`, `AutocompleteState`, `autocomplete_visible`, recompute/dismiss/move/accept helpers.
- Acceptance criteria:
  - `input.rs` and `render.rs` continue using the same `MissionControlState` behavior.
  - Unicode width, multiline prompt, cursor scroll, and slash autocomplete tests pass unchanged or move with equivalent assertions.
  - TUI state remains display-only and is not serialized.
- Guardrails:
  - Do not change keybindings or command execution authority.
  - Do not add runtime dependencies or terminal validation requirements for unit-testable logic.
  - Do not persist prompt/autocomplete fields.
- Verification:
  - `cargo fmt --check`
  - `cargo test tui::state`
  - `cargo test tui::input`
  - If filters miss tests: `cargo test tui::` or `cargo test`
  - `cargo check`

### Task 4.2 — Extract transcript/activity reducer helpers from `src/tui/state.rs`
- What: Move activity tree, transcript reconciliation, preview sanitization, and detail formatting helpers into private child modules as mechanical slices.
- References: `src/tui/state.rs`, new `src/tui/activity.rs`, new `src/tui/transcript.rs`, `src/tui/events.rs`, `src/output.rs`.
- Candidate moved items:
  - Activity types/helpers: `ActivityNode`, status/kind labels, metadata compaction, `visible_nodes`, attach/aggregate/select behavior.
  - Transcript helpers: `push_transcript`, assistant delta reconciliation, `transcript_entry_parts`, visual text formatting, preview truncation/sanitization.
- Acceptance criteria:
  - Critical event reconciliation behavior remains unchanged: assistant final/tool result can repair dropped deltas.
  - Activity expansion/selection/scroll behavior remains unchanged.
  - Preview sanitization still uses shared redaction and strips control sequences.
- Guardrails:
  - Do not change `ActivityEvent` classifications, channel semantics, or event loss rules.
  - Do not leak credentials or hidden reasoning in previews/detail text.
  - Avoid circular module visibility; keep `state.rs` as the state facade if needed.
- Verification:
  - `cargo fmt --check`
  - `cargo test tui::state`
  - `cargo test tui::events`
  - `cargo check`

### Task 4.3 — Stop splitting TUI state if cohesion worsens
- What: Evaluate whether remaining `state.rs` still has too many cross-cutting private helpers after Tasks 4.1-4.2.
- References: `src/tui/state.rs`, new TUI child modules.
- Acceptance criteria:
  - If further extraction would require broad public visibility or semantic rewrites, stop and document remaining large-file risk instead of forcing it.
  - Remaining `state.rs` retains the `MissionControlState` type and event application facade.
- Guardrails:
  - Do not chase arbitrary line-count goals.
  - Do not create a directory under `src/tui/` unless a boundary is clearly directory-worthy and justified.
- Verification:
  - Manual: inspect final visibility (`pub(crate)`/`pub(super)`) and module dependencies.
  - `cargo clippy -- -D warnings` before leaving this phase if many visibility/import changes occurred.

## Phase 5 — Split TUI Render by Pane/Component

### Task 5.1 — Extract layout and pane geometry from `src/tui/render.rs`
- What: Move layout structs/geometry helpers into a private child module while preserving external render facade functions.
- References: `src/tui/render.rs`, new `src/tui/layout.rs`, `src/tui/state.rs`, `src/tui/input.rs`.
- Candidate moved items:
  - `TuiPane`, `TuiLayout`, `layout_for`, `content_text_area_for_pane`, `contains`, `centered_rect`, inset helpers.
- Acceptance criteria:
  - Mouse routing/pane hit testing remains unchanged.
  - Prompt height and help overlay geometry remain unchanged.
  - Render tests for layout still pass.
- Guardrails:
  - Do not change pane proportions or status/help text in this extraction.
  - Do not expose layout beyond `tui` unless an existing call site requires it.
- Verification:
  - `cargo fmt --check`
  - `cargo test tui::render`
  - `cargo test tui::input`
  - `cargo check`

### Task 5.2 — Extract pane drawing functions
- What: Move cohesive pane/component rendering functions into private child modules, keeping `render::draw()` as the high-level facade.
- References: `src/tui/render.rs`, possible new files `src/tui/render_header.rs`, `src/tui/render_transcript.rs`, `src/tui/render_activity.rs`, `src/tui/render_prompt.rs`, or fewer files if that is less churn.
- Candidate moved items:
  - Header/status/help block helpers.
  - Transcript line rendering.
  - Activity tree/detail rendering.
  - Prompt/autocomplete rendering.
- Acceptance criteria:
  - `draw()` call sequence and visible strings/styles remain unchanged.
  - Tests that assert help text, prompt rendering, transcript rendering, and tree/detail behavior pass unchanged or move with equivalent assertions.
  - `theme.rs` remains the styling source; no duplicated color constants.
- Guardrails:
  - Keep extraction coarse enough to reduce file size without scattering tightly coupled widget code.
  - Do not redesign ratatui widgets, style palette, or layout.
  - Do not require browser/live terminal validation; unit tests remain primary for this mechanical pass.
- Verification:
  - `cargo fmt --check`
  - `cargo test tui::render`
  - `cargo test tui::`
  - `cargo check`

## Phase 6 — Reassess `src/tui/input.rs` After State/Render Moves

### Task 6.1 — Split only if a safe keybinding/action boundary remains obvious
- What: After state/render extraction, decide whether `input.rs` still needs a mechanical split. If yes, move keybinding metadata/help text into a private child module and keep `handle_key*` as input facade functions.
- References: `src/tui/input.rs`, possible new `src/tui/keybindings.rs`, `src/tui/state.rs`, `src/tui/render.rs`.
- Acceptance criteria:
  - Default keybindings, help text, and action mapping remain unchanged.
  - `handle_key` and `handle_key_with_viewport` behavior remains unchanged.
  - Existing input tests pass.
- Guardrails:
  - Do not alter key labels/descriptions as part of extraction.
  - Do not move command execution into input; autocomplete remains advisory only.
  - If split requires large visibility widening, stop and document it as out of scope.
- Verification:
  - `cargo fmt --check`
  - `cargo test tui::input`
  - `cargo test tui::`
  - `cargo check`

### Task 6.2 — Batch checkpoint after TUI phase
- What: Review TUI extraction as a separate batch before dead-code/API cleanup.
- References: `src/tui/state.rs`, `src/tui/render.rs`, `src/tui/input.rs`, any new `src/tui/*.rs` modules.
- Acceptance criteria:
  - TUI state/render/input behavior has been verified with relevant tests.
  - Any forced or unsafe split opportunity is explicitly deferred instead of completed by broad visibility widening.
  - Diff is reviewed for mechanical-only TUI changes before proceeding to cleanup.
- Guardrails:
  - Do not proceed to dead-code removal if TUI tests fail or if the split required semantic changes.
  - Do not force a bad TUI split to satisfy line-count goals.
- Verification:
  - `cargo fmt --check`
  - `cargo test tui::` or `cargo test` if the narrow filter is insufficient
  - `cargo check`
  - `git diff --check`
  - `git diff --stat`

## Phase 7 — Dead-Code and Unused-API Reassessment

### Task 7.1 — Review existing dead-code allowance and new visibility after splits
- What: Reassess dead code once modules compile, especially current `#[allow(dead_code)]` on `ToolRuntime::dispatch` and any new helper visibility added during extraction.
- References: `src/tools/mod.rs`, new `src/tools/*.rs`, `src/tui/*.rs`, `src/lib.rs`, `tests/foundation.rs`.
- Acceptance criteria:
  - No new unnecessary `pub`/`pub(crate)` exposure remains solely from refactor convenience.
  - Existing `ToolRuntime::dispatch` compatibility helper is either still justified by tests/compatibility comment or safely removed with proof all call sites use `dispatch_with_context`/other paths.
  - No new `#[allow(dead_code)]`, `#[allow(unused_imports)]`, `as any` equivalent, or warning suppression is introduced.
- Guardrails:
  - Do not delete exported/public API without reference verification and tests proving no external need within this crate.
  - Do not remove compatibility helpers just because private tests do not exercise them.
- Verification:
  - `cargo clippy -- -D warnings`
  - `cargo test --test foundation`
  - `grep -R "allow(dead_code)\|allow(unused" -n src tests`

### Task 7.2 — Final full verification and behavior-preservation review
- What: Run full formatting, compilation, tests, and linting; review diffs for mechanical-only scope.
- References: all modified files.
- Acceptance criteria:
  - All final verification commands pass.
  - Diff shows file moves/docs/import/visibility changes only, with no intentional user-facing behavior changes.
  - Any skipped oversized recommendation is documented as deferred with reason.
- Guardrails:
  - Do not claim behavior preservation if tests fail or if semantic edits were needed.
  - Do not hide failing clippy/test output; either fix in-scope mechanical issues or report blocker.
- Verification:
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - `git diff --check`
  - `git diff --stat`
  - `git diff -- src/lib.rs src/tools src/tui src/rendering src/cli tests/foundation.rs`
  - Review the final diff manually and confirm it is limited to approved docs, mechanical moves, imports, tests, and visibility adjustments.

## Explicit Out of Scope
- Splitting `src/agent.rs` in this pass. It is large, but prior approved order prioritized API/docs/tools/TUI/dead-code; agent splitting should get a separate plan because prompt assembly and tool continuation semantics are higher-risk.
- Provider, transport, SSE, auth, or session semantic changes.
- TUI feature changes, keybinding changes, pane proportion/style redesigns, or live terminal/browser validation beyond existing unit tests.
- Public API narrowing unless separately justified by reference verification and tests.
- PRD/ADR creation; no user-facing behavior or architecture decision change is intended.
- New abstractions, trait hierarchies, async runtime migration, or directory restructuring not backed by existing boundaries.

## Risks and Mitigations
- Risk: Mechanical moves can accidentally widen visibility or change private helper behavior. Mitigation: move tests with code, prefer `pub(super)`/private, run clippy with `-D warnings`.
- Risk: TUI state helpers are tightly coupled and extraction could worsen readability. Mitigation: stop after prompt/autocomplete and transcript/activity if further splitting requires broad visibility or semantic rewrites.
- Risk: Tool path and bash safety semantics are security-sensitive. Mitigation: split one concern at a time and run tool tests after each move.
- Risk: Generated `AGENTS.md` convention may require a generator not identified during planning. Mitigation: discover the generator/custom-file workflow first, use `AGENTS_CUSTOM.MD` casing, and avoid hand-editing generated docs unless the workflow requires it.

## Implementation Order Summary
1. Baseline/status/instruction refresh.
2. Public API audit/protection.
3. Discover AGENTS generator/custom-file workflow, then add boundary docs for `tools`, `rendering`, and `cli` if missing and appropriate.
4. Tools split: `fs`, `bash`, `grep`, then tests rebalance and checkpoint the docs/tools batch.
5. TUI state split: prompt/autocomplete, then transcript/activity, then stop if cohesion worsens.
6. TUI render split: layout, then pane/component drawing.
7. Optional input split only if keybinding boundary remains obvious, then checkpoint the TUI batch.
8. Dead-code/visibility reassessment.
9. Full verification suite plus `git diff --check`, `git diff --stat`, and final diff review.

## Self-Review Verdict
PASS — The revised plan addresses the review blockers: it uses `AGENTS_CUSTOM.MD` casing, requires workflow discovery before boundary docs, forbids hand-editing generated AGENTS output unless required, requires baseline `cargo test` before source moves or a stop for caller direction, adds batch checkpoints, and includes final diff hygiene review.
