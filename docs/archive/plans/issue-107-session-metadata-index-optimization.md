# Issue 107 Plan: Optimize session metadata paths

## Status update — 2026-06-14

Implemented and execution re-review passed. Session metadata sidecars now provide rebuildable, non-authoritative discovery data for listing, `--continue`, picker labels, and pruning while JSONL remains authoritative for replay and audit. ADR-0037 and the changelog record the persistence decision and user-visible performance behavior.

## Objective

Fix GitHub issue #107: optimize session listing, `--continue`, pruning, and append persistence without changing authoritative JSONL replay semantics.

## Issue evidence

Observed via `gh issue view 107 --json number,title,body,labels,state,author,comments,url --comments`:

- Title: `Optimize session listing, continuation, pruning, and append persistence`
- State: `OPEN`
- Labels: none
- URL: https://github.com/magimetal/magi-code/issues/107
- Scope: `src/sessions/**`, `src/persistence.rs`, session JSONL read/write paths.
- Acceptance: session picker avoids full JSONL title scan; `--continue` avoids full per-session parse unless replay is required; pruning uses metadata path where possible; append still redacts secrets and preserves crash-safe writes; no JSONL format corruption.

## Observed current code

- `src/tui/sessions/commands.rs::session_picker_rows` uses `SessionManager::list_metadata_activity()` for ordering, then `session_title_label()` calls `latest_session_title()`, which scans JSONL through `session_title_metadata()`.
- `src/sessions/mod.rs::SessionManager::most_recent()` calls `list()`, and `list()` computes activity through `session_activity_time()`, which streams each JSONL file.
- `src/sessions/mod.rs::prune_candidates()` also calls `session_activity_time()` per session.
- `src/sessions/mod.rs::Session::append()` clones the event, redacts payload, serializes, writes, flushes, and `sync_data()`s under per-path and cross-process locks.
- `src/context/mod.rs::build_conversation_replay()` still requires full bounded JSONL replay for provider continuity; issue #107 must not make provider replay read derived metadata.

## Documentation decisions

- PRD: skipped. This is performance/internal persistence optimization for existing session behavior, no new user-facing scope.
- RFC: skipped. ADR-0037 records selected approach; no open proposal gate needed.
- ADR: created by `TARS-Document-Authoring` because sidecar/index changes persistence model.
  - `docs/adr/0037-non-authoritative-session-metadata-index-sidecar.md`
  - `docs/adr/README.md`

## Implementation plan

### Task 1 — Add non-authoritative session metadata sidecar

- What: Add typed metadata sidecar helpers for session discovery.
- Where:
  - `src/sessions/mod.rs`
  - New crate-private structs/functions near `SessionManager`/`Session`: `SessionMetadataRecord`, `metadata_path_for_valid_id`, `read_session_metadata`, `rebuild_session_metadata_from_jsonl`, `write_session_metadata`, `session_metadata_for_listing`.
  - Sidecar filename: `<session-id>.metadata.json`, so existing `session_from_entry()` keeps accepting only authoritative `<session-id>.jsonl` files.
- Why: Session picker, continuation, and pruning need title/activity metadata without replaying every JSONL file.
- Acceptance criteria:
  - Metadata stores only non-secret derived fields: schema version, session id, latest activity timestamp, latest sanitized title, user input count if needed, JSONL len/modified marker.
  - Missing, stale, or corrupt sidecar falls back to JSONL scan and rebuilds best-effort.
  - JSONL remains authoritative; provider replay continues through `src/context/mod.rs` only.
- Guardrails:
  - Do not store raw prompt text, assistant text, tool output, provider bodies, credentials, auth codes, bearer headers, account ids, or API keys in sidecar.
  - Do not change JSONL event schema.
  - Do not add SQLite or external dependency.
- Verification:
  - `cargo test sessions -- --quiet`
  - Add focused tests for missing/stale/corrupt sidecar fallback and rebuild.
  - Add schema/redaction tests proving sidecar never stores raw user prompt text, assistant/tool output, provider request/response bodies, credential-like keys, API keys, OAuth/auth tokens, auth codes, bearer headers, or account ids.

### Task 2 — Update append path without weakening durability

- What: Update metadata after successful durable JSONL append and reduce event clone/redaction duplication where current API allows.
- Where:
  - `src/sessions/mod.rs::Session::append`
  - `record_session_event`, `try_record_session_event`
  - `append_event_line_durably`, `redact_json_value`
- Why: Keeps sidecar fresh for fast paths and addresses issue evidence about append cloning/redaction overhead.
- Acceptance criteria:
  - JSONL line is validated, redacted, serialized, written, flushed, and synced before sidecar write.
  - Sidecar write uses `persistence::atomic_write` or equivalent atomic helper.
  - Sidecar write failure never corrupts JSONL and does not roll back durable append.
  - Internal owned-event append path avoids unnecessary clone for hot call sites while preserving public `Session::append(&SessionEvent)` compatibility.
- Guardrails:
  - Do not remove `CrossProcessFileLock` or per-path append lock.
  - Keep sidecar update inside the same append critical section as JSONL append: after JSONL validation/redaction/write/flush/sync, before process-local append lock and `CrossProcessFileLock` guards are dropped. If implementation rebuilds sidecar from JSONL instead of incremental update, hold an equivalent lock while replacing sidecar.
  - Do not skip redaction before JSONL serialization.
  - Do not make sidecar failure report that required JSONL append failed when JSONL succeeded.
- Verification:
  - Existing append tests still pass.
  - Add test proving sidecar update happens only after valid append and resulting JSONL remains parseable after concurrent appends.
  - Add concurrent append test asserting latest metadata is not lost when multiple events append to one session.

