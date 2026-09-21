# Claude Code `/login` Setup Instructions Plan

## Objective
Fix Claude Code `/login` UX so selecting `claude-code` shows accurate setup guidance instead of unsupported-provider failure.

## Current Evidence
- Observed: `src/tui/controller/app/auth.rs:5-38` builds TUI login picker using `crate::login::provider_status()` for every non-custom provider. `claude-code` therefore reports OAuth auth.json status, not Claude Code credential readiness.
- Observed: `src/tui/controller/app/auth.rs:162-185` (`start_login`) only branches for `custom-provider`/`custom` and `openai-codex`; `claude-code` falls into `unsupported login provider` error.
- Observed: `src/shell/auth.rs:26-48` (`handle_login_builtin_interactive`) has same branch shape and rejects `claude-code` before any instructions print.
- Observed: `src/shell/mod.rs:302-320` (`handle_builtin` non-interactive login path) supports `custom-provider` error and `openai-codex` login only; `claude-code` rejected.
- Observed: `src/login.rs:137-170` already special-cases CLI provider list status for `claude-code` as `setup via Claude Code CLI`, but usage still says only `/login openai-codex` or `/login custom-provider`.
- Observed: `src/providers/claude_code/auth.rs:42-82` resolves Claude Code auth from `ClaudeCodeCredentialStore::default().read_oauth_credential()` first, then provider-keyed `claude-code` API key in magi-code `auth.json`.
- Observed: `src/providers/claude_code/auth.rs:366-389` reads macOS Keychain service `Claude Code-credentials`; non-macOS returns none.
- Observed: `src/providers/claude_code/auth.rs:699-704` missing-auth message names macOS Keychain service, `~/.claude/.credentials.json`, provider-keyed API key, and Anthropic API-credit billing caveat.
- Inferred: Best surgical fix is shared login guidance string/function in `src/login.rs`, called by TUI and shell login entry points.

## Documentation Decision
- PRD: skipped. Bugfix restores expected UX for existing provider selection; no new product surface.
- RFC: skipped. One obvious behavior fix; no unsettled API/contract decision.
- ADR: skipped. No architecture change; no new subsystem, persistence format, or dependency.

## Scope
In scope:
- Add Claude Code setup guidance for `/login claude-code` in TUI, interactive shell, and non-interactive shell.
- Update login picker/list status for Claude Code to reflect actual credential readiness when feasible.
- Add focused tests for all changed control paths.

Out of scope:
- Implement magi-code Claude Code OAuth flow.
- Invoke `claude auth login` from magi-code.
- Change ClaudeCodeAuth credential lookup order or persistence.
- Widen shell execution, cwd/root access, or provider runtime behavior.

## Proposed User-Facing String
Add one shared helper in `src/login.rs`:

```text
Claude Code setup: run `claude auth login` in your shell, then use `claude-code/<model>` in magi-code. magi-code reads Claude Code OAuth credentials from macOS Keychain service `Claude Code-credentials` or `~/.claude/.credentials.json`. You can also configure a provider-keyed API key for `claude-code` in magi-code auth.json; API-key fallback bills Anthropic API credits.
```

Rationale:
- Exact command: `claude auth login`.
- Exact stores: macOS Keychain service `Claude Code-credentials`, `~/.claude/.credentials.json`.
- Exact fallback: provider-keyed API key for `claude-code` in magi-code `auth.json`.
- Exact billing caveat from provider code.
- Avoids implying magi-code owns Claude Code OAuth.

## Implementation Tasks

### Task 1 — Centralize Claude Code setup text and readiness status
- What: Add `pub(crate) fn claude_code_login_instructions() -> &'static str` or `String` in `src/login.rs`; add `pub(crate) fn claude_code_provider_status(paths: &McPaths) -> anyhow::Result<LoginProviderStatus>` if status fix included.
- Where: `src/login.rs`; call `crate::providers::claude_code::auth::ClaudeCodeAuth::readiness_credential(&auth)` or equivalent accessible path.
- Why: One source of truth prevents TUI/shell wording drift and lets provider lists use actual Claude Code auth semantics.
- Acceptance criteria:
  - `/login claude-code` message contains `claude auth login`, `Claude Code-credentials`, `~/.claude/.credentials.json`, `provider-keyed API key`, and `Anthropic API credits`.
  - Claude Code status no longer depends on OpenAI-style auth.json OAuth account_id fields.
- Guardrails:
  - Do not expose secrets or credential JSON contents.
  - Do not run `security`, `claude`, or shell commands from login handler beyond existing readiness lookup behavior.
  - Keep helper provider-neutral except Claude Code-specific guidance.
- Verification:
  - Focused unit tests in `src/login.rs` for instruction contents and status behavior.

Status decision: include status fix in same patch. It is same UX surface, already identified as misleading, and can be surgical by reusing `ClaudeCodeAuth::readiness_credential(&auth)`.

### Task 2 — Fix TUI `/login claude-code`
- What: In `MissionControlApp::start_login`, branch `provider_id == crate::providers::CLAUDE_CODE_PROVIDER` before unsupported-provider check; set `ui_state.status` to shared setup instructions and return without spawning worker.
- Where: `src/tui/controller/app/auth.rs:162-185`.
- Why: TUI picker selection becomes informative, not erroneous.
- Acceptance criteria:
  - Selecting Claude Code does not emit `TuiEvent::Error("unsupported login provider ...")`.
  - No login worker starts; `self.active_run` remains false, `self.worker` remains none.
  - Status displays shared setup instructions.
- Guardrails:
  - Preserve running-prompt guard behavior: if a prompt/worker is active, return same `cannot start login while a prompt is running` error before showing instructions.
  - Do not open active OAuth modal for Claude Code.
