# Issue #22 `/prune-sessions` Implementation Plan

## Objective

Implement opt-in `/prune-sessions [days]` for `magi-code`, aligned to PRD-0052. Command deletes only old, local, top-level session JSONL files under configured session storage when explicitly requested, defaults to 30 retention days, rejects invalid arguments without deletion, skips active session, works in classic shell and Mission Control, updates docs/tests/changelog, and prepares PR with `Closes #22`.

## Source of Truth

- Product scope: `docs/prd/0052-opt-in-session-pruning-via-prune-sessions.md`
- Command registry: `src/commands/mod.rs`
- Session storage and listing: `src/sessions/mod.rs`
- Classic shell command dispatch: `src/shell.rs`, `src/cli/interactive.rs`
- Mission Control command dispatch/state: `src/tui/submit_command.rs`, `src/tui/mod.rs`, `src/tui/session_commands.rs`, `src/tui/session_history.rs`
- User docs: `README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/sessions-context-cache.md`
- Release notes: `CHANGELOG.md`

## Implementation Decisions

- Add pruning behavior in `src/sessions/mod.rs` as crate-visible helpers so shell and TUI share one storage contract without adding config or persistence architecture.
- Parse `/prune-sessions [days]` with one shared parser and explicit tokenization: after the command name, split the remaining raw argument tail on whitespace and keep only non-empty tokens. Zero non-empty tokens means default `30`; exactly one token must be a positive base-10 ASCII integer; more than one token is an invalid no-op. Reject zero, signs, decimals, words, integer overflow, and multi-token input before any session scan or deletion.
- Age uses existing session-listing semantics: latest valid event timestamp when available; file modified time fallback for empty/malformed legacy files.
- Cutoff is strict: delete only sessions with activity time `< now - days`.
- Candidate files are only top-level regular `*.jsonl` files discovered through the configured `SessionManager` root scan with valid session IDs. Do not recurse, follow symlinks, or accept arbitrary paths.
- Active session is skipped by session ID even when older than cutoff.
- Result text is count-based and sanitized: retention days, deleted count, skipped active count when nonzero, failed count/IDs when nonzero. No session contents, provider payloads, credentials, or raw JSONL parse text.
- TUI pruning runs synchronously as local filesystem work, only while idle, then refreshes any open session picker rows and footer context without resetting transcript/focus/render state.
- ADR not needed unless implementation changes session root layout, config schema, JSONL event schema, runtime ownership, or deletion policy beyond direct bounded session-file removal.

## Assumptions

- Direct `std::fs::remove_file` is acceptable for v1 unless product decision changes to OS trash. PRD leaves this open; current plan keeps bounded direct deletion and documents irreversibility.
- Subagent/nested session artifacts are out of scope. Only top-level user-visible session JSONL files under the configured session root are candidates.
- No confirmation prompt or dry-run in v1. Command itself is explicit opt-in maintenance action.
- PRD-0052 remains draft during this planning task. Any PRD status/index update should be done only if explicitly requested through the documentation-governance workflow.

## Phase 1 — Shared command registration and parsing

### Task 1.1 — Register `/prune-sessions`
- **What:** Add `BuiltInCommand::PruneSessions`, include it in `BuiltInCommand::ALL`, define `name()` as `prune-sessions`, add terse description, and update registry tests for deterministic sorted command names.
- **References:** `src/commands/mod.rs`, `src/tui/autocomplete_sources.rs`.
- **Acceptance criteria:** `/prune-sessions` appears in shared registry/list output; TUI slash autocomplete includes it through existing registry candidates; removed commands such as `/session`, `/resume`, `/skill:*` remain absent.
- **Guardrails:** Do not bypass `CommandRegistry`. Do not add alias names. Do not make command provider-visible.
- **Verification:** `cargo test commands::tests::command_registry_registers_mvp_builtins`; focused autocomplete test if current coverage needs explicit `/prune-sessions` assertion.

