# Issue #315 — Close public session API, resume/prune CLI, and deletion diagnostic contracts

## Objective

Resolve GitHub issue #315 without redesigning session storage. Close public API inventory gaps, make CLI resume/continue failures actionable and stable, and preserve bounded/redacted prune diagnostics across shell, Mission Control, and binary paths.

Issue title: **Close public session API, resume/prune CLI, and deletion diagnostic contracts**.

## Evidence and boundaries

- **Observed:** `src/sessions/mod.rs` exports `Session`, `SessionManager`, `SessionEvent`, metadata helpers, read types, validation, and write helpers publicly; crate-private re-exports support internal callers.
- **Observed:** `SessionManager::open` validates IDs and constructs a path even when JSONL is absent. `src/cli/mod.rs` separately checks `session.path().exists()` for `--resume`; `--continue` uses `most_recent()` and creates a new session when none exists.
- **Observed:** CLI has no binary subcommand for prune. `/prune-sessions` is implemented through `src/shell/mod.rs` and reused by TUI command handling.
- **Observed:** `PruneSessionsReport` stores failed IDs and diagnostics, but `prune_sessions_with` discards the `remove_file` error (`Err(_)`) and summary only lists IDs.
- **Observed:** `SessionAppendError` now distinguishes `NotWritten`, `RolledBack`, and `Uncertain`; issue #315 must consume this settled issue-#314 contract, not redefine it.
- **Observed:** issues #312 and #313 are closed and changelog records their bounded-history and filesystem-boundary behavior. Treat those behaviors as prerequisites, not redesign targets.
- **Inferred:** `--resume` and `--continue` are existing user-facing contracts; fix missing/invalid/unreadable/bounded-read behavior while preserving valid invocations and exit-code split (`2` usage, `1` runtime).
- **Unknown to resolve during implementation:** exact post-#312/313 diagnostic type/message details and whether current branch contains all prerequisite changes. Re-read current symbols before edits; do not copy historical issue assumptions over source behavior.

## Implementation sequence

### 1. Inventory and lock supported public session contract

- **What:** Enumerate every `pub` export in `src/sessions/mod.rs`, classify each as supported external API, internal-only, or migration/deprecation candidate. Check repository callers and `tests/foundation.rs` for evidence. Narrow exports only where no supported external contract requires them; otherwise retain and document the intended contract in code-level API naming/docs as appropriate.
- **Where:** `src/sessions/mod.rs`, `src/sessions/{event,manager,metadata,read,write}.rs`, `tests/foundation.rs`, repository-wide session imports.
- **Why:** Acceptance requires public API inventory and tests pinned only to approved surface; prevents accidental compatibility promises from current incidental exports.
- **Acceptance:** Inventory is explicit in implementation notes/tests; `tests/foundation.rs` asserts only approved public types/functions; internal helpers remain `pub(crate)` and compile callers unchanged; no storage format change.
- **Guardrails:** Do not make all current exports permanent by default. Do not remove an export without proving no supported external use and updating the foundation contract. Do not expose diagnostic internals, paths, or session payloads publicly.
- **Verification:** `cargo test --quiet --test foundation`; `cargo check`; inspect `cargo public-api` only if already configured—do not add dependency solely for inventory.

### 2. Define shared bounded, redacted session diagnostic presentation

- **What:** Establish one presentation boundary for session read/open/prune failures. Preserve operation category, session ID only where safe, stable category text, and bounded error detail; redact persisted content, credentials, and unrestricted local paths. Make bounded-read failures distinguishable from missing/invalid/unreadable sessions.
- **Where:** `src/sessions/read.rs`, `src/sessions/prune.rs`, `src/sessions/metadata.rs` diagnostic helpers, `src/cli/mod.rs`/`src/cli/diagnostics.rs`, and shell/TUI call sites that surface report messages.
- **Why:** Same session failures currently risk inconsistent output across binary, shell, and TUI; issue requires actionable but safe diagnostics.
- **Acceptance:** Diagnostic strings identify safe operation/category, cap detail length, contain no JSONL line/payload, credentials, or unrestricted absolute path; bounded-read failure tells user history is preserved and gives safe recovery direction.
- **Guardrails:** Keep durable JSONL and redaction paths unchanged. Do not stringify raw `anyhow` chains at user boundaries unless passed through the bounded/redacted formatter. Do not log full paths or malformed content.
- **Verification:** Add unit assertions for redaction and maximum output length; run focused session/CLI tests and grep test output fixtures for forbidden secret/path/content leakage.

