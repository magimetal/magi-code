# ADR-0030: Session Compaction Checkpoints

- **Status:** Superseded by ADR-0052
- **Date:** 2026-05-27
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0050](../prd/0050-session-compaction-slash-command.md); [ADR-0004](0004-use-token-aware-context-and-local-caching.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0013](0013-runtime-markdown-prompt-templates.md); [ADR-0023](0023-use-full-structured-conversation-replay-for-session-continuity.md); [`src/context/mod.rs`](../../src/context/mod.rs); [`src/sessions/mod.rs`](../../src/sessions/mod.rs); [`src/agent/mod.rs`](../../src/agent/mod.rs); [`src/commands/mod.rs`](../../src/commands/mod.rs); [`src/config/settings.rs`](../../src/config/settings.rs); [`prompts/`](../../prompts/)
- **Supersedes:** None

## Context

`magi-code` currently treats durable session continuity as full structured replay. ADR-0023 intentionally rejected silent truncation and deferred summarization until a separate design existed. That keeps provider requests faithful to the append-only JSONL transcript, but long sessions eventually hit the configured context threshold and fail before dispatch.

The requested `/compact` feature adds an explicit user action that asks an AI model to summarize the session and then uses that summary as the earliest future context. That crosses architectural boundaries: slash-command behavior, provider request construction, append-only session persistence, replay semantics, non-secret settings, and runtime markdown prompt templates. The decision must preserve auditability while making the cutoff behavior hard and predictable.

## Decision Drivers

- Keep compaction explicit, user-invoked, and inspectable rather than automatic silent truncation.
- Preserve raw prior transcript on disk for audit, debugging, and future replay tools.
- Give future provider requests a bounded context anchor after long sessions exceed practical replay size.
- Make the history cutoff durable so resumed sessions behave the same after restart.
- Keep generated memory visibly separate from canonical raw transcript events.
- Allow optional explicit provider/model override for summary generation without storing credentials in session files or settings.
- Reuse runtime markdown prompt-file patterns instead of hardcoding summary instructions in Rust.

## Options Considered

### Option A: Keep full structured replay with hard failure only

- Pros: Matches ADR-0023 exactly; no lossy state; simplest persistence and replay semantics.
- Cons: Long sessions remain dead-ended except by starting a new session, and users cannot create a durable continuity summary inside the same session.

### Option B: Automatic rolling summarization when budget is exceeded

- Pros: Keeps long sessions moving with less user intervention.
- Cons: Reintroduces silent lossy memory, makes failures harder to reason about, and can hide important tool or code facts without an explicit user checkpoint.

### Option C: Explicit durable compaction checkpoint barrier

- Pros: User controls when lossy summarization happens; summary is durable and replayable; raw prior JSONL remains intact; provider requests after the checkpoint have a clear context boundary.
- Cons: Generated summaries can omit or distort details, and replay logic must understand a new checkpoint event type and cutoff rule.

### Option D: Rewrite or delete older session events after compaction

- Pros: Smaller session files and simpler provider replay after compaction.
- Cons: Destroys audit/replay history, breaks append-only persistence expectations, and makes compaction irreversible at the storage level.

## Decision

Chosen: **Explicit durable compaction checkpoint barrier**.

`/compact` creates a model-generated session summary and appends it as a durable session checkpoint event. The event is a barrier: future provider request construction uses the latest valid checkpoint summary as the earliest session context, then replays only provider-visible events that occurred after that checkpoint. Raw events before the checkpoint remain in the JSONL file and remain readable for audit, diagnostics, export, and future tooling, but they are not sent to providers after the checkpoint except through the generated summary.

The checkpoint summary is generated through a dedicated compaction prompt markdown file loaded by the runtime prompt-template system. Repository defaults live under `prompts/`; user overrides use the same `MC_HOME` prompt override convention from ADR-0013. The prompt must instruct the model to preserve actionable user intent, decisions, files touched, commands/results, unresolved tasks, constraints, and known failures while excluding secrets and irrelevant chatter.

Compaction model selection is non-secret configuration under `settings.json`, aligned with ADR-0008. If compaction provider/model settings are absent, `/compact` inherits the active assistant provider/model. If both override fields are configured and non-blank, `/compact` uses that configured provider/model instead. Partial or blank override settings are invalid and fail with an actionable local diagnostic rather than falling back silently to an unrelated provider/model. The runtime must use existing provider readiness/auth boundaries for the selected compaction provider, including Codex OAuth versus custom-provider auth separation.

