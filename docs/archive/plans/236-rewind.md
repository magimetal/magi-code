# Issue #236 `/rewind` + `/changes` Implementation Plan

## Objective

Implement first-class filesystem rewind for agent-authored file mutations: `/changes` shows rewindable file changes by turn, `/rewind` restores a selected turn range using per-session snapshots, and both classic shell and Mission Control expose the same safe behavior. Restore must be hash-gated, path-bounded, secret-safe, durable, and incremental.

## Source Inputs

- GitHub issue: `#236` — Add `/rewind` for range-based filesystem restore from agent turns.
- File mutation tools: `src/tools/fs.rs::write_file`, `src/tools/fs.rs::edit`.
- Durable write helpers: `src/persistence.rs::atomic_write*`, `AtomicWriteCommittedButUndurable`.
- Slash command registry/dispatch: `src/commands/mod.rs`, `src/shell/mod.rs`, `src/tui/input/submit_command.rs`.
- Session events/replay: `src/sessions/event.rs`, `src/context/replay.rs`.
- Config paths: `src/config/paths.rs::McPaths`.
- TUI modal patterns: `src/tui/render/modals/sessions.rs`, `src/tui/controller/app/modals.rs`.
- Storage lifecycle: existing session prune code path from issue #22 implementation surfaces.

## Implementation Decisions

1. **Turn numbering source:** use persisted user-input ordinal as v1 turn number. Add a small typed snapshot turn reference derived when a tool mutation is associated with the current user turn. Do not invent provider message IDs. If existing runtime has no accessible ordinal at mutation site, add explicit crate-private turn context passed into `ToolRuntime`; persist ordinal in snapshot ledger and rewind event.
2. **Delete semantics:** use `trash` for user-visible safe deletes when restoring a file that was created by a rewound turn and still exists. If `trash` fails or is unavailable in tests, executor must return `SkipUnavailable` or a sanitized failure, not permanent-delete fallback. For internal checkpoint pruning tied to session pruning, direct checkpoint directory removal is acceptable because blobs are tool-created implementation cache, not user worktree files.
3. **Denylist source of truth:** add one shared checkpoint exclusion predicate in new checkpoints module, backed by `McPaths` and path-name rules. Always exclude `auth.json`, settings/auth secret-bearing files, checkpoint storage itself, session JSONL files, `.env*`, `*.pem`, `*.key`, `id_rsa`, `id_ed25519`, files under `.git/`, and paths outside active tool cwd/root guard. Call this predicate before reading pre/post images.
4. **Dry-run placement:** `/changes` is read-only preview. `/rewind --dry-run --to <turn>` and `/rewind --dry-run <turn>` use same planner as executor but stop before mutation and report planned statuses. Plain interactive `/rewind` opens a picker/numbered list and requires confirmation before execution. Plain `/rewind --to <turn>` or `/rewind <turn>` previews current-latest-back-through-turn restore and requires confirmation in interactive modes.
5. **Bash side effects:** bash is explicitly non-rewindable. Do not snapshot arbitrary shell mutations in v1. `/changes` must label only file-tool snapshots as rewindable and list excluded/oversized/non-rewindable file-tool attempts with sanitized reasons when known.
6. **Provider replay contract:** persist sanitized rewind facts so future replay can tell the model prior file effects were reverted: target turn/range, relative paths, operation statuses/counts. Never include bytes, diffs, blob hashes for denied paths, raw absolute paths, or secret-looking names.
7. **Durability:** all ledger/blob writes use `persistence::atomic_write*`. If helper can return `AtomicWriteCommittedButUndurable`, surface a sanitized warning in debug/log path only; do not claim fsync-level durability.
8. **Docs:** PRD/RFC/ADR are skipped for this planning artifact because user requested one implementation plan from existing issue context. Implementation must update provider-visible help, README/feature docs, and command help when shipping behavior.

## Phase 1 — Paths and checkpoint storage foundations

