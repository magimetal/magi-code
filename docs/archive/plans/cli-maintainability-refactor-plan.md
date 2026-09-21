# CLI Maintainability Refactor Implementation Plan

## Objective

Refactor `src/cli/mod.rs` into smaller internal seams while preserving current synchronous CLI/TUI behavior. This is an internal maintainability change only: no README update, public UX change, async runtime, widened cwd/path/session/tool access, or provider behavior change is intended.

## Context and Constraints

- Runtime remains synchronous/blocking. Do not introduce async or Tokio.
- Scope is bounded to `src/cli` plus the minimum dependent runtime/TUI imports needed to remove the provider runner from CLI.
- Preserve current behavior for print mode, classic interactive mode, Mission Control TUI, diagnostics persistence, provider auth separation, sessions, skills, tools, and subagents.
- Do not broaden `src/lib.rs` public API. Prefer `pub(crate)` seams unless an integration test requires crate-public surface.
- Root/source guidance observed: `AGENTS_CUSTOM.md` is absent; `src/AGENTS.md` and `src/tui/AGENTS.md` require synchronous runtime, explicit diagnostics, and unchanged TUI provider/session semantics.
- Use `rust-dev` practices: mechanical extraction first, intentional imports/exports, no dead code/imports, verification after each material step.

## Baseline / Pre-Edit Verification

**What**
- Establish whether the current branch is green before refactoring.
- Record any failures as pre-existing and stop if they are broad or directly overlap the target behavior.

**References**
- `Cargo.toml`
- `src/cli/mod.rs`
- `src/tui/mod.rs`
- `tests/foundation.rs`

**Acceptance criteria**
- Baseline command results are known before code movement starts.
- If a targeted test fails for reasons unrelated to the refactor, the failure text is recorded before proceeding.

**Guardrails**
- Do not edit code during this step.
- Do not refactor through unknown red tests.

**Verification**
```sh
cargo fmt --check
cargo test print_mode
cargo test interactive_
cargo test --test foundation
```

## Ordered Tasks

### Task 1 — Add foundation-level CLI behavior coverage where feasible

**What**
- Add or extend characterization tests before moving CLI behavior.
- Prefer existing `#[cfg(test)]` tests in `src/cli/mod.rs` for private helper behavior, and add only crate-level behavior tests to `tests/foundation.rs` when they can exercise public APIs without widening exports.
- Pin the user-visible contracts most likely to regress during extraction: print-mode missing auth diagnostic persistence, print-mode runner error diagnostic persistence, print-mode streaming output finalization, interactive missing-auth message/persistence, and TUI launch validation conflicts if currently testable.

**References**
- Primary: `src/cli/mod.rs` existing test module around print-mode tests.
- Secondary: `tests/foundation.rs` for public CLI/library surface coverage only if already accessible.
- Related: `src/sessions/mod.rs` for JSONL event assertions.

**Acceptance criteria**
- Tests cover existing diagnostic persistence for both print and interactive paths without changing messages.
- Tests do not require real credentials, network, provider calls, or TTY-only terminal state.
- New tests fail only if current behavior is not as assumed; in that case adjust the plan/implementation to preserve observed behavior, not desired behavior.

**Guardrails**
- Do not expose private CLI internals solely for integration tests.
- Do not snapshot volatile paths, session IDs, timestamps, or credential values.
- Do not alter production code in this task except tiny testability-preserving visibility changes inside `#[cfg(test)]` if unavoidable.

**Verification**
```sh
cargo fmt --check
cargo test print_mode
cargo test interactive_
cargo test --test foundation
```

### Task 2 — Move provider runner into a runtime seam outside `cli`

**What**
- Create a provider-runner module that owns `ProviderRunOptions` and `run_provider_once_streaming`.
- Move the current implementation mechanically from `src/cli/mod.rs` into the new module, preserving auth/provider selection, context budget loading, `AgentSession` construction, output events, tool runtime creation, subagent wiring, session handling, and sync execution.
- Update CLI and TUI call sites to import from the new seam.

