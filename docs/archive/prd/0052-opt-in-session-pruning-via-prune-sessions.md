# PRD-0052: Opt-in Session Pruning via /prune-sessions

- **Status:** Completed
- **Date:** 2026-05-29
- **Author:** Magi Metal
- **Related:** Issue #22, [PRD-0025](0025-sessions-session-switching-modal.md), [PRD-0041](0041-full-structured-conversation-history-replay.md), [PRD-0050](0050-session-compaction-slash-command.md), [docs/features/sessions-context-cache.md](../features/sessions-context-cache.md), [docs/features/commands-and-interfaces.md](../features/commands-and-interfaces.md)
- **Supersedes:** N/A

## Problem Statement

`magi-code` stores durable JSONL session files under `~/.mc/sessions` so users can continue, resume, inspect, compact, and switch conversation history. That persistence is useful, but it can accumulate stale local session artifacts over time.

Users need an explicit `/prune-sessions` slash command that deletes old local session files only when requested. The command should default to pruning sessions older than 30 days and accept an optional positive integer day threshold such as `/prune-sessions 7` for sessions older than 7 days. Because this is destructive local file deletion, the command must be predictable, bounded to session storage, report what happened, and avoid deleting the currently active session.

## User Stories

- As a long-term `magi-code` user, I want to run `/prune-sessions` so that stale local session files older than the default 30-day threshold are removed.
- As a user managing disk usage or sensitive local history, I want `/prune-sessions 7` so that I can choose a shorter retention window when needed.
- As a Mission Control user, I want pruning to update session-switching state safely so that deleted sessions no longer appear while the active session remains usable.
- As a classic shell user, I want clear prune output with counts and skipped active-session information so that I know what was deleted.
- As a maintainer, I want pruning scoped to session JSONL files under the configured session root so that command handling cannot delete arbitrary paths or unrelated `~/.mc` data.

## Scope

### In Scope

- Add `/prune-sessions` as a shared slash command in the command registry and supported interactive surfaces.
- Support `/prune-sessions` with no argument as `30` retention days.
- Support `/prune-sessions <days>` where `<days>` is a positive base-10 integer retention threshold.
- Reject missing-extra, non-numeric, zero, negative, fractional, or multiple arguments with a clear usage diagnostic and no deletion.
- Prune only regular top-level session JSONL files managed by `SessionManager` under the configured `~/.mc/sessions` root.
- Determine session age from latest session activity timestamp using existing session-listing semantics where possible; fall back to file modified time for empty or legacy session files.
- Delete sessions whose activity time is strictly older than `now - days`.
- Never delete the currently active session, even when its activity timestamp is older than the cutoff.
- Return a local summary showing retention days, deleted session count, skipped active-session count when applicable, and failure count if any file could not be deleted.
- In Mission Control, prevent pruning while another provider/tool run is active and refresh any session-listing modal/state after successful pruning.
- Preserve session safety behavior for malformed or unreadable session files: report bounded diagnostics, skip unsafe paths, and continue only when the target remains a valid session artifact under the session root.
- Update README and feature docs for command syntax, default threshold, destructive behavior, active-session protection, and failure modes.
- Add focused automated tests for command registration, parsing, shell execution, TUI command routing, age cutoff behavior, active-session skip, invalid args, safe path bounds, partial deletion failures, and docs coverage.

### Out of Scope

- Automatic background session pruning on startup, exit, provider error, or size threshold.
- Pruning by disk size, count, provider, model, title, cwd, substring, or interactive multi-select.
- Dry-run mode, undo/restore, archive, export, compression, or moving files to another retention store in v1.
- Pruning cache files, auth files, settings, prompt overrides, primary-agent profiles, skills, hooks, model catalogs, or non-session `~/.mc` data.
- Deleting the current active session.
- Recursively pruning subagent session artifacts unless implementation explicitly proves they are user-visible session files managed by the same retention contract.
- Changing `/sessions`, `/compact`, `/new`, `--continue`, or `--resume` semantics beyond handling pruned files cleanly.
- Adding new configuration settings for default retention days.
- Introducing a new persistence architecture or changing the JSONL session event schema.

## Acceptance Criteria