### Task 1.1 — Add checkpoint storage path
- **What:** Add checkpoint directory derivation and creation alongside existing config/session paths.
- **Where:** `src/config/paths.rs::McPaths`, path constructor(s), tests near existing path tests.
- **Why:** Rewind needs a stable per-MC_HOME storage root without mixing blobs into sessions or config.
- **Acceptance criteria:** `McPaths` exposes `checkpoints_dir` or equivalent; default is under configured `MC_HOME`; directory creation path is explicit and idempotent.
- **Guardrails:** Do not widen root/cwd access. Do not place checkpoints in project worktree. Do not store secrets in config.
- **Verification:** `cargo test config::paths` and focused test for MC_HOME-derived checkpoint path.

### Task 1.2 — Create checkpoints module and schema
- **What:** Add checkpoint storage module with content-addressed blobs and JSONL ledger.
- **Where:** New `src/checkpoints.rs` or `src/sessions/checkpoints.rs`; wire module from `src/lib.rs`/crate root only as crate-private.
- **Why:** Centralizes snapshot format, hashing, malformed handling, and path safety for `/changes` and `/rewind`.
- **Acceptance criteria:** Module defines typed `FileSnapshotEvent`, `SnapshotBlobRef`, `SnapshotLedgerRecord`, and status enums; ledger is append-only JSONL; blobs stored by SHA-256; missing/malformed ledger records are skipped with sanitized diagnostics.
- **Guardrails:** No public API unless tests prove need. No provider-visible bytes. No raw absolute paths in provider context.
- **Verification:** `cargo test checkpoints::tests::blob_store_round_trips_by_hash`; `cargo test checkpoints::tests::ledger_skips_malformed_lines`.

### Task 1.3 — Implement durable blob/ledger writes
- **What:** Reuse `persistence::atomic_write*` for blobs and ledger segment writes; add helper for append-safe ledger update if needed.
- **Where:** `src/persistence.rs` helpers if missing; checkpoint module write path.
- **Why:** Snapshot metadata must survive process interruption as well as existing session writes.
- **Acceptance criteria:** Blob write is content-addressed and idempotent; ledger append cannot leave partially parsed valid record; committed-but-undurable result is surfaced internally.
- **Guardrails:** Do not hand-roll temp-file rename logic outside persistence unless helper is insufficient and tests cover it. Do not use async.
- **Verification:** `cargo test checkpoints::tests::blob_write_is_idempotent`; `cargo test checkpoints::tests::ledger_append_recovers_after_truncated_line`.

## Phase 2 — Secret/path exclusions and snapshot capture

### Task 2.1 — Add shared snapshot exclusion and size policy
- **What:** Implement `classify_snapshot_eligibility(...) -> SnapshotEligibility` using `McPaths`, tool root/cwd guard result, filename/path denylist, and max snapshot byte size.
- **Where:** checkpoint module; called from `src/tools/fs.rs` before reading or storing bytes.
- **Why:** Prevent credential capture, path escape, and unbounded blob growth while still making `/changes` explain non-rewindable file-tool attempts.
- **Acceptance criteria:** Excludes `auth.json`, settings/auth paths, checkpoint/session dirs, `.env*`, private keys, `.git`, oversized files, and any path not allowed by existing file-tool guard; records sanitized `Excluded`/`Oversized` ledger entry without bytes when a file-tool mutation is skipped for checkpointing.
- **Guardrails:** Deny before reading secret content. Never log excluded file contents. Keep denylist and max-size policy one source of truth.
- **Verification:** `cargo test checkpoints::tests::snapshot_excludes_auth_and_secret_paths`; `cargo test checkpoints::tests::snapshot_rejects_path_escape`; `cargo test checkpoints::tests::snapshot_records_oversized_as_non_rewindable`.

