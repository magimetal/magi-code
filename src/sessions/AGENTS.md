<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/sessions KNOWLEDGE BASE

## OVERVIEW
JSONL session boundary: ids, append durability, replay reads, metadata cache, pruning, AI title events.

## WHERE TO LOOK
| Task | File | Symbols | Notes |
|------|------|---------|-------|
| Session lifecycle | `mod.rs` | `SessionManager`, `Session` | Create/open/list/prune; ids become `{id}.jsonl`. |
| Event model | `mod.rs` | `SessionEvent`, `SessionEventKind` | Stable `event_type` strings; unknown legacy kinds tolerated. |
| Append path | `mod.rs` | `Session::append_owned` | Validate ids, redact payload, lock, append, sync, update metadata. |
| Durable write helper | `mod.rs` | `append_event_line_durably` | Serialize one JSON object plus newline; flush and `sync_data`. |
| Locking | `mod.rs` | `session_append_lock`, `CrossProcessFileLock` | In-process path lock plus cross-process file lock. |
| Metadata cache | `mod.rs` | `SessionMetadataRecord` | Sidecar invalidates on schema/id/JSONL marker mismatch. |
| Replay reads | `mod.rs` | `read_events*`, `visit_events_tolerant_bounded` | Strict reads fail; tolerant reads keep valid events plus capped diagnostics. |
| Compaction | `mod.rs` | `CompactionCheckpoint` | Redacted summaries; latest valid checkpoint wins. |
| Titles | `titles.rs` | `SessionTitleJob`, `SessionTitleUpdate` | PRD-0033 background title generation and notification. |

## CONVENTIONS
- Session ids stay path-safe: no empty, `..`, separator, absolute path, or non `[A-Za-z0-9_-]` chars.
- New sessions do not create JSONL file until first append; avoids orphan shells.
- `Session::append_owned` is session durability boundary. Keep id validation, redaction, locks, newline append, flush, sync, and metadata update together.
- Payload redaction happens inside append path before disk write; credential-like keys become `<redacted>` where applicable.
- Metadata is cache, not source of truth. Rebuild from JSONL when marker/schema/id validation fails.
- JSONL marker = file length plus modified ns. Update after successful append only.
- Replay size accounting uses original JSONL line bytes. Do not reserialize events for byte budgets.
- Tolerant reads report line number and parse/read error only. Never include malformed line content.
- Diagnostic caps stay bounded; overflow message uses line `0` summary.
- Local-only event kinds stay out of provider replay unless caller explicitly filters otherwise.
- Title generation uses first prompt context, max 2000 chars input, max 50 chars output.
- Title diagnostics must sanitize/redact, single-line, bounded to 500 chars.
- Best-effort event recording may warn but must not abort provider/tool execution.
- User-visible session writes should return append errors to caller.

## ANTI-PATTERNS
- Do not bypass `Session::append_owned` for JSONL writes.
- Do not write session JSONL with `fs::write`, partial rewrites, or unflushed buffered output.
- Do not remove either lock layer; concurrent appends must remain parseable.
- Do not trust sidecar metadata when JSONL marker changed.
- Do not expose corrupted/malformed JSONL line text in diagnostics, logs, UI, or provider payloads.
- Do not let session title failures break active runs.
- Do not accept user-supplied path fragments as session ids; validate through session-id rules before file access.
- Do not make unknown event types fatal during replay.
- Do not change persisted `event_type` strings without migration and replay tests.
