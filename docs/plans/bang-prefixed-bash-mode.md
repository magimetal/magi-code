# Bang-Prefixed Bash Mode Implementation Plan

## Objective

Add local bash-mode submission for user prompts beginning with `!`: `!git status` runs `git status` through existing bash tool semantics, records and renders the bash result in transcript, and makes Mission Control prompt pane visibly switch from normal green to bash-mode yellow while input starts with `!`.

## Observed Sources

- Existing bash execution: `src/tools/bash.rs`, `src/tools/mod.rs`, `src/tools/args.rs`.
- Existing provider-run construction and tool runtime settings: `src/agent/runner.rs`.
- Existing tool lifecycle/session/output event shapes: `src/agent/tool_lifecycle.rs`, `src/agent/session_persistence.rs`, `src/output.rs`, `src/sessions/mod.rs`.
- Classic shell prompt routing: `src/shell/mod.rs`, `src/cli/interactive.rs`.
- Mission Control submit/render path: `src/tui/mod.rs`, `src/tui/input/mod.rs`, `src/tui/render/prompt.rs`, `src/tui/theme.rs`.
- Ratatui version: `ratatui = 0.30`; crossterm version: `0.29` in `Cargo.toml`.

## Key Assumptions

- Bash-mode trigger is only first character of submitted prompt: `prompt.starts_with('!')` after existing shell/TUI input trimming. `hello !cmd` stays normal provider prompt.
- Command sent to bash is prompt after first `!`, preserving remainder exactly except existing shell/TUI outer input trim. `! git status` runs ` git status`; shell handles leading space.
- Bare `!` or `!   ` fails locally via existing `BashArgs::validate()` (`command must not be empty`) and displays that as a failed bash result, not provider call.
- Bash-mode bypasses provider auth/model checks. User asked direct bash passthrough; requiring configured provider would be wrong impact.
- Bash-mode uses existing `ToolRuntime::bash` dispatch and hook/runtime settings. No widened cwd/root/shell behavior.
- Bash output remains bounded/redacted by existing output renderers; raw command output may contain user-requested file content just like normal bash tool.

## Documentation Decision

- PRD: skipped for this planning artifact. Feature is user-facing, but requested deliverable is scoped implementation plan only. Implementation should update README/help docs if repo convention requires user-visible behavior docs.
- ADR: skipped. Uses existing tool runtime, session, output, and TUI display architecture; no new subsystem boundary.
- RFC: skipped. One obvious approach: local command dispatch through existing bash tool path.

## Phase 1 — Central Bash-Mode Parser

### Task 1.1 — Add prompt classifier
- **What:** Add small crate-private helper to detect and split bang-prefixed prompts, e.g. `BashModePrompt { original, command }` and `parse_bash_mode_prompt(prompt: &str) -> Option<&str>`.
- **Where:** Prefer new focused module `src/bash_mode.rs` with `mod bash_mode;` in `src/lib.rs`, or colocate in `src/shell/mod.rs` only if implementation chooses shell/TUI duplication avoidance differently.
- **Why:** One parser keeps classic shell and TUI behavior identical and testable.
- **Acceptance criteria:** `!git status` maps to `git status`; `!cat some-file.md` maps to `cat some-file.md`; `!` maps to empty command and is still bash-mode; non-leading bang does not map; slash commands still win because shell/TUI slash parsing happens before prompt execution.
- **Guardrails:** Do not parse escaped bang, history expansion, aliases, or multiline mode semantics. Do not trim internal command text beyond removing first `!` unless existing caller already trims outer input.
- **Verification:** Unit tests for leading bang, bare bang, leading slash, embedded bang, and prompt with newline.

## Phase 2 — Shared Direct Bash Runner

