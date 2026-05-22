# Scoped `src/` Maintainability Cleanup Implementation Plan

## Scope

Create low-risk, architecture-preserving cleanup slices under `src/`, with tests in existing test locations when useful. This plan intentionally prioritizes characterization and small deduplication seams over broad module decomposition.

## Evidence Baseline

Observed from repository inspection:

- `src/tui/state.rs` is large (`5114` lines) and contains repeated picker clamp logic for login, model, and session picker state.
- `src/tui/mod.rs` is large (`4977` lines) and contains repetitive slash-command submit branches around `/login`, `/logout`, `/model`, `/skills`, `/sessions`, and `/system-prompt`.
- `src/agent.rs` is highly concentrated (`3134` lines); `src/agent_runner.rs` is already the shared provider-turn runner and must not be bypassed.
- `src/output.rs` is large (`1703` lines) and mixes redaction helpers, output events, activity metadata, and tool display summaries.
- `src/config/mod.rs` is large (`2179` lines) and combines settings, auth paths/files, provider selection, hooks, and custom-provider re-exports.
- Repository instructions require flat module boundaries until a real seam, blocking/synchronous runtime preservation, display-only TUI state, redaction before user-visible text/metadata, and no widened safety boundaries without focused tests.

## Non-Goals / Defer Boundaries

Defer these until after low-risk cleanup proves stable:

- Splitting `src/tui/state.rs` or `src/tui/mod.rs` into many submodules without a narrow seam.
- Rewriting the agent run loop or changing stream → tool call → continuation ordering.
- Moving provider transport, session persistence, tool execution, or slash-command authority into TUI display modules.
- Changing user-visible command behavior, output formatting, auth behavior, cwd/root safety, tool limits, subagent limits, or event-channel semantics.
- Adding dependencies, async runtime changes, public exports, or new Cargo binaries.
- Editing PRDs/ADRs; this is an architecture-preserving cleanup plan.

## Cross-Cutting Implementation Guardrails

- Read `src/tui/AGENTS.md` before implementing Slices 0–2 and preserve its TUI constraints: display-only state, existing blocking worker/thread/channel path, and `mod.rs`/shell command ownership of slash-command execution.
- Use exact targeted test filters created during implementation in slice verification notes and final implementation reports; the filters below are placeholders until the test names exist.
- Keep each slice independently revertible. If a slice reveals behavior ambiguity, stop at the documented boundary instead of broadening the cleanup.

## Ordered Implementation Slices

### Slice 0 — Characterization Test Baseline for Existing Cleanup Seams

**What**

Add focused tests that freeze behavior before cleanup:

1. Picker clamp behavior in `src/tui/state.rs` for empty lists, selected index past end, scroll above selected, selected below visible window, and visible row count of `0`.
2. TUI `submit_decision` behavior in `src/tui/mod.rs` only for empty prompts, active-run non-command prompt rejection, and normal prompt acceptance. Do not test slash-command busy behavior through `submit_decision`; slash commands are handled before `submit_decision` in `src/tui/mod.rs`.
3. Output redaction invariants in `src/output.rs` for bearer tokens, API-key assignments, OAuth-ish token keys, and non-secret text preservation.

**References**

- `src/tui/AGENTS.md`
- `src/tui/state.rs`
- `src/tui/mod.rs`
- `src/output.rs`
- Existing module-local `#[cfg(test)]` sections if present; otherwise add small module-local test sections in the same files.

**Acceptance Criteria**

- Tests document current behavior without changing runtime behavior.
- `submit_decision` tests are limited to empty prompts, active non-command prompt rejection, and normal prompt acceptance.
- No slash-command busy behavior is asserted through `submit_decision`.
- No tests require a real terminal, network, credentials, provider calls, or filesystem writes outside test temp scope.
- Redaction tests do not include real secrets; use fake sentinel strings only.
- Tests are named after behavior, not implementation details.

**Guardrails**

- Do not refactor production code in this slice except minimal visibility adjustments required for same-file tests.
- Do not snapshot secret-shaped real values.
- Do not test ratatui rendering or terminal lifecycle here.
- Do not introduce slash-command classifier tests in this slice unless Slice 2's private classifier is introduced at the same time; then test the classifier separately from `submit_decision`.

**Verification**

- `cargo test tui::state::<exact_clamp_test_filter_created>`
- `cargo test tui::<exact_submit_decision_test_filter_created>`
- `cargo test output::<exact_redaction_test_filter_created>`
- `cargo fmt --check`

**Rollback / Stop Boundary**

If behavior is hard to test without changing production seams, stop and record the missing seam. Do not introduce broad public APIs only for tests.

---

### Slice 1 — Deduplicate TUI Picker Clamp Logic

**What**