### Task 2.2 — Capture snapshots in `write_file`
- **What:** Capture pre-image metadata/content before mutation and post-image hash after successful mutation.
- **Where:** `src/tools/fs.rs::write_file` lines ~332-360; `ToolRuntime` state if storage/turn context needed.
- **Why:** `/rewind` needs pre-image for overwritten files and created-file status for new files.
- **Acceptance criteria:** For existing eligible file, ledger records pre hash/blob and post hash; for newly created eligible file, ledger records `pre=None`, `post=hash`; failed writes emit no snapshot event.
- **Guardrails:** Do not snapshot denied paths. Do not capture bash writes. Do not widen file-tool path guards.
- **Verification:** `cargo test tools::fs::tests::write_file_records_snapshot_for_existing_file`; `cargo test tools::fs::tests::write_file_records_created_file_snapshot`; `cargo test tools::fs::tests::write_file_does_not_snapshot_auth_json`.

### Task 2.3 — Capture snapshots in `edit`
- **What:** Use already-loaded original content as pre-image; record post-image after successful edit.
- **Where:** `src/tools/fs.rs::edit` lines ~362-500.
- **Why:** Edit has clean capture point and must be rewindable without extra reads.
- **Acceptance criteria:** Successful edit records pre/post hashes and blobs; no-op or failed edit has deterministic snapshot behavior documented in tests; multi-edit same file emits one file snapshot per tool call.
- **Guardrails:** Do not duplicate large reads when original content is already in memory. Do not snapshot denied paths.
- **Verification:** `cargo test tools::fs::tests::edit_records_pre_and_post_snapshot`; `cargo test tools::fs::tests::failed_edit_does_not_record_snapshot`.

## Phase 3 — Turn indexing and `/changes` read model

### Task 3.1 — Persist stable turn association
- **What:** Ensure each snapshot record includes session id and user-turn ordinal.
- **Where:** agent/tool runtime boundary (`src/agent/`, `src/tools/runtime.rs`), checkpoint module schema.
- **Why:** `/rewind 3..5` must map to tool mutations caused by those user turns.
- **Acceptance criteria:** Snapshot ledger records deterministic turn ordinal; ordinal matches displayed `/changes` grouping; existing sessions without snapshot records simply show no rewindable changes.
- **Guardrails:** Do not change provider payload semantics. Do not expose internal tool IDs to user unless useful and non-secret.
- **Verification:** `cargo test checkpoints::tests::snapshots_group_by_user_turn_ordinal`.

### Task 3.2 — Build read-only `/changes` planner input
- **What:** Add query that reads ledger for current session, groups file-mutating turns, and presents sanitized path/status summaries.
- **Where:** checkpoint module; shell/TUI command helpers.
- **Why:** Users need discoverability before rewind; dry-run uses same data.
- **Acceptance criteria:** `/changes` reports turn ordinal, command/tool source (`write_file`/`edit`), relative path, created/modified/deleted classification, and latest post hash for rewindable entries; malformed/missing blobs, denied paths, oversized files, and bash side effects show sanitized `unavailable`/`non-rewindable` reasons but do not abort listing.
- **Guardrails:** No bytes, no secrets, no raw JSONL, no provider payload. Keep read-only.
- **Verification:** `cargo test checkpoints::tests::changes_lists_rewindable_turns_without_bytes`; `cargo test checkpoints::tests::changes_marks_missing_blob_unavailable`.

## Phase 4 — Rewind planner

### Task 4.1 — Parse rewind target and compute candidate events
- **What:** Implement parser for `/rewind`, `/rewind <turn>`, `/rewind --to <turn>`, plus optional `--dry-run`. Treat target as restore from current latest rewindable turn back through selected turn; do not support arbitrary historical cherry-pick subsets in v1.
- **Where:** shared command helper near checkpoint module or `src/commands/rewind.rs` if command modules exist.
- **Why:** Issue #236 expects latest-back-through-target semantics and no-arg picker UX, not arbitrary middle-range rollback.
- **Acceptance criteria:** No-arg returns `NeedsSelection`; `<turn>` and `--to <turn>` accept positive turn; optional `--dry-run` is order-tolerant; rejects zero, negatives, arbitrary `start..end`, extra tokens, and missing target in non-interactive print mode; invalid parse mutates nothing.
- **Guardrails:** Do not partially parse. Do not submit invalid slash command to provider. Do not implement cherry-pick range rollback unless issue scope changes.
- **Verification:** `cargo test commands::rewind::tests::parse_rewind_target_matrix`.

