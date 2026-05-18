# Rust Structure Audit Cleanup Implementation Plan

## Objective
Implement the prior Rust structure audit recommendations in the safest order: confirm the intentional crate API, reduce integration-test-driven visibility where feasible, and extract only low-risk stable seams when directly justified. Preserve current MVP flat-boundary rules and all user-visible CLI/TUI/tool behavior.

## Evidence Read Before Planning
- `src/AGENTS.md`: synchronous runtime; keep module boundaries flat until a directory owns a real seam; do not add public crate exports without integration-test or external import need; do not widen cwd/root/session paths, shell execution, subagent nesting, or event-drain loops.
- `src/tui/AGENTS.md`: Mission Control state is display-only; do not serialize TUI display state; keep blocking worker/channel path; critical events must not be lossy.
- `docs/AGENTS.md`: `docs/plans` are historical execution aids; verify against source before trusting.
- `src/lib.rs`: public crate surface is `run_from_env()`, public modules `commands`, `config`, `context`, `instructions`, `sessions`, `skills`, and provider type re-exports `ChatMessage`, `MessageRole`, `Usage`.
- `tests/foundation.rs`: currently imports the public library surface and is the main known in-repo reason several modules/types remain public.
- `src/output.rs`, `src/subagents/mod.rs`, `src/tui/state.rs`, `src/tui/mod.rs`: candidate structural cleanup areas, but only after the API/test audit says the move is low-risk.
- `rg "magi_code::|use magi_code" -n . --glob '!target'`: observed in-repo crate-level imports in the two binaries, `tests/foundation.rs`, and historical plan text only.

## Non-Negotiable Guardrails
- No broad redesign, async migration, trait-layer invention, or architecture churn.
- Do not change user-visible CLI behavior, provider auth precedence, cwd/root access, tool execution scope, session persistence format, TUI persisted state, subagent limits, or the synchronous runtime.
- Do not make private runtime internals public for refactor convenience.
- Do not narrow public exports unless repository import evidence shows they are used only by tests and the tests are moved or rewritten to module/unit tests preserving coverage.
- Do not split large files merely because they are large. Extract only cohesive seams that already exist and can be verified mechanically.
- If a seam touches behavior or safety policy, skip it and record a follow-up instead of forcing the extraction.

## Phase Boundaries and Go/No-Go Criteria
1. **Phase 1: Public API audit** must complete before any source edits. Go only if the implementer can classify each public export as binary-needed, externally intended, integration-test-only, or unknown. No-go if downstream/external usage is unknown and the requested change would narrow that symbol.
2. **Phase 2: Test relocation/narrowing** may proceed only for tests that require no process-level behavior and can live beside the internals they validate. No-go if moving a test would reduce coverage of the library as consumed by external callers.
3. **Phase 3: Focused seam extraction** may proceed only after Phase 2 leaves a clean compile/test baseline. Go one seam at a time. No-go for any seam requiring public API expansion, semantic rewrites, state serialization changes, concurrency changes, or widespread call-site churn.
4. **Phase 4: Final verification and cleanup** runs only after each accepted seam passes local checks. No-go for additional refactors discovered during verification; record them separately.

## Ordered Implementation Tasks

### Task 1 — Refresh instructions and capture baseline state
#### What
Re-read applicable local instructions and capture the starting repository state before any source edits.
#### References
- `src/AGENTS.md`
- `src/tui/AGENTS.md` if touching `src/tui/**`
- `git status --short`
- `Cargo.toml`
#### Acceptance criteria
- Implementation notes record which instruction files were read.
- Starting `git status --short` is recorded.
- Any unrelated dirty files are identified before edits.
#### Guardrails
- Do not edit generated `AGENTS.md` files.
- Do not proceed with ambiguous dirty source changes without caller confirmation.
#### Verification
- `git status --short`
- Manual evidence note: instruction files read.

### Task 2 — Audit actual crate-level public imports and intended API
#### What
Search all in-repo crate-level imports and classify each `src/lib.rs` public item as intended public API, binary entrypoint, integration-test-only exposure, or unknown. Update only comments if the classification needs to be documented; do not narrow yet.
#### References
- `src/lib.rs`
- `src/bin/magi-code.rs`
- `src/bin/mc.rs`
- `tests/foundation.rs`
- `Cargo.toml`
#### Acceptance criteria
- A short implementation note lists each current public export and its observed in-repo consumers:
  - `run_from_env()` used by both binaries.
  - `commands`, `config`, `context`, `instructions`, `sessions`, `skills`, `ChatMessage`, `Usage` currently used by `tests/foundation.rs`.
  - `MessageRole` currently re-exported; confirm whether it has direct in-repo import use before changing.
