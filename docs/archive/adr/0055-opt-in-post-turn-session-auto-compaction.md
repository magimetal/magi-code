# ADR-0055: Opt-in Post-Turn Session Auto-Compaction

- **Status:** Superseded by ADR-0057
- **Date:** 2026-08-09
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0075](../prd/0075-opt-in-automatic-session-compaction.md); [PRD-0050](../prd/0050-session-compaction-slash-command.md); [PRD-0062](../prd/0062-real-time-message-steering-mission-control-tui.md); [ADR-0023](0023-use-full-structured-conversation-replay-for-session-continuity.md); [ADR-0037](0037-non-authoritative-session-metadata-index-sidecar.md)
- **Supersedes:** ADR-0052

## Context

ADR-0052 made explicit `/compact` physically bound active provider replay by rotating byte-preserved primary JSONL into immutable history. It deliberately retained ADR-0030's no-automatic-compaction constraint. Users must therefore anticipate context exhaustion and invoke `/compact` before another request crosses the configured threshold.

PRD-0075 adds explicit opt-in automatic compaction for long-running persisted primary sessions. This changes turn-loop scheduling and settings shape, and must define when lossy summarization is safe, how the provider run resumes, how Mission Control steering interacts with runtime-authored continuation, and which file remains authoritative after each failure stage.

## Decision Drivers

- Keep generated lossy memory disabled unless user explicitly opts in.
- Compact only at a clean boundary where provider/tool state is complete and durably representable.
- Reuse the proven physical rotation and immutable-history contract instead of creating a second compaction format.
- Continue active work automatically while making runtime-authored input visible and replay-safe.
- Preserve queued user steering as higher-priority intent than generic continuation.
- Keep failures atomic, diagnosable, bounded, and secret-safe.
- Exclude subagents, non-persisted runs, and internal provider jobs from autonomous session mutation.

## Options Considered

### Option A: Keep manual `/compact` only

- Pros: Preserves explicit control and existing ADR-0052 behavior; no autonomous lossy summary or continuation.
- Cons: Users must monitor context and can reach a hard failure between maintenance commands.

### Option B: Compact immediately before any oversized provider request

- Pros: Runs only when needed and can rescue a pending request.
- Cons: Trigger can occur after new user input or amid recovery state; ownership of that input and failure rollback become harder to explain; tool/stream state may not be clean.

### Option C: Opt-in compaction after clean turns, then continue explicitly

- Pros: Uses a stable completed boundary; keeps persisted state authoritative; permits physical rotation before new input; gives steering deterministic priority; makes automatic continuation auditable.
- Cons: Adds one summary request and one continuation request; automatic continuation can incur latency/cost and generated summary remains lossy.

## Decision

Chosen: **Opt-in compaction at clean primary-session boundaries, followed by explicit provider-visible continuation**.

`settings.json` gains nested `compaction.auto`: `enabled` plus optional `threshold_percent` and `threshold_tokens`. Missing/default config is disabled. Enabling requires exactly one threshold. Percentage accepts `1..=100`; fixed tokens accepts values greater than zero. Both thresholds are invalid. Existing `compaction.provider` and `compaction.model` resolution remains unchanged.

A clean boundary exists only after provider success with either complete assistant/action processing or a settled tool lifecycle, required session writes, and cancellation checks. At a settled tool boundary, scheduling runs before the next provider continuation. Failed, cancelled, incomplete, partial, TTSR/reasoning-only recovery, or unsafe-tool-progress states are ineligible. Subagents, `--no-session` runs, title generation, vision/tool-internal calls, compaction calls, and other secondary provider jobs are ineligible. Automatic scheduling also requires enabled context budgeting and a normal persisted primary session.

At an eligible boundary, runtime projects the actual next provider request. Tool boundaries include pending collapsed steering without persisting or acknowledging it; completed-turn boundaries use pending steering when present, otherwise literal lowercase `continue`. `threshold_percent` compares projected tokens with active model maximum; `threshold_tokens` compares projection with configured fixed count. Reaching or exceeding configured boundary triggers existing no-tools compaction using configured/inherited compaction provider/model and `prompts/compact.md`. This trigger is not derived from `max_tokens - reserve_tokens`.

Successful compaction keeps ADR-0052's storage guarantees: snapshot and validate summary first; under session locks, copy active primary byte-for-byte to immutable `.history/`; synchronize; atomically replace top-level primary with valid checkpoint; keep top-level primary as only provider replay source. Manual `/compact` uses same path but remains user-triggered and does not receive synthetic continuation.

After automatic checkpoint commit, runtime chooses exactly one continuation:

1. If steering is pending, observe ordered collapsed steering batch, durably append it as existing labeled user input, acknowledge only persisted prefix, and submit it. Do not append fallback `continue`.
2. Otherwise, durably append and submit literal lowercase `continue`. Persist event as `user_input` with `origin = "automatic_compaction"`; CLI and Mission Control render it as `you [automatic]: continue`. UI label is not provider message content.

