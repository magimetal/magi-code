# ADR-0023: Use Full Structured Conversation Replay for Session Continuity

- **Status:** Accepted
- **Date:** 2026-05-23
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0041](../prd/0041-full-structured-conversation-history-replay.md); [ADR-0004](0004-use-token-aware-context-and-local-caching.md); [`src/agent/mod.rs`](../../src/agent/mod.rs); [`src/context/mod.rs`](../../src/context/mod.rs); [`src/sessions/mod.rs`](../../src/sessions/mod.rs); [`src/providers/request.rs`](../../src/providers/request.rs); [`src/providers/openai.rs`](../../src/providers/openai.rs)
- **Supersedes:** None

## Context

`magi-code` persists sessions as append-only JSONL events, then currently rebuilds continuity by flattening recent provider-visible session events into a bounded text block appended to the system prompt. That preserves some recent facts, but it loses provider-native conversation structure: user turns, assistant turns, tool calls, and tool results become prose lines instead of ordered request records.

The runtime already has provider request boundaries for system/user messages, response items, tool results, and provider-specific serialization in `src/providers/openai.rs`. Session continuity should feed those boundaries directly instead of asking the next model turn to reinterpret a flattened transcript. This matters most for tool-heavy sessions, where assistant tool-call records and tool outputs need stable ordering to remain valid provider input.

This ADR narrows ADR-0004 for session continuity. Token-aware budgeting remains required, but conversation replay should be canonical ordered records with hard context-window failure rather than silent truncation of the recent session block. Summarization and compaction remain deferred until a separate design exists.

## Decision Drivers

- Preserve provider-native user/assistant/tool ordering across resumed or continued sessions.
- Avoid silent loss of earlier conversation facts caused by bounded flattened recent context.
- Keep session persistence append-only and replayable from durable JSONL events.
- Make provider requests easier to inspect and test as structured records instead of prose summaries.
- Fail clearly when replay does not fit the configured context window.
- Keep stable request prefixes friendly to provider-side prompt caching without depending on cache hits.
- Defer compaction until its correctness and persistence contract are explicit.

## Options Considered

### Option A: Keep current flattened bounded context block

- Pros: Already implemented; simple token cap via `keep_recent_tokens`; provider-agnostic text works for every backend.
- Cons: Destroys native message/tool structure, can silently drop older session events, mixes continuity into the system prompt, and makes tool-call replay dependent on model interpretation of transcript text.

### Option B: Full structured replay with hard cap failure

- Pros: Replays canonical ordered conversation records; preserves provider-native user/assistant/tool boundaries; keeps failures explicit when context exceeds budget; enables deterministic request-shape tests; keeps system prompt more stable for provider-cache friendliness.
- Cons: Requires a structured replay builder, provider-visible event filtering, migration-safe handling of existing JSONL events, and stricter context-window errors for long sessions.

### Option C: Add summarization or compaction now

- Pros: Could keep very long sessions usable after exceeding context limits; may reduce request size and latency.
- Cons: Introduces new lossy state, prompt design, validation burden, and recovery semantics before canonical replay is in place. Bad summaries could hide important tool/context facts as silently as truncation does.

## Decision

Chosen: **Full structured replay with hard cap failure**.

Session continuity will be rebuilt as canonical ordered provider conversation records from append-only session events. Provider-visible events must preserve their native sequence: user inputs, assistant outputs or response items, tool calls, and tool results appear in the same logical order the provider saw or produced them. The agent must build the next provider request from the stable system prompt plus replayed prior conversation records plus the new user prompt.

The runtime must not silently truncate conversation replay to fit `keep_recent_tokens` or any similar recent-context cap. If the estimated replayed request exceeds the configured context threshold, the run fails with an actionable context-window error before sending the provider request. Users can then start a new session, reduce context, or use a future compaction feature once one exists.

Compaction, summarization, and lossy transcript compression are intentionally out of scope for this decision. They require a separate ADR or product document because they change persistence semantics and introduce model-generated memory.

Provider-cache friendliness is a design benefit, not a contract. Keeping the system prompt stable and replaying an append-only prefix may improve provider-side cache reuse when a provider supports it, but `magi-code` must not assume or promise cache hits.

## Consequences

- **Positive:** Continued sessions preserve the real conversation/tool structure instead of a lossy prose transcript.
- **Positive:** Context loss becomes explicit and testable because over-budget replay fails before provider dispatch.
- **Positive:** Provider request construction aligns with existing request/message/tool-result types and provider serializers.
- **Positive:** Stable system prompt plus append-only replay prefix is friendlier to provider-side caching than rewriting a flattened recent context block each turn.
- **Negative:** Long sessions may fail sooner until compaction exists.
- **Negative:** Existing session events need careful replay mapping, especially assistant chunks/output, tool calls, tool results, and provider response items.
- **Follow-on constraints:** Future compaction must be explicit, append-only, and distinguish generated memory from canonical replayed records.

## Implementation Impact

- **Agent request assembly:** Replace `session_context_block` use in `AgentSession::build_messages` with structured replay records loaded before the new user prompt. Keep the system prompt stable and outside replayed conversation records.
- **Context module:** Replace or retire flattened `recent_events_context` / `session_context_block` behavior for provider continuity. Add a replay builder that estimates full request size and returns a hard error when the configured threshold is exceeded.
- **Session persistence:** Continue append-only JSONL. Define which event types are provider-visible replay inputs and how each maps to canonical conversation records. Keep diagnostics, cache telemetry, hook diagnostics, and metadata out of provider replay unless explicitly made provider-visible later.
- **Provider request model:** Extend `ProviderRequest` or adjacent replay types as needed so prior user/assistant/tool records can be passed without flattening. Preserve provider-native ordering for both Codex Responses and OpenAI-compatible Chat Completions serialization.
- **Provider serializers:** Ensure `src/providers/openai.rs` converts replayed records into valid Responses `input` items and chat-completions messages/tool messages without duplicate or orphaned tool results.
- **Context cache:** Key cache entries from stable system prompt plus ordered structured replay. Treat provider cache hits as opportunistic; do not expose behavior that depends on remote cache reuse.
- **Migration behavior:** Existing sessions remain readable. If older events cannot reconstruct a valid tool-call pairing, replay should fail clearly or skip only events proven non-provider-visible; it must not invent tool structure from flattened prose.

## Verification

- **Automated:** Add replay-builder tests proving ordered user, assistant, tool call, and tool result events produce canonical provider records in original order.
- **Automated:** Add budget tests proving over-threshold structured replay fails before provider dispatch and no silent recent-event truncation occurs.
- **Automated:** Add provider serialization tests for Codex Responses and OpenAI-compatible Chat Completions showing replayed tool calls and tool outputs serialize as valid native records.
- **Automated:** Add filtering tests proving diagnostics, hook diagnostics, context-cache telemetry, and session metadata are excluded from provider replay.
- **Automated:** Add migration/readability tests for existing JSONL session shapes, including text-only sessions and tool-heavy sessions.
- **Manual:** Resume a session with multiple user/assistant/tool turns and inspect the provider request shape through existing test fakes or debug-safe local instrumentation; confirm records remain ordered and no secrets appear.

## Notes

This ADR does not require provider-cache hits, summarization, compaction, semantic memory, or transcript editing. Those are separate decisions. The important contract is simple: replay the durable conversation structure completely, or fail before sending.

## Status History

- 2026-05-23: Accepted