**References**
- Create: `src/agent_runner.rs` (preferred flat runtime seam per `src/AGENTS.md`).
- Edit: `src/lib.rs` add `mod agent_runner;` as internal module only.
- Edit: `src/cli/mod.rs` remove runner implementation/import provider-specific items no longer needed.
- Edit: `src/tui/mod.rs` change `crate::cli::{run_provider_once_streaming, ProviderRunOptions}` to `crate::agent_runner::{run_provider_once_streaming, ProviderRunOptions}`.
- Related read-only context: `src/agent.rs`, `src/tools/mod.rs`, `src/subagents/mod.rs`, `src/providers/mod.rs`.

**Acceptance criteria**
- `ProviderRunOptions` and `run_provider_once_streaming` no longer live in `src/cli/mod.rs`.
- `src/tui/mod.rs` no longer imports provider-runner symbols from `crate::cli`.
- Runner behavior is byte-for-byte or mechanically equivalent except import paths.
- No new public crate API is introduced; the seam is `pub(crate)`.
- Unsupported provider/auth mismatch error behavior remains unchanged.

**Guardrails**
- Do not change provider request shape, transport selection, context budget semantics, subagent limits, cwd/session path handling, or output event order.
- Do not move TUI worker logic or render/input state in this task.
- Do not add abstractions beyond the moved options struct and runner function.

**Verification**
```sh
cargo fmt --check
cargo test print_mode
cargo test interactive_
cargo test --test foundation
```

### Task 3 — Split print-mode helpers into `src/cli/print.rs`

**What**
- Move print-mode-specific orchestration from `src/cli/mod.rs` into a new `src/cli/print.rs` submodule.
- Keep `CliOutputSink` in `src/cli/mod.rs` initially if interactive mode also uses it; otherwise move it only if imports stay simple and behavior unchanged.
- Expose a narrow `pub(super)`/`pub(crate)` entry such as `run_print_mode(...)` for `cli::run`.
- Keep existing print tests with the moved functions, either by moving relevant unit tests into `print.rs` or keeping wrapper-level tests that still exercise the path.

**References**
- Create: `src/cli/print.rs`.
- Edit: `src/cli/mod.rs` add `mod print;`, call `print::run_print_mode(...)`, remove print-only helper bodies.
- Use: `src/agent_runner.rs` for provider execution.
- Tests: print-mode tests currently embedded in `src/cli/mod.rs`.

**Acceptance criteria**
- Print mode still joins trailing prompt args with spaces and rejects empty prompt with the same error.
- Missing auth still records one `diagnostic` event before returning the same actionable error.
- Runner errors still finish the output line, persist a `diagnostic`, and return the original error.
- Existing/new `print_mode` tests pass.
- `src/cli/mod.rs` materially shrinks and no longer contains print-mode runner wrappers except the top-level dispatch call.

**Guardrails**
- Do not alter stdout formatting, rich/plain mode rendering, session headers, or diagnostic JSON shape.
- Do not make print mode depend on TTY state.
- Do not change `CliArgs` or README-visible flag behavior.

**Verification**
```sh
cargo fmt --check
cargo test print_mode
cargo test --test foundation
```

### Task 4 — Split interactive helpers into `src/cli/interactive.rs`

**What**
- Move classic interactive-mode setup and prompt execution into `src/cli/interactive.rs`.
- Preserve selection between `run_tty_repl` and `run_repl`, `NO_COLOR` handling, output mode, shell state setup, skill context consumption, rich header suppression, and diagnostic persistence.
- Keep only top-level mode selection in `src/cli/mod.rs`.

**References**
- Create: `src/cli/interactive.rs`.
- Edit: `src/cli/mod.rs` add `mod interactive;`, call `interactive::run_interactive(...)`, remove `InteractivePromptContext` from `mod.rs`.
- Use: `src/agent_runner.rs` and shared CLI output sink.
- Related: `src/shell.rs`, `src/commands/mod.rs`, `src/output.rs`.

**Acceptance criteria**
- Interactive mode still uses line editor only when stdin/stdout are TTY and `NO_COLOR` is unset.
- Missing auth still returns the same message string and records a `diagnostic` event.
- Provider-run errors still finish the renderer line, record a `diagnostic`, and return the error string to the REPL.
- Skill context is consumed exactly once per prompt as before.
- Existing/new `interactive_` tests pass.

**Guardrails**
- Do not change slash command behavior, shell state mutation, model/auth/session persistence, or TTY requirements.
- Do not introduce async, background workers, or channels for classic interactive mode.
- Do not update README unless this task accidentally changes UX; if that happens, stop instead of documenting drift.