Runtime projects compacted request against same configured trigger before sending continuation. New steering arriving after observed batch remains queued. Another automatic compaction requires subsequent provider-visible growth and a later clean boundary; same-run automatic compaction is capped at four attempts.

Failure authority follows commit stage:

- Before checkpoint commit, old primary remains authoritative; no continuation is appended or submitted.
- After checkpoint commit but before continuation append, new checkpoint primary remains authoritative; no provider continuation is submitted.
- After continuation append but before/during provider response, normal durable partial-turn and recovery rules apply; runtime must not invent another continuation or roll history backward.

All failures emit bounded sanitized local diagnostics. No automatic fallback model, retry loop, archive deletion, silent truncation, or hidden continuation is allowed.

## Consequences

- **Positive:** Opted-in persisted primary sessions can cross context boundaries without manual timing.
- **Positive:** Automatic lossiness and runtime-authored continuation remain visible, durable, and replayable through typed origin metadata and automatic UI label.
- **Positive:** Users can choose percentage of active model maximum or explicit fixed token trigger.
- **Positive:** Existing compaction checkpoint, physical rotation, archive exclusion, and provider/auth boundaries stay shared with `/compact`.
- **Positive:** Pending user steering wins over fallback runtime intent without risking acknowledgement before persistence.
- **Negative:** Automatic mode adds provider calls, latency, token cost, and lossy-summary risk.
- **Negative:** Turn orchestration needs explicit clean-boundary, threshold, continuation-source, and staged-failure state.
- **Follow-on constraints:** Do not broaden automatic mutation to subagents/non-persisted/internal runs without another decision. Do not identify automatic continuation by display text alone; persist explicit typed metadata. Keep archives provider-invisible and non-authoritative for active replay.

## Implementation Impact

- **Agent orchestration:** Add post-clean-turn eligibility and projection against configured percentage/fixed-token trigger, invoke shared compaction, then continue with one durable user item. Guard against nested/repeated automatic compaction.
- **Compaction/session persistence:** Keep ADR-0052 rotation ordering. Persist fallback as literal `continue` with `user_input.origin = "automatic_compaction"`; preserve staged failure authority.
- **Replay/steering:** Use typed origin for automatic UI labeling. Preserve durable-before-ack steering and concurrent append behavior.
- **Configuration:** Extend `CompactionSettings` with default-disabled `auto`; validate exactly one percentage (`1..=100`) or fixed-token (`>0`) trigger when enabled and reject both; include generated schema, serde/default tests, README, and feature docs. Existing files need no migration.
- **Output:** Distinguish automatic compaction success, failed stage, steering continuation, and automatic fallback prompt without exposing raw paths, provider bodies, credentials, or archive names as stable API.
- **Migration/ops:** No session migration. Existing settings remain manual-only. Existing and newly rotated histories retain ADR-0052 layout and pruning lifecycle.

## Verification

- **Automated:** Test missing/default-disabled config, explicit opt-in, exclusive threshold validation, generated schema, and existing provider/model validation.
- **Automated:** Test eligibility exclusions for no-session, subagent/internal, disabled context budgeting, cancellation, provider failure, incomplete response, unsafe tool progress, and unsettled tool state.
- **Automated:** Test percentage against active model maximum, fixed-token boundary, pending continuation content, and below/at-threshold behavior.
- **Automated:** Test shared physical rotation, summary/checkpoint validation, archive exclusion, and manual `/compact` no-continuation behavior.
- **Automated:** Test literal `continue` persistence with `origin = "automatic_compaction"`, automatic UI label, steering precedence, durable-before-ack, concurrent queued steering, post-compaction threshold check, and no recursion without new growth.
- **Automated:** Inject failures before checkpoint, after checkpoint, during continuation append, and during resumed provider stream; assert authoritative file and provider-call count at each stage.
- **Manual:** In isolated `MC_HOME`, enable percentage or fixed-token trigger, drive persisted primary session across low test threshold, inspect visible compaction plus `you [automatic]: continue`, restart/resume, and verify provider replay uses checkpoint plus suffix only. Repeat with queued Mission Control steering and forced compaction-provider failure.

## Notes

Automatic compaction is generated memory, not exact history. Immutable archives remain local audit records and are never normal provider input. `/compact [custom instructions]` remains available when user wants control over timing or summary emphasis; `/new` remains clean-session reset.

ADR-0052 remains historical source for physical rotation rationale. This ADR carries that storage decision forward while replacing its manual-only/no-automatic constraint.

## Status History

- 2026-08-09: Accepted; supersedes ADR-0052 by retaining physical history rotation and adding opt-in post-clean-turn automatic compaction and continuation.
- 2026-08-09: Corrected approved settings shape and trigger contract; clarified literal `continue` payload, typed persistence origin, and automatic UI label.
- 2026-08-11: Clarified that settled tool continuations are clean boundaries, required non-failure compaction handoff state, and bounded repeated compaction after new provider-visible growth.
- 2026-08-23: Superseded by ADR-0057, which extends the eligible persisted scope to child sessions and defines dual percentage/token first-hit behavior.