### Task 4.2 — Merge same-file edits and produce restore plan
- **What:** For selected target, collect snapshots from latest rewindable turn down through target turn, then collapse multiple snapshots per path into one restore operation using earliest pre-image and latest current expected hash.
- **Where:** checkpoint planner types in checkpoint module.
- **Why:** Restoring back through a turn should return each file to state before first selected mutation, not bounce through intermediate states.
- **Acceptance criteria:** Emits operations: `Restore`, `DeleteCreated`, `ResurrectDeleted`, `SkipConflict`, `SkipUnavailable`; same-file multiple edits merge deterministically; operations sorted stable by path; arbitrary middle-only ranges are rejected before planning.
- **Guardrails:** Do not overwrite when current file hash differs from expected post hash. Do not read denied paths during planning.
- **Verification:** `cargo test checkpoints::tests::planner_merges_same_file_edits`; `cargo test checkpoints::tests::planner_emits_skip_conflict_on_hash_mismatch`; `cargo test checkpoints::tests::planner_emits_delete_created_and_resurrect_deleted`.

### Task 4.3 — Handle missing/malformed storage
- **What:** Make planner tolerant of missing ledger, missing blobs, malformed lines, and deleted worktree files.
- **Where:** checkpoint module planner.
- **Why:** Rewind must be safe and explain skipped work rather than panic or clobber.
- **Acceptance criteria:** Missing ledger returns empty changes; missing pre blob yields `SkipUnavailable`; missing current file can be `ResurrectDeleted` when pre blob exists or `SkipConflict` when unsafe.
- **Guardrails:** No panic on corrupted checkpoint storage. No best-effort overwrite without hash proof.
- **Verification:** `cargo test checkpoints::tests::planner_tolerates_missing_ledger_and_blobs`.

## Phase 5 — Rewind executor and session event

### Task 5.1 — Execute restore operations safely
- **What:** Apply restore plan with immediate pre-mutation hash recheck, file locks/path guards, atomic writes, and trash-based safe delete.
- **Where:** checkpoint module executor; reuse `src/tools/fs.rs` safety/path helpers or extract crate-private helper without widening surface.
- **Why:** Planner can go stale; executor must prevent clobber and path escape at last moment.
- **Acceptance criteria:** `Restore` and `ResurrectDeleted` write via atomic helper; `DeleteCreated` moves current file to trash only when hash matches expected post hash; any mismatch becomes `SkipConflict`; denied/out-of-root path becomes skip.
- **Guardrails:** Never permanent-delete user files for rewind. Never bypass existing cwd/root checks. Never write blobs directly to paths without atomic helper.
- **Verification:** `cargo test checkpoints::tests::executor_rechecks_hash_before_restore`; `cargo test checkpoints::tests::executor_uses_trash_for_delete_created`; `cargo test checkpoints::tests::executor_skips_denied_path`.

### Task 5.2 — Record sanitized rewind session event
- **What:** Add session event kind for rewind result: target range, paths, operation statuses, counts, no file bytes.
- **Where:** `src/sessions/event.rs`, session append path, checkpoint executor caller.
- **Why:** Rewind actions must be auditable and replay-safe without leaking content.
- **Acceptance criteria:** Event serializes/deserializes; contains session id/turn range/status counts/path list only; no blob hashes unless deemed non-secret and useful; no bytes.
- **Guardrails:** Do not put file contents, diffs, provider payloads, or secret paths in JSONL. Redact denied paths as excluded.
- **Verification:** `cargo test sessions::event::tests::rewind_event_round_trips_without_bytes`.

