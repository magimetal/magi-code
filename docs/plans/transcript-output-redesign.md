# Transcript Output Redesign — TUI-First Phased Implementation Plan

## Objective
Make the TUI transcript and activity experience excellent first, then keep classic CLI / `--print` output simple, predictable, and script-safe. Execute one phase at a time and stop after each phase for user validation before continuing.

## Current State / Caveats
- The existing plan was CLI-first and treated TUI work as optional late-phase alignment. This revision reverses that priority.
- The working tree may already contain unrelated/pre-existing TUI context-usage changes. Treat them as current context, not automatically in-scope for this plan.
- The working tree may also contain old Phase 1 CLI rich-renderer polish changes. Before implementing, inspect the diff and decide whether to keep, adapt, or revert them to fit this TUI-first plan.
- Do not claim any redesigned behavior is shipped until the relevant phase is implemented and user-validated.

## Ground Rules
- Hard stop after every phase. Do not start the next phase until the user explicitly approves.
- TUI quality is the priority: transcript readability, hierarchy, activity clarity, scrolling/wrapping, and terminal polish matter most.
- CLI output should stay simple and script-safe. Avoid adding rich CLI behavior unless it is clearly necessary and explicitly approved.
- Keep default non-TTY / piped `--print` output backward-compatible and machine-friendly.
- Do not introduce new dependencies unless a phase proves stdlib/local helpers are insufficient and the user approves.
- Preserve secret redaction behavior in `src/output.rs`, `src/tool_display.rs`, and any TUI presentation path.
- Keep changes narrow: transcript/activity presentation only, not provider/session/tool execution semantics.
- No PRD/ADR required.

## Current Surfaces / References
- `src/tui/state.rs`: TUI transcript/activity state, event ingestion, context usage state.
- `src/tui/render.rs`: Ratatui rendering for transcript, activity tree/detail panes, layout, scroll/wrap/help behavior.
- Other `src/tui/**` files as needed for theme/input/state tests.
- `src/output.rs`: CLI renderer/output events; use only where shared presentation or CLI cleanup requires it.
- `src/tool_display.rs`: plain `--- TOOL START/END` compatibility formatter and redaction behavior.
- `src/cli/mod.rs`, `src/cli/print.rs`, `src/cli/interactive.rs`: CLI dispatch and print/interactive output paths.
- `README.md`: user-facing mode documentation.
- `tests/foundation.rs`: print-mode and tool-block compatibility coverage.

## Phase 1 — TUI Transcript Excellence

### What
Redesign the TUI transcript surface so conversations are easy to scan, visually balanced, and robust under streaming, wrapping, and scrollback.

### References
- Primary: `src/tui/state.rs`, `src/tui/render.rs`, existing TUI tests.
- Context only: existing working-tree TUI context-usage diffs; keep only what supports transcript excellence.

### Expected Diffs
- Improve transcript entry structure/display for user messages, assistant messages, tool summaries, system/status notices, and context usage when present.
- Improve visual hierarchy: labels, spacing, borders, muted metadata, selected/focused state, empty/loading states.
- Preserve or improve scroll/wrap behavior for long assistant text, multiline input/output, and terminal resize.
- Add or update focused TUI state/render tests where feasible without broad refactors.

### Acceptance Criteria / Checklist
- [ ] TUI transcript clearly distinguishes user, assistant, tool/activity, and status/context entries.
- [ ] Long text wraps cleanly and remains navigable via existing scroll behavior.
- [ ] Streaming assistant output does not duplicate text or damage newline hygiene.
- [ ] Empty, loading, and error-ish states remain legible.
- [ ] Context-usage presentation, if retained, feels integrated and does not crowd the transcript.
- [ ] Existing unrelated context-usage changes are either explicitly incorporated or left untouched with a note for the user.

### Guardrails
- Must not alter provider/session/tool execution semantics.
- Must not make CLI rich output a prerequisite for TUI improvements.
- Must not hide or remove important tool/status information to make the UI look cleaner.
- Must not leak secret or raw write/edit payload content in transcript presentation.

### Verification
Implementation phase should run focused TUI tests and a real terminal smoke check, for example:
```sh
cargo fmt --check
cargo test tui::state
cargo test tui::render
cargo test
cargo run --bin mc -- --tui
```
Manual TUI check: submit prompts that produce assistant text, long wrapped text, and at least one tool call. Confirm transcript readability, scrolling, resize behavior, help overlay, and context/activity visibility.