### Task 1.2 — Add shared argument parser and usage text
- **What:** Add a shared parser for optional days argument. Tokenization is exact: split the argument tail after `/prune-sessions` on whitespace, ignore empty whitespace-only segments, return default `30` for zero non-empty tokens, accept exactly one positive base-10 ASCII integer token, and reject more than one token as an invalid no-op.
- **References:** `src/sessions/mod.rs` or a crate-private helper used by `src/shell.rs` and `src/tui/submit_command.rs`.
- **Acceptance criteria:** Valid command/input forms: `/prune-sessions`, `/prune-sessions   `, `/prune-sessions 7`, `/prune-sessions 30`, and leading/trailing whitespace around one numeric token such as `/prune-sessions   7   `. Invalid command/input forms: `/prune-sessions 0`, `/prune-sessions -1`, `/prune-sessions +7`, `/prune-sessions 1.5`, `/prune-sessions seven`, `/prune-sessions 7 now`, and integer overflow. Invalid cases return `usage: /prune-sessions [days]` plus a positive-integer requirement and delete nothing.
- **Guardrails:** Do not partially parse (`7 now` must fail). Do not accept negative, zero, fractional, signed, or non-ASCII numeric forms. Do not trigger session scans before parse success.
- **Verification:** Unit tests for parser valid/default/invalid matrix in the module that owns the parser.

## Phase 2 — Session pruning storage helper

### Task 2.1 — Add root-bounded pruning candidate scan
- **What:** Implement a `SessionManager` helper that scans configured session root for valid, top-level, regular `*.jsonl` session files, reusing `validate_session_id` and path construction rules.
- **References:** `src/sessions/mod.rs` (`SessionManager::list`, `session_from_entry`, `validate_session_id`, `session_activity_time`).
- **Acceptance criteria:** Only regular top-level files with `.jsonl` extension and valid session IDs become candidates. Directories, symlinks, nested files, wrong extensions, invalid IDs, and missing root are skipped safely.
- **Guardrails:** Do not recurse. Do not follow symlinks. Do not canonicalize user-controlled child paths into deletion targets. Do not widen session root access.
- **Verification:** Session tests for missing root no-op, valid JSONL candidates, invalid IDs skipped, nested JSONL ignored, non-jsonl ignored, symlink skipped where platform supports symlinks.

### Task 2.2 — Compute cutoff and activity age
- **What:** Use existing latest-event timestamp semantics where possible and file modified time fallback for empty/malformed legacy session files; delete only when activity time is strictly older than cutoff.
- **References:** `src/sessions/mod.rs` (`session_activity_time`, `latest_event_timestamp_bounded`, tolerant/malformed tests).
- **Acceptance criteria:** Sessions newer than cutoff or exactly equal to cutoff are retained; sessions older than cutoff are eligible; malformed/empty files use bounded metadata fallback without exposing contents.
- **Guardrails:** Do not read whole session contents into diagnostics. Do not fail the whole prune because one file has malformed JSONL. Do not change `SessionManager::list()` newest-first behavior except by sharing safe helper code if needed.
- **Verification:** Session tests for old deletion, new retention, equal-cutoff retention, latest-event timestamp winning over filename/id order, malformed line followed by a valid recent event retaining the session when latest valid event timestamp logic is used, empty file metadata fallback, malformed JSONL metadata fallback.

### Task 2.3 — Delete eligible sessions with active-session skip and partial-failure report
- **What:** Add `prune_sessions` helper returning structured report: retention days, deleted IDs/count, skipped active count/ID, failed IDs/count/errors sanitized.
- **References:** `src/sessions/mod.rs`, `src/output.rs` redaction helpers if error text needs sanitization.
- **Acceptance criteria:** Active session ID is never deleted; unrelated eligible sessions continue deleting after a failure; report includes deleted count, skipped active count when applicable, failed count/IDs when applicable.
- **Guardrails:** Do not abort all deletion after one file removal error. Do not print raw OS paths outside session root. Do not include session contents. Do not delete current active session even if its timestamp is old.
- **Verification:** Session tests for active old session skipped, inactive old session deleted, partial failure via injectable remover/test seam, report formatting with deleted/skipped/failed counts.

## Phase 3 — Classic shell integration

### Task 3.1 — Route `/prune-sessions` as local built-in
- **What:** Extend shell command handling so `/prune-sessions [days]` invokes shared parser/pruning and returns local summary instead of calling provider prompt flow.
- **References:** `src/shell.rs`, `src/cli/interactive.rs`.
- **Acceptance criteria:** `/prune-sessions` and `/prune-sessions 7` prune using current `ShellState.session_manager` and `ShellState.current_session`; invalid args return usage and delete nothing; command is not submitted to `on_prompt`.
- **Guardrails:** Do not require provider auth/config. Do not create a new session just to prune. Do not write deleted session contents to shell output or diagnostics.
- **Verification:** Shell tests for action parsing, default days, custom days, invalid no-op, not routed to prompt, summary output, active session skip message.

