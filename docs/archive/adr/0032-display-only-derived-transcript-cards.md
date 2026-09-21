# ADR-0032: Display-Only Derived Transcript Cards

- **Status:** Accepted; TachyonFX effect-target details removed by ADR-0040
- **Date:** 2026-05-31
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0058](../prd/0058-mission-control-transcript-card-timeline.md); [ADR-0007](0007-opt-in-ratatui-mission-control-tui.md); [ADR-0009](0009-reusable-terminal-markdown-and-syntax-highlighting.md); [ADR-0023](0023-use-full-structured-conversation-replay-for-session-continuity.md); [ADR-0040](0040-remove-tachyonfx-from-mission-control.md); [`src/tui/render/transcript.rs`](../../src/tui/render/transcript.rs); [`src/tui/state/mod.rs`](../../src/tui/state/mod.rs); [`src/tui/`](../../src/tui/)
- **Supersedes:** None

## Context

Mission Control currently renders the transcript from prefix-coded strings held in `MissionControlState.transcript` and rendered in `src/tui/render/transcript.rs`. Entries such as `you:`, `tool:`, `thinking:`, `session:`, and diagnostics are parsed back into labels and bodies with helper functions, then projected into Ratatui lines. That kept the initial TUI simple, but it makes a richer card/timeline transcript brittle because visual meaning is encoded in string prefixes instead of typed display roles.

Mission Control already has stronger display-only structures elsewhere: the activity tree and selected detail track tool/subagent lifecycle, previews, final status, metadata, and nested relationships through activity events. Earlier versions of this ADR also referenced TachyonFX effect targets; ADR-0040 removed that effect subsystem, so those references are historical only and no longer current implementation guidance.

The transcript revamp crosses the ADR trigger threshold because it alters the TUI rendering architecture and likely introduces a typed transcript card/timeline view model. The decision must preserve the existing architectural boundaries: provider response items, tool-call continuation, session JSONL events, replay semantics, and output events remain the semantic source of truth. Rich cards are a display projection, not a session migration.

## Decision Drivers

- Replace brittle prefix-string rendering with typed display roles for cards, timeline markers, tool rows, assistant content, user prompts, diagnostics, and status context.
- Preserve provider/session semantics exactly: no JSONL migration, no provider payload shape change, no tool-result continuation change.
- Keep Mission Control display state local to `src/tui/` and derived from existing output/activity/session state.
- Reuse existing activity lifecycle/detail state for tool and subagent richness instead of duplicating runtime truth in transcript rendering.
- Keep Markdown/code/diff rendering reusable through the existing `src/rendering/` boundary.
- Keep scroll, selection, wrapping, redaction, and transcript cache behavior deterministic and testable.
- Historical TachyonFX target support from the original ADR text is removed by ADR-0040; current transcript cards are static Ratatui rendering only.

## Options Considered

### Option A: Continue prefix-string transcript rendering and add richer styling around it

- Pros: Smallest immediate code movement; preserves current `MissionControlState.transcript` cache shape; low migration risk.
- Cons: Card semantics remain inferred from strings; tool/subagent status needs more ad hoc parsing; future transcript features keep accumulating prefix rules.

### Option B: Migrate sessions and provider-visible transcript records to a typed card schema

- Pros: One canonical typed structure for storage, replay, and UI; cards could be reconstructed exactly after restart.
- Cons: Changes persistence and provider-continuation contracts for a visual revamp; risks invalid tool-call replay; requires migration/backcompat work unrelated to TUI rendering.

### Option C: Derive typed transcript cards as a display-only view model from existing TUI state

- Pros: Gives renderer typed roles and stable display IDs while preserving provider/session semantics; can link to activity IDs and detail previews; keeps rich UI isolated behind Mission Control; allows caching and focused tests without schema migration.
- Cons: Adds another display projection layer; requires careful invalidation and consistency with existing transcript/activity reducers.

### Option D: Make the activity tree the canonical timeline and reduce the transcript to assistant/user text only

- Pros: Avoids duplicate tool lifecycle display; leans on already typed activity state.
- Cons: Loses narrative transcript continuity; makes tool results harder to read inline with assistant turns; does not meet rich card/timeline transcript goal.

## Decision

Chosen: **Derive typed transcript cards as a display-only view model from existing TUI state**.

Mission Control should render the revamped transcript from a private typed card/timeline projection derived from existing `MissionControlState` transcript entries, activity nodes, active tool/subagent transcript state, context/status data, and output-event reducer state. The projection may be cached inside display-only TUI state, but it must be recomputable from current in-memory state and must not become a persisted session format or provider-visible request format.

The card model should represent display roles explicitly: user prompt, assistant response, thinking summary, tool activity/result, subagent activity, diagnostic/error, session/system metadata, context usage, separators, and empty states. Cards should carry stable display IDs based on transcript index and activity IDs where available. Those IDs are for scroll anchoring and selection only; they are not durable session IDs.

The renderer should consume cards and produce Ratatui lines/blocks with semantic styles, timeline connectors, compact metadata, and Markdown/code/diff rendering through `src/rendering/`. Tool and subagent cards should link to existing activity tree/detail data rather than re-parsing final preview text as a new source of truth.

