# Sessions, context, and cache

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Understand persisted JSONL sessions, full structured history replay, private fidelity-preserving export archives, automatic retention cleanup, manual and opt-in automatic compaction, context budget behavior, and local cache records.

## Details

Sessions are JSONL files under `~/.magi-code/sessions`. They record user prompts, assistant responses, diagnostics, tool calls/results, context/cache events, rewind events, and subagent summaries where applicable. Slash-command errors are recorded as diagnostics when a session is active. `/changes` reads per-session checkpoint ledgers under `~/.magi-code/checkpoints` and reports only sanitized file-tool snapshot metadata. `/rewind` appends a sanitized local rewind event with target turn, relative paths, statuses, and counts; file bytes, diffs, blob hashes, secret-looking paths, and denied paths are omitted. Existing sessions without checkpoint dirs show empty `/changes` and need no migration. `/prune-sessions [days]` provides manual destructive cleanup; command syntax and interaction behavior live in [Commands and interfaces](commands-and-interfaces.md).

`/export` creates a new owner-private ZIP at `$MC_HOME/exports/<session-id>-<UTC>[-N].zip` (or `~/.magi-code/exports/<session-id>-<UTC>[-N].zip` by default) for the active persisted session. It copies session JSONL byte-for-byte and includes the optional primary metadata sidecar, immutable compaction-history generations, referenced child-session JSONL/metadata/history, and `manifest.json` with member sizes, SHA-256 digests, child relationships, and completeness warnings. Missing or unsafe optional descendants are omitted with bounded warnings; unsafe or missing primary data aborts the export. Existing destination files are never overwritten, and a successful export does not change the active session or invoke a provider.

Checkpoint ledgers remain one ordered JSONL file per session, but new records use serialized durable append rather than rereading and rewriting prior records. Snapshot blobs are synchronized before their referencing record is published. A complete record is flushed and synchronized before success; first-file creation also synchronizes the ledger directory. If final synchronization fails after bytes become visible, the append reports a committed-but-undurable outcome so callers do not retry blindly. Readers accept earlier valid records when a final record is incomplete, report that tail separately, and continue to treat malformed committed middle records as corruption. Blob and session pruning retain the shared checkpoint mutation lock, so pruning cannot pass an in-progress blob/record publication.

Default context budget:

| Setting | Default |
| --- | ---: |
| `agent.context.enabled` | `true` |
| `agent.context.max_tokens` | `128000` |
| `agent.context.reserve_tokens` | `16384` |
| `agent.context.keep_recent_tokens` | `20000` (legacy; not used for active provider replay) |

Active session continuity replays full provider-visible JSONL history as ordered structured conversation records before the current user prompt until a valid `/compact` checkpoint exists. Prior user turns, assistant text, provider response items, tool calls, and tool results remain distinct; local telemetry such as hook diagnostics, hook lifecycle records, session titles, and context-cache events is excluded.

Local-only event types include `hook_diagnostic`, `hook_lifecycle`, `context_cache`, `session_title`, and `diagnostic`. `hook_lifecycle` records preserve sanitized hook start/success/failure history for local audit and Mission Control replay without rerunning hooks. They are excluded from provider replay, recent context helpers, context-budget accounting, and cache-key material. No session history is silently summarized, recent-sliced, or truncated for provider requests.

OpenAI Responses diagnostics retain bounded metadata per HTTP attempt: requested model, optional provider-reported `response.model`, optional `x-request-id`, attempt sequence, and outcome. Metadata is local-only, excluded from provider replay, recent-context text, and cache-key material. An ordinary successful first attempt is silent. After a successful terminal attempt, recovery after retries emits one informational diagnostic; any requested/reported model mismatch observed across those attempts instead emits one warning. The displayed diagnostic is also persisted locally. A terminal provider error remains the only displayed error for an unsuccessful request. `response.model` is provider-reported observability data, not proof or cryptographic attestation of routing correctness; values may be absent or differ across retries.

`/compact [custom instructions]` creates an explicit replay checkpoint for an active persisted session. The command sends the current provider-visible replay state to the selected compaction model with `prompts/compact.md`, no tool execution, and no tool definitions. On success, the current active JSONL is copied byte-for-byte into an immutable `.history/<session-id>/` archive under the sessions root, then the top-level active file is atomically replaced with one checkpoint plus any events appended after the bounded snapshot. The active file is the only provider replay source; archives preserve local audit history but are never sent to providers or used for normal listing/title reads. Raw earlier JSONL events remain durable. Future provider requests include exactly the latest valid summary boundary plus provider-visible events after that checkpoint. Repeated compaction rotates each active generation. Sessions disabled with `--no-session` or missing an active session fail locally before provider dispatch.