### Task 3.2 — Keep shell diagnostics safe
- **What:** Ensure invalid-argument or filesystem-failure messages are concise, sanitized, and recorded as diagnostics only when appropriate under existing shell error behavior.
- **References:** `src/shell.rs` (`append_shell_diagnostic`, `handle_builtin`).
- **Acceptance criteria:** Invalid args and deletion failures produce local error/status text without credentials or session payloads. Successful prune does not create provider-visible user input.
- **Guardrails:** Do not log API keys, OAuth tokens, account IDs, raw provider payloads, auth codes, bearer headers, or session event payloads. Do not mark prune as assistant response.
- **Verification:** Shell tests assert invalid/failure output contains usage/counts and does not contain fixture secret strings.

## Phase 4 — Mission Control integration

### Task 4.1 — Add TUI command classification and idle rejection
- **What:** Add `TuiSubmitCommand::PruneSessions(Option<&str>)`, route it from `tui_submit_command`, mark it `requires_idle()`, and define active-run error.
- **References:** `src/tui/submit_command.rs`, `src/tui/mod.rs`.
- **Acceptance criteria:** TUI recognizes `/prune-sessions` and `/prune-sessions 7`; rejects while provider/tool/login/compaction worker active with `cannot prune sessions while a prompt is running`; unsupported command behavior remains unchanged.
- **Guardrails:** Do not let prune run concurrently with provider/tool work. Do not submit prune text as normal prompt. Do not make TUI autocomplete execution authority; registry still owns command list.
- **Verification:** TUI submit-command tests for parsing, arg capture, requires-idle, active-run error, unsupported slash command unaffected.

### Task 4.2 — Execute TUI prune and refresh session picker
- **What:** Add a small TUI helper, likely in `src/tui/session_commands.rs`, that invokes shared prune helper, updates status, refreshes open session picker rows, and preserves active transcript/UI state.
- **References:** `src/tui/mod.rs`, `src/tui/session_commands.rs`, `src/tui/state/modal.rs`, `src/tui/session_history.rs`.
- **Acceptance criteria:** Successful prune sets status to shared summary; if session picker modal is open, removed sessions disappear and active row remains marked; current transcript/activity/focus/render state is not reset or serialized.
- **Guardrails:** Do not call `reset_for_new_session`. Do not hydrate or switch sessions after pruning. Do not persist TUI display state. Do not alter active session file.
- **Verification:** TUI/session command tests for prune success, open-picker refresh, active session retained/marked, transcript/focus unchanged, active-run rejection path.

## Phase 5 — User documentation and changelog

### Task 5.1 — Update README command reference and session path notes
- **What:** Document `/prune-sessions [days]`, default `30`, example `/prune-sessions 7`, destructive local deletion, active-session protection, invalid-arg behavior, and `~/.mc/sessions` scope.
- **References:** `README.md`.
- **Acceptance criteria:** README command table lists `/prune-sessions [days]`; configuration/session section states deleted JSONL files cannot be resumed through `magi-code`; no `mc` Cargo binary wording introduced.
- **Guardrails:** Do not imply background pruning. Do not promise trash/undo/dry-run. Do not show secret-looking examples.
- **Verification:** Doc read-through; `rg '/prune-sessions|prune-sessions' README.md` confirms expected references.

### Task 5.2 — Update feature docs
- **What:** Add command syntax/semantics to commands docs and add retention/deletion/session-root behavior to sessions docs.
- **References:** `docs/features/commands-and-interfaces.md`, `docs/features/sessions-context-cache.md`.
- **Acceptance criteria:** Docs explain default 30 days, positive integer validation, invalid forms no-op, active session skip, top-level JSONL-only scope, and failure reporting.
- **Guardrails:** Do not document out-of-scope filters, dry-run, size/count pruning, archives, or config defaults. Do not expose raw session paths beyond documented `~/.mc/sessions` root.
- **Verification:** `rg '/prune-sessions|older than 30|active session' docs/features/commands-and-interfaces.md docs/features/sessions-context-cache.md`.

### Task 5.3 — Update changelog
- **What:** Add Unreleased entry for `/prune-sessions` support and documentation.
- **References:** `CHANGELOG.md`.
- **Acceptance criteria:** Changelog has concise `Added` and/or `Documentation` bullets under `[Unreleased]` mentioning issue #22 behavior.
- **Guardrails:** Do not mention PR URL before PR exists. Do not duplicate existing release sections.
- **Verification:** Manual readback of `[Unreleased]` section.

## Phase 6 — Verification and release workflow

