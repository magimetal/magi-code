# PRD-0041: Full Structured Conversation History Replay

- **Status:** Completed
- **Date:** 2026-05-23
- **Author:** Magi Metal
- **Related:** [ADR-0004](../adr/0004-use-token-aware-context-and-local-caching.md); [ADR-0023](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md)
- **Supersedes:** N/A

## Problem Statement

Session persistence currently keeps complete JSONL event history, but active provider request construction does not replay that history as first-class conversation turns. `AgentSession::build_messages` sends the system prompt plus the current user prompt, while prior session continuity is flattened into a bounded text block through `src/context/mod.rs` using `keep_recent_tokens` with a default of 20,000 tokens.

That behavior can silently remove important earlier instructions or plans from the provider-visible prompt even though the session file still contains them. A user can resume a session and assume the assistant remembers all prior turns, while the provider only sees a recent flattened slice. For implementation planning and coding-agent work, that mismatch is worse than high token use because it creates inaccurate decisions from incomplete context.

## User Stories

- As a coding-agent user, I want resumed sessions to replay the complete prior conversation in order so that later assistant turns can rely on earlier requirements, plans, and tool results.
- As a user who values accuracy over token cost, I want the request to fail clearly when full history exceeds the provider context window so that missing context is never hidden.
- As a maintainer, I want persisted session JSONL to remain readable after the change so that existing sessions do not become unusable.
- As a provider/cache maintainer, I want history replay and cache keys to be stable and append-only so that provider-side cache prefixes can be reused safely when conversation history only grows.

## Scope

### In Scope

- Replace bounded flattened session continuity in active assistant request construction with full structured replay of provider-visible session history.
- Convert prior persisted user, assistant, tool-call, and tool-result events into ordered provider messages or provider-native response items where supported.
- Preserve exact ordering across old turns, tool calls, tool results, and current user prompt.
- Remove `keep_recent_tokens`-style truncation from active provider request construction.
- Fail with a clear local diagnostic before provider submission when the full structured request exceeds the configured/provider context window.
- Keep existing session JSONL files readable and replay them with explicit best-effort handling for legacy event shapes.
- Keep provider cache input stable for unchanged history and append-only as new conversation items are added.
- Preserve secret redaction boundaries already applied to session persistence; do not add raw credential capture or provider payload logging.
- Add focused tests for full-history replay, ordering, no silent truncation, context-window failure, cache-key stability, and legacy-session handling.

### Out of Scope

- Summarization, compaction, or automatic history condensation. Those belong in a later explicit feature after full-history correctness exists.
- User controls for selecting which turns to omit or compress.
- Provider-specific long-term memory, remote thread state, or server-side conversation storage beyond normal request payloads/cache behavior.
- Recovering information that was never persisted in older sessions.
- Changing session-title generation, TUI transcript rendering, slash commands, or tool execution semantics except where they must consume the new replay model.
- Creating a new ADR unless implementation reverses or materially expands the accepted context/cache architecture.

## Acceptance Criteria

- [ ] Resuming a session replays previous provider-visible turns as structured ordered conversation items before the current user prompt.
- [ ] Prior user inputs, assistant outputs, tool calls, and tool results remain distinguishable as user/assistant/tool or provider-native equivalent items instead of being flattened into one system-context text block.
- [ ] Active request construction no longer uses `keep_recent_tokens`, `recent_events_context`, or equivalent recent-only token truncation to decide which prior session events the provider sees.
- [ ] No session history is silently dropped to fit a token budget; when full structured history exceeds the configured/provider context threshold, the run fails locally with a clear message naming the estimated size, threshold, and remediation.
- [ ] Full-history replay preserves chronological ordering across persisted JSONL events, including multi-step tool continuations.
- [ ] Provider requests keep a stable prefix for unchanged system prompt and unchanged historical conversation; appending a new turn changes only the suffix-dependent cache material.
- [ ] Legacy session files continue to open and can be replayed best-effort with explicit handling for event types that cannot be reconstructed exactly.
- [ ] Legacy event-shape lossiness is visible in code/tests and does not masquerade as exact structured replay.
- [ ] `hook_diagnostic`, session-title metadata, context-cache metadata, and other local-only telemetry remain excluded from provider-visible replay.
- [ ] Existing redaction guarantees for stored session events remain intact; full replay does not introduce logging or serialization of API keys, OAuth tokens, bearer headers, account ids, auth codes, or credential bodies.
- [ ] New tests cover a session where an old plan appears before the 20,000-token recent slice and confirm the plan remains provider-visible in the next request.
- [ ] New tests cover over-window full history and assert clear failure instead of truncation or summarization.
- [ ] New tests cover provider request construction for at least OpenAI-compatible chat completions and OpenAI Codex responses boundaries if their structured item formats differ.
- [ ] README or user-facing session documentation states that active sessions replay full history, do not summarize/truncate silently, and can fail when history exceeds model context.