`/prune-sessions [days]` selects only regular top-level `*.jsonl` session files under the configured session root. Activity age comes from the latest valid event timestamp when available, with file mtime as fallback for empty or malformed legacy files. Files newer than or equal to the cutoff stay; files strictly older than the cutoff are removed unless they have a live writer lease. Directories, nested files, symlinks, wrong extensions, invalid session ids, cache files, auth/settings files, and non-session `~/.magi-code` data are ignored. After primary deletion it attempts to remove the matching metadata sidecar, validated `.history` archive, checkpoint ledger, and any checkpoint blobs left unreferenced; blobs referenced by another ledger stay. Results report deleted count, skipped active-session count when applicable, and failed deletion count with bounded categories such as `permission_denied` or `not_found`; raw paths, JSONL content, and OS error chains are never shown. Deleted session files cannot be resumed through `magi-code`.

Background retention cleanup is scheduled before TUI entry on an unjoined background thread and may overlap interactive startup; it is not readiness-critical and does not block interactive launch. Configure its retention window or disable it with `sessions.retention_days` as documented in [Configuration](configuration.md). Each run reuses manual primary-session pruning, then removes old subagent JSONL files by mtime. After primary or subagent deletion it attempts to remove the matching metadata sidecar, validated `.history` archive, checkpoint ledger, and any checkpoint blobs left unreferenced. The cleanup also retries old orphan sidecars, history archives, and checkpoint ledgers, and removes unreferenced checkpoint blobs. Fresh sessions, the active primary session, and sessions with a live writer lease stay. Cleanup is best-effort; filesystem failures never fail agent startup. Manual `/prune-sessions` remains available.

Session storage trust boundary: configured session root must be a non-symlink, owner-private directory on Unix (`0700` or stricter). Top-level primary JSONL and metadata sidecar files must be owner-private regular files (`0600` or stricter), use names derived from validated session IDs, and reject symlinks, directories, replacements, unsafe owners, or unsafe permissions. Opens use no-follow protection on Unix and bind opened objects to expected paths. Windows reports permission repair as unsupported. Existing unsafe objects are rejected rather than followed. For recognized broad legacy layouts, run `magi-code sessions repair-permissions`; it resolves `MC_HOME`, prompts by default, supports `--yes` and `--dry-run`, never recurses or follows links, and fails closed on unknown or unsafe entries. Unsafe layouts require manual inspection.

Compaction uses the active provider/model by default. To override, set both non-blank `agent.compaction.provider` and `agent.compaction.model` in `settings.json`; partial or blank override fails without writing a checkpoint. Use `/new` when you want a clean session instead of a summarized continuation boundary.

Automatic compaction is disabled when `agent.compaction.auto` is missing or `agent.compaction.auto.enabled` is false. Enable it with one or both triggers:

```json
{
  "agent": { "compaction": {
    "auto": {
      "enabled": true,
      "max_compactions_per_run": 4,
      "threshold_percent": 80,
      "threshold_tokens": 100000
    }
  }
  } }
```

- `threshold_percent` accepts `1` through `100`; `threshold_tokens` accepts any value greater than `0`; `max_compactions_per_run` is optional, defaults to `4` when omitted, accepts `0` through `255`, and uses `0` only to remove the per-run compaction-count cap. Existing provider, tool, context, and cancellation bounds still apply. Enabling without either trigger is invalid, while both triggers are valid. With both triggers set, the first reached condition triggers compaction; the effective continuation cutoff is the lower of the percentage-derived ceiling (`ceil(max_tokens * percent / 100)`) and fixed token value. Percentage mode compares projected next-request tokens with active model maximum, and token mode compares projection with fixed count. This trigger is independent of `agent.context.max_tokens - agent.context.reserve_tokens`, though automatic scheduling still requires context budgeting enabled.

Automatic scheduling runs for normal persisted primary sessions and persisted child-agent sessions at clean successful boundaries: completed turns or settled tool continuations after required session writes and cancellation checks. It does not run while tools are active or during incomplete-stream, reasoning-only, TTSR, cancelled, failed, partial, or unsafe-tool-progress recovery. It also excludes `--no-session`, title/vision/tool-internal provider jobs, and compaction requests. Child compaction is strictly scoped to that child's JSONL under `sessions/subagents/`; it never rotates the parent session.

