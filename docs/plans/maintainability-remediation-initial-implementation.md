# Maintainability Remediation Initial Implementation Plan

## Scope

Implement a low-risk first pass from the prior `src/` maintainability audit. This plan deliberately limits the implementation stage to characterization tests, TUI submit/slash-command extraction, and compatibility-helper documentation/coverage review. It does **not** attempt full decomposition of `src/tui/state.rs`, `src/tui/render.rs`, `src/agent.rs`, or provider orchestration.

## Evidence Baseline

Observed during planning:

- `src/tui/mod.rs` contains submit-time slash-command token helpers and a long `MissionControlApp::submit` method with repeated busy checks for `/login`, `/logout`, `/model`, `/skills`, `/sessions`, `/new`, and normal prompt dispatch.
- `src/tui/mod.rs` already has module-local tests for slash-token recognition, unsupported slash commands, `/new`, `/quit`, `/model`, `/system-prompt`, and provider-refresh behavior.
- `src/commands/mod.rs` defines the built-in slash command catalogue (`BuiltInCommand`, `CommandRegistry`) and has registry tests. TUI autocomplete already filters this registry in `tui_autocomplete_candidates`.
- `src/agent.rs` and `src/tools/mod.rs` retain `#[allow(dead_code)]` compatibility helpers (`AssistantTextSink`, `run_print_with_tools`, `run_print_with_tools_streaming`, `ToolRuntime::new`, `ToolRuntime::dispatch`). `src/lib.rs` documents the intended public compatibility surface and `tests/foundation.rs` imports that surface.
- Repository instructions require the blocking runtime, TUI display-only state, existing provider runner path, cwd/tool safety guards, and public compatibility exports to remain unchanged unless evidence justifies removal.

## Non-Goals / Explicit Scope Cuts

- Do not split `src/tui/state.rs`, `src/tui/render.rs`, `src/agent.rs`, or `src/agent_runner.rs` in this pass.
- Do not change provider streaming, tool continuation ordering, session JSONL persistence, cwd/root safety, subagent limits, channel capacities, or TUI terminal lifecycle.
- Do not alter user-visible slash-command semantics, command names, aliases, status text, README promises, or model/provider behavior.
- Do not remove public compatibility exports or private compatibility helpers solely because they are quiet under current tests.
- Defer stringly typed model catalog/TUI error boundary work until after this smaller command-routing extraction lands cleanly.

## Cross-Cutting Guardrails

- Before implementation, re-read `src/AGENTS.md` and `src/tui/AGENTS.md`.
- Keep changes private to existing modules unless a narrow seam is proven by tests.
- Add characterization tests before production refactors whenever behavior is not already frozen.
- Preserve `CommandRegistry` as the slash-command catalogue and keep execution authority in `src/tui/mod.rs`; autocomplete/input/render modules must not become command executors.
- Use fake sentinel strings only in tests; do not fixture real API keys, tokens, account ids, auth codes, or bearer headers.
- Keep each task independently revertible. If a task requires broad lifecycle mocking or terminal integration, stop at the characterization boundary.

## Ordered Implementation Tasks

### Task 1 — Freeze TUI Submit Command Classification Behavior

**What**

Add or extend focused module-local tests in `src/tui/mod.rs` for the existing slash-command classification seams before extraction:

- `slash_command_token` trims leading/trailing whitespace, stops at any whitespace, and ignores non-slash prompts.
- `unsupported_slash_command` treats every `BuiltInCommand::ALL` entry as supported and rejects unknown slash tokens.
- `submit_decision` remains limited to empty prompt, active non-command rejection, and normal prompt acceptance.
- Busy behavior stays as observed for submit-handled commands: `/login`, `/logout`, `/model`, `/skills`, `/sessions`, and `/new` reject while a provider run is active; `/system-prompt` and `/quit` must preserve their current active-run/idle behavior exactly. Do not “normalize” them into idle-only commands unless existing tests prove that is already the current behavior.

**References**

- `src/tui/AGENTS.md`
- `src/tui/mod.rs`
- `src/commands/mod.rs`

**Acceptance Criteria**

- Tests fail if a command is added to `BuiltInCommand::ALL` but omitted from TUI supported-command classification.
- Tests use existing `test_app`/channel/tempdir patterns already present in `src/tui/mod.rs`; no real terminal, network, credentials, or provider call is required.
- `submit_decision` tests do not assert slash-command busy behavior; slash-command behavior is tested through submit-specific helpers or existing `MissionControlApp::submit` tests.
- No production behavior changes are made in this task except minimal private helper visibility needed for same-file tests.

