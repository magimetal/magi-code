# PRD-0075: Opt-in Automatic Session Compaction

- **Status:** Superseded by PRD-0078
- **Date:** 2026-08-09
- **Author:** Magi Metal
- **Related:** [PRD-0050](0050-session-compaction-slash-command.md); [PRD-0062](0062-real-time-message-steering-mission-control-tui.md); [ADR-0055](../adr/0055-opt-in-post-turn-session-auto-compaction.md)
- **Supersedes:** N/A

## Problem Statement

Long primary-agent sessions currently stop at the context threshold unless the user invokes `/compact` before the next request. Manual compaction remains useful, but it requires users to monitor context usage and interrupt active work at the right boundary. Missing that boundary can leave an otherwise healthy persisted session unable to continue without manual recovery.

Users need an opt-in mode that reuses durable physical compaction after a clean completed turn, then continues the same task without silently truncating history. Automatic behavior must preserve explicit user steering, remain limited to persisted primary sessions, and fail without corrupting the active replay boundary.

## User Stories

- As a user running a long primary-agent session, I want to opt into automatic compaction with an explicit percentage or token trigger so work can continue before the next request exceeds model capacity.
- As a user, I want automatic compaction to preserve immutable history and show runtime continuation as automatic so generated memory and runtime-authored input remain auditable.
- As a Mission Control user who queued steering during a run, I want my pending message to replace fallback `continue` so current user intent wins.
- As a user diagnosing provider or persistence failures, I want compaction failure to stop safely at a completed turn with no fabricated continuation or ambiguous checkpoint state.

## Scope

### In Scope

- Add non-secret `compaction.auto` configuration. Missing/default config is disabled. Enabling requires `enabled: true` and exactly one of `threshold_percent` (`1..=100`) or `threshold_tokens` (`>0`); both thresholds are invalid.
- Evaluate automatic compaction only at clean primary-agent boundaries: after a successfully completed turn or after a settled tool lifecycle before its provider continuation, with required persistence complete and no cancellation, incomplete response, failed turn, reasoning-only recovery, TTSR retry, or unsafe tool progress.
- Limit automatic compaction to normal persisted primary sessions with context budgeting enabled. Exclude `--no-session`, subagents, session-title jobs, vision/tool-internal provider calls, and compaction provider request itself.
- Project the actual next provider request. Settled tool boundaries include pending steering without persisting or acknowledging it; completed-turn boundaries use pending steering when present, otherwise literal lowercase `continue`. Percentage trigger compares projection with active model maximum; token trigger compares projection with configured fixed count. Trigger at or above configured boundary.
- Reuse `/compact` provider/model selection, prompt, summary validation, active-primary rotation, immutable history archive, and replay-boundary behavior.
- After successful automatic compaction, append and submit one provider-visible continuation. With no queued steering, persist and submit literal `continue` with `user_input.origin = "automatic_compaction"`; UI labels it `automatic`. With pending steering, persist and submit existing collapsed steering message instead.
- Preserve pending-steering order and precedence: queued user steering replaces fallback `continue`, and is acknowledged only after durable persistence.
- Surface bounded, sanitized success/failure diagnostics. Any failure stops before provider continuation and preserves last authoritative session state.
- Keep `/compact [custom instructions]` available as explicit user command; manual compaction does not synthesize automatic continuation.
- Add focused tests and update settings, session, README, PRD, and ADR documentation.

### Out of Scope

- Enabling automatic compaction by default; lossy generated memory requires explicit user consent.
- Automatic compaction for non-persisted runs, subagents, or secondary/internal model requests.
- Compaction during streaming, while tools are running, after cancellation/failure, or from partial provider output.
- Silent truncation, recent-history slicing, deletion of immutable archives, or provider-visible archive replay.
- Turn-count triggers, reserve-derived automatic triggers, multiple simultaneous triggers, or dynamic trigger selection.
- Multiple automatic continuations, retries, or fallback models after one failed automatic-compaction attempt.
- Changing manual `/compact` custom-instruction behavior or adding editable summaries.

## Acceptance Criteria