### 3. Correct `--resume` and `--continue` binary behavior

- **What:** Centralize session selection/validation for startup. Define stable behavior for: valid existing session; missing ID/file; invalid ID; unreadable or unsafe session object; bounded replay failure; `--continue` with no eligible session; and conflicting flags. Map invalid user input to usage exit (`2`) and runtime/storage/read failures to runtime exit (`1`), with diagnostics on stderr and normal output on stdout only.
- **Where:** `src/cli/mod.rs` startup selection around lines 259–278; `src/cli/validation.rs`; session manager/read boundary as needed; `tests/cli_smoke.rs`; focused `src/cli` tests.
- **Why:** Existing `open` plus filesystem existence check gives incomplete distinctions and can fail later during replay. CLI acceptance requires actionable behavior before provider execution.
- **Acceptance:** `--resume <valid-id>` attaches; missing file/session reports stable actionable stderr and nonzero runtime status; malformed/unsafe ID reports usage status without path traversal; unreadable/bounded-read cases report safe recovery guidance; `--continue` either resumes eligible latest session or creates a new one according to existing contract; no provider request occurs on selection failure.
- **Guardrails:** Preserve `--no-session`, `--print`, TUI selection, subcommand conflict rules, and `AppError` exit semantics. Do not read whole oversized history just to validate a resume target. Do not expose raw filesystem error paths or persisted event text.
- **Verification:** Extend `tests/cli_smoke.rs` using isolated `MC_HOME` fixtures and local provider only where a successful turn is needed. Assert status, stdout, stderr, no secret/raw JSONL/path leakage, and session side effects. Run `cargo test --quiet --test cli_smoke`.

### 4. Preserve prune continuation and expose per-session deletion failure category

- **What:** Replace discarded deletion error with a safe bounded failure record attached to failed session ID. Distinguish deletion failure category (permission/not found/type/other, based on stable `io::ErrorKind` mapping) and bounded diagnostic detail. Keep processing remaining eligible sessions. Decide whether summary reports one compact per-failure diagnostic or a bounded count plus diagnostics; keep successful deletion and active-session skip semantics unchanged.
- **Where:** `src/sessions/prune.rs`, `PruneSessionsReport`, `PruneSessionsReport::summary`, `prune_sessions_with`, existing prune unit tests.
- **Why:** Current `Err(_)` loses the actionable cause, violating issue acceptance and making partial cleanup hard to diagnose.
- **Acceptance:** Failed session remains in `failed_ids`; report contains safe category/detail for that ID; later eligible session still deletes; summary/status includes failure category without raw path/content; diagnostics remain capped; archive/checkpoint cleanup failures retain current best-effort semantics and safe wording.
- **Guardrails:** Never include raw `Path`, JSONL payload, credentials, or unbounded OS error text. Do not turn one deletion failure into global abort. Do not alter lock/recheck, symlink/file-type validation, active-session protection, retention cutoff, or checkpoint pruning semantics.
- **Verification:** Update `src/sessions/prune.rs` tests for permission-denied, not-found, and arbitrary long/sensitive error text; assert continuation, category, cap, and redaction. Run focused prune tests and `cargo test --quiet sessions`.

### 5. Align shell and Mission Control output with shared prune report

- **What:** Route `/prune-sessions` shell and TUI command seams through the updated report presentation. Ensure invalid retention input remains usage text, successful/partial results are visible, and shell/TUI status does not claim full success when failures exist.
- **Where:** `src/shell/mod.rs` `handle_prune_sessions_builtin`; `src/tui/sessions/commands.rs` or controller helper implementing `execute_prune_sessions_command`; `src/tui/controller/app/submit.rs`; focused shell/TUI tests.
- **Why:** Issue scope explicitly includes shell/TUI seams; binary and interactive users must see same safe failure contract.
- **Acceptance:** Shell output includes bounded failure category and continues; TUI status includes equivalent partial-failure signal; active session remains protected; invalid days returns existing usage contract; no raw diagnostics leak through either surface.
- **Guardrails:** Do not serialize TUI focus/layout state into sessions. Do not add a second prune implementation. Keep interactive error handling behavior and bounded output.
- **Verification:** Run focused shell/TUI tests, including invalid days, success, partial failure, active skip, and sensitive error text cases.

