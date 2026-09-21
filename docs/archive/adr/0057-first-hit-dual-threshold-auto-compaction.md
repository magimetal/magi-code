# ADR-0057: First-Hit Dual-Threshold Automatic Compaction

- **Status:** Accepted
- **Date:** 2026-08-23
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0078](../prd/0078-first-hit-auto-compaction-thresholds.md); [ADR-0055](0055-opt-in-post-turn-session-auto-compaction.md); [ADR-0052](0052-physical-session-history-rotation.md)
- **Supersedes:** ADR-0055

## Context

ADR-0055 established opt-in automatic compaction at safe primary-session boundaries, with physical history rotation, a durable checkpoint, and a visible continuation. The shipped child-session parity work now applies the same maintenance behavior to persisted child sessions without allowing a child to rewrite its parent. The threshold contract also needs to support users who want both a percentage guard and a fixed token guard.

This is a material change to the active scope and trigger decision, so ADR-0055 remains preserved as the historical primary-only decision and is superseded rather than rewritten.

## Decision Drivers

- Preserve opt-in, clean-boundary compaction and existing checkpoint/failure authority.
- Give persisted primary and child sessions the same maintenance policy without allowing child runs to mutate parents.
- Make combined percentage/token triggers deterministic, visible, and safe while reusing existing persistence paths.

## Options Considered

### Option A: Keep exclusive thresholds and primary-only scope

- Pros: Smallest change and preserves ADR-0055's simple configuration and eligibility boundary.
- Cons: Leaves child sessions without parity and cannot express two independent context guards.

### Option B: Allow both thresholds with precedence/one-wins semantics

- Pros: Supports combined configuration with an explicit priority rule.
- Cons: Makes one threshold arbitrarily irrelevant when the other is configured and adds precedence-specific policy cases.

### Option C: Allow both thresholds with OR / first-hit semantics

- Pros: Each configured guard remains meaningful; the first reached boundary is deterministic, with the lower effective cutoff for continuation.
- Cons: Adds combined-display and tie/math cases that require focused coverage.

## Decision

Automatic compaction remains opt-in and is current for **eligible persisted primary and child sessions** with context budgeting enabled. A child session is independently eligible; its compaction rotates only that child's JSONL under `sessions/subagents/` and never rewrites or compacts the parent session. Non-persisted runs and secondary provider jobs remain outside the scope.

`compaction.auto` preserves percentage-only and token-only configurations. When enabled, at least one valid trigger is required: `threshold_percent` is `1..=100`, and `threshold_tokens` is greater than zero. Both fields may be configured together.

The triggers use OR / first-hit semantics. The projected next provider request triggers compaction when either configured condition reaches its boundary: percentage compares projected tokens with the active model maximum, while fixed tokens compares projected tokens with the configured count. The continuation cutoff is the configured single threshold when only one is present. When both are present, it is:

```text
min(ceil(model_max_tokens * threshold_percent / 100), threshold_tokens)
```

This is a policy cutoff, not `max_tokens - reserve_tokens`. Diagnostics and user-facing compaction status retain the combined configuration as `<percent>% or <tokens> tokens`; single-threshold displays retain their existing form.

The physical compaction and eligibility safety from ADR-0055 is unchanged. Compaction runs only at clean completed-turn or settled tool-continuation boundaries after required persistence and cancellation checks. Streaming, active tools, failed/cancelled/incomplete or recovery states, unsafe tool progress, disabled context budgeting, missing sessions, and internal compaction/title/vision jobs remain ineligible. Primary steering still takes precedence over fallback continuation; child runs have no primary steering queue.

Persistence and failure authority are unchanged. Summary validation, session locking, byte-preserving immutable `.history/` rotation, checkpoint replacement, archive exclusion, durable `user_input` continuation with `origin = "automatic_compaction"`, bounded sanitized diagnostics, and the staged failure-authority rules remain shared with `/compact`: before checkpoint commit, the existing active file for the affected primary or child session remains authoritative; after checkpoint commit but before continuation append, the new checkpoint for that same session remains authoritative. A failed compaction sends no fallback continuation. Primary replay uses only the active primary checkpoint; child replay uses only the active child checkpoint.

## Consequences

- **Positive:** Users can select a percentage guard, a fixed-token guard, or both without changing the durable compaction format.
- **Positive:** Either threshold can protect a persisted primary or child session, and the visible combined display explains which policy is active.
- **Positive:** Child parity preserves the parent/child session boundary and reuses the existing physical checkpoint safety.
- **Negative:** Dual thresholds add policy and diagnostic cases, while automatic compaction still incurs provider calls, latency, token cost, and lossy-summary risk.
- **Follow-on constraints:** Do not add new trigger types, enable automatic mode by default, broaden eligibility into unsafe boundaries, or change session persistence without another decision.

## Implementation Impact

- **Agent orchestration:** Resolve one or both thresholds with OR / first-hit behavior and the lower effective continuation cutoff for both primary and child loops.
- **Compaction/session persistence:** Reuse the existing summary, physical rotation, checkpoint, archive, replay, and staged-failure paths; child jobs pass only their own session.
- **Output:** Preserve single-threshold labels and render both configured values in the combined threshold diagnostic.
- **Documentation and tests:** Keep README, configuration, session, and subagent guidance aligned; cover policy math, primary orchestration, child parity, persistence boundaries, and failure authority.

## Verification

- **Automated:** Validate missing/default-disabled settings, percentage-only and token-only settings, both-threshold parsing/schema round-trip, invalid values, combined display, OR / first-hit boundaries, tie behavior, disabled mode, large values, and ceil/minimum math.
- **Automated:** Exercise the completed-turn primary path with both thresholds and assert the combined trigger display; exercise the persisted child path with both thresholds and assert child compaction/continuation plus parent-session preservation.
- **Automated:** Retain physical rotation, archive exclusion, clean-boundary eligibility, recovery exclusions, continuation persistence, bounded diagnostics, and staged failure tests.
- **Repository:** Recheck governance indexes, cross-links, changelog references, current user documentation, formatting, compilation, tests, and clippy.

## Notes

ADR-0055 remains the historical primary-only decision. This ADR changes automatic-compaction scope and trigger policy; physical rotation, replay boundaries, and staged failure authority remain shared with the existing compaction path.

## Status History

- 2026-08-23: Accepted; supersedes ADR-0055 by extending current automatic compaction to eligible persisted primary and child sessions and allowing dual first-hit thresholds without changing physical checkpoint or failure authority.
