# src/agent agent guide

## Overview

The agent subsystem owns prompt construction, structured replay, provider streaming, tool continuation, cancellation, hooks, and session persistence.

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Session boundary | `mod.rs` | `AgentSession`, run requests, output sink, replay, and context budget. |
| Run setup and dispatch | `runner.rs` | Provider selection, options, session setup, and the high-level run seam. |
| Preparation | `runner/preparation.rs` | Credential refresh, settings/tools/hooks, prompt agents, provider construction, and title setup. |
| Automatic compaction | `runner/auto_compaction.rs` | Preflight and continuation compaction around provider requests. |
| Stream mapping | `provider_stream.rs` | Assistant/reasoning deltas, tool-call assembly, and usage. |
| Tool lifecycle | `tool_lifecycle.rs` | Start/finish events, hooks, and provider-visible results. |
| Continuation | `tool_continuation.rs`, `turn_state.rs` | Call/result order, duplicate suppression, and iteration boundaries. |
| Persistence and cancellation | `session_persistence.rs`, `cancellation.rs` | Required records, replay diagnostics, and boundary checks. |

## Local conventions

- `runner.rs` coordinates the run; keep setup in `preparation.rs` and the request/compaction loop in `auto_compaction.rs` without duplicating provider loops.
- Persist user input before provider execution and each tool call before its result. Preserve provider item order through continuation.
- Send `OutputEvent::AssistantDelta` to the sink before mutating output, turn, or chunk-batch state. A rejected send must not advance state.
- Flush assistant completion before tools, preserve cancelled/failed partial assistant text, and check cancellation before stream, between tools, before continuation, and before completion.

## Boundaries

- Do not instantiate providers or start parallel stream loops outside the runner/session path.
- Do not put display metadata, hook internals, hidden reasoning, previews, or UI state into provider conversation items.
