# Sessions, context, and cache

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Understand persisted JSONL sessions, full structured history replay, context budget behavior, and local cache records.

## Details

Sessions are JSONL files under `~/.mc/sessions`. They record user prompts, assistant responses, diagnostics, tool calls/results, context/cache events, and subagent summaries where applicable. Slash-command errors are recorded as diagnostics when a session is active.

Default context budget:

| Setting | Default |
| --- | ---: |
| `context.enabled` | `true` |
| `context.max_tokens` | `128000` |
| `context.reserve_tokens` | `16384` |
| `context.keep_recent_tokens` | `20000` (legacy; not used for active provider replay) |

Active session continuity replays full provider-visible JSONL history as ordered structured conversation records before the current user prompt. Prior user turns, assistant text, provider response items, tool calls, and tool results remain distinct; local telemetry such as hook diagnostics, hook lifecycle records, session titles, and context-cache events is excluded.

Local-only event types include `hook_diagnostic`, `hook_lifecycle`, `context_cache`, `session_title`, and `diagnostic`. `hook_lifecycle` records preserve sanitized hook start/success/failure history for local audit and Mission Control replay without rerunning hooks. They are excluded from provider replay, recent context helpers, context-budget accounting, and cache-key material. No session history is silently summarized, recent-sliced, or truncated for provider requests.

If full assembled request exceeds `context.max_tokens - context.reserve_tokens` while `context.enabled` is `true`, the run fails locally before provider dispatch with estimated size, threshold, and remediation. Current remediation: start a new session; explicit compaction is future work.

`context.keep_recent_tokens` remains accepted for settings compatibility and bounded non-provider helper reads, but it no longer selects active provider-visible session history.

Reusable context diagnostics may be cached under `~/.mc/cache`. Cache keys are SHA-256 hex digests over provider, model, stable system prompt, ordered structured conversation input, and file fingerprints when present. These are local diagnostics only; provider-side cache hits are opportunistic and not promised.

OpenAI Codex and custom-provider model catalogs are cached under `~/.mc/cache/model-catalog/<provider>.json`. Catalog cache entries contain sanitized model identifiers and display metadata only, never API keys, OAuth tokens, bearer headers, account ids, or raw provider responses. Context budgets use only explicit context/input metadata; output-token limits remain separate output metadata and are never used as context-window fallback.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
