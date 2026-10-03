# Transcript cards agent guide

## Where to look

| Task | Location |
| --- | --- |
| Shared facade and display limits | `../transcript_cards.rs` |
| Card types and transcript/activity conversion | `projection.rs` |
| Span cache, subagent grouping, tool adapters | `projection/`; per-tool builders: `projection/tool_adapters/` |
| Code Mode batch summaries and bounded nested-call progress | `projection/code_mode.rs` |
| Wrapped visual lines and visible windows | `visual_lines.rs`; history: `visual_lines/scrollback.rs`; cards/body: `visual_lines/{card,body}.rs`; text spans: `visual_lines/{user_prompt,assistant,subagent,width}.rs` |
| Display cells to source-text copy positions | `copy_mapping.rs` |
| Visual-line types and copy byte ranges | `visual_lines/types.rs`, `visual_lines/copy_ranges.rs` |
| Selection-aware orchestration | `../transcript_projection.rs` |

## Local contracts

- Card types live in `projection.rs`; `../transcript_cards.rs` reexports the shared surface. Keep implementation children private to their owning module.
- Preserve source/activity ids for navigation and cache identity without turning cards into session records.
- Wrapping must respect grapheme boundaries and terminal display columns. Copy mapping must agree with visual wrapping, including narrow panes.
- Window visible history and reuse cached projections rather than rebuilding every card per frame.
- Multiline streaming bodies use bounded sparse cursors in `visual_lines/streaming.rs`; unbroken text keeps full formatting. Sanitize the whole source and compare completed prefixes exactly before reusing measured checkpoints. Measure non-ASCII generated lines with Ratatui; grapheme width alone can undercount terminal rows. Copy/navigation use those measured heights too.
- Use shared rendering roles and tool adapters. Both visible and copied text must be sanitized/redacted; copy must not reveal hidden metadata or control sequences.
- Main-transcript images reserve fixed non-copyable rows after card text. Preserve source row indices when clipping; do not resize the remaining fragment when its top scrolls away. Activity/subagent viewers remain text-only.
- Projection must not mutate source transcript rows. Cache reuse must still let final events rebuild meaningful content after dropped previews.
- Code Mode uses host-owned execution evidence for final counts and child activities for live progress. Keep script success separate from inner failures. Its model-response token estimate arrives in display metadata; do not estimate from the compact card or sum nested results.
- Keep selection orchestration outside card primitives and runtime/provider/session decisions outside this directory.