### Task 6.1 — Run targeted verification
- **What:** Run focused tests for changed modules first.
- **References:** `src/commands/mod.rs`, `src/sessions/mod.rs`, `src/shell.rs`, `src/tui/submit_command.rs`, `src/tui/session_commands.rs`, docs files.
- **Acceptance criteria:** Targeted tests pass and cover registry, parser, cutoff math, safe bounds, active skip, partial failure, shell dispatch, TUI routing/idle rejection, picker refresh, docs references.
- **Guardrails:** Do not skip failing tests. Do not claim verification without command output.
- **Verification:** Suggested commands:
  - `cargo test commands::tests::command_registry_registers_mvp_builtins`
  - `cargo test sessions::tests::prune_sessions`
  - `cargo test shell::tests::line_handler_supports_parity_slash_commands`
  - `cargo test shell::tests::prune_sessions`
  - `cargo test tui::submit_command`
  - `cargo test tui::session_commands::tests::prune_sessions`

### Task 6.2 — Run broad verification
- **What:** Run project checks after targeted tests pass.
- **References:** repository root.
- **Acceptance criteria:** Format, check, full test suite, clippy, and help output pass.
- **Guardrails:** Use `cargo run --bin magi-code`, not `mc` binary. Do not ignore dead-code/unused warnings.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - `cargo run --bin magi-code -- --help`

### Task 6.3 — Manual smoke in isolated profile
- **What:** Use isolated `MC_HOME` to create test sessions with old/new timestamps, run shell and TUI command paths, and confirm active session remains.
- **References:** `README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/sessions-context-cache.md`.
- **Acceptance criteria:** `/prune-sessions` deletes only old inactive JSONL files; `/prune-sessions 7` uses strict 7-day cutoff; invalid forms delete nothing; TUI rejects during active run and refreshes session picker after idle success.
- **Guardrails:** Use throwaway `MC_HOME`. Do not run against real `~/.mc/sessions`. Do not include real session contents in notes.
- **Verification:** Manual command transcript summary in PR body.

### Task 6.4 — GitHub issue fix workflow finish
- **What:** After verification, inspect diff/status, commit, push, and create PR linked to issue #22.
- **References:** `git status`, `git diff`, `gh pr create`, issue #22.
- **Acceptance criteria:** Commit includes implementation, tests, docs, and changelog; PR body includes `Closes #22`, summary, verification evidence, risks/unknowns.
- **Guardrails:** Do not commit/push during planning. Do not include credentials or local session files. Do not open PR before verification evidence exists.
- **Verification:**
  - `git status --short`
  - `git diff --check`
  - Commit with repository-style message
  - Push branch
  - `gh pr create` with `Closes #22`

## Acceptance Mapping

- Registry/help/autocomplete: Phase 1.1, Phase 4.1.
- Default 30 days and optional positive integer: Phase 1.2, Phase 3.1, Phase 4.1.
- Invalid args delete nothing: Phase 1.2, Phase 3.1, Phase 4.2.
- Bounded top-level session JSONL deletion only: Phase 2.1.
- Strict cutoff and activity-time fallback: Phase 2.2.
- Active session skipped: Phase 2.3, Phase 3.1, Phase 4.2.
- Partial deletion failure reported: Phase 2.3, Phase 3.2.
- Shell local command, not provider prompt: Phase 3.1.
- TUI rejects during active run and refreshes session list: Phase 4.1, Phase 4.2.
- `--continue` and `/sessions` ignore pruned files through existing listing: Phase 2.1, Phase 4.2, verification tests.
- Secret/session-content exclusion: Phase 2.3, Phase 3.2, Phase 5.
- README/feature docs/changelog: Phase 5.
- Tests and final verification: Phase 6.

## Risks / Unknowns

- **Observed:** PRD open question asks whether deletion should move to OS trash. Current plan uses direct file removal because PRD acceptance describes delete/remove and no existing trash dependency exists.
- **Observed:** PRD open question asks whether deleted titles/IDs should be displayed. Current plan uses counts plus failed IDs only when needed, minimizing destructive-command output and avoiding session-content exposure.
- **Inferred:** Platform-specific symlink and permission behavior can make deletion-failure tests flaky if they rely on filesystem permissions. Use injectable remover/test seam for partial-failure unit coverage.
- **Unknown:** Whether PRD-0052 should be marked Active/Completed in this issue branch. That is documentation-governance work; not needed for implementation unless explicitly dispatched.

## ADR Need

No ADR needed for this plan. Implementation stays within existing slash-command, session-manager, and TUI ownership boundaries. Create/report mode boundary only if implementation needs new config schema, session root layout, JSONL event schema, background pruning, trash/archive retention architecture, or runtime command ownership changes.