### Task 5.3 — Replay handling
- **What:** Teach replay to include sanitized rewind facts as local context so future provider turns know prior file effects were reverted, without replaying rewind as a user/assistant message.
- **Where:** `src/context/replay.rs` lines ~190-246.
- **Why:** Provider must not reason from stale file effects after rewind, but replay must stay secret-safe.
- **Acceptance criteria:** Replay tolerates rewind events from sessions; provider-visible reconstructed context includes only target turn/range, relative paths, statuses/counts, and no bytes/diffs; old sessions without rewind events replay unchanged.
- **Guardrails:** Do not inject file contents, blob hashes for denied paths, raw absolute paths, or secret-looking paths. Do not alter prior user/assistant transcript ordering.
- **Verification:** `cargo test context::replay::tests::rewind_events_add_sanitized_context_only`.

## Phase 6 — Slash commands, help, and classic shell

### Task 6.1 — Register `/changes` and `/rewind`
- **What:** Add `BuiltInCommand::Changes` and `BuiltInCommand::Rewind` with names/descriptions.
- **Where:** `src/commands/mod.rs::BuiltInCommand`, `ALL`, `name()`, `description()`, registry tests.
- **Why:** Commands must appear in common registry/help/autocomplete.
- **Acceptance criteria:** Registry contains both commands; deterministic ordering maintained; descriptions mention local filesystem rewind.
- **Guardrails:** No aliases. Do not add new binary target.
- **Verification:** `cargo test commands::tests::command_registry_registers_mvp_builtins`.

### Task 6.2 — Wire classic shell dispatcher
- **What:** Handle `/changes`, no-arg `/rewind` picker, `/rewind --dry-run --to <turn>`, and `/rewind --to <turn>` locally.
- **Where:** `src/shell/mod.rs` lines ~287-380 and shell command tests.
- **Why:** Classic CLI users need same functionality without TUI and must confirm before filesystem mutation.
- **Acceptance criteria:** `/changes` prints sanitized read-only summary; no-arg `/rewind` prints numbered file-mutating turns, prompts for target, previews plan, then requires `y/N`; targeted interactive `/rewind` previews plan and requires `y/N`; dry-run prints plan only; non-interactive/print mode requires explicit target and never prompts; invalid args print usage and mutate nothing.
- **Guardrails:** Do not route commands to provider. Do not require provider auth. Do not print file bytes or secret paths. Default confirmation is No.
- **Verification:** `cargo test shell::tests::changes_command_lists_snapshots`; `cargo test shell::tests::rewind_command_requires_confirmation`; `cargo test shell::tests::rewind_dry_run_never_mutates`; `cargo test shell::tests::rewind_invalid_args_noop`.

### Task 6.3 — Update help/autocomplete/provider-visible docs
- **What:** Add command help text everywhere slash commands are listed.
- **Where:** `README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/sessions-context-cache.md`, TUI help/keybindings/autocomplete sources, any prompt/help templates that list commands.
- **Why:** New commands alter user-visible surface and provider-visible help.
- **Acceptance criteria:** Help lists `/changes` and `/rewind [--to <turn>] [--dry-run]`; docs say no-arg `/rewind` opens picker/confirmation, bash side effects are non-rewindable, oversized/excluded files are reported as non-rewindable, and secret files are excluded.
- **Guardrails:** Do not promise whole-worktree rollback. Do not imply bash/tool side effects beyond write/edit are covered. No secret examples.
- **Verification:** `rg '/rewind|/changes|non-rewindable' README.md docs src prompts` plus command help tests if present.

## Phase 7 — Mission Control command and modal

### Task 7.1 — Add TUI command parsing
- **What:** Extend TUI submit command enum/parser for `/changes`, no-arg `/rewind`, `/rewind <turn>`, `/rewind --to <turn>`, and dry-run.
- **Where:** `src/tui/input/submit_command.rs` lines ~10-28, ~71-95.
- **Why:** TUI must not submit rewind commands to provider.
- **Acceptance criteria:** Parser recognizes commands and args; no-arg `/rewind` opens selection modal; targeted `/rewind` opens preview/confirmation modal; requires idle for executing `/rewind`; `/changes` can run read-only while idle only unless app policy allows otherwise.
- **Guardrails:** Do not execute rewind while provider/tool run active. Do not alter prompt text for invalid commands.
- **Verification:** `cargo test tui::input::submit_command::tests::parses_changes_and_rewind`.

