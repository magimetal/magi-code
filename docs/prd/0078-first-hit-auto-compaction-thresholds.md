# PRD-0078: First-Hit Automatic Compaction Thresholds

- **Status:** Completed
- **Date:** 2026-08-23
- **Author:** Magi Metal
- **Related:** [ADR-0057](../adr/0057-first-hit-dual-threshold-auto-compaction.md); [PRD-0075](0075-opt-in-automatic-session-compaction.md)
- **Supersedes:** PRD-0075

## Problem Statement

Automatic compaction is already available as an opt-in safety valve, and persisted child sessions now need the same behavior as persisted primary sessions. Users also need to combine a model-relative percentage guard with a fixed token guard so whichever boundary is reached first protects the next request. The expanded scope must retain the existing checkpoint, replay, and safety boundaries.

## User Stories

- As a user with a long primary or child session, I want percentage-only, token-only, or combined automatic compaction thresholds so the first reached boundary keeps work moving.
- As a user, I want both configured values shown in diagnostics so I can understand the active policy.
- As a user, I want child compaction to preserve the parent session and continue only the child after its own checkpoint.
- As a user diagnosing a failure, I want existing persistence authority and bounded diagnostics to remain predictable.

## Scope

### In Scope

- Preserve default-off `compaction.auto` and validate percentage-only and token-only configurations; when enabled, require at least one valid threshold and allow both fields together.
- Apply OR / first-hit trigger behavior to projected next-request tokens. Percentage uses the active model maximum; fixed tokens use the configured count. With both thresholds, continuation uses `min(ceil(model_max_tokens * threshold_percent / 100), threshold_tokens)`.
- Maintain parity for eligible persisted primary and child sessions with context budgeting enabled. Run only at the existing clean completed-turn or settled tool-continuation boundaries. Child compaction rotates only the child JSONL and never the parent.
- Preserve the existing physical rotation, immutable archive, checkpoint, replay, durable continuation, steering precedence, failure authority, and no-unsafe-boundary rules.
- Keep combined threshold diagnostics/display, current user-facing configuration and session guidance, governance links, and focused unit/orchestration/integration coverage aligned.

### Out of Scope / Non-Goals

- Enabling automatic compaction by default or changing existing default settings.
- Adding new trigger types, including turn-count, time-based, reserve-derived, or other dynamic triggers.
- Changing JSONL/checkpoint/archive persistence, replay boundaries, continuation origin metadata, or parent/child session ownership.
- Moving compaction into streaming, active-tool, cancelled/failed/incomplete/recovery, non-persisted, internal-provider, or other unsafe boundaries.
- Changing manual `/compact`, adding fallback models/retries, or changing summary content controls.

## Acceptance Criteria

- [x] Missing/default configuration remains disabled; percentage-only and token-only settings remain valid; enabled settings require at least one valid threshold; both thresholds parse, validate, serialize, and round-trip.
- [x] Percentage and token conditions use OR / first-hit semantics, including percent-first, token-first, tie, exact-boundary, disabled, large-value, and ceil/minimum cases. Combined diagnostics display both configured values, and continuation uses the lower effective cutoff.
- [x] Eligible persisted primary and child sessions with context budgeting enabled compact only at existing clean boundaries. A child checkpoint rotates only the child JSONL and the child, not the parent, receives automatic `continue`.
- [x] Existing physical compaction, replay, persistence ordering, steering precedence, failure authority, bounded diagnostics, and unsafe eligibility exclusions remain covered.
- [x] Primary completed-turn orchestration is configured with both thresholds and asserts the combined trigger/display; child orchestration is configured with both thresholds and proves child compaction still triggers and continues.
- [x] README, configuration, session/context, subagent, ADR, PRD, index, and changelog guidance is synchronized, with superseded records preserved as history.

## Technical Surface

- **Configuration and policy:** `src/config/settings.rs` and `src/agent/runner.rs` retain threshold validation, display, OR / first-hit math, and `ceil`/`min` continuation policy.
- **Primary and child orchestration:** `src/agent/runner.rs` and `src/subagents/worker.rs` apply the same eligible-session policy while keeping child persistence isolated.
- **Persistence and replay:** Existing compaction/session paths remain authoritative; no format or archive migration is introduced.
- **Output and documentation:** Combined threshold diagnostics plus README and feature guidance describe both settings and primary/child parity.
- **Verification:** Unit cases cover policy boundaries; primary and child integration cases cover combined settings, trigger/continuation behavior, physical child-only rotation, and parent preservation; repository-wide checks cover links, formatting, compilation, tests, and clippy.
- **Related ADRs:** [ADR-0057](../adr/0057-first-hit-dual-threshold-auto-compaction.md) is authoritative; [ADR-0055](../adr/0055-opt-in-post-turn-session-auto-compaction.md) remains historical for the superseded primary-only policy.

## UX Notes

Automatic compaction remains visible maintenance, not silent history loss. A combined policy reports both configured thresholds, while an automatic continuation remains literal lowercase `continue` with `origin = "automatic_compaction"` and the existing `automatic` display label. Child continuation is local to the child session.

## Open Questions

- None.

## Revision History

- 2026-08-23: Completed; supersedes PRD-0075 with dual first-hit thresholds and persisted primary/child parity while preserving existing persistence and safety boundaries.