### Task 3 — Route listing, picker labels, `--continue`, and pruning through metadata-first API

- What: Replace full-scan discovery paths with metadata-first helpers.
- Where:
  - `src/sessions/mod.rs::SessionManager::list`, `list_metadata_activity`, `most_recent`, `prune_candidates`
  - `src/tui/sessions/commands.rs::session_picker_rows`, `session_title_label`, `execute_switch_session_command`, `execute_prune_sessions_command`
  - `src/cli/mod.rs` `--continue` branch via `SessionManager::most_recent()`
- Why: Directly satisfies issue acceptance for picker, continuation, and pruning.
- Acceptance criteria:
  - Session picker labels use indexed sanitized title when metadata is valid; no full JSONL title scan for steady-state rows.
  - `--continue` selects most recent session from indexed activity when valid; it parses full session only when actual provider replay starts.
  - Pruning selects candidates by indexed activity where possible, validates safe session id/path before deletion, and skips active session by id.
  - Deleting a session ignores or removes stale `<session-id>.metadata.json`; a sidecar pointing to missing JSONL must never keep a deleted session visible.
  - Fallback behavior remains correct for old sessions with no sidecar.
- Guardrails:
  - Do not change `/resume <id>` existence validation.
  - Do not let stale sidecar delete missing/unsafe paths.
  - Do not preload session previews; keep `load_session_preview()` bounded and lazy.
- Verification:
  - Add/update tests in `src/sessions/mod.rs` and `src/tui/sessions/commands.rs` for indexed title/order, fallback, active skip, stale sidecar, and sidecar cleanup/ignore after deletion.
  - Add tests proving valid sidecar lets session picker labels and `SessionManager::most_recent()` succeed without full JSONL title/activity scan; use malformed or oversized JSONL to catch accidental parsing. Add separate tests proving stale/corrupt sidecar falls back to JSONL and rebuilds.
  - `cargo test sessions -- --quiet`
  - `cargo test tui::sessions -- --quiet` if module filters match; otherwise run bare relevant test names.

### Task 4 — Preserve structured replay and title-generation correctness

- What: Keep provider-visible continuity and title-generation triggers correct after metadata sidecar changes.
- Where:
  - `src/context/mod.rs::build_conversation_replay`
  - `src/sessions/titles.rs::should_start_title_generation_metadata`
  - `src/agent/mod.rs::run_print_with_tools_streaming_output_inner`
- Why: Metadata optimization must not change provider request context, title generation, or compaction checkpoint semantics.
- Acceptance criteria:
  - Provider replay never reads sidecar.
  - `session_title` event remains authoritative for latest title when rebuilding metadata.
  - First-user-input title generation still works for new sessions after owned append/metadata changes.
- Guardrails:
  - Do not store first prompt in sidecar just to avoid a scan; raw prompt text is session content, not discovery metadata.
  - Do not alter compaction checkpoint cutoff logic.
- Verification:
  - `cargo test context -- --quiet`
  - `cargo test session_title -- --quiet` or relevant bare test names if filter differs.

### Task 5 — Documentation and changelog touchpoints

- What: Document internal architecture decision and user-visible performance behavior only where repo conventions require.
- Where:
  - `docs/adr/0037-non-authoritative-session-metadata-index-sidecar.md` already created.
  - `CHANGELOG.md` if this repo expects issue-fix changelog entries before commit.
  - README only if implementation exposes new files/behavior users must know about.
- Why: Persistence-sidecar decision needs future maintainer context; users do not need new commands or settings.
- Acceptance criteria:
  - ADR remains aligned with implementation.
  - Changelog notes performance fix if commit workflow requires it.
  - No user docs claim new configuration or commands unless implementation adds them.
- Guardrails:
  - Do not document sidecar as authoritative session history.
  - Do not expose internal file format as stable public contract unless implementation intentionally does so.
- Verification:
  - `git diff --check`
  - Documentation readback.

## Verification expectations

Run after implementation:

```bash
cargo fmt --check
cargo test sessions -- --quiet
cargo test persistence -- --quiet
cargo test context -- --quiet
cargo test --quiet
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
```

Optional manual smoke with isolated `MC_HOME`:

```bash
MC_HOME=$(mktemp -d) cargo run --bin magi-code -- --print "hello"
MC_HOME=<same-dir> cargo run --bin magi-code -- --continue --print "continue"
```

Then inspect `MC_HOME/sessions` for parseable JSONL and derived sidecar files containing no raw prompt/tool/provider secret-bearing content.

## Risks / unknowns

- Inferred: single-session sidecar files are safer than one global index because append updates stay small and avoid rewriting metadata for unrelated sessions.
- Inferred: sidecar should be best-effort after append; treating sidecar failure as append failure can mislead callers after JSONL is already durable.
- Unknown: exact internal metadata helper names may shift during implementation, but sidecar filename should stay `<session-id>.metadata.json` to avoid colliding with authoritative `*.jsonl` session discovery.
- Risk: tests using synthetic event timestamps may need adjusted expectations if metadata uses append/file activity. Preserve latest valid event timestamp in sidecar to avoid semantic drift.

## PR workflow readiness

Implementation PR should include:

- Summary with `Closes #107`.
- Files changed summary for `src/sessions/mod.rs`, `src/tui/sessions/commands.rs`, `src/cli/mod.rs` if touched, docs ADR, and any tests/docs.
- Verification evidence from commands above.
- Explicit note: JSONL remains authoritative; sidecar is rebuildable optimization only.