### Stop Gate
Stop and ask the user to validate the TUI transcript before Phase 2.

## Phase 2 — TUI Tool and Activity Presentation

### What
Make TUI tool/activity presentation excellent: clear what is running, what succeeded/failed, what matters, and where details live.

### References
- Primary: `src/tui/state.rs`, `src/tui/render.rs`, current activity/detail pane code.
- Context: `src/tool_display.rs` only for redaction and safe summarization behavior; do not change plain compatibility blocks unless necessary.

### Expected Diffs
- Improve activity tree/status rows for pending/running/succeeded/failed tools.
- Improve detail pane summaries for common tools such as bash/read/edit/write while keeping sensitive payloads redacted or omitted.
- Present failures and cancellations in a way that is visually obvious without overwhelming the transcript.
- Preserve ordering between assistant transcript deltas and tool/activity events.
- Add or update tests for activity state transitions, redaction, ordering, and detail rendering where feasible.

### Acceptance Criteria / Checklist
- [ ] Running, success, failure, and cancelled states are visually distinct in TUI.
- [ ] Tool detail text is useful for humans but does not expose secret/raw payloads.
- [ ] Activity tree and transcript complement each other instead of duplicating noisy blocks.
- [ ] Tool events remain ordered relative to assistant output.
- [ ] TUI remains usable in narrow terminals.

### Guardrails
- Must not change default plain CLI tool block shape: `--- TOOL START`, `STATUS`, metadata, `OUTPUT`, `--- TOOL END`.
- Must not leak write/edit payloads, command secrets, metadata secrets, or parallel subagent child payloads.
- Must not couple TUI rendering to provider-specific behavior.

### Verification
Implementation phase should run focused activity/render checks and a real TUI smoke check, for example:
```sh
cargo fmt --check
cargo test tui::state
cargo test tui::render
cargo test tool_display::tests
cargo test
cargo run --bin mc -- --tui
```
Manual TUI check: trigger at least one successful read-only tool and one failing command/tool. Confirm activity tree, detail pane, transcript summaries, scrolling, and redaction.

### Stop Gate
Stop and ask the user to validate TUI tool/activity UX before Phase 3.

## Phase 3 — Minimal Shared Presentation Model Only If Useful

### What
Introduce a small shared presentation model only if it reduces duplication or prevents CLI/TUI drift without compromising TUI quality. Skip this phase if Phase 1–2 improvements are clean without sharing.

### References
- `src/tui/state.rs`, `src/tui/render.rs`
- `src/output.rs`
- `src/tool_display.rs`

### Expected Diffs
- Optional small structs/enums for presentation-safe concepts such as transcript role, tool summary, status, and context usage.
- TUI may map runtime events into these concepts before Ratatui rendering.
- CLI may consume only the subset needed for simple text output.
- Keep terminal-specific styling separate: Ratatui styling stays in TUI; writer/ANSI concerns stay in CLI.

### Acceptance Criteria / Checklist
- [ ] Shared model is smaller than the duplication it removes.
- [ ] TUI transcript/activity behavior remains stable or improves.
- [ ] CLI does not inherit TUI complexity or rich-by-default behavior.
- [ ] Tests cover mapping/order/redaction for any shared model introduced.

### Guardrails
- Must be skipped unless there is a clear implementation benefit.
- Must not merge Ratatui rendering concerns into CLI writer rendering.
- Must not force broad refactors of output/session/provider code.
- Must not create a public compatibility contract accidentally.

### Verification
If implemented, run focused mapping/render/output checks, for example:
```sh
cargo fmt --check
cargo test tui::state
cargo test tui::render
cargo test output::tests
cargo test
```
Manual check both surfaces:
```sh
cargo run --bin mc -- --tui
cargo run --bin mc -- --print "Summarize this repo."
cargo run --bin mc -- --print "Summarize this repo." | cat
```

### Stop Gate
Stop and ask the user whether to keep, iterate, or skip/revert the shared model before Phase 4.

## Phase 4 — CLI Simple / Script-Safe Cleanup Only

### What
Clean up CLI transcript output only where needed after TUI work. The CLI goal is boring reliability: readable enough for humans, stable enough for scripts.

### References
- `src/output.rs`
- `src/tool_display.rs`
- `src/cli/mod.rs`, `src/cli/print.rs`, `src/cli/interactive.rs`
- `tests/foundation.rs`

