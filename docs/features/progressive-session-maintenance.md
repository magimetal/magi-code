# Progressive Session Maintenance

Progressive Session Maintenance (PSM) writes background summaries of saved session events. It is enabled by default and separate from the [Summary pane](session-summarizer.md). Summaries are built from saved records by fixed rules. PSM makes no provider requests.

## Settings

Open `/settings` → **Manage sessions and context** → **Background session summaries (PSM)**, or search for `PSM`. Turn **Maintain background summaries** off to stop new summaries, or change the event threshold. Save with `Ctrl-S` and restart. An in-flight pass uses its captured settings.

```json
{
  "sessions": {
    "psm": {
      "enabled": true,
      "event_threshold": 20
    }
  }
}
```

| Setting | Behavior |
| --- | --- |
| `enabled` | Default `true`. Enables observation after turn preparation. |
| `event_threshold` | Default `20`; accepts 1 through 1000 tracked events. Turn completion also triggers maintenance. |

Older `provider`, `model`, and `reasoning` keys under `sessions.psm` are ignored.

PSM no longer depends on the `beta` flag. With `enabled: false`, no observer, summary, or status snapshot starts. Existing summary and status files remain exportable and are still removed during session pruning.

PSM observes persisted primary, side, and local-agent turns. Separate subagent sessions and nested Code Mode event types are not independently summarized. `--no-session` produces no PSM output.

## Inputs and output

Tracked events are `user_input`, `assistant_output`, `tool_call`, and `tool_result`. PSM reads full original JSONL records, not replay projections. Compaction archives remain eligible; repeated event IDs are read once. Legacy records without event IDs are skipped.

Only user input, assistant output, and tool calls produce summary entries. Tool results supply evidence for the corresponding call, never standalone entries. Each tool-call entry links to its result's event ID through `response_id`. A call without a result waits until a later trigger or turn completion.

Summary rules:

- User and assistant text of at most 240 characters is copied exactly. Longer text has whitespace collapsed and is cut at the last sentence end within 240 characters, followed by `…`.
- Tool calls use `<tool>: <intent> → <outcome>`. When `intent` is missing, the first nonblank `command`, `path`, `pattern`, or `action` argument is used instead.
- Outcomes come from result metadata: exit code or timeout for `bash`; job status for `bash_job`; files read for `read`; matching files for `grep`; path and added/removed lines for `edit`; bytes and path for `write`; inner-call tools, failures, and changed paths for `code_mode`. Other successful tools report `succeeded`. Failed calls report `failed:` with the first 240 characters of the error. When the result's saved prompt-injection decision is enforced and does not allow the output unchanged (including a pending decision), the summary reads `failed: output not shown (prompt-injection protection)` instead.
- All summaries pass through sensitive-text redaction. Tool output text is not copied.

Summaries append to `<session-id>.psm.ndjson` beside the original session. Each line commits one batch:

```json
{"schema_version":1,"source_event_ids":["a1","a2"],"entries":[{"event_id":"a1","type":"tool_call","summary":"read: Inspect the parser → 1 of 1 files read","response_id":"a2"}]}
```

`source_event_ids` includes tool results and records which inputs have been processed. `entries` preserves source order. Files written by earlier model-based versions use the same format and remain valid. PSM does not modify session JSONL, replay, compaction, context caches, or the Summary pane. Session exports include readable PSM files; session pruning removes them.

## `session_history` tool

`session_history` gives the agent read-only access to the current session's summaries and the saved records behind them, including turns from before a compaction. It is a direct tool and also runs inside Code Mode. It stays a direct tool when Code-mode Only is on. Turn it off with `capabilities.tools.disabled` (direct) or `capabilities.tools.code_mode.disabled` (inside Code Mode). Inspection-only agents do not receive it. The session comes from the running agent, never from tool arguments. Runs without a saved session (`--no-session`) and sessions without a summary file return an error. A summary file written before PSM was turned off stays readable.

`list` returns summary entries newest first as JSON: `entries[{event_id, type, summary, has_result}]`, `next_cursor` and `has_more`. Optional fields:

- `before_event_id`: return entries older than this listed entry, in summary-file order. Pass `next_cursor` from the previous page.
- `type`: `user_input`, `assistant_output` or `tool_call`.
- `query`: case-insensitive literal text that the summary must contain.
- `limit`: 1 to 100 entries; default 30.

Entries for `session_history` calls are left out.

`get` takes a listed `event_id` and returns one saved record as JSON: `text` and `origin` for user input, `text` for assistant output, and a JSON document with `name` and `arguments` for tool calls. With `include_result: true`, a tool call also includes `result{success, content}` and `result_status` (`included`, `withheld` or `no_result`). Result content uses the saved prompt-injection decision exactly as history replay does; it is never assessed again, so withheld output stays withheld. Text then passes through sensitive-text redaction. Pages hold at most 16 KiB and end on a UTF-8 character boundary; when `complete` is `false`, pass `next_offset` as `offset`.

`get` scans compaction archives in order, then the active session file. The first occurrence of an event ID wins, every record must belong to the current session, and a partial final line from an append in progress is skipped. When the record is not found, the scan repeats once to cover a compaction during the lookup. The tool never locks or repairs the summary file. Scans use the PSM limits below; exceeding them returns a scan-limit error.

## Diagnose progress

Each maintenance pass updates `<session-id>.psm.status.json` beside the summary file. This is an atomically replaced diagnostic snapshot, not another event log. It does not change conversation revisions or provider context.

For example, inspect an active session with:

```bash
cat ~/.magi-code/sessions/SESSION_ID.psm.status.json
```

The snapshot includes process ID, trigger event ID, timestamps, pending and current-batch record counts, and saved-batch counts. Counts reset each pass. `last_success_at` and `last_error` survive retries and restarts; a completed pass can retain an earlier error for diagnosis.

Stages distinguish waiting for a file lock, reading summaries/history, summarizing a batch, writing summaries, waiting for a tool result, completion, and failure. `last_error` contains its timestamp, failed stage, and a redacted message capped at 2000 characters. Status files from earlier versions with provider fields are replaced on the next pass.

`updated_at` and `elapsed_ms` change on stage transitions and completed batches, not on a timer. A stale snapshot can mean a stopped process or a failed diagnostic write; it is not proof of a live worker. Check `process_id` separately. The file first appears when a worker starts, not when PSM is enabled.

Status files are owner-private, limited to 16 KiB, included in exports, and removed during session pruning. They do not copy source records or generated summaries. Diagnostic writes are best effort: storage errors can leave a missing or stale status file without blocking the conversation or summary generation.

## Failures and limits

One worker per session processes a coalesced pending trigger. History and storage errors do not interrupt conversation turns or append diagnostics to their history. Failed batches remain unacknowledged and retry on a later threshold or turn-completion trigger. Restarting does not immediately run maintenance; the next prepared turn triggers recovery. Exiting can interrupt background work, leaving it for a later trigger. A partial final sidecar line is discarded before retry.

Bounds limit resource use:

- At most 128 archive-directory entries, 512 MiB scanned, and one million source records per pass.
- At most 8 MiB per source record and 64 MiB of pending source text in memory.
- At most 1000 records per batch.
- At most 64 MiB per sidecar.

Oversized records or call/result spans, malformed complete sidecar lines, and exhausted limits prevent further progress until their cause is resolved. They do not advance the processed-event cursor.