### Task 2.1 — Add local bash-mode runtime function
- **What:** Add function that builds existing `ToolRuntime` and `HookRuntime` from settings, creates a `ToolCall` named `bash` with arguments `{ "command": command }`, emits session/header/user/tool events, executes through existing/extracted agent tool lifecycle helpers, and returns `AgentRunOutput { tool_results: vec![result], text: String::new(), usage: None }`.
- **Where:** Prefer `src/agent/runner.rs` beside `run_provider_once_streaming`, e.g. `run_bash_mode_once(...)`, reusing `EffectiveConfig.paths` for settings and `ProviderRunOptions` fields that still matter: `session`, `cwd`, `output_sink`, `cancellation`, `invocation_mode`.
- **Why:** Existing caller paths already know config/session/cwd/sink; direct bash must reuse existing output/session/hook contracts without invoking provider.
- **Acceptance criteria:** No provider is constructed; no auth readiness required; settings load from `config.paths`; bash-mode executes through existing agent tool lifecycle helpers so `ToolStarted`, `ToolResult`, session `tool_call`/`tool_result`, hook before/after policy, activity events, cancellation, and tool settings match provider-driven bash calls.
- **Guardrails:** Do not call `std::process::Command` directly. Do not bypass `preflight_bash_cwd_scope`, timeout, bounded stdout/stderr, process-tree cleanup, hook policy, activity events, or output redaction. Do not call `ToolRuntime::dispatch_with_context` directly from the bash-mode runner except inside an extracted lifecycle helper after hook checks. Do not serialize TUI state.
- **Verification:** Unit test with temp cwd and settings proving `!printf hi` emits `UserPrompt`, `ToolStarted`, `ToolResult`, persists `user_input`, `tool_call`, `tool_result`, honors a blocking before_tool hook, and does not require configured auth/provider.

### Task 2.2 — Preserve transcript/session shape
- **What:** Use existing `OutputEvent::UserPrompt` with original prompt including `!`, existing `ToolCall`/`ToolResult` display summary, and existing session event kinds.
- **Where:** `src/agent/runner.rs`, `src/output.rs` tests if needed, `src/sessions/mod.rs` tests if needed.
- **Why:** Transcript should show exactly what user typed plus bash output block, matching normal tool display.
- **Acceptance criteria:** Rich/plain shell output contains bash result block; TUI transcript contains user prompt card and tool result card; session replay can read these events without malformed diagnostics.
- **Guardrails:** Do not invent new session event kind unless existing `user_input`/`tool_call`/`tool_result` cannot represent behavior. Do not record a fake assistant response.
- **Verification:** Output sink fake asserts event order: `SessionHeader` optional first, `UserPrompt`, `ToolStarted`, `ToolResult`.

## Phase 3 — Classic Shell Wiring

### Task 3.1 — Route bang prompts before provider run
- **What:** In interactive shell prompt execution, detect `!` and call shared bash-mode runner instead of `run_provider_once_streaming`.
- **Where:** `src/cli/interactive.rs::InteractivePromptContext::run`; existing shell parsing in `src/shell/mod.rs::handle_line` can keep returning `ShellAction::Prompt` for bang inputs.
- **Why:** Classic shell users get direct bash output without model latency or provider auth.
- **Acceptance criteria:** `!git status` in interactive shell runs bash, writes result to transcript/output, and returns empty message on success. Missing provider auth does not block bash-mode.
- **Guardrails:** Slash commands remain slash commands. Rustyline history behavior remains unchanged except bang inputs may be stored like normal prompts. No new CLI flags.
- **Verification:** Add test in `src/cli/interactive.rs` using temp session/cwd and fake or plain output sink: missing auth + `!printf hi` still produces bash output/session events.

## Phase 4 — Mission Control Wiring

### Task 4.1 — Detect bash-mode submit and run local worker path
- **What:** In `MissionControlApp::submit_with_pacer`, classify prompt before provider auth readiness checks. For bash-mode, start worker that calls shared bash-mode runner with current session/cwd/settings/sink and same cancellation/final-event mechanics.
- **Where:** `src/tui/mod.rs` around `submit_with_pacer` before current `auth_state.is_ready()` gate; worker completion remains through `send_completion` and `WorkerFinalEvent`.
- **Why:** TUI bash-mode must be direct/local and still keep terminal responsive/cancelable.
- **Acceptance criteria:** `!cat some-file.md` starts active run, records running prompt, emits bash tool output, updates status to complete/failure, and does not call provider/auth refresh.
- **Guardrails:** Keep provider work on existing blocking worker/thread/channel path. Do not print directly to stdout/stderr inside alternate screen. Do not duplicate event handling or create unbounded channels.
- **Verification:** TUI unit test for missing provider auth + bash prompt: submit returns true, status starts as bash-mode/running, queued events can render tool result, no provider readiness error emitted.

### Task 4.2 — Status labels for bash-mode
- **What:** Set TUI status to a clear local mode label such as `bash-mode: running command…`; shell/rich render already shows tool label.
- **Where:** `src/tui/mod.rs`, maybe `src/tui/state/prompt_state.rs` if running prompt status enum needs mode metadata.
- **Why:** User requested clear bash-mode indication, not only color.
- **Acceptance criteria:** While command runs, prompt pane title/status contains `bash-mode` or equivalent textual label; after completion status returns existing completion/failure pattern.
- **Guardrails:** Do not rely on color alone. Do not change provider prompt statuses.
- **Verification:** State/status unit test asserts bash-mode status text.