- At an eligible settled tool boundary, magi-code projects the pending provider continuation. Primary runs include observed steering without acknowledging it; child runs have no steering. At an eligible completed-turn boundary, it projects pending primary steering when available, otherwise literal lowercase `continue`. Below configured trigger, execution continues normally. At or above trigger, runtime compacts before another provider request, reusing `/compact` provider/model selection, prompt, summary validation, immutable archive rotation, and a checkpoint in the same primary or child session. It verifies the compacted request falls below the same configured trigger before continuing. New provider-visible growth can trigger another compaction in the same run, up to the configured finite limit. Setting `0` removes only the per-run compaction-count cap; existing provider, tool, context, and cancellation bounds still apply. A hard-budget preflight compaction counts as one finite-limit attempt.

After successful automatic compaction, pending Mission Control steering replaces fallback for primary runs and is submitted in existing collapsed order. Without steering—including every child run—the runtime durably appends and submits literal `continue`; persisted `user_input` payload has `origin: "automatic_compaction"`, while CLI and Mission Control render it as `you [automatic]: continue`. Manual `/compact` never adds this continuation solely because auto mode is enabled.

Failure stops automatic continuation. Before checkpoint commit, the existing active file for the affected primary or child session remains authoritative. After checkpoint commit but before continuation append, the new checkpoint for that same session remains authoritative. No provider request is sent without durable continuation input; pending steering is acknowledged only after its append succeeds. Diagnostics are bounded and sanitized. Recovery remains explicit: after fixing the reported provider, auth, settings, or persistence issue, retry the affected primary input or child task. `/compact` and `/new` are primary-session recovery options, not child commands.
### Compaction visibility and authority

Mission Control reconciles each manual or automatic compaction into exactly one primary transcript card. The card first shows progress, then replaces it with the sanitized checkpoint summary when compaction completes; the same summary is retained in the existing child compaction activity item, with bounded display projection and truncation metadata. Classic, plain, and rich CLI output remain status-only. A committed checkpoint remains authoritative even if continuation validation or append work fails afterward. Reopening a session rebuilds the summary card from the durable checkpoint event. Cancellation does not discard a committed summary.


Incomplete provider streams in primary and child agent loops receive one ephemeral automatic continuation when recoverable partial assistant text or parser-only partial tool-call progress exists and no completed tool call or provider function-response item entered agent state. This includes transport/body failures: incomplete tool arguments are abandoned and never executed or reconstructed. Recovery appends available partial assistant text plus `Continue` only to in-memory provider replay, emits `AutomaticUserPrompt`, and does not persist synthetic `user_input`; completed tool/protocol items, cancellation, and a second failure remain terminal.

Context budget resolution starts from the global/default `agent.context` settings, then uses cached model-catalog context-window metadata when available, then applies `agent.context.model_overrides["provider/model"]` when the active provider/model key matches exactly. Explicit overrides win over cached catalog metadata and affect normal runs, context usage display, and `/compact` request-fit checks. They are local budget settings only; setting a larger limit than the provider really supports can still produce a provider-side rejection.

Token counting is local. The agent loop uses `tiktoken-rs` with embedded `o200k_base` and `cl100k_base` tokenizer tables, selects by model family, and projects token budget without a provider round-trip.

If full assembled request exceeds `agent.context.max_tokens - agent.context.reserve_tokens` while `agent.context.enabled` is `true`, an eligible persisted primary or child run preflights automatic compaction before recording or sending current input. This hard-budget rescue is independent of configured post-turn trigger. It preserves expanded prompt injections, verifies current input fits after compaction, then sends original input once; no automatic `continue` follows. Child preflight rotates only that child session. Preflight does not run when automatic compaction is disabled, the relevant session is absent, cancellation is already active, or prompt plus static request content exceeds hard budget even without history. Current remediation is run `/compact` for a primary session, choose a larger compaction model/context override, shorten current input, or start `/new`.

`agent.context.keep_recent_tokens` remains accepted for settings compatibility and bounded non-provider helper reads, but it no longer selects active provider-visible session history.

Reusable context diagnostics may be cached under `~/.magi-code/cache`. Cache keys are SHA-256 hex digests over provider, model, stable system prompt, ordered structured conversation input, and file fingerprints when present. These are local diagnostics only; provider-side cache hits are opportunistic and not promised.

OpenAI Codex and custom-provider model catalogs are cached under `~/.magi-code/cache/model-catalog/<provider>.json`. Catalog cache entries contain sanitized model identifiers and display metadata only, never API keys, OAuth tokens, bearer headers, account ids, or raw provider responses. Context budgets use only explicit context/input metadata; output-token limits remain separate output metadata and are never used as context-window fallback.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