### 6. Add binary-level prune command only if contract requires it

- **What:** Reconcile issue wording “prune CLI” with current architecture. Prefer extending existing canonical CLI only if issue acceptance requires non-interactive binary prune; otherwise document that binary-level coverage targets resume/continue and `/prune-sessions` remains shell/TUI-only. If adding a subcommand is necessary, define exact arguments, stdout/stderr, exit codes, `MC_HOME` resolution, active-session behavior, and validation before coding.
- **Where:** `src/cli/mod.rs`, `src/cli/sessions.rs` or new narrowly scoped CLI module, `src/cli/validation.rs`, `tests/cli_smoke.rs`, README command documentation.
- **Why:** Current code has no `sessions prune` binary command, while acceptance asks binary-level tests for prune “where applicable.” Avoid inventing a new CLI contract unless required by issue interpretation.
- **Acceptance:** Implementation has an explicit decision backed by issue/source evidence. If no new binary command: tests cover existing executable contract and plan/docs state why prune is interactive-only. If added: help, invalid input, success, partial failure, exit status, stream routing, and redaction are tested.
- **Guardrails:** Do not silently create a new public CLI surface. Do not combine provider flags/session attachment with a diagnostic subcommand. Keep one binary target.
- **Verification:** `cargo test --quiet --test cli_smoke`; `magi-code --help` checks if command surface changes.

### 7. Update user documentation and changelog

- **What:** Document only changed user-visible resume/continue/prune behavior, diagnostics, recovery guidance, and supported public session API boundary. Add one `CHANGELOG.md` Unreleased entry for issue #315.
- **Where:** `README.md`, likely `docs/features/commands-and-interfaces.md` and/or `docs/features/sessions-context-cache.md` after checking current command documentation, `CHANGELOG.md`.
- **Why:** `git-issue-fix` workflow requires changelog; CLI contract changes must be discoverable.
- **Acceptance:** Examples match actual flags/output; no credentials, raw session content, or unrestricted paths; changelog references #315 and summarizes behavior.
- **Guardrails:** Do not claim unsupported Windows permission semantics. Do not document incidental internal exports as stable API. Keep docs scoped to issue.
- **Verification:** Read docs against `--help` and test assertions; `cargo fmt --check` does not cover Markdown, so manually inspect changed sections.

## Final verification and delivery

1. Re-read every changed file and confirm no production code outside scoped session/CLI/shell/TUI/docs surfaces.
2. Run focused checks:
   - `cargo test --quiet --test foundation`
   - `cargo test --quiet --test cli_smoke`
   - focused session prune, shell, and TUI tests
3. Run full checks:
   - `cargo fmt --check`
   - `cargo check`
   - `cargo test --quiet`
   - `cargo clippy --all-targets --all-features -- -D warnings`
4. Create branch from current clean `main`: `git switch -c issue-315-session-contracts` (or repository-approved equivalent). Do not implement on `main`.
5. Commit implementation plus changelog using repository commit style. Keep one issue-focused commit unless local history requires otherwise.
6. Push branch and open linked PR with title referencing issue #315 and body containing `Closes #315`, summary, test results, API inventory decision, CLI contract, and redaction guarantees.

## Risks and controls

- **Public API break:** retain only evidenced supported exports; foundation integration test is contract gate.
- **Prerequisite drift:** re-read #312/#313/#314-affected code before edits; do not duplicate their storage/security changes.
- **Diagnostic leakage:** centralize bounded formatting; test long errors, sensitive markers, raw JSONL, and paths.
- **Exit-code regression:** assert `2` for usage and `1` for runtime failures at real binary boundary.
- **Partial cleanup ambiguity:** retain per-ID failure and continue loop; never report complete success when failed IDs exist.
- **Cross-surface divergence:** shell and TUI consume same report summary/diagnostic model.
- **Platform behavior:** use portable `ErrorKind` categories; avoid claiming Unix-only permission guarantees for prune/resume.

## Definition of done

All five issue acceptance criteria pass with focused and full verification evidence; public session API inventory is explicit; resume/continue and prune behavior is stable across applicable binary, shell, and TUI surfaces; diagnostics are bounded/redacted; changelog and user docs match behavior; branch and PR link issue #315.
