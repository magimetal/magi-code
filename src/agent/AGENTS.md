# src/agent agent guide

## Overview

The agent subsystem owns prompt construction, structured replay, provider streaming, tool continuation, hooks, and session persistence. It composes shared cancellation primitives for run-boundary checks.

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Session boundary | `mod.rs` | `AgentSession`, run requests, output sink, replay, and context budget. |
| Run setup and dispatch | `runner.rs` | Run options, session setup, dispatch, and the high-level run seam. |
| Preparation | `runner/preparation.rs` | Credential refresh, provider selection resolution, settings/tools/hooks, prompt agents, provider-factory invocation, and title setup. |
| Automatic compaction | `runner/auto_compaction.rs` | Preflight and continuation compaction around provider requests. |
| Stream mapping | `provider_stream.rs` | Assistant/reasoning deltas, tool-call assembly, and usage. |
| Tool lifecycle | `tool_lifecycle.rs` | Start/finish events, hooks, and provider-visible results. |
| Continuation | `tool_continuation.rs`, `turn_state.rs` | Call/result order, duplicate suppression, and iteration boundaries. |
| Cancellation | `../cancellation.rs` | Shared token/error primitives; the agent composes them for run-boundary checks. |
| Persistence | `session_persistence.rs` | Required records and replay diagnostics. |

## Local conventions

- `runner.rs` coordinates the run; `preparation.rs` resolves provider selection and invokes the provider factory. Keep setup there and the request/compaction loop in `auto_compaction.rs` without duplicating provider loops.
- Persist user input before provider execution and each tool call before its result. Preserve provider item order through continuation.
- Send `OutputEvent::AssistantDelta` to the sink before mutating output, turn, or chunk-batch state. A rejected send must not advance state.
- Flush assistant completion before tools, preserve cancelled/failed partial assistant text, and check cancellation before stream, between tools, before continuation, and before completion.

## Boundaries

- Keep normal-run selection resolution in `runner/preparation.rs`; use `../providers/factory.rs` for concrete-provider validation/construction, and do not start parallel stream loops elsewhere.
- Do not put display metadata, hook internals, hidden reasoning, previews, or UI state into provider conversation items.
