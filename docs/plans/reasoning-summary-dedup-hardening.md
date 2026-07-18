# Reasoning-summary deduplication hardening plan

Status: Ready for implementation
Objective: stop intermittent duplicate reasoning summaries in Mission Control activity detail and transcript without collapsing legitimate distinct reasoning items.

## Findings and design constraints

- Observed: `StreamParser` emits `ProviderEvent::ReasoningSummaryComplete(String)` with text-only identity; raw Responses items already contain `rs_*` IDs in `src/providers/stream/mod.rs`.
- Observed: `TuiOutputSink::emit_primary_reasoning_summary_lines` always asks `ReasoningSummaryGroup` for `reasoning/1`; the group accumulates every completion in `src/tui/events/mod.rs` and `src/tui/activity.rs`.
- Observed: transcript completion reconciliation in `MissionControlState::reconcile_thinking_summary` falls back to prefix/suffix/text matching after active index loss in `src/tui/state/output_events.rs`.
- Observed: deltas are best-effort; completion events are critical in `src/tui/events/delivery.rs`.
- Inferred: exact-text global dedupe would delete valid rapid reasoning items, including distinct items with equal text.
- Non-goals: no async redesign, no dependency, no provider-wide text dedupe, no merging activity and transcript surfaces, no broad session rewrite.

## Recommended event contract

Change the internal normalized contract, not provider-specific JSON:

- Replace text-only completion payload with a small internal value carrying `text`, optional stable `item_id`, and logical `turn_id`/request identity.
- `StreamParser` derives `item_id` from reasoning response item `id` (`rs_*`) and carries it through `ProviderEvent`.
- `ProviderEvent` remains crate-private in practice; `OutputEvent` and persisted `SessionEventKind::ReasoningSummary` gain optional fields, for example `{text, item_id, turn_id}`.
- Legacy records with only `text` remain readable. Fallback identity is scoped to one logical request/turn and completion sequence, never session-global text.
- Keep same text from different item IDs as distinct records. Same item ID may reconcile repeated provider lifecycle notifications.

Compatibility impact: optional fields are additive to JSONL. Existing sessions hydrate through generated per-event fallback IDs. No migration command or dependency required. Verify provider replay/context code continues ignoring `ReasoningSummary` for provider-visible context.

## Priority 1 — immediate bug fix: identity-based activity grouping

### What / where

1. Update `src/providers/stream/mod.rs` and `src/providers/stream/reasoning.rs` around `ProviderEvent`, `StreamParser::reconcile_reasoning_summary_complete`, `reasoning_summary_text`, and response-item parsing. Emit completion records with item identity when available. Deduplicate repeated completion notifications only by item identity plus logical attempt; retain text-only fallback only inside one parser attempt.
2. Update `src/agent/provider_stream.rs`, `ProviderEventCollector::collect_provider_events`, and session persistence payload creation. Forward identity to `OutputEvent::ThinkingSummaryComplete` and persist optional identity/turn fields. Preserve critical completion delivery.
3. Update `src/output/events.rs` `OutputEvent::ThinkingSummaryComplete` to carry optional identity metadata. Keep field optional for old providers/tests.
4. Update `src/tui/events/mod.rs` `TuiOutputSink` and `src/tui/activity.rs` `ReasoningSummaryGroup`. Replace fixed `reasoning/1` plus one global line buffer with per-logical-turn/per-item state. A completion for new `rs_1` starts or updates one activity node; `rs_2` starts another even when text matches. Repeated `rs_1` completion replaces/reconciles same node rather than appending.
5. Update `src/tui/sessions/history.rs` to hydrate optional persisted identity and create deterministic legacy fallback IDs from event order scoped to the hydrated turn. Do not use summary text as ID.

### Why

Stable identity makes activity grouping independent of timing and prevents rapid distinct items from accumulating into one misleading node. It also makes retries and repeated provider notifications deterministic.

### Acceptance criteria

- Two completions with IDs `rs_1` and `rs_2`, same or different text, produce two activity nodes.
- `rs_1` emitted through item-done and response-completed paths produces one node with final text.
- Completion with dropped deltas still produces one complete activity node.
- No activity node uses fixed `reasoning/1` for all items in a turn.
- Same text in separate IDs is never removed.
- Existing text-only session records still display once.

### Guardrails

- Do not dedupe by text across IDs, turns, attempts, or surfaces.
- Do not make activity updates best-effort; completion remains critical.
- Do not expose provider IDs in provider-visible prompts or durable fields beyond optional local display/session metadata already allowed.
- Keep blocking channel/thread architecture unchanged.

### Focused tests

- `src/providers/stream/mod.rs`: item-done plus response-completed same `rs_1`; `rs_1` and `rs_2` equal text; completion after delta; completion without delta; separate parser attempts do not collapse equal text.
- `src/agent/provider_stream.rs` or nearby module tests: identity survives provider event → output event → persisted JSON payload.
- `src/tui/events/mod.rs`: two IDs create two activity IDs; repeated ID updates one; legacy missing ID gets deterministic distinct fallback.
- `src/tui/activity.rs` and existing subagent/activity tests: grouping boundaries and metadata counts.
- `src/tui/sessions/history.rs`: legacy and identity-bearing history hydration.

## Priority 2 — immediate bug fix: deterministic transcript reconciliation

### What / where

Update `src/tui/state/output_events.rs` methods `apply_output_event`, `append_thinking_delta`, `append_thinking_visible_delta`, and `reconcile_thinking_summary`, plus reconciliation helpers in `src/tui/transcript.rs` if needed.