## Phase 5 — Prompt Pane Yellow Border

### Task 5.1 — Add bash-mode visual style
- **What:** Add yellow/orange color(s) and helper style to theme, e.g. `bash_yellow`, `bash_border(active)`, `bash_title(active)`.
- **Where:** `src/tui/theme.rs`.
- **Why:** Prompt pane border needs distinct mode color while input starts with `!`.
- **Acceptance criteria:** Theme exposes yellow border style with active/inactive contrast; normal prompt remains green.
- **Guardrails:** Avoid broad theme redesign. Keep color accessible with textual label from Task 4.2.
- **Verification:** Renderer test inspects buffer cell foreground for prompt border in normal vs bash-mode state.

### Task 5.2 — Render prompt block based on current input
- **What:** Add `MissionControlState::is_bash_mode_input()` or call parser from `src/tui/render/prompt.rs`; when state input starts with `!`, `prompt_block` uses yellow border/title/accent and title includes `Bash Mode`.
- **Where:** `src/tui/render/prompt.rs`, `src/tui/state/mod.rs` if helper belongs on state.
- **Why:** Border changes immediately while user types `!`, before submit.
- **Acceptance criteria:** Empty prompt = green. `!` = yellow bash-mode. Removing `!` returns green. Submitted running prompt remains visibly bash-mode until input clears/running status replaces it if state keeps original running prompt.
- **Guardrails:** Do not mutate state from render code. Do not make TUI display state provider-visible or session-persisted.
- **Verification:** Ratatui `TestBackend` render test for normal input and `!git status` input checking border color and `Bash Mode` text.

## Phase 6 — Tests and Verification

### Task 6.1 — Focused tests
- **What:** Add tests at parser, runner, shell, TUI render, and TUI submit boundaries.
- **Where:** `src/bash_mode.rs` or parser location, `src/agent/runner.rs`, `src/cli/interactive.rs`, `src/tui/render/prompt.rs`, `src/tui/mod.rs`.
- **Why:** Feature crosses CLI/TUI/runtime; focused tests prevent regressions without broad harness rewrites.
- **Acceptance criteria:** Tests prove no provider/auth requirement, existing bash safety settings are used, event/session order is stable, and yellow UI mode appears.
- **Guardrails:** No network/credential tests. No real destructive shell commands. Use temp dirs and harmless commands like `printf`, `pwd`, `cat fixture`.
- **Verification:** Commands below.

### Task 6.2 — Verification commands
- **What:** Run targeted then broad Rust checks.
- **Where:** Repo root.
- **Why:** Validate compile, formatting, and behavior.
- **Acceptance criteria:** All commands pass or failures are documented with exact output and next fix.
- **Guardrails:** Do not skip failed focused tests and claim completion.
- **Verification:**
  - `cargo test bash_mode`
  - `cargo test cli::interactive`
  - `cargo test tui::render::prompt`
  - `cargo test tui::tests` or focused TUI test names added by implementation
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`

## Risks / Unknowns

- **Observed:** Existing `ToolRuntime::dispatch_with_context` catches bash validation errors as failed `ToolResult`; bare `!` can be shown as failed bash result without special casing.
- **Observed:** TUI submit currently checks provider auth before starting provider worker; bash-mode must branch before that or direct mode will be wrongly blocked.
- **Observed:** Existing `emit_tool_started`, `execute_tool_call`, and `emit_tool_finished` are private to `agent::tool_lifecycle`; implementation may either make narrow crate-private helpers or duplicate minimal event/session sequence in `runner.rs`. Prefer extracting helpers if it avoids drift.
- **Inferred:** Hooks should run for bash-mode because the request says pass through to bash and constraints say respect existing safety/cwd semantics; hook policy is part of current tool execution semantics.
- **Risk:** Running `!cat some-file.md` can expose file contents in transcript by design. Keep existing redaction only; do not add surprise content filtering.

## Final Acceptance Criteria

- `!git status` runs `git status` locally through existing bash tool path and displays stdout/stderr/exit metadata in shell and TUI transcript.
- `!cat some-file.md` displays file contents through bash stdout in transcript.
- Bash-mode bypasses provider model/auth/network path.
- Bash-mode honors cwd, absolute path setting, shell expansion setting, timeout, cancellation, output bounds, hooks, and session persistence.
- TUI prompt pane changes from green to yellow immediately when current input starts with `!`, with text label indicating bash-mode.
- No new public API, dependency, binary target, or widened shell access.
