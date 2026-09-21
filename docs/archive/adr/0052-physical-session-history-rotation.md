# ADR-0052: Physical Session History Rotation

- **Status:** Superseded by ADR-0055
- **Date:** 2026-07-11
- **Decision Maker:** Magi Metal
- **Related:** [Issue #312](https://github.com/magimetal/magi-code/issues/312); [ADR-0023](0023-use-full-structured-conversation-replay-for-session-continuity.md); [ADR-0030](0030-session-compaction-checkpoints.md); [ADR-0037](0037-non-authoritative-session-metadata-index-sidecar.md); [Issue #107](https://github.com/magimetal/magi-code/issues/107)
- **Supersedes:** ADR-0030

## Context

ADR-0030 preserves raw pre-compaction events by appending a checkpoint to the active session JSONL. That leaves the primary file physically oversized, so bounded replay can reject a session before reaching its latest usable checkpoint. Issue #312 requires bounded replay and bounded metadata, title, listing, and recent-context reads without discarding durable history.

The persistence change affects session-file lifecycle, compaction ordering, replay input, pruning, and recovery of legacy oversized files. ADR-0037 keeps JSONL authoritative while metadata sidecars remain rebuildable; this decision preserves that boundary.

## Decision Drivers

- Keep active replay input physically bounded after successful user-triggered compaction.
- Preserve every pre-rotation JSONL event as immutable local history.
- Make replacement crash-safe under existing session locks and atomic-write rules.
- Keep archives out of normal discovery and provider replay.
- Provide bounded, redacted recovery for existing oversized files that have not been rotated.

## Options Considered

### Option A: Append checkpoints only

- Pros: No storage-layout change; preserves current append behavior.
- Cons: Primary JSONL remains oversized and can fail bounded replay before checkpoint discovery.

### Option B: Segment history with a replay manifest

- Pros: Separates active and historical data while allowing multiple segments.
- Cons: Adds manifest authority, routing, validation, and migration complexity to session replay and pruning.

### Option C: Rotate active JSONL into immutable archives

- Pros: Keeps existing active-file format, bounds replay to one primary, and preserves raw history without a new replay manifest.
- Cons: Successful compaction temporarily duplicates history and requires archive cleanup during pruning.

## Decision

Chosen: **Physical compaction with immutable history rotation**.

A successful `/compact` first generates and validates its summary from a bounded active-session snapshot. While holding existing process-local and cross-process session locks, it copies the current `<session-id>.jsonl` byte-for-byte to `.history/<validated-session-id>/<generation>.jsonl` under the sessions root, synchronizes the archive and directory, then atomically replaces the active file with one valid compaction checkpoint whose `cutoff_event_count` is zero. Future appends target that new active JSONL. Repeated compactions archive each active generation.

The active top-level `<session-id>.jsonl` is the only provider replay source. `.history/` is immutable audit history, excluded from session discovery, metadata/title/listing reads, and provider input. Archive names and paths are internal storage details, not a public API or user diagnostic contract.

If archive copy or synchronization fails, or active replacement cannot complete, the old active JSONL remains authoritative and usable. Sidecar update failure does not invalidate JSONL; sidecars remain non-authoritative and rebuildable under ADR-0037.

Existing oversized legacy JSONL is not silently rewritten, summarized, or deleted. If bounded replay cannot use it, return one capped, redacted recovery diagnostic naming only the operation and safe session-file category, preserve the file, and direct the user to start a new session plus inspect or back up durable session data.

This supersedes ADR-0030's append-only physical compaction implementation while retaining its explicit `/compact` trigger, durable summary checkpoint semantics, latest-valid-checkpoint replay boundary, raw-history preservation, and no-automatic-compaction constraint.

## Consequences

- **Positive:** Successful compaction produces bounded active replay input while retaining byte-preserved historical JSONL.
- **Positive:** Crash ordering prevents rotation failure from leaving an empty or truncated active primary.
- **Positive:** Archives remain available for local audit and future tooling without becoming provider context.
- **Negative:** Rotation temporarily requires additional disk space and adds archive lifecycle handling to pruning.
- **Negative:** Legacy oversized sessions cannot regain exact bounded replay context without user-directed recovery.
- **Follow-on constraints:** Never delete or rewrite archive history during rotation; delete validated archives only after successful primary deletion under the session lock. Do not make archives provider-visible or metadata-authoritative.

## Implementation Impact

- **sessions:** Add validated archive paths, locked copy/sync/replace rotation, archive exclusion from discovery, and prune cleanup only after primary deletion succeeds.
- **context/compaction:** Generate and validate summary before rotation; replay only active primary with checkpoint summary and post-checkpoint suffix.
- **metadata:** Keep sidecars non-authoritative; refresh after replacement on a best-effort basis and use bounded, sanitized read outcomes.
- **Migration/ops:** No migration rewrites existing files. Unrotated oversized legacy files remain durable and receive bounded recovery diagnostics. No new dependency or public archive format.

## Verification

- **Automated:** Test successful, repeated, and post-rotation compaction; byte-preserved archives; copy/replace failure recovery; lock serialization; archive exclusion; prune cleanup; bounded legacy replay and metadata/title/listing diagnostics.
- **Manual:** Inspect a rotated session in isolated session storage, restart and resume it, verify provider input uses only checkpoint summary plus active suffix, and confirm archive data is not sent to providers.

## Notes

Physical rotation refines the compaction checkpoint contract rather than changing user-triggered compaction semantics. ADR-0023 remains the full structured replay basis for sessions without a valid checkpoint. ADR-0037 remains authoritative for non-authoritative metadata sidecars.

## Status History

- 2026-07-11: Accepted; supersedes ADR-0030 for physical session-history handling required by Issue #312.
- 2026-08-09: Superseded by ADR-0055, which retains physical history rotation and replaces the manual-only constraint with default-off post-clean-turn automatic compaction.