Track active reasoning row by logical reasoning identity, not only mutable transcript index. On completion:

1. If matching identity row exists, replace it with sanitized final text.
2. Else if active row belongs to same identity, replace it.
3. Else append one final row.
4. Clear active reasoning state after reconciliation.

Retain prefix/suffix matching only as a legacy fallback when no identity exists, and constrain it to the current stream segment. Never replace an unrelated prior reasoning row solely because text matches.

### Why

A stale index is a state-location failure. Identity gives completion a deterministic target; final completion remains authoritative when deltas dropped.

### Acceptance criteria

- Sequence `delta("draft") → stale-index mutation → complete("final")` leaves exactly one `thinking: final` row.
- Sequence `complete("final")` with no delta appends exactly one row.
- Sequence `delta("draft") → complete("draft plus")` replaces, never appends duplicate.
- Two same-text reasoning items retain two transcript rows when identities differ.
- Assistant completion remains unaffected and still reconciles after dropped assistant deltas.

### Guardrails

- Do not globally scan and dedupe transcript text.
- Do not treat a preceding row from an earlier turn as active.
- Preserve sanitization, cache invalidation, transcript index-base adjustment, and redaction behavior.

### Focused tests

Add state tests for each trigger sequence above, including bounded-channel simulation where delta is absent and completion is present. Assert exact transcript rows and activity links, not only rendered text.

## Priority 3 — hardening: attempt and turn boundaries

### What / where

1. `src/agent/provider_stream.rs`: assign/forward logical request/turn identity already available as `request_sequence`; distinguish retry/attempt identity where provider trace exposes it. Reset reasoning collector state only at explicit turn boundary, not on every completion.
2. `src/providers/stream/mod.rs`: scope parser completion bookkeeping to item ID plus attempt; preserve distinct reasoning items from one response. Keep parser-local exact-string suppression only for duplicate lifecycle notifications of same item.
3. `src/tui/events/mod.rs`: reset reasoning group state at explicit turn/run boundary and namespace generated fallback IDs by activity namespace plus turn sequence.
4. `src/tui/state/output_events.rs`: make identity boundary explicit when user prompt, tool lifecycle, session header, diagnostic, or other hard boundary calls `finish_hard_stream_boundary`.

### Acceptance criteria

- Same summary text from retry attempt or later turn remains visible as distinct reasoning item unless stable identity proves it is same item.
- A tool boundary cannot cause next reasoning completion to update prior reasoning transcript row.
- Generated fallback IDs are deterministic within one hydration/run and do not collide across namespaced runs.

### Guardrails

- Do not infer item identity from text, timing, or array position when provider ID exists.
- Do not alter retry policy, semantic timeout policy, or stream ordering.

### Focused tests

Parser tests for repeated item IDs across notifications, equal text across IDs, equal text across attempts, and hard-boundary reset. TUI tests for prompt/tool boundary between reasoning items and activity namespace collision.

## Priority 4 — hardening: hydration idempotence

### What / where

`src/tui/sessions/history.rs::hydrate_session_history` currently relies on callers creating/resetting fresh state. Make the contract explicit and test it. Preferred minimal implementation: hydrate into a fresh `MissionControlState` snapshot as already done by `src/tui/sessions/commands.rs::hydrate_session_history_snapshot`; if direct calls must be supported, add a history-projection reset at function entry that clears transcript/activity/reconciliation-owned state without touching unrelated UI selection/modal state.

Do not dedupe hydrated events by text. Use persisted identity or deterministic legacy event IDs and update same identity exactly once during hydration.

### Acceptance criteria

- Hydrating identical event slice twice into fresh snapshots yields byte-for-byte equivalent transcript, links, and activity nodes.
- Replaying duplicate lifecycle records for same persisted item ID yields one logical item.
- Two persisted same-text items with different IDs remain distinct.
- Legacy text-only records remain readable without schema migration.

### Guardrails

- Do not silently discard malformed records; retain current tolerant diagnostics behavior.
- Do not reset live prompt/modal/focus state unless direct hydration API contract requires it.

### Focused tests

`src/tui/sessions/history.rs` and `src/tui/sessions/commands.rs`: snapshot equivalence, duplicate same-ID record, distinct same-text records, legacy records.

## Sequencing

1. Add/adjust event-contract tests and parser identity extraction.
2. Thread optional identity through provider collector, output event, persistence, and TUI sink.
3. Replace activity fixed-key grouping.
4. Replace transcript completion targeting and add stale-index/dropped-delta tests.
5. Add attempt/turn boundary hardening.
6. Confirm hydration idempotence and legacy fixtures.
7. Run formatting, focused filters, check, then full relevant suite if focused checks pass.

## Verification

- `cargo fmt --check`
- Focused provider stream tests: reasoning summary identity, repeated item lifecycle, equal-text distinct items, cross-attempt behavior.
- Focused TUI output reconciliation tests: dropped delta, stale index, same-text distinct IDs, hard boundaries.
- Focused activity grouping tests: multiple item IDs and fallback IDs.
- Focused history hydration tests: legacy records, duplicate same-ID records, snapshot equivalence.
- `cargo check`
- `cargo test --quiet` after focused tests pass.

No commands run during planning; implementation verification remains pending.

## Explicit rejection

Reject exact-text global dedupe. It would hide legitimate distinct reasoning items emitted rapidly by models such as gpt-5.6 and would make activity/transcript state depend on presentation text rather than protocol identity.