### Expected Diffs
- Review old CLI Phase 1 rich-renderer diffs already in the working tree and either keep minimal safe fixes, adapt them, or revert them if they conflict with the TUI-first direction.
- Preserve default `--print` plain output and existing plain tool block compatibility.
- Fix only concrete CLI issues discovered during TUI/shared work, such as duplicated assistant text, broken newline hygiene, or redaction regressions.
- Avoid adding CLI flags unless the user explicitly requests richer CLI modes.

### Acceptance Criteria / Checklist
- [ ] `mc --print "..."` remains plain and script-safe by default.
- [ ] Piped output remains plain and contains no ANSI escapes by default.
- [ ] Existing `--- TOOL START/END` block compatibility is preserved.
- [ ] No duplicated assistant output or newline damage in CLI paths.
- [ ] `NO_COLOR=1` behavior remains respected where color/styling exists.

### Guardrails
- Must not make rich CLI output the default.
- Must not add opt-in rich CLI flags unless separately approved.
- Must not change plain tool block byte shape without explicit user approval.
- Must not expand this into a broad CLI redesign.

### Verification
Implementation phase should run CLI compatibility checks, for example:
```sh
cargo fmt --check
cargo test output::tests
cargo test tool_display::tests
cargo test cli::tests::print_mode_streams_visible_read_tool_block
cargo test cli::tests::print_mode_keeps_newlines_around_tool_blocks_without_duplicate_final_answer
cargo test cli::tests::print_mode_streams_multiple_tool_blocks_in_order
cargo test
```
Manual checks:
```sh
cargo run --bin mc -- --print "Summarize this repo in one sentence."
cargo run --bin mc -- --print "Summarize this repo in one sentence." | cat
NO_COLOR=1 cargo run --bin mc -- --print "Summarize this repo in one sentence."
```

### Stop Gate
Stop and ask the user to validate CLI simplicity and compatibility before Phase 5.

## Phase 5 — Documentation

### What
Document the final behavior after implementation, emphasizing TUI as the polished human interface and CLI / `--print` as the simple script-safe interface.

### References
- `README.md`
- Existing help output from `src/cli/mod.rs`
- This plan for implementation intent only; docs must match implemented behavior.

### Expected Diffs
- Update README sections for interactive/TUI/print usage.
- State that TUI is the recommended rich transcript/activity experience.
- State that `--print` is plain and script-safe by default.
- Document `NO_COLOR=1` behavior only where applicable.
- Avoid documenting optional or skipped phases as shipped.

### Acceptance Criteria / Checklist
- [ ] README examples match actual implemented commands and help output.
- [ ] TUI is presented as the best human transcript/activity experience.
- [ ] CLI/print compatibility guidance is explicit for pipes/scripts.
- [ ] Docs do not claim behavior not covered by tests/manual checks.
- [ ] No PRD/ADR is created.

### Guardrails
- Must not create PRD/ADR.
- Must not document unstable/internal details as a public API unless the user approves.
- Must not imply rich CLI behavior exists unless implemented and approved.

### Verification
Implementation phase should verify docs against actual help and smoke commands, for example:
```sh
cargo fmt --check
cargo test
cargo run --bin mc -- --help
cargo run --bin mc -- --print "hello" | cat
cargo run --bin mc -- --tui
```

### Stop Gate
Stop and ask the user to approve documentation and final release readiness.

## Final Cross-Phase Release Checklist
Run only after the final approved phase:
```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```
Manual smoke checks:
```sh
cargo run --bin mc -- --help
cargo run --bin mc -- --tui
cargo run --bin mc -- --print "Summarize this repo."
cargo run --bin mc -- --print "Summarize this repo." | cat
NO_COLOR=1 cargo run --bin mc -- --print "Summarize this repo."
```

## Key Assumptions
- The user wants TUI quality prioritized over CLI richness.
- Plain CLI / `--print` compatibility is more important than adding rich terminal formatting to print mode.
- Existing context-usage and old CLI-rich diffs are pre-existing implementation context, not automatically accepted final behavior.
- Shared presentation work is optional and should happen only if it makes the implementation safer or simpler.

## Open Risks / Unknowns
- The exact shape of existing working-tree TUI context-usage changes must be inspected before implementation.
- Old CLI Phase 1 rich-renderer diffs may need partial revert or adaptation.
- Real TUI polish may require live terminal/browser-like visual validation that unit tests cannot fully cover.
- Narrow-terminal behavior and scroll/wrap edge cases may expose additional TUI state/render bugs.