- Verification:
  - Add focused TUI test near existing login tests in `src/tui/tests.rs` asserting status string and no worker/error.

### Task 3 — Fix TUI Claude Code picker status
- What: In `MissionControlApp::open_login_picker`, special-case `CLAUDE_CODE_PROVIDER` to use new Claude Code status helper: configured => `ready via Claude Code auth`; missing/needs-relogin => `run claude auth login` or `setup via Claude Code CLI`.
- Where: `src/tui/controller/app/auth.rs:5-38`.
- Why: Picker status matches actual Claude Code credential source instead of magi-code OAuth auth.json.
- Acceptance criteria:
  - With no Claude credentials/API key, Claude Code row status is setup-oriented, not `missing` from OAuth store.
  - With provider-keyed `claude-code` API key in auth.json, row reports ready/configured.
- Guardrails:
  - If Keychain/file read errors, preserve existing `auth store error` notice pattern; redact any error text already redacted by lower layers.
  - If readiness lookup causes noticeable TUI delay, do not query Keychain from picker; show setup-oriented status and rely on provider runtime readiness.
- Verification:
  - Add focused TUI picker test if test harness can seed `auth.json` provider-keyed API key; otherwise cover status helper in `src/login.rs` and keep TUI branch visually simple.

### Task 4 — Fix interactive shell `/login claude-code`
- What: In `handle_login_builtin_interactive`, branch `provider == crate::providers::CLAUDE_CODE_PROVIDER` after custom-provider branch and before openai-codex guard; return shared setup instructions.
- Where: `src/shell/auth.rs:26-48`.
- Why: Interactive shell no longer rejects selectable provider.
- Acceptance criteria:
  - `/login claude-code` returns setup text without spawning OpenAI Codex login worker.
  - Writer remains unused except normal return path; no OAuth prompt appears.
- Guardrails:
  - Do not prompt for sensitive input for Claude Code.
  - Do not call `claude auth login`.
- Verification:
  - Add test in `src/shell/auth.rs` or `src/shell/mod.rs` using existing `ShellState` helpers; assert returned text contains setup markers and no unsupported-provider error.

### Task 5 — Fix non-interactive shell `/login claude-code`
- What: In `handle_builtin` login branch, branch `provider == crate::providers::CLAUDE_CODE_PROVIDER` after custom-provider guard and before openai-codex guard; return shared setup instructions.
- Where: `src/shell/mod.rs:302-320`.
- Why: Non-interactive slash handling matches interactive shell and TUI.
- Acceptance criteria:
  - `handle_builtin(BuiltInCommand::Login, Some("claude-code"), ...)` returns setup text.
  - Unsupported provider error still applies to unknown provider ids.
- Guardrails:
  - Keep custom-provider non-interactive error unchanged.
  - Keep OpenAI Codex login flow unchanged.
- Verification:
  - Add focused shell unit test in `src/shell/mod.rs`.

### Task 6 — Update provider list usage text
- What: Update `src/login.rs:137-170` usage footer to mention `/login claude-code` as an instruction command, not only external setup.
- Where: `src/login.rs`.
- Why: Picker/list should advertise selectable Claude Code action accurately.
- Acceptance criteria:
  - Provider list usage mentions `/login claude-code` and `claude auth login`.
  - Existing Anthropic/custom guidance remains accurate.
- Guardrails:
  - Do not imply Anthropic supports `/login anthropic` unless implementation exists.
- Verification:
  - Existing/new provider list test asserts footer contains `/login claude-code`.

### Task 7 — Remove related dead code/imports
- What: After edits, remove unused imports/helpers introduced or made obsolete.
- Where: touched modules only.
- Why: Project rule requires no unused imports/exports.
- Acceptance criteria: `cargo clippy -- -D warnings` and `cargo fmt --check` pass.
- Guardrails: No broad cleanup outside touched modules.
- Verification: formatting, check, tests, clippy commands below.

## Suggested Test Additions
- `src/login.rs` tests:
  - `claude_code_login_instructions_names_external_setup_and_credential_sources`.
  - `provider_list_mentions_login_claude_code`.
  - Optional: `claude_code_provider_status_uses_provider_keyed_api_key` by writing auth provider record for `CLAUDE_CODE_PROVIDER`.
- `src/tui/tests.rs`:
  - `start_login_claude_code_shows_setup_instructions_without_worker`.
  - Optional picker row status test if existing helpers make row inspection simple.
- `src/shell/mod.rs`:
  - `non_interactive_login_claude_code_returns_setup_instructions`.
- `src/shell/auth.rs`:
  - `interactive_login_claude_code_returns_setup_instructions_without_oauth_prompt`.

## Verification Commands
Run after implementation:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

Use `cargo test --quiet` per repo note to avoid bounded-output broken pipe noise.

## Risks / Unknowns
- Observed risk: `ClaudeCodeAuth::readiness_credential` currently lives in `crate::providers::claude_code::auth`; it is `pub(crate)` and accessible, but importing provider auth logic into `login.rs` couples login UI status to provider internals. Acceptable because existing provider auth already owns Claude Code credential semantics.
- Unknown: macOS Keychain read may be slow up to 5 seconds. Current auth readiness helper can query Keychain via `security`; using it in TUI picker status may add latency. Mitigation: if this is judged too risky during implementation, keep status as `setup via Claude Code CLI` and only implement setup instructions. Implementation readiness remains yes because core bug is login selection failure.
- Observed risk: `provider_status()` semantics are OAuth-centric for OpenAI Codex and API-key-aware for Anthropic. Avoid changing generic function behavior for all providers; add Claude-specific branch/helper instead.
- Observed risk: user-facing wording must not suggest magi-code writes Claude Code credentials. Keep language read-only: "magi-code reads".

## Ready For Implementation
YES