### Task 7.2 — Add rewind modal state/render/input
- **What:** Add modal to preview rewind plan, show operation statuses, accept confirm/cancel, and support scroll/mouse.
- **Where:** state modules under `src/tui/state*`, render under `src/tui/render/modals/` modeled on `sessions.rs`, input/mouse handlers, `src/tui/controller/app/modals.rs` open pattern.
- **Why:** Destructive restore needs explicit confirmation in Mission Control and readable status display.
- **Acceptance criteria:** No-arg `/rewind` opens picker modal listing file-mutating turns; selecting target opens preview modal; targeted `/rewind <turn>`/`--to <turn>` opens preview modal; Enter/confirm executes; Esc/cancel no-ops; dry-run opens or prints preview without execution; mouse wheel scrolls modal only.
- **Guardrails:** Do not persist modal state into sessions. Do not show file bytes/diffs. Do not block render loop with long scans beyond existing synchronous local command pattern.
- **Verification:** `cargo test tui::rewind_modal::tests::opens_with_plan`; `cargo test tui::rewind_modal::tests::confirm_executes_and_cancel_noops`; `cargo test tui::rewind_modal::tests::mouse_scroll_does_not_fall_through`.

### Task 7.3 — Add `/changes` TUI presentation
- **What:** Render changes summary in status area or a read-only modal/list.
- **Where:** TUI controller command handler, modal/state/render if needed.
- **Why:** Users need browseable rewind candidates before selecting range.
- **Acceptance criteria:** `/changes` shows grouped turn/path summary; empty state says no rewindable file changes; unavailable/conflict statuses are clear.
- **Guardrails:** No bytes/diffs/secrets. Do not switch sessions or mutate checkpoint state.
- **Verification:** `cargo test tui::changes::tests::shows_empty_and_grouped_changes`.

## Phase 8 — Storage lifecycle and pruning

### Task 8.1 — Prune checkpoints with sessions
- **What:** When session pruning removes a session JSONL, also remove corresponding checkpoint ledger/blobs if unreferenced.
- **Where:** `src/sessions/prune.rs::SessionManager::prune_sessions_with`; checkpoint module prune helper.
- **Why:** Prevent unbounded checkpoint storage and orphaned secret-risk blobs.
- **Acceptance criteria:** Pruning a session removes that session ledger and unreferenced blobs; active session checkpoints are untouched; failure reports sanitized.
- **Guardrails:** Do not delete blobs still referenced by other session ledgers. Do not recurse outside checkpoint root. Use direct removal only under checkpoint root.
- **Verification:** `cargo test sessions::prune::tests::prune_sessions_removes_checkpoints`; `cargo test checkpoints::tests::prune_keeps_shared_blob_referenced_by_other_session`.

### Task 8.2 — Startup/read tolerance for old sessions
- **What:** Ensure existing sessions without checkpoint dirs/ledgers work unchanged.
- **Where:** checkpoint module query paths; `/changes` and `/rewind` handlers.
- **Why:** Feature must be additive for older installs.
- **Acceptance criteria:** Missing checkpoint root returns empty changes and no rewind candidates; no startup migration required.
- **Guardrails:** Do not rewrite old session files. Do not require one-time migration.
- **Verification:** `cargo test checkpoints::tests::missing_checkpoint_root_is_empty_state`.

## Phase 9 — Final verification and release workflow handoff

### Task 9.1 — Focused verification by phase
- **What:** Run narrow tests after each phase before moving on.
- **Where:** Changed modules listed above.
- **Why:** Keep implementation incremental and bisectable.
- **Acceptance criteria:** Each phase has passing focused tests before next phase begins.
- **Guardrails:** Do not defer all testing to end. Remove unused imports/exports after each phase.
- **Verification:** Run relevant commands named in each phase.

