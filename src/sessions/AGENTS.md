<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/sessions KNOWLEDGE BASE

## OVERVIEW
JSONL session boundary: ids, durable append, tolerant/strict replay, metadata cache, pruning, compaction checkpoints, titles, and git-worktree scope.

## STRUCTURE
```text
src/sessions/
├── event.rs       # stable event model and local-only classification
├── manager.rs     # SessionManager/Session lifecycle
├── read.rs        # bounded strict/tolerant JSONL reads
├── write.rs       # redacted durable append and record helpers
├── metadata.rs    # sidecar cache/rebuild and compaction lookup
├── prune.rs       # retention parsing/deletion
├── scope.rs       # primary worktree normalization
└── titles.rs      # background title job/update
```

## WHERE TO LOOK
| Need | File | Contract |
|------|------|----------|
| Lifecycle | `manager.rs` | Safe ids, create/open/list, `{id}.jsonl` paths. |
| Append | `write.rs` | Lock, redact, append, flush/sync, rollback, metadata update. |
| Replay | `read.rs`, `event.rs` | Bounded bytes, tolerant diagnostics, local-only filtering. |
| Metadata | `metadata.rs` | Marker validation; JSONL remains source of truth. |
| Prune/title/scope | `prune.rs`, `titles.rs`, `scope.rs` | Retention, background title, linked worktree rules. |

## CONVENTIONS
- Validate ids before path access: no empty, absolute, separator, `..`, dot-extension, or invalid characters.
- New sessions need not create JSONL until first append. `Session::append_with_outcome` enters the durability path; internal `append_owned_batch` performs validation, redaction, locking, durable append/rollback, and metadata update.
- Metadata is a cache and invalidates on JSONL length/mtime/schema/id marker mismatch. Replay byte budgets use original line bytes, not reserialized values.
- Tolerant reads report line number and safe error only; never include malformed line text. Keep diagnostic caps bounded.
- Unknown event types remain replay-tolerated. Local-only events stay out of provider replay unless explicitly selected. Cancelled/failed partial assistant text remains replayable with terminal status.
- Primary worktree scope is recorded for linked worktrees. Title input/output stays bounded; title failure is best effort.

## ANTI-PATTERNS
- Do not bypass `Session::append_with_outcome`, locks, atomic/durable semantics, redaction, or id validation.
- Do not trust stale sidecars, rewrite partial JSONL, expose malformed content, or change persisted `event_type` strings without migration/tests.
- Do not let title or best-effort metadata work abort active provider/tool execution.