**Verification**
```sh
cargo fmt --check
cargo test interactive_
cargo test print_mode
cargo test --test foundation
```

### Task 5 — Centralize CLI diagnostic persistence helper

**What**
- Replace duplicated direct calls that persist `"diagnostic"` events from CLI print/interactive paths with one small helper.
- Keep helper local to `src/cli` unless `src/tui` has an identical duplicated pattern that can safely share without widening APIs. If sharing with TUI is necessary, use a `pub(crate)` helper in a runtime-owned module, not a public API.

**References**
- Preferred create/edit: `src/cli/diagnostics.rs` with `record_diagnostic(session, cwd, level, message)` or equivalent.
- Edit: `src/cli/print.rs`.
- Edit: `src/cli/interactive.rs`.
- Optional minimal edit: `src/tui/mod.rs` only if exact duplicate diagnostic persistence can be replaced without behavior change.
- Existing API: `src/sessions/mod.rs::record_session_event`.

**Acceptance criteria**
- Diagnostic JSON remains `{"level":"error", "message": ...}` for current error paths.
- Error propagation semantics remain unchanged: helper failures still surface where previous `record_session_event(...)?` surfaced.
- No duplicate hand-built CLI diagnostic JSON remains in print/interactive code.
- Print and interactive diagnostic tests pass.

**Guardrails**
- Do not centralize non-diagnostic session events.
- Do not swallow diagnostic persistence errors.
- Do not redact or rewrite existing diagnostic text in this refactor.

**Verification**
```sh
cargo fmt --check
cargo test print_mode
cargo test interactive_
cargo test --test foundation
```

### Task 6 — Cleanup module imports, visibility, and embedded tests

**What**
- Remove dead imports from `src/cli/mod.rs` after extraction.
- Keep helper visibility as narrow as Rust permits (`fn`, `pub(super)`, then `pub(crate)` only when cross-module use requires it).
- Relocate tests next to the modules they exercise if that keeps private helper access without widening production visibility.
- Confirm no exports were added without an external import reason.

**References**
- Edit: `src/cli/mod.rs`.
- Edit: `src/cli/print.rs`.
- Edit: `src/cli/interactive.rs`.
- Edit: `src/cli/diagnostics.rs`.
- Edit: `src/agent_runner.rs`.
- Edit: `src/lib.rs`.
- Tests: `tests/foundation.rs` only if Task 1 added/adjusted public behavior tests.

**Acceptance criteria**
- `src/cli/mod.rs` is reduced to argument parsing, top-level mode setup/dispatch, TUI validation, summary output, shared sink if still needed, and module declarations.
- No unused imports, dead code, or gratuitous public exports are introduced.
- Module boundaries are flat and minimal: no directory nesting beyond `src/cli/*.rs`.
- TUI behavior compiles against the new runner seam unchanged.

**Guardrails**
- Do not rename CLI flags, environment variables, session fields, or provider IDs.
- Do not perform unrelated broad refactors in `agent`, `providers`, `tools`, `shell`, or `tui`.
- Do not add new dependencies.

**Verification**
```sh
cargo fmt --check
cargo test print_mode
cargo test interactive_
cargo test --test foundation
```

## Final Verification Sequence

Run the full requested sequence after all tasks are complete:

```sh
cargo fmt --check
cargo test print_mode
cargo test interactive_
cargo test --test foundation
cargo test
```

If any command fails, fix within the bounded refactor scope. If the fix requires behavior changes, README updates, async/runtime redesign, or widened access boundaries, stop and report the blocker instead.

## Rollback and Risk Notes

- Best rollback unit is per task: revert the most recent extraction module and restore prior imports before continuing.
- Highest-risk seam is moving `run_provider_once_streaming` because TUI currently imports it from `cli`; mitigate with a mechanical move and immediate TUI compile/test verification.
- Diagnostic centralization is low risk but can silently alter error propagation if helper swallows errors; keep `?` semantics identical.
- Test movement can create false confidence if private helpers are tested instead of behavior; preserve behavior-level assertions around sessions/output.
- Do not continue if provider runner movement changes auth mismatch, context budget, subagent, or output event behavior. That would be mission drift dressed as cleanup.