Extract the repeated selected/scroll clamp math in `src/tui/state.rs` into one private helper, then update picker states to call it:

- `LoginPickerState::clamp`
- `ModelPickerState::clamp`
- `SessionPickerState::clamp`
- `SkillsModalState::clamp`
- Any additional picker clamp method in the same file that is structurally identical after inspection.

Recommended helper shape:

```rust
fn clamp_picker_window(item_count: usize, selected: &mut usize, scroll: &mut usize, visible_rows: usize)
```

Keep it private to `state.rs` unless a second file has a real call site.

**References**

- `src/tui/AGENTS.md`
- `src/tui/state.rs`

**Acceptance Criteria**

- All existing clamp behavior from Slice 0 remains unchanged.
- Repeated clamp bodies, including `SkillsModalState::clamp` if structurally identical, are replaced with calls to a single helper.
- No TUI persistence, provider, session, or command semantics change.
- No new module directory is created for this helper.

**Guardrails**

- Do not generalize into traits/macros unless there is clear payoff. A private function is sufficient.
- Do not alter picker field names, modal ownership, or render assumptions.
- Do not change scroll behavior to be “nicer” in this cleanup slice.

**Verification**

- `cargo test tui::state::<exact_clamp_test_filter_created>`
- `cargo fmt --check`
- `cargo clippy -- -D warnings` if the implementation touches enough code to risk lint fallout; otherwise run before final cleanup batch.

**Rollback / Stop Boundary**

If any characterization test changes expected output, revert this slice and re-check whether the helper missed a picker-specific invariant.

---

### Slice 2 — Centralize TUI Submit Slash-Command Busy Handling

**What**

Reduce repetitive command-specific busy/dispatch checks in `src/tui/mod.rs` by extracting a small private helper around submit-time slash-command classification and busy rejection. Preserve `CommandRegistry` as command catalogue and keep execution authority in `src/tui/mod.rs`.

Recommended implementation direction:

1. Keep existing `submit_decision(active_run, prompt)` behavior stable and limited to non-command prompt acceptance/rejection.
2. Add a narrow private enum/helper only if it removes repeated slash-command branches without moving command execution elsewhere.
3. If a private slash-command classifier is introduced, add focused tests for that classifier separately from `submit_decision`.
4. Apply it first to the modal-opening slash commands already handled in `submit`: `/login`, `/logout`, `/model`, `/skills`, `/sessions`, and `/system-prompt`.

**References**

- `src/tui/AGENTS.md`
- `src/tui/mod.rs`
- `src/commands/mod.rs` for command catalogue semantics only; avoid changes unless an existing helper already fits.
- `src/tui/input.rs` only if submit action call sites need test context; avoid behavioral edits.

**Acceptance Criteria**

- `submit_decision` behavior remains unchanged for empty prompts, active non-command prompt rejection, and normal prompt acceptance.
- Slash-command busy behavior is covered by classifier/helper tests if and only if the classifier/helper is introduced.
- Active-run slash-command behavior is unchanged: commands currently allowed while busy remain allowed, and commands currently blocked while busy remain blocked consistently.
- Slash-command dispatch still flows through existing TUI submit path.
- No command behavior changes in print mode or interactive shell.
- No README update needed because user-visible behavior is unchanged.

**Guardrails**

- Do not bypass `CommandRegistry`.
- Do not move provider/session/tool work into autocomplete, rendering, or input modules.
- Do not add new slash commands or alter aliases.
- Do not change status text except where tests explicitly freeze current behavior and change is approved.

**Verification**

- `cargo test tui::<exact_submit_decision_test_filter_created>`
- `cargo test tui::<exact_slash_command_classifier_test_filter_created>` if a classifier/helper test is added
- `cargo test tui::`
- `cargo fmt --check`

**Rollback / Stop Boundary**

If extraction requires mocking worker threads, channels, or terminal state, stop. The safe seam is classification/helper logic only, not full lifecycle orchestration.

---

### Slice 3 — Split Output Redaction Into a Private Submodule

**What**

Move redaction-specific logic out of `src/output.rs` into a narrow private child module while preserving the same public crate surface and call sites.

Recommended file layout:

- Keep `src/output.rs` as the `output` module.
- Add `src/output/redaction.rs` and declare it from `src/output.rs` with a private `mod redaction;`.
- Do not convert `src/output.rs` into `src/output/mod.rs` unless a separate, justified module-layout change is approved.
- Re-export nothing publicly; keep `redact_sensitive_text` and secret-key detection reachable only where current internal call sites need them.

**References**

- `src/output.rs`
- `src/output/redaction.rs` after creation
- Call sites found by `rg "redact_sensitive_text|is_sensitive|ToolDisplaySummary|ActivityMetadata" src tests`

**Acceptance Criteria**