- No new public exports are introduced.
- If `src/lib.rs` is changed, it is comment-only unless later tasks prove a safe narrowing.
#### Guardrails
- Do not remove a public export solely because only `rg` inside this repo found no consumer; external crate consumers may exist.
- Do not expose provider, tool, subagent, or TUI internals to make tests easier.
#### Verification
- `rg "magi_code::|use magi_code" -n . --glob '!target'`
- `cargo check`

### Task 3 — Identify integration tests that only need internals
#### What
Review `tests/foundation.rs` test-by-test and decide which cases are true crate-level behavior tests versus module-internal behavior tests that can be moved next to their implementation.
#### References
- `tests/foundation.rs`
- `src/commands/**`
- `src/config/**`
- `src/context/**`
- `src/instructions/**`
- `src/sessions/**`
- `src/skills/**`
#### Acceptance criteria
- Each test in `tests/foundation.rs` is classified as one of:
  - keep as integration/public behavior test;
  - move to module tests and then consider narrowing export;
  - leave unchanged because moving would reduce behavior coverage or require churn.
- Security/behavior coverage is preserved for config precedence, auth precedence, instruction/skill discovery, session path safety, and command registry behavior.
#### Guardrails
- Do not move tests that intentionally validate the public library API surface.
- Do not weaken env-var isolation (`ENV_LOCK`) or temp-dir path safety.
- Do not change auth precedence, `MC_HOME` handling, session ID validation, or discovery root rules.
#### Verification
- Manual classification note in implementation summary.
- No source changes required for the classification step.

### Task 4 — Move/narrow only low-risk internals-backed tests
#### What
For tests classified as internal-only, move them into `#[cfg(test)]` module tests beside the owning implementation and remove the corresponding public-import dependency from `tests/foundation.rs`. After each move, consider whether the related `src/lib.rs` module export can be narrowed without losing intended external API.
#### References
- `tests/foundation.rs`
- Candidate owners: `src/config/mod.rs`, `src/context/mod.rs`, `src/instructions/mod.rs`, `src/sessions/mod.rs`, `src/skills/mod.rs`, `src/commands/mod.rs`
- `src/lib.rs`
#### Acceptance criteria
- Moved tests still assert the same behavior and failure cases.
- `tests/foundation.rs` remains focused on behavior that must be visible through the library crate.
- Any public export narrowed in `src/lib.rs` has no remaining in-repo public import need and has equivalent module-level test coverage.
- If a public export is unknown or plausibly external API, leave it public and document why.
#### Guardrails
- Do not move all integration tests by default; keep at least the tests that intentionally prove public crate behavior.
- Do not use `pub`/`pub(crate)` expansion to compensate for a moved test unless the implementation already needed that visibility.
- Do not hide type errors or use `as any`-style workarounds; Rust equivalent: no broad `allow(dead_code)` or `allow(unused)` to mask fallout.
#### Verification
- After each moved cluster: `cargo test --test foundation`
- Relevant module tests, for example `cargo test config::`, `cargo test sessions::`, or the narrowest matching filter.
- `cargo check`

### Task 5 — Extract output tool-summary seam only if mechanically clean
#### What
If `src/output.rs` changes are still justified after test/API cleanup, extract cohesive tool display summary construction/metadata helpers into a private child module owned by output rendering. Keep event shapes and redaction behavior unchanged.
#### References
- `src/output.rs`
- New candidate file only if needed: `src/output/tool_summary.rs` or equivalent private child under an `output/` directory if converting the file to a module is mechanical and low-risk
- `src/tool_display.rs`
- Call sites that construct or consume `ToolDisplaySummary`, `OutputEvent::ToolResult`, `ActivityMetadata`
#### Acceptance criteria
- `ToolDisplaySummary`, `ToolStatus`, `OutputEvent`, and activity event behavior remain source-compatible for existing crate-internal call sites.
- Redaction helpers and credential-like key behavior are unchanged.
- Provider/tool JSON payload boundaries are not widened with new `serde_json::Value` plumbing.
- Extraction is mostly move/import adjustment; no semantic rewrite.
#### Guardrails
- Skip this task if converting `output.rs` into a directory module causes widespread import churn.
- Do not change rendered CLI/TUI strings, icons/marks, metadata keys, or redaction regex semantics.
- Do not make output internals public.
#### Verification
- `cargo fmt --check`
- `cargo check`
- `cargo test` or a narrower output/tool-display test filter if one exists.