Provider, session, and tool semantics must remain unchanged. `OutputEvent` handling may feed the same display state it already feeds today, but rich card labels, timeline glyphs, selection anchors, and render caches must not enter JSONL sessions, provider payloads, tool results, hook records, or classic/print output. TachyonFX target rectangles and related effect state from the original ADR are removed by ADR-0040 and remain historical only.

## Consequences

- **Positive:** Transcript rendering gains typed semantics for cards and timeline rows without changing stored sessions or provider request construction.
- **Positive:** Tool/subagent cards can show richer lifecycle/status data by linking to existing activity state instead of parsing flat strings.
- **Positive:** Tests can validate card projection separately from Ratatui drawing and avoid brittle full-screen snapshots.
- **Negative:** TUI state gains a derived projection/cache layer that must be invalidated when transcript, activity, selection, wrapping, or focus changes.
- **Negative:** During transition, prefix-string transcript entries may still exist as reducer input until the projection fully owns display semantics.
- **Negative:** Visual restart fidelity remains bounded by existing session replay/display reconstruction, not by storing card layout state.
- **Follow-on constraints:** Do not persist card structs, timeline glyphs, selection anchors, render caches, or card expansion state into session JSONL.
- **Follow-on constraints:** Do not change provider replay, tool-call/result ordering, hook visibility, or classic/print output as part of the visual transcript revamp.
- **Follow-on constraints:** Redaction must happen before text is projected into card labels, metadata, previews, or card text.

## Implementation Impact

- **TUI state/projection (`src/tui/state/`, possible `src/tui/transcript_view.rs`):** Add a private derived card/timeline view model and cache. Invalidate it from existing transcript/activity cache invalidation paths. Keep it display-only and crate-private.
- **Transcript reducer (`src/tui/state/mod.rs`, `src/tui/transcript.rs`):** Continue consuming existing `OutputEvent` and activity state. Prefer building typed card inputs from reducer state; avoid widening provider/session events to satisfy UI-only layout needs.
- **Transcript renderer (`src/tui/render/transcript.rs`):** Replace prefix-line assembly as the primary render path with card/timeline rendering. Preserve scroll math, wrapping, selection text extraction, empty-state behavior, and context/cancel/status titles.
- **Activity integration (`src/tui/activity*`, `src/tui/state/activity_state.rs`):** Reuse activity IDs, statuses, metadata, previews, and selected-detail rendering for tool/subagent cards. Do not create a second lifecycle tracker with conflicting status truth.
- **Rendering boundary (`src/rendering/`, `src/tui/render/`):** Continue using the existing Markdown/code/diff display renderer for assistant bodies and detail-like card content. Add only semantic card-to-style mapping inside TUI rendering.
- **Static rendering (`src/tui/render/transcript.rs`):** Current post-ADR-0040 implementation has no TachyonFX effect targets or assistant reveal layer; transcript cards remain static display-only rendering.
- **Provider/session/runtime (`src/output.rs`, `src/sessions/`, `src/providers/`, `src/agent/`):** No schema migration or semantic contract change expected. Only add event fields if implementation proves they are already runtime-semantic, not just visual decoration.
- **Docs:** If the implementation changes user-visible Mission Control behavior or settings, update README/config docs in the implementation change. This ADR alone changes only governance documentation.

## Verification

- **Automated:** Add projection tests proving user, assistant, thinking, tool, subagent, diagnostic, error, session, and empty-state inputs produce expected card roles and stable display IDs.
- **Automated:** Add isolation tests proving card structs, timeline glyphs, render caches, selection anchors, and card expansion state are not serialized into JSONL sessions or provider payloads.
- **Automated:** Add regression tests proving provider response item ordering, tool-call/result continuation, duplicate tool-call suppression, and structured session replay behavior remain unchanged.
- **Automated:** Add TUI render tests using Ratatui `TestBackend` or focused line-level assertions for card layout, timeline markers, scroll overflow, wrapping, selection extraction, and small-terminal fallback.
- **Automated:** Add activity integration tests proving tool/subagent card status and detail links follow existing activity events and do not diverge from the activity tree.
- **Automated:** Add redaction tests proving sensitive text is sanitized before reaching card labels, metadata, previews, transcript output, or card text.
- **Manual:** In a real TTY, run Mission Control through user prompt, streaming assistant, completed assistant, successful/failing tool call, nested `parallel_subagents`, diagnostic/error, scrolling, selection/copy, and small terminal flows. Confirm card/timeline readability, terminal restoration, and unchanged provider/session behavior.
- **Manual:** Resume an existing session and confirm the transcript revamp reconstructs readable display from existing events without requiring a JSONL migration.

## Notes

This decision authorizes the rendering architecture, not a specific visual skin. Card borders, glyphs, and spacing may evolve as long as they remain display-only and bounded. TachyonFX effects originally mentioned here were removed by ADR-0040 and are not current guidance.

Practical invariant: provider/session events fly the ship; transcript cards are the cockpit display. Nice cockpit. Still not flight controls.

## Status History

- 2026-06-14: Updated after ADR-0040; TachyonFX effect-target and assistant-reveal details marked historical/removed, while display-only transcript card decision remains accepted.
- 2026-05-31: Accepted