- [ ] `/prune-sessions` appears in the shared command registry and slash-command autocomplete/help wherever supported.
- [ ] Entering `/prune-sessions` in classic shell prunes sessions older than 30 days and does not submit the text as a normal assistant prompt.
- [ ] Entering `/prune-sessions 7` prunes sessions older than 7 days and uses a strict cutoff of `now - 7 days`.
- [ ] The optional days argument accepts only one positive integer; invalid forms such as `/prune-sessions 0`, `/prune-sessions -1`, `/prune-sessions 1.5`, `/prune-sessions seven`, or `/prune-sessions 7 now` fail with usage text and delete nothing.
- [ ] The command deletes only regular top-level `*.jsonl` session files returned by the configured session root scan and never follows paths outside that root.
- [ ] The currently active session is skipped and remains usable even when older than the cutoff.
- [ ] Sessions newer than or equal to the cutoff are retained.
- [ ] Old sessions without parseable events are evaluated using bounded file metadata and either deleted safely or skipped with a sanitized diagnostic.
- [ ] Partial deletion failure reports the failed count or affected session ids without aborting unrelated valid deletions.
- [ ] The result message includes retention days and deleted count; when applicable it also includes skipped active-session and failed deletion counts.
- [ ] Mission Control rejects `/prune-sessions` while a prompt/tool run is active with a local diagnostic.
- [ ] Mission Control successful pruning refreshes session-switching data so removed sessions are no longer selectable, while current transcript/focus/render state is not serialized or corrupted.
- [ ] `--continue` and `/sessions` behavior after pruning ignores deleted session files and still selects from remaining sessions using existing newest-first activity semantics.
- [ ] No API keys, OAuth tokens, bearer headers, auth codes, account ids, raw provider payloads, or session contents are printed, logged, or added to diagnostics while pruning.
- [ ] README, `docs/features/commands-and-interfaces.md`, and `docs/features/sessions-context-cache.md` document `/prune-sessions [days]`, default `30`, destructive local deletion, active-session protection, and invalid-argument behavior.
- [ ] Automated verification covers command registry/listing, shell parser argument capture, shell command execution summary, TUI command routing and active-run rejection, cutoff math, active-session skip, safe root bounds, invalid-argument no-op behavior, partial deletion reporting, and docs references.

## Technical Surface

- **Command registry (`src/commands/mod.rs`):** Add `BuiltInCommand::PruneSessions`, command name `prune-sessions`, user-facing description, listing/autocomplete expectations, and registry tests.
- **Classic shell (`src/shell/mod.rs`):** Parse optional days argument through existing built-in command argument flow, reject invalid argument forms before deletion, run pruning as a local command, and append sanitized diagnostics only on errors.
- **Mission Control command routing (`src/tui/input/submit_command.rs`, `src/tui/mod.rs`, `src/tui/sessions/commands.rs`, `src/tui/sessions/history.rs`):** Recognize `/prune-sessions [days]`, require idle state, execute local pruning through shared logic, show concise success/failure toasts/status, and refresh session lists after deletion.
- **Session management (`src/sessions/mod.rs`):** Add a focused helper to list/prune eligible top-level session JSONL files by activity age, preserving `validate_session_id`, root-bounded path construction, active-session skip, tolerant timestamp handling, and partial-failure reporting.
- **CLI/session startup (`src/cli/interactive.rs`, `src/cli/mod.rs` if needed):** Ensure command has access to configured `SessionManager` even when no active session exists, and ensure continued/resumed sessions handle missing pruned files through existing errors/selection behavior.
- **Documentation (`README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/sessions-context-cache.md`):** Document syntax, default retention, examples, destructive local deletion, active-session protection, and unsupported argument forms.
- **Tests (`src/commands/mod.rs`, `src/shell/mod.rs`, `src/tui/*`, `src/sessions/mod.rs`, docs/example checks as appropriate):** Cover shared command discovery, parse/dispatch, pruning behavior, safety bounds, TUI idle guard, result text, no-op errors, and documentation references.
- **Related ADRs:** N/A for expected implementation; no ADR required unless pruning changes persistence architecture, session root layout, config schema, or runtime command ownership.

## UX Notes

- `/prune-sessions` is an explicit maintenance command, not chat input. It should not call a provider.
- Default output should be terse and factual, for example: `pruned 4 sessions older than 30 days`.
- If the active session is old enough to prune, output should mention it was skipped, for example: `pruned 4 sessions older than 30 days; skipped active session`.
- Invalid arguments should show usage: `usage: /prune-sessions [days]` and state that `days` must be a positive integer.
- Destructive behavior should be documented plainly: deleted session files are removed from local session history and cannot be resumed through `magi-code`.
- Mission Control should keep the active transcript visible and avoid surprising focus changes after pruning.

## Open Questions

- Should v1 prune only top-level user sessions, or should subagent session artifacts under nested session directories be included after explicit product confirmation?
- Should deletion move files to the OS trash when available, or is direct file removal acceptable for session JSONL pruning?
- Should successful pruning create a diagnostic event in the active session for auditability, or avoid writing any session event for a cleanup command?
- Should TUI display the list of deleted session titles/ids or only counts to keep destructive-command output compact?

## Revision History

- 2026-05-29: Draft created.
- 2026-05-29: Status changed to Active; implementation starting after plan review PASS.
- 2026-05-29: Status changed to Completed after implementation/review PASS; delivered `/prune-sessions [days]` with 30-day default, positive-integer validation, bounded top-level session JSONL deletion, active-session protection, shell and Mission Control routing, docs/tests/changelog, and verification via `cargo fmt --check`, `cargo check`, `cargo test -- --quiet`, `cargo clippy -- -D warnings`, `cargo run --bin magi-code -- --help`, and `git diff --check`.
