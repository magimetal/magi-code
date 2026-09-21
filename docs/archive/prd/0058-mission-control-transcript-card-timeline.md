# PRD-0058: Mission Control Transcript Card Timeline

- **Status:** Completed
- **Date:** 2026-05-31
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0005](0005-live-tui-streaming-assistant-tool-events.md), [PRD-0011](0011-assistant-markdown-code-rendering.md), [PRD-0014](0014-mission-control-tui-mouse-selection-copy-and-cursor-placement.md), [PRD-0048](0048-configurable-mission-control-tui-effects.md), [PRD-0049](0049-mission-control-advanced-tui-effects.md), [PRD-0056](0056-expose-codex-reasoning-summaries-and-thinking-usage-by-default.md), [PRD-0057](0057-add-tabbed-right-column-panes-to-mission-control-tui.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0029](../adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md), [ADR-0032](../adr/0032-display-only-derived-transcript-cards.md), [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md)
- **Supersedes:** N/A

> Historical status: issue #128 / ADR-0040 removed TachyonFX effects and the supported `tui.effects` setting. This PRD remains current for static transcript card/timeline behavior, while TachyonFX/card-effect requirements are historical only.

## Problem Statement

Mission Control transcript currently reads like a flat prefixed log. User prompts, reasoning summaries, tool calls, `parallel_subagents`, and assistant turns share mostly the same string-entry surface, so dense agent runs become hard to scan. Users can see that work happened, but not quickly reconstruct turn boundaries, tool/subagent nesting, or the difference between thinking, acting, and answering.

Users need the transcript to become a card/timeline surface: each turn should present prompt, reasoning, tools, subagent batches, and assistant output as distinct readable cards with stable ordering, wrap/scroll behavior, and copy-safe text. The revamp must remain display-only inside the Mission Control TUI and must not change provider payloads, session JSONL semantics, tool execution, or classic CLI output.

## User Stories

- As a Mission Control user, I want each prompt/assistant turn rendered as a card in a timeline so that long sessions are easier to scan than a prefix log.
- As a Mission Control user, I want reasoning summaries visually distinct from final assistant text so that provider-authored thinking summaries remain understandable without being confused for the answer.
- As a Mission Control user, I want tool calls rendered as compact status cards with names, status, key metadata, and readable output previews so that tool-heavy turns do not flatten into noise.
- As a Mission Control user running `parallel_subagents`, I want a special batch card that summarizes child agents, labels their statuses, and preserves child result readability so that parallel work is understandable at a glance.
- As a Mission Control user in a narrow terminal, I want the transcript to degrade to a simple readable timeline without broken borders or clipped essential text.
- As a user copying transcript text, I want card styling and effects to never corrupt selected/copied content.
- As a maintainer, I want the revamp to preserve activity pane behavior and keep transcript presentation display-only. Historical TachyonFX polish from the original implementation was later removed by issue #128 / ADR-0040.

## Scope

### In Scope

- Replace Mission Control transcript's flat prefix-based presentation with a card/timeline design for transcript rendering.
- Cover these transcript entry types in the card model:
  - user prompt cards;
  - provider reasoning summary cards;
  - tool call lifecycle/result cards;
  - `parallel_subagents` batch cards with child-agent rows/results;
  - final and streaming assistant response cards;
  - local/session/error diagnostic cards where already shown in transcript.
- Preserve provider event order and readable turn chronology while grouping related cards under the same user turn where data supports it.
- Keep assistant Markdown/code rendering inside assistant cards, including existing streaming preview bounds for large in-progress responses.
- Render reasoning summaries with a dedicated label/style separate from assistant answer text and tool cards.
- Render normal tool cards with tool name, status, concise metadata, and bounded preview/detail text consistent with existing redaction rules.
- Render `parallel_subagents` as a distinct card type that summarizes batch status and lists child labels/personas, statuses, and bounded child summaries/results.
- Preserve Activity pane and right-column tab behavior from PRD-0057; transcript cards must not replace the activity tree/detail pane.
- Preserve transcript scrolling, bottom-pinned latest behavior, scrollback labels, and prompt-focused transcript scroll shortcuts.
- Preserve mouse selection and copy behavior from PRD-0014; copied text must be plain readable transcript content, not box-drawing garbage or animation artifacts.
- Provide a narrow-terminal fallback that uses plain labels, indentation, and minimal separators instead of wide bordered cards when pane width is too small.
- Historical implementation added display-only TachyonFX polish only after static card/timeline layout passed acceptance, using then-existing `tui.effects` modes and ADR-0029 boundaries. Issue #128 / ADR-0040 later removed that polish and the active setting.
- Keep all card layout, grouping, effect targets, focus markers, scroll positions, and animation state display-only.
- Add focused automated tests for card grouping/rendering, narrow fallback, wrap/scroll math, selection/copy text integrity, activity pane compatibility, and effect gating/target safety.
- Document user-visible Mission Control transcript changes in README or feature docs when implementation ships.