### Task 6 — Extract subagent scheduler seam only if it preserves limits exactly
#### What
If still low-risk, split the scheduling/concurrency loop from `src/subagents/mod.rs` into a private helper module while keeping the tool facade, argument validation, output summary shape, and hard limits unchanged.
#### References
- `src/subagents/mod.rs`
- Candidate private child: `src/subagents/scheduler.rs`
- `src/tools/**` subagent dispatch call sites
- `src/agent.rs` only if required for type imports
#### Acceptance criteria
- `MAX_SUBAGENT_TASKS`, `DEFAULT_SUBAGENT_CONCURRENCY`, `MAX_SUBAGENT_CONCURRENCY`, and `MAX_SUBAGENT_DEPTH` semantics remain unchanged.
- `dispatch_parallel_subagents` and `run_parallel_subagents` behavior and output JSON shape remain unchanged.
- Child session cwd/root containment, changed-file reporting, and activity events remain unchanged.
#### Guardrails
- Do not increase concurrency, nesting depth, queue length, event-drain behavior, or session persistence content.
- Do not introduce async runtime or background lifecycle changes.
- Do not change provider/tool execution authority.
- Skip if extraction requires changes across agent/provider/tool contracts.
#### Verification
- `cargo fmt --check`
- `cargo check`
- `cargo test subagents::` or the narrowest available subagent/tool test filter.
- If narrow filters are not meaningful: `cargo test`.

### Task 7 — Extract TUI reducer/view helpers only if display-only and localized
#### What
If a focused TUI cleanup remains warranted, extract pure reducer/view helper functions from `src/tui/state.rs` or `src/tui/mod.rs` into private TUI child modules. This must be a display-only move with no event contract or persistence changes.
#### References
- `src/tui/AGENTS.md`
- `src/tui/state.rs`
- `src/tui/mod.rs`
- Candidate private children: `src/tui/state/reducer.rs`, `src/tui/state/view.rs`, or simpler flat files under `src/tui/` if they match existing module style
- `src/tui/events.rs`, `src/tui/render*.rs` only for direct call-site imports
#### Acceptance criteria
- `MissionControlState` remains display-only and is not serialized.
- Critical events remain non-lossy; preview deltas remain best-effort as before.
- Existing prompt, transcript, activity tree, detail, autocomplete, status, and help behavior are unchanged.
- Unit tests for moved reducers/helpers remain present or are moved with the code.
#### Guardrails
- Do not alter channel capacity, worker thread model, event timeout policy, keybindings, persisted session format, or provider messages.
- Do not make TUI required for print/shell modes.
- Skip if the move requires broad render/input/state rewrites.
#### Verification
- `cargo fmt --check`
- `cargo check`
- `cargo test tui::` or the narrowest matching TUI unit-test filter.
- Manual note if no TUI-specific tests exist and full `cargo test` is used instead.

### Task 8 — Final verification and scope audit
#### What
Run the full verification ladder and review the final diff for accidental behavior/API expansion.
#### References
- Entire repository diff
- `src/lib.rs`
- `tests/foundation.rs`
- Any files touched in Tasks 4–7
#### Acceptance criteria
- Full verification passes, or any failure is clearly unrelated and documented with evidence.
- Final diff contains only test relocation, visibility narrowing that was proven safe, comments, and accepted low-risk seam extractions.
- No public exports were added.
- No user-visible CLI/TUI/tool/provider/session behavior changed.
#### Guardrails
- Do not fix unrelated failures as part of this cleanup without caller approval.
- Do not continue adding seams after the first risky extraction is identified; stop and report skipped work.
#### Verification
- `cargo fmt --check`
- `cargo check`
- `cargo test`
- `cargo clippy -- -D warnings`
- `git diff --stat`
- `git diff -- src/lib.rs tests/foundation.rs src/output.rs src/subagents/mod.rs src/tui/state.rs src/tui/mod.rs`

## Explicit Skip Rules
Skip and record, rather than implement, any change that:
- requires changing public API with uncertain external consumers;
- requires publicizing private internals;
- changes auth, cwd/root, tool execution, session persistence, provider transport, TUI persistence, subagent limits, or runtime model;
- combines behavior changes with file moves;
- causes widespread import churn outside the named candidate areas;
- needs new architecture documentation/ADR to justify.

## Key Assumptions
- The crate is primarily a single-crate CLI/library workspace, and in-repo public API pressure is currently visible through binaries and `tests/foundation.rs`.
- The caller wants structural quality cleanup, not feature work or behavioral hardening.
- Some public exports may remain intentionally public even if current in-repo usage is test-driven; conservative stability wins over cosmetic narrowing.

## Open Risks / Unknowns
- External users of the library API are unknown from repository inspection alone.
- Existing test coverage may not isolate output/subagent/TUI seams enough for confident extraction; skip rules handle this.
- Historical plans mention prior structural work, but source files and current AGENTS instructions are authoritative.