**Guardrails**

- Do not add public APIs solely for tests.
- Do not move command execution yet.
- Do not update README; behavior is unchanged.

**Verification**

- `cargo test slash_command_recognizers_use_command_token_after_trim`
- `cargo test unsupported_slash_command_recognizer_keeps_new_model_skills_system_prompt_and_quit_tokens`
- `cargo test submit_decision`
- `cargo fmt --check`

---

### Task 2 — Extract a Private TUI Submit Command Routing Helper

**What**

Reduce the repetitive top half of `MissionControlApp::submit` by introducing a small private routing helper in `src/tui/mod.rs`. Recommended shape:

- A private enum such as `SubmitCommand` / `TuiSubmitCommand` representing the existing submit-time command cases and arguments (`Login(Option<&str>)`, `Logout(Option<&str>)`, `Model(Option<&str>)`, `Skills`, `Sessions(Option<&str>)`, `SystemPrompt`, `New`, `Quit`, `Unsupported(&str)`, `None`).
- A private parser/helper that derives this enum from `slash_command_token` and the raw prompt.
- A private `requires_idle()` or equivalent method for commands that currently reject while `active_run || worker.is_some()`. Preserve `/system-prompt` and `/quit` active-run/idle behavior exactly as currently implemented; this extraction must not convert them into idle-only commands unless a failing characterization test first proves that behavior already exists.
- `MissionControlApp::submit` still performs the actual side effects: opening modals, starting login/logout, switching sessions, computing system prompt, recording diagnostics, and spawning provider workers.

**References**

- `src/tui/AGENTS.md`
- `src/tui/mod.rs`
- `src/commands/mod.rs` for the authoritative list of built-ins
- Existing tests near `slash_command_recognizers_use_command_token_after_trim`, `submit_new_rejects_while_provider_run_active`, `submit_invalid_model_command_reports_error_and_creates_no_worker`, and `submit_system_prompt_opens_modal_without_worker_or_session_event`

**Acceptance Criteria**

- `MissionControlApp::submit` no longer repeats the command-token comparison and busy-check boilerplate for each idle-only slash command.
- Command side effects and status/error strings remain unchanged.
- `/sessions` with arguments still reports `usage: /sessions` and creates no worker.
- Unknown slash commands still record a diagnostic session event when a session exists and send the same `unknown command: ...` error.
- Normal prompt execution still uses `run_provider_once_streaming` through the existing worker thread and existing cancellation path.
- No changes are made to `src/tui/input.rs`, render modules, provider modules, tool modules, or session serialization.

**Guardrails**

- Do not bypass or duplicate `CommandRegistry` beyond temporary private mapping needed to preserve current behavior; prefer deriving supported status from `BuiltInCommand::ALL` where practical.
- Do not create a new `src/tui/commands.rs` module unless the private helper becomes too large for the existing file; if a new module is created, it must contain classification only, not execution.
- Do not make the helper public or expose it through `src/lib.rs`.
- Do not alter current behavior to make command handling “cleaner.” This is extraction, not redesign. Humans find redesign irresistible. That is not evidence.

**Verification**

- `cargo test slash_command_recognizers_use_command_token_after_trim`
- `cargo test unsupported_slash_command_recognizer_keeps_new_model_skills_system_prompt_and_quit_tokens`
- `cargo test submit_new_rejects_while_provider_run_active`
- `cargo test submit_new_drains_stale_events_resets_ui_and_creates_no_worker`
- `cargo test submit_new_with_args_resets_ui_and_creates_no_worker`
- `cargo test submit_quit_with_args_creates_no_worker`
- `cargo test submit_invalid_model_command_reports_error_and_creates_no_worker`
- `cargo test submit_system_prompt_opens_modal_without_worker_or_session_event`
- `cargo test provider_ready_becomes_false_when_refresh_fails_before_prompt_run`

---

### Task 3 — Add Agent/Tool Compatibility Characterization Without Refactor

**What**

Review the compatibility helpers currently hidden behind `#[allow(dead_code)]` and add the smallest test/documentation reinforcement that preserves intent without broad exports:

- Confirm `src/lib.rs` remains the only public crate compatibility surface required by `tests/foundation.rs`.
- For `src/agent.rs`, add a narrow module-local test only if an existing fake provider/test harness can exercise `run_print_with_tools` or `run_print_with_tools_streaming` without network/provider side effects. If no safe harness already exists, leave behavior unchanged and make comments-only updates near the helpers to state why they are retained.
- For `src/tools/mod.rs`, add a module-local test for `ToolRuntime::new`/`dispatch` only if it can use tempdir-scoped safe built-in calls without widening cwd/root access. If no safe harness already exists, leave behavior unchanged and make comments-only updates near the helpers to state why they are retained.

**References**

- `src/AGENTS.md`
- `src/agent.rs`
- `src/tools/mod.rs`
- `src/lib.rs`
- `tests/foundation.rs`

**Acceptance Criteria**

- No compatibility helper is removed unless a focused search and test evidence prove it is not part of intended compatibility. Default action is retain.
- Any new tests are side-effect-light and credential-free.
- No public exports are added.
- Comments explain compatibility intent well enough that future cleanup does not blindly delete the helpers.
- ToolRuntime tests, if added, keep cwd/root safety unchanged and operate only inside temp directories.

**Guardrails**

- Do not change `AgentSession` provider/tool continuation ordering.
- Do not change `ToolRuntime::dispatch_with_context`, tool schemas, command execution, cwd guards, or settings behavior.
- Do not silence dead-code warnings with broader crate-level allows.

**Verification**

- `cargo test agent` if agent characterization tests are added
- `cargo test tools` if tool characterization tests are added
- `cargo test --test foundation`

---

### Task 4 — Focused Final Verification and Cleanup

**What**

Run focused Rust verification for the implemented slices, then only broaden if failures or touched files justify it.

**References**

- `Cargo.toml`
- `src/tui/mod.rs`
- `src/commands/mod.rs`
- `src/agent.rs` and/or `src/tools/mod.rs` only if touched
- `tests/foundation.rs`

**Acceptance Criteria**

- Formatting passes.
- Focused TUI tests pass.
- Foundation integration test passes if compatibility comments/tests touched public compatibility assumptions.
- Clippy is run when implementation changes production logic beyond tests/comments, or the reason it was skipped is reported explicitly.
- Final implementation report lists exact files changed and exact command results.

**Guardrails**

- Do not chase unrelated pre-existing warnings or test failures into broad refactors.
- Do not update README unless user-visible behavior changes, which this plan forbids.
- Do not add dependencies, feature flags, public modules, async runtime changes, or new binaries.

**Verification**

Minimum expected commands after implementation:

```bash
cargo fmt --check
cargo test slash_command_recognizers_use_command_token_after_trim
cargo test unsupported_slash_command_recognizer_keeps_new_model_skills_system_prompt_and_quit_tokens
cargo test submit_new_rejects_while_provider_run_active
cargo test submit_new_drains_stale_events_resets_ui_and_creates_no_worker
cargo test submit_new_with_args_resets_ui_and_creates_no_worker
cargo test submit_quit_with_args_creates_no_worker
cargo test submit_invalid_model_command_reports_error_and_creates_no_worker
cargo test submit_system_prompt_opens_modal_without_worker_or_session_event
cargo test provider_ready_becomes_false_when_refresh_fails_before_prompt_run
cargo test --test foundation
```

Optional broader confidence command when the TUI slice is touched heavily:

```bash
cargo test tui::tests::submit
```

Run if production Rust logic was touched and time permits:

```bash
cargo clippy -- -D warnings
```

## Deferred Audit Items

- Full decomposition of `MissionControlState` in `src/tui/state.rs`.
- Splitting `src/tui/render.rs` into smaller render domains.
- Agent/provider orchestration refactor in `src/agent.rs` and `src/agent_runner.rs`; before attempting this, first add characterization tests for stream → tool call → tool result → continuation ordering.
- Typed model catalog/TUI error boundary cleanup.
- Broader compatibility export pruning beyond comments or narrow tests.

## Key Assumptions

- The first implementation pass should prefer evidence and extraction over structural surgery.
- Existing module-local tests in `src/tui/mod.rs` are the safest place to freeze TUI submit behavior.
- Public crate compatibility remains intentionally conservative until external-use evidence changes that policy.

## Open Risks / Unknowns

- **Observed:** `MissionControlApp::submit` mixes parsing, busy rejection, modal side effects, provider auth refresh, and worker spawning, so extraction must stop before lifecycle orchestration.
- **Inferred:** Some compatibility helpers may only exist for external/simple callers and may not be easily testable without new harness code.
- **Unknown:** Whether `cargo clippy -- -D warnings` is clean before this implementation; execution should report exact output if it fails.
