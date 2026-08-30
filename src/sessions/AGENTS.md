<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/sessions KNOWLEDGE BASE

## OVERVIEW
JSONL session boundary: ids, durable append, tolerant/strict replay, metadata cache, pruning, compaction checkpoints, and git-worktree scope. Title-provider/background orchestration lives in `../session_titles.rs`; this directory owns durable recording.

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
└── store.rs       # secure session-root preparation and repair
```

## WHERE TO LOOK
| Need | File | Contract |
|------|------|----------|
| Lifecycle | `manager.rs` | Safe ids, create/open/list, `{id}.jsonl` paths. |
| Append | `write.rs` | Lock, redact, append, flush/sync, rollback, metadata update. |
| Replay | `read.rs`, `event.rs` | Bounded bytes, tolerant diagnostics, local-only filtering. |
| Metadata | `metadata.rs` | Marker validation; JSONL remains source of truth. |
| Title persistence | `write.rs`, `metadata.rs`; orchestration in `../session_titles.rs` | Bounded title events and latest-title metadata. |
| Prune/scope/store | `prune.rs`, `scope.rs`, `store.rs` | Retention, linked worktree rules, and secure root preparation. |

## CONVENTIONS
- Validate ids before path access: no empty, absolute, separator, `..`, dot-extension, or invalid characters.
- New sessions need not create JSONL until first append. `Session::append_with_outcome` enters the durability path; internal `append_owned_batch` performs validation, redaction, locking, durable append/rollback, and metadata update.
- Metadata is a cache and invalidates on JSONL length/mtime/schema/id marker mismatch. Replay byte budgets use original line bytes, not reserialized values.
- Tolerant reads report line number and safe error only; never include malformed line text. Keep diagnostic caps bounded.
- Unknown event types remain replay-tolerated. Local-only events stay out of provider replay unless explicitly selected. Cancelled/failed partial assistant text remains replayable with terminal status.
- Primary worktree scope is recorded for linked worktrees. Title persistence is bounded and best effort; title provider orchestration is outside this module.

## ANTI-PATTERNS
- Do not bypass `Session::append_with_outcome`, locks, atomic/durable semantics, redaction, or id validation.
- Do not trust stale sidecars, rewrite partial JSONL, expose malformed content, or change persisted `event_type` strings without migration/tests.
- Do not let title or best-effort metadata work abort active provider/tool execution.
