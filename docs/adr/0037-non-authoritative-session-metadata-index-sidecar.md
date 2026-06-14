# ADR-0037: Non-Authoritative Session Metadata Index Sidecar

- **Status:** Accepted
- **Date:** 2026-06-14
- **Decision Maker:** Magi Metal
- **Related:** [Issue #107](https://github.com/magimetal/magi-code/issues/107); [ADR-0022](0022-session-title-metadata-and-generation-boundary.md); [ADR-0023](0023-use-full-structured-conversation-replay-for-session-continuity.md); [ADR-0030](0030-session-compaction-checkpoints.md); [`src/sessions/mod.rs`](../../src/sessions/mod.rs); [`src/tui/sessions/commands.rs`](../../src/tui/sessions/commands.rs); [`src/cli/mod.rs`](../../src/cli/mod.rs); [`src/persistence.rs`](../../src/persistence.rs)
- **Supersedes:** None

## Context

Issue #107 targets slow session listing, continuation, pruning, and append persistence paths. Current session discovery walks JSONL files under the sessions root. Some paths derive activity by streaming each session file to find the latest valid event timestamp. Mission Control session rows already avoid eager preview loading, but title lookup and accurate activity ordering can still require JSONL scans as session count or file size grows.

Session JSONL files are also more than cache data. ADR-0022 stores friendly titles as append-only session metadata events. ADR-0023 makes append-only JSONL the source for structured conversation continuity. ADR-0030 adds compaction checkpoints as append-only barrier events. Any optimization must keep those events authoritative and preserve durable append, redaction, tolerant read, and file-lock semantics.

The architectural question is whether session discovery should keep deriving metadata directly from every JSONL file, replace JSONL-derived lookup with another authoritative store, or add a rebuildable sidecar used only for fast discovery.

## Decision Drivers

- Reduce cold session-list, `--continue`, session picker, and pruning cost without changing conversation replay semantics.
- Preserve append-only JSONL as the authoritative session history and audit log.
- Keep title, compaction, and replay decisions from ADR-0022, ADR-0023, and ADR-0030 intact.
- Avoid introducing a database or migration requirement for local CLI session state.
- Make stale or corrupt optimization data recoverable by rescanning JSONL.
- Keep credential redaction and durable write ordering explicit.
- Preserve safe behavior across multiple `magi-code` processes.

## Options Considered

### Option A: Continue deriving all session metadata by scanning JSONL

- Pros: One authoritative format; simplest correctness model; no cache invalidation.
- Cons: Listing, continuation, and pruning remain proportional to total session-file bytes, so large histories make common startup/TUI flows slow.

### Option B: Make a new metadata store authoritative for session discovery and continuation

- Pros: Fast lookup; clear typed metadata model; fewer JSONL reads in hot paths.
- Cons: Splits source of truth, creates migration/recovery risk, and can make `--continue` or pruning wrong if metadata diverges from JSONL.

### Option C: Add a rebuildable non-authoritative session metadata index sidecar

- Pros: Fast common path for listing, `--continue`, picker rows, and pruning while JSONL remains authoritative; corrupt or stale index entries can be ignored and rebuilt; no required migration.
- Cons: Implementation must keep sidecar updates ordered after successful appends and must handle stale/missing entries.

### Option D: Move sessions into SQLite or another embedded database

- Pros: Strong query/index semantics and transaction support.
- Cons: Adds dependency and migration surface, changes the local persistence model too much for issue #107, and complicates append-only JSONL audit behavior.

## Decision

Chosen: **Add a rebuildable non-authoritative session metadata index sidecar**.

`magi-code` may maintain a session metadata/index sidecar under the sessions root to accelerate session discovery paths. The sidecar is an optimization, not authority. Append-only session JSONL remains the source of truth for conversation replay, titles, compaction checkpoints, diagnostics, audit, and recovery.

The sidecar may contain only derived, non-secret metadata needed for discovery and display, such as session id, JSONL path or filename, latest valid event timestamp, file size or modified time used for staleness checks, latest sanitized title, and bounded display metadata required by session picker rows. It must not contain credentials, bearer headers, OAuth tokens, API keys, auth codes, account ids, raw provider request/response bodies, or unbounded transcript content.

Session append order is fixed: validate and redact the event, append the JSONL line durably under the existing process-local and cross-process locks, then update the sidecar through atomic write semantics. A sidecar update failure must not roll back or rewrite an already durable JSONL append. Callers may surface a sanitized warning and leave the sidecar stale; later list/continue/prune paths must be able to detect stale/missing/corrupt sidecar data and rebuild or fall back to JSONL scanning.

Session picker rows, `--continue`, and pruning may use the sidecar for fast ordering and candidate selection only after validating that referenced session ids and JSONL paths are safe and still exist. If sidecar metadata disagrees with JSONL, JSONL wins. Provider replay must never consume the sidecar; it continues to read durable session events and checkpoint semantics from JSONL.

No migration is required. Existing session files remain valid. First run after upgrade can lazily build sidecar metadata by scanning existing JSONL files, then subsequent appends keep it fresh best-effort.

## Consequences

- **Positive:** Common session discovery flows avoid full JSONL scans for every session in the steady state.
- **Positive:** `--continue`, pruning, and Mission Control session picker can share one derived metadata path instead of each re-reading different portions of session files.
- **Positive:** Corrupt or stale sidecar state is recoverable because JSONL remains authoritative.
- **Positive:** Existing title, replay, compaction, redaction, and append-only guarantees remain intact.
- **Negative:** Persistence code gains cache invalidation and stale-entry handling complexity.
- **Negative:** Some append paths may do extra sidecar work after durable JSONL append.
- **Follow-on constraints:** Do not make the sidecar a provider replay input, a credential store, or the only record of session metadata.
- **Follow-on constraints:** Do not delete or prune sessions solely because a sidecar entry says so; verify the JSONL session path/id before deletion.

## Implementation Impact

- **Session persistence (`src/sessions/mod.rs`):** Add typed sidecar/index metadata helpers and rebuild/fallback logic. Keep `Session::append` JSONL durability, redaction, id validation, process-local append lock, and `CrossProcessFileLock` behavior intact. Update sidecar only after successful JSONL append.
- **Durable writes (`src/persistence.rs`):** Reuse `atomic_write` / `atomic_write_with_permissions` for sidecar replacement and existing lock behavior for read-modify-write updates. Do not introduce partial sidecar writes.
- **CLI continuation (`src/cli/mod.rs`):** Allow `--continue` to use indexed latest activity when available, with JSONL fallback/rebuild if the sidecar is absent, stale, corrupt, or points at a missing session.
- **Mission Control sessions (`src/tui/sessions/commands.rs`):** Use indexed metadata for picker row ordering and labels. Keep previews bounded/lazy unless explicitly added to the sanitized sidecar schema.
- **Pruning (`src/sessions/mod.rs`, `src/tui/sessions/commands.rs`):** Use indexed activity for candidate selection only after validating session ids and paths. Skip active session by durable id and delete only verified JSONL files.
- **Migration/ops:** Existing sessions continue to work without sidecar files. Missing sidecar data triggers lazy rebuild or JSONL fallback, not user-visible failure.

## Verification

- **Automated:** Add session-index tests proving sidecar writes happen after durable JSONL append, stale/missing/corrupt sidecar data falls back to JSONL scanning, and rebuilt metadata matches latest valid JSONL events.
- **Automated:** Add redaction/schema tests proving sidecar metadata excludes credential-like keys, tokens, raw provider bodies, and unbounded transcript text.
- **Automated:** Add `--continue` tests proving most recent session selection uses indexed latest activity when valid and JSONL fallback when sidecar data is invalid.
- **Automated:** Add pruning tests proving deletion candidates are validated against existing safe session paths and active session id is skipped even when sidecar metadata is stale.
- **Automated:** Add Mission Control session picker tests proving indexed titles/activity order hydrate rows without eager full-file preview scans.
- **Manual:** In an isolated `MC_HOME`, create multiple sessions, corrupt/delete the sidecar, run `magi-code --continue`, open Mission Control session picker, run `/prune-sessions`, and confirm behavior remains correct with sanitized warnings only where expected.

## Notes

This ADR does not require SQLite, background indexing daemons, cross-session search, transcript export, or changing JSONL event schemas. Future work that makes an index authoritative, adds query/search semantics, or stores richer transcript-derived content needs a separate decision.

## Status History

- 2026-06-14: Accepted