- Redaction behavior remains unchanged per Slice 0 tests.
- Existing `redact_sensitive_text` call sites still redact before user-visible output is emitted or metadata/activity structures are constructed.
- No public crate exports are added.
- Output event/activity/tool metadata types remain import-compatible for existing internal call sites.
- Module layout remains minimal: `src/output.rs` plus private `src/output/redaction.rs` is acceptable; automatic conversion to `src/output/mod.rs` is not part of this slice.

**Guardrails**

- Do not change redaction regexes in this slice unless tests prove an existing bug and the fix is explicitly scoped.
- Do not move rendering or tool display formatting in the same slice.
- Do not log or fixture real secrets.

**Verification**

- `cargo test output::<exact_redaction_test_filter_created>`
- `cargo test`
- `cargo fmt --check`
- `cargo clippy -- -D warnings`

**Rollback / Stop Boundary**

If module restructuring cascades into broad import churn, stop and leave redaction in `src/output.rs`. File size is less important than preserving the security boundary.

---

### Slice 4 — Compatibility / Dead-Code Surface Audit With Tiny Removals Only

**What**

Audit exports and dead-code allowances for maintainability, then remove only clearly unused private helpers. Treat public crate exports as compatibility surface.

**References**

- `src/lib.rs`
- `src/output.rs` dead-code allowance around activity status support
- `src/config/mod.rs` custom-provider re-exports
- Search commands:
  - `rg "pub use|pub mod|allow\(dead_code\)|pub\(crate\)" src`
  - `rg "<symbol_name>" src tests README.md docs`

**Acceptance Criteria**

- Every removed item has no internal test, docs, README, or public compatibility use.
- No public export is removed unless there is explicit approval and a compatibility note.
- Stop before removing anything whose public compatibility status is ambiguous; record the ambiguity instead.
- Any `allow(dead_code)` retained has a short local reason tied to live/TUI paths or compatibility.

**Guardrails**

- Do not remove `src/lib.rs` exports without external-use evidence and approval.
- Do not combine this with config decomposition.
- Do not change behavior to satisfy a cleanup preference.
- Do not infer public compatibility removal from `rg` alone; absence of in-repo references is not proof of absence of external users.

**Verification**

- `cargo check`
- `cargo test`
- `cargo clippy -- -D warnings`
- `cargo fmt --check`

**Rollback / Stop Boundary**

If an item is only “probably unused,” leave it and document the uncertainty. This crate exposes selected compatibility modules intentionally. Slice 4 stops before removing public compatibility ambiguity.

---

## Explicitly Deferred Larger Phases

### Deferred A — Split `src/tui/state.rs` by Display-Only Seams

Proceed only after Slices 0–2 pass. Candidate seams: picker/modal state structs, transcript/activity reducers, toast/notice state. Must preserve rule that TUI state is display-only and never serialized into sessions/provider payloads.

### Deferred B — Decompose `src/agent.rs` Run Loop

Proceed only with dedicated characterization tests around prompt assembly, tool-call continuation, and provider event ordering. Must preserve `agent_runner.rs` as shared CLI/TUI provider-turn runner and stream → tool call → continuation ordering.

### Deferred C — Split `src/config/mod.rs`

Proceed only with a separate plan because config combines settings/auth/provider behavior and credential safety. Candidate seam: settings data types vs auth file/path persistence. Must not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.

## Recommended First Implementation Slice

Start with **Slice 0**, then **Slice 1** in the same implementation pass if Slice 0 produces stable tests quickly. This gives immediate risk reduction and a small maintainability win without touching provider, session, auth, tool, or output security architecture.

## Final Verification Batch After Any Multi-Slice Pass

Run, in order:

1. Targeted tests for touched modules using the exact filters created during implementation, e.g. `cargo test tui::state::<exact_clamp_test_filter_created>`, `cargo test tui::<exact_submit_decision_test_filter_created>`, and `cargo test output::<exact_redaction_test_filter_created>`.
2. `cargo fmt --check`.
3. `cargo test`.
4. `cargo clippy -- -D warnings`.

If any command fails, stop and either fix within the current slice or revert/report the blocker before starting the next slice.

## Key Assumptions

- Cleanup is maintainability-only; behavior changes require separate approval.
- Tests may be added under existing module-local tests or existing `tests/` files if module privacy makes that cleaner.
- Existing blocking/synchronous runtime and safety boundaries remain unchanged.

## Open Risks / Unknowns

- Unknown: exact current module-local test coverage in each target file until implementation inspects lower sections of those files.
- Inferred: TUI submit extraction may reveal lifecycle coupling that makes only `submit_decision` plus a private classifier/helper safe in one pass.
- Inferred: output redaction module movement may create more import churn than it saves; stop boundary protects against that.