### Out of Scope

- Changing provider request construction, provider event ordering, tool continuation semantics, duplicate tool-call suppression, or subagent dispatch behavior.
- Changing JSONL session schema solely to store visual card layout, grouping, scroll, selection, or effect state.
- Sending card labels, box drawing, timeline glyphs, animation state, or display-only grouping metadata to providers, tools, hooks, or subagents.
- Replacing the Activity pane, Selected Activity Detail pane, or right-column Activity/Git tabs.
- Adding collapsible transcript cards, transcript filtering, search, or per-card keyboard navigation unless needed for basic scroll/selection correctness.
- Adding or reintroducing TachyonFX modes, user-authored effects, long-running decorative animation, or full-screen animation without a new ADR.
- Changing classic shell, `--print`, non-TTY output, or README examples unrelated to Mission Control transcript behavior.
- Deferring any listed in-scope transcript entry type to a later PRD; prompt, reasoning, tool, `parallel_subagents`, and assistant coverage all belong to this revamp.

## Acceptance Criteria

- [ ] Mission Control transcript renders user prompts as distinct timeline cards with stable labels and readable wrapped prompt text.
- [ ] Mission Control transcript renders streaming and completed assistant output as assistant cards, preserving Markdown/code rendering and existing large-streaming preview bounds.
- [ ] Mission Control transcript renders provider reasoning summaries as dedicated reasoning cards that are visually distinct from assistant answer text and never display encrypted reasoning content.
- [ ] Mission Control transcript renders tool activity/results as tool cards with tool name, status, concise metadata, and bounded redacted preview/output text.
- [ ] `parallel_subagents` renders as a special batch card, not a generic tool blob, with parent batch status plus child agent rows/results in provider event order.
- [ ] Card/timeline rendering preserves chronological turn order across prompt, reasoning, tool, `parallel_subagents`, assistant, session, and error entries.
- [ ] Card grouping does not change provider continuation payloads, tool results, session replay semantics, or activity lifecycle events.
- [ ] Narrow transcript panes fall back to readable compact timeline formatting without broken borders, clipped essential labels, panics, or prompt corruption.
- [ ] Wide transcript panes use card/timeline styling that remains readable in the existing Mission Control theme.
- [ ] Transcript scroll calculations remain correct with wrapped cards, separators, Markdown-rendered assistant content, and narrow fallback rows.
- [ ] Bottom-pinned transcript behavior keeps latest output visible during streaming unless the user has manually scrolled back.
- [ ] Scrollback labels still report latest/top/lines-above-latest accurately after card rendering changes.
- [ ] Mouse selection in the transcript highlights correct visual text ranges across card boundaries, wrapped lines, reasoning cards, tool cards, and assistant Markdown lines.
- [ ] Copying selected transcript text produces plain readable content with labels and body text, excluding decorative borders, timeline glyph noise, and TachyonFX artifacts.
- [ ] Activity pane tree/detail behavior remains compatible and unchanged except for any necessary shared event-to-display mapping reuse.
- [ ] Right-column Activity/Git tabs from PRD-0057 remain usable while card transcript is active.
- [ ] Historical TachyonFX polish from the original implementation was removed by issue #128 / ADR-0040; current transcript cards have no active card effects or `tui.effects` mode checks.
- [ ] Static card rendering never alters stored transcript text, selection/copy text, scroll math, provider payloads, session JSONL, tool output, hook payloads, or subagent summaries.
- [ ] Automated tests cover prompt, reasoning, tool, `parallel_subagents`, assistant, session/error card rendering, narrow fallback, wrap/scroll behavior, selection/copy integrity, and activity pane compatibility.
- [ ] Manual real-TTY verification confirms card/timeline transcript readability in normal and narrow terminal sizes, live streaming/tool/subagent runs, mouse selection/copy, and scrolling. Historical `tui.effects` mode checks no longer apply after issue #128 / ADR-0040.