A checkpoint does not edit, delete, or reorder earlier events. Multiple checkpoints may exist; provider replay uses the latest valid checkpoint as the active barrier. Older checkpoints remain historical events. If a checkpoint event is malformed, replay ignores that checkpoint and uses the previous valid checkpoint or full structured replay, with a sanitized diagnostic.

This ADR refines ADR-0023 without superseding it. Full structured replay remains the default for sessions without a valid compaction checkpoint. After a checkpoint, full structured replay applies to the post-checkpoint suffix, with the checkpoint summary inserted as the durable context anchor for everything before it.

## Consequences

- **Positive:** Long sessions can continue without silent truncation or starting a new session.
- **Positive:** Users can audit the raw pre-compaction transcript because JSONL remains append-only.
- **Positive:** Provider requests after compaction have stable, testable cutoff semantics.
- **Positive:** Generated memory is visible as a distinct session checkpoint rather than hidden in the system prompt or cache.
- **Negative:** The summary is lossy and can omit details the next model turn may need.
- **Negative:** Replay builders, serializers, and session readers need checkpoint-aware ordering and validation.
- **Negative:** Users need valid readiness/auth for the selected compaction provider/model before `/compact` can run.
- **Follow-on constraints:** Do not add automatic compaction unless a future ADR accepts silent/threshold-triggered lossy memory.
- **Follow-on constraints:** Do not use checkpoint summaries as credentials, auth metadata, or a replacement for raw session audit logs.

## Implementation Impact

- **Session persistence:** Add an append-only compaction checkpoint event type with sanitized summary text and non-secret metadata such as provider id, model id, checkpoint timestamp, and a source range marker or digest. Keep credentials, bearer headers, OAuth tokens, API keys, account ids, auth codes, and raw provider response bodies out of the event.
- **Replay/context:** Update the conversation replay builder so the latest valid checkpoint becomes a hard cutoff. Emit one provider-visible summary context item before replaying post-checkpoint events. Preserve local-only filtering for diagnostics, hooks, session titles, and cache telemetry.
- **Agent request assembly:** Build compaction requests using current session content and the dedicated compaction prompt, then append the checkpoint only after a successful summary response. Future assistant turns consume the checkpoint through normal provider request construction, not by mutating the base system prompt.
- **Commands:** Add `/compact` through the shared command registry so classic shell and Mission Control command discovery stay consistent. The command should report whether a checkpoint was written and which session it applies to.
- **Settings:** Add typed non-secret compaction configuration to `settings.json`, including optional provider/model override fields. If omitted, compaction inherits the active assistant provider/model; if present, both fields must be non-blank. Preserve CLI/env/settings/default precedence if equivalent process overrides are introduced.
- **Prompts:** Add a repository default compaction prompt markdown file under `prompts/` and support the same user-over-repo override semantics used by existing runtime prompt templates.
- **Provider boundary:** Reuse existing provider readiness, auth, timeout, streaming, and redaction behavior. Do not route custom-provider API keys into Codex or Codex OAuth tokens into custom providers.
- **Migration/ops:** Existing sessions without checkpoints continue to replay under ADR-0023. Existing historical compaction-like events are not trusted unless they match the new checkpoint schema.

## Verification

- **Automated:** Add session persistence tests proving checkpoint events append, round-trip, preserve raw earlier events, and reject or ignore malformed summaries without exposing secrets.
- **Automated:** Add replay tests proving the latest valid checkpoint is the cutoff, older raw events are omitted from provider input, post-checkpoint user/assistant/tool records remain ordered, and sessions without checkpoints still use full structured replay.
- **Automated:** Add provider request tests proving the checkpoint summary appears as the earliest session context and not as a mutation of the base system prompt.
- **Automated:** Add settings tests proving compaction inherits the active provider/model when overrides are absent, accepts a complete non-secret provider/model override, and never reads or writes credential material in `settings.json`.
- **Automated:** Add prompt-template tests proving the compaction prompt resolves from user override first and repository default second.
- **Automated:** Add command-registry and shell/TUI routing tests proving `/compact` is discoverable and invokes the shared compaction path.
- **Manual:** In an isolated `MC_HOME`, run a session with multiple tool turns, invoke `/compact`, restart, resume the session, and inspect debug-safe request construction or test fakes to confirm only the summary plus post-checkpoint events are sent.

## Notes

Compaction is generated memory, not proof. If the exact pre-checkpoint conversation matters, inspect the raw session JSONL. Future work that wants editable summaries, automatic compaction, cross-session memory, or compaction of repository context needs a separate decision.

## Status History

- 2026-05-27: Accepted
- 2026-07-11: Superseded by ADR-0052 for physical session-history handling required by Issue #312.