- [x] `compaction.auto` is typed, non-secret, and disabled when missing/default or when `enabled` is false.
- [x] Enabling requires exactly one trigger: `threshold_percent` accepts `1..=100`; `threshold_tokens` accepts values `>0`; neither while enabled, both together, zero tokens, and percentage outside range fail validation.
- [x] Automatic mode is honored only for persisted primary-agent sessions with context budgeting enabled.
- [x] Eligibility is checked after successfully completed clean turns and after settled tool lifecycles before another provider request.
- [x] No automatic compaction runs for `--no-session`, subagents, internal provider jobs, cancelled/failed/incomplete turns, or compaction requests.
- [x] Projection includes provider-visible current state and static, subagent, and dynamic tool schemas; settled tool boundaries also include observed pending steering, while completed-turn boundaries use pending collapsed steering when available or literal lowercase `continue`.
- [x] Percentage trigger uses projected next-request tokens divided by active model maximum; token trigger uses fixed projected-token count; trigger occurs at or above configured boundary, not at `max_tokens - reserve_tokens`.
- [x] Below-trigger turns finish without compaction or synthetic input. After compaction, projection must fall below same trigger before continuation is sent.
- [x] Successful automatic compaction uses existing compaction provider/model resolution and produces same validated checkpoint, immutable history rotation, and active-primary replay boundary as `/compact`.
- [x] With no pending steering, success durably appends and submits literal `continue`; persisted event is `user_input` with `origin = "automatic_compaction"`, and UI labels prompt `automatic`.
- [x] If steering is pending after compaction, ordered collapsed steering message is durably appended and submitted instead of fallback `continue`.
- [x] Pending steering is acknowledged only after session append succeeds; concurrent later message remains queued.
- [x] Automatic compaction never loops recursively without new provider-visible growth and is capped at four attempts per top-level run.
- [x] Summary generation, validation, archive, replacement, continuation persistence, cancellation, or provider failure emits bounded sanitized diagnostic, sends no fallback continuation request, and leaves valid authoritative active session.
- [x] Failure before checkpoint commit leaves old primary JSONL authoritative; continuation-append failure after checkpoint commit leaves new checkpoint authoritative and sends no provider request.
- [x] Manual `/compact` remains explicit and never adds automatic continuation solely because `compaction.auto.enabled` is true.
- [x] README and feature docs explain exact config shape and validation, trigger math, eligibility, clean-turn timing, literal persisted continuation, automatic UI label, steering precedence, physical history preservation, and failure behavior.

## Technical Surface

- **Agent loop (`src/agent/`):** Detect eligible clean boundaries, project next request against configured percentage/fixed-token trigger, coordinate automatic compaction, and resume with steering or fallback `continue` without recursive triggering.
- **Compaction (`src/compaction.rs`):** Reuse summary generation, provider/model resolution, request-fit validation, cancellation, and physical checkpoint rotation for manual and automatic callers.
- **Session replay/persistence (`src/sessions/`, `src/context/`):** Persist literal `continue` as `user_input` with `origin = "automatic_compaction"` and retain atomic primary/history authority rules.
- **Configuration (`src/config/settings.rs`):** Define default-disabled `compaction.auto` with exclusive validated percentage/token triggers in typed settings and generated JSON Schema while retaining provider/model validation.
- **Mission Control steering (`src/agent/steering.rs`, `src/tui/`):** Label fallback prompt `automatic`; preserve collapsed-message order, durable-before-ack behavior, and steering precedence over fallback.
- **Output/docs/tests:** Add bounded lifecycle diagnostics, focused automatic-compaction coverage, and user-facing configuration/runtime documentation.
- **Related ADRs:** [ADR-0055](../adr/0055-opt-in-post-turn-session-auto-compaction.md) supersedes ADR-0052 and records automatic scheduling, continuation, and failure architecture.

## UX Notes

Automatic compaction is visible maintenance, not silent history loss. Success identifies session compaction and continuation. Runtime submits literal lowercase `continue`, persists `origin = "automatic_compaction"`, and UI displays `you [automatic]: continue`, distinct from text typed by user.

When steering exists, user sees normal steering label/content and no fallback `continue`. Failure copy names safe stage category, states whether old primary or new checkpoint remains authoritative, and states no automatic continuation was sent. Suggested recovery: retry normal input, run `/compact`, choose/fix compaction provider settings, or start `/new`.

## Open Questions

- None for v1. Configuration shape, percentage/fixed-token trigger math, eligibility, literal continuation, UI label, steering precedence, and failure authority are fixed by ADR-0055.

## Revision History

- 2026-08-09: Active requirements created for implementation; linked accepted ADR-0055.
- 2026-08-09: Corrected approved configuration to `compaction.auto` with exclusive percentage/token triggers and aligned literal continuation persistence versus automatic UI labeling.
- 2026-08-09: Completed implementation and verification; exact request projection includes enabled tool schemas, and post-checkpoint normal context overflow stops before continuation.
- 2026-08-23: Superseded by PRD-0078, which expands the eligible persisted scope to child sessions and defines dual percentage/token first-hit behavior.