## Technical Surface

- **Agent request assembly (`src/agent/mod.rs`):** Replace `build_messages` behavior that appends a flattened session context block to the system prompt with structured full-history request assembly. Keep current user prompt last and maintain existing tool-continuation loop semantics.
- **Context policy (`src/context/mod.rs`):** Remove or bypass `keep_recent_tokens` from active provider-visible session replay. Retain token estimation and explicit context-window failure paths as local validation, not selection/truncation.
- **Session persistence (`src/sessions/mod.rs`):** Read full session JSONL in chronological order for replay, preserve bounded readers for UI/listing use where appropriate, and document/test best-effort legacy reconstruction.
- **Provider request model (`src/providers/request.rs`):** Ensure `ChatMessage`, response items, and tool results can represent replayed user/assistant/tool history without flattening. Add typed structures if current fields cannot express legacy and provider-native tool events safely.
- **OpenAI/Codex providers (`src/providers/openai.rs`):** Map structured replay into chat-completions messages and Codex responses items while preserving tool-call/result relationships and provider-specific constraints.
- **Context cache (`src/context/mod.rs`, `src/agent/mod.rs`):** Rework cache key/material if needed so unchanged historical prefixes stay stable and new turns append suffix data rather than rewriting meaning through a flattened recent block.
- **Documentation/tests (README, `tests/foundation.rs`, focused module tests):** Document full-history behavior and verify no truncation, clear over-window failure, cache stability, legacy-session readability, and local telemetry exclusion.
- **Related ADRs:** [ADR-0004: Use Token-Aware Context and Local Caching](../adr/0004-use-token-aware-context-and-local-caching.md); [ADR-0023: Use Full Structured Conversation Replay for Session Continuity](../adr/0023-use-full-structured-conversation-replay-for-session-continuity.md). Implementation may require a new ADR if it reverses token-aware context selection into an explicit no-truncation replay policy.

## UX Notes

- Error copy should be direct: full session history exceeds context window, nothing was omitted, and the user must start a new session or use a future explicit compaction feature.
- Do not call best-effort legacy replay "complete" when event data cannot reconstruct exact provider-native items. Label fallback reconstruction clearly in diagnostics or developer-facing comments/tests.
- Accuracy is the v1 product promise. Higher token use is acceptable; hidden omission is not.

## Completion Notes

Implemented full structured session history replay for active provider request construction. Prior turns now replay as ordered provider-visible conversation items instead of a flattened recent-context block, with the current user prompt appended last. The shipped behavior excludes local-only telemetry, preserves readable legacy-session handling, persists provider response items in order, deduplicates assistant chunk/output replay, keeps cache material based on ordered input, and fails locally with a clear over-window diagnostic instead of silently truncating or summarizing history.

Verification reported by implementation and final execution review passed: `cargo fmt --check`, `cargo check`, `cargo test`, `cargo clippy -- -D warnings`, and `cargo run --bin magi-code -- --help`. README session documentation was updated to state full-history replay, no silent truncation/summarization, and context-window failure behavior.

## Open Questions

- Which provider-visible event types from existing JSONL sessions can be reconstructed exactly, and which need legacy best-effort text fallback?
- Should context-window thresholds use static configuration, discovered model context windows, provider-reported errors, or a combination for v1?
- Should current `context_budget.enabled` remain capable of disabling the local preflight failure, or should full-history replay always fail locally before known over-window requests?
- Does provider cache prefix stability require a dedicated serialized conversation item format instead of hashing `ChatMessage` debug strings?
- Is an ADR needed to update or supersede ADR-0004 once implementation removes truncation from active session replay?

## Revision History

- 2026-05-23: Status changed from Active to Completed after implementation and execution review PASS; delivered full structured ordered history replay, hard over-window failure, provider response item persistence/order, assistant chunk/output deduplication, cache material from ordered input, README updates, and passing fmt/check/test/clippy/help verification.
- 2026-05-23: Activated for implementation start; scope unchanged and ADR-0023 cross-link recorded.
- 2026-05-23: Draft created.