## Technical Surface

- **Transcript rendering (`src/tui/render/transcript.rs`):** Replace string-prefix rendering with card/timeline projection while preserving pure deterministic rendering, assistant Markdown rendering, streaming preview bounds, scroll labels, and assistant reveal targeting where still applicable.
- **TUI transcript/state model (`src/tui/state/mod.rs`, `src/tui/state/*`, `src/tui/transcript.rs`):** Introduce display-only transcript view models/grouping helpers as needed. Do not serialize visual grouping, card IDs, scroll-derived layout, or effect metadata.
- **Output events (`src/output.rs`, `src/tui/events/*`):** Reuse existing prompt, reasoning summary, assistant, tool, hook/local diagnostic, and subagent events without changing provider-visible semantics.
- **Activity integration (`src/tui/activity.rs`, `src/tui/render/activity.rs`, `src/tui/state/activity*`):** Reuse safe display metadata where useful while preserving Activity pane tree/detail behavior and right-column tab compatibility.
- **Subagents (`src/subagents/`, `src/tools/parallel_subagents*` if present, `src/tui/state/*`):** Ensure `parallel_subagents` transcript projection can identify parent batch and child results from existing events/session replay data without widening subagent limits or exposing child-local secrets.
- **Effects:** No active TachyonFX/card-effect surface remains after issue #128 / ADR-0040. Static card rendering stays display-only through normal Ratatui rendering; any future animation subsystem requires new governance.
- **Selection/copy (`src/tui/input/selection.rs`, `src/tui/input/mouse.rs`, transcript visual text helpers):** Keep visual coordinate mapping and copied transcript text aligned after cards, wrapping, and narrow fallback are introduced.
- **Layout (`src/tui/layout.rs`, transcript pane sizing helpers):** Define width thresholds for wide card versus compact fallback and guard small rectangles before rendering borders.
- **Documentation/tests (`README.md`, focused `src/tui/*` tests):** Document shipped user-visible transcript behavior and cover deterministic rendering/state boundaries with tests.
- **Related ADRs:** [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md) remains the governing Mission Control display boundary. [ADR-0032](../adr/0032-display-only-derived-transcript-cards.md) governs the display-only derived transcript card architecture. [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md) supersedes [ADR-0029](../adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md) and governs TachyonFX removal. Create a new ADR only if implementation changes persistence, provider payloads, runtime architecture, or reintroduces an effects architecture.

## UX Notes

- The transcript should read as a flight log: prompt starts the turn, reasoning shows model progress, tools/subagents show action, assistant card closes the turn.
- Cards should improve scanability without turning the transcript into another Activity pane. Activity remains operational detail; transcript remains chronological narrative.
- `parallel_subagents` needs a stronger visual treatment than normal tools because child work is concurrent. Parent card summarizes batch state; child rows show who ran and what happened.
- Narrow fallback should prefer labels and indentation over Unicode borders. Readability beats decoration. Oxygen before upholstery.
- Existing Matrix-green theme stays. Use contrast, spacing, and labels before adding motion.
- Current card/timeline behavior is static Ratatui rendering. Historical TachyonFX polish was required to be small-target and finite; issue #128 / ADR-0040 removed that polish and the active `tui.effects` setting.
- Selection/copy is a product requirement, not an implementation afterthought. If users copy a card, they should get useful text, not terminal confetti.

## Open Questions

- None for PRD scope. Implementation plan should choose exact card glyphs, width thresholds, and effect recipes while satisfying the acceptance criteria above.

## Revision History

- 2026-06-14: Marked TachyonFX/card-effect scope historical after issue #128 / ADR-0040 removed TachyonFX and supported `tui.effects` behavior. Static transcript card/timeline requirements remain current.
- 2026-05-31: Completed after implementation review PASS; wide/compact transcript cards, prompt/reasoning/tool/`parallel_subagents`/assistant/session/diagnostic/cancel/error card coverage, selection/copy integrity, display-only finite TachyonFX polish, and automated verification delivered. Manual real-TTY smoke remains unverified in this harness.
- 2026-05-31: Status moved to Active after plan review PASS; implementation phase approved to begin.
- 2026-05-31: Draft created for Mission Control transcript card/timeline revamp covering prompt, reasoning, tools, `parallel_subagents`, assistant turns, narrow fallback, selection/copy integrity, activity pane compatibility, and display-only TachyonFX polish.