### Task 9.2 — Broad repository checks
- **What:** Run full formatting, type, test, lint, and help checks after implementation.
- **Where:** repository root.
- **Why:** Slash commands, TUI, sessions, and tools cross multiple surfaces.
- **Acceptance criteria:** All checks pass or documented external blocker exists.
- **Guardrails:** Use `cargo test --quiet` for full suite per repo note. Do not ignore dead code.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`
  - `cargo run --bin magi-code -- --help`

### Task 9.3 — Manual smoke in isolated workspace
- **What:** Use throwaway `MC_HOME` and temp git worktree/files to exercise write/edit, `/changes`, dry-run, execute rewind, conflict skip, TUI modal cancel/confirm.
- **Where:** local shell and Mission Control.
- **Why:** Restore semantics depend on real filesystem state and trash behavior.
- **Acceptance criteria:** Rewind restores only expected files; conflicts skip; created files go to trash; denied files never checkpoint; bash-created file not listed.
- **Guardrails:** Never test against real secrets or user home files. Do not include file bytes in PR body.
- **Verification:** PR body includes sanitized command summary and check outputs.

## Acceptance Mapping to Issue #236

- First-class `/rewind` latest-back-through-target rollback: Phases 4, 5, 6, 7.
- No-arg `/rewind` picker plus confirmation: Phases 4, 6, 7.
- `/changes` command: Phases 3, 6, 7.
- Per-session file snapshots: Phases 1, 2, 3.
- Hash-gated conflict protection: Phases 4 and 5.
- Capture in `write_file` and `edit`: Phase 2.
- Bash side effects documented non-rewindable: Phases 3 and 6.
- Secret/path denylist: Phase 2.
- Session rewind event and replay handling: Phase 5.
- Mission Control modal: Phase 7.
- Storage lifecycle pruning: Phase 8.
- Incremental verification: Phase 9 plus per-phase commands.

## Risk Containment

- **Secret snapshots:** `AGENTS.md` forbids logging/fixture/snapshot of credentials. Denylist runs before any content read; tests include auth/secret fixtures with fake marker strings and assert no snapshot blob/ledger stores them.
- **Path escape:** Reuse file-tool cwd/root validation; checkpoint planner/executor rechecks paths and never accepts ledger paths as authority.
- **Clobber risk:** Planner and executor both hash-check current file against expected post hash. Any mismatch becomes `SkipConflict`.
- **Durability ambiguity:** Use existing persistence helpers and surface committed-but-undurable only as sanitized diagnostic; do not promise fsync durability.
- **Turn identity drift:** User-turn ordinal is persisted in snapshot record at capture time; `/changes` and `/rewind` use stored ordinal, not reconstructed provider text.
- **TUI persistence boundary:** Modal state stays display-only; session JSONL gets sanitized rewind event only.
- **Runtime architecture:** Keep blocking/synchronous. No async runtime, background scanner, or new Cargo binary.
- **Dead code:** Remove unused helpers/imports after each phase; broad clippy check gates completion.

## Recommended Implementation Sequence

1. Phase 1: checkpoint path/module/schema.
2. Phase 2: denylist and write/edit capture.
3. Phase 3: turn grouping and `/changes` read model.
4. Phase 4: pure planner.
5. Phase 5: executor/session event/replay.
6. Phase 6: shell/registry/help.
7. Phase 7: Mission Control modal.
8. Phase 8: pruning lifecycle.
9. Phase 9: full verification and PR handoff.

## Documentation / Governance

- **PRD:** skipped for this artifact; issue #236 supplies scope and user explicitly requested executable implementation plan only.
- **RFC:** skipped; plan chooses direct implementation within existing slash-command/session/tool architecture.
- **ADR:** skipped unless implementation changes runtime architecture, persistence format beyond additive checkpoint files, config schema semantics, or deletion policy away from trash for user files.
- **Required shipping docs:** `README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/sessions-context-cache.md`, TUI/help/autocomplete command docs, and changelog if repository release workflow expects it.
