# src/tui/render agent guide

## Overview

Pure Ratatui projection for Mission Control panes, modals, transcript cards, activity details, prompt input, and redacted display text.

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Render entry | `mod.rs` | `draw`, pane dispatch, modal geometry, and shared helpers. |
| Transcript widget | `transcript.rs` | Visible lines, scroll labels, title, selection, and transcript pane layout. |
| Shared transcript projection | `../transcript_projection.rs` | Windowed visible lines and selection overlay built from card primitives. |
| Activity | `activity.rs` | Tree rows, detail lines, roles, and redaction. |
| Prompt | `prompt.rs` | Wrapping, cursor/selection, bash styling, and autocomplete overlay. |
| Modals | `modals/` | Pure provider, session, skill, tool, usage, MCP, auth, and system-prompt views. |

## Local conventions

- Render functions consume state and a `Rect`; they do not mutate state, apply events, send channels, or call worker/provider/session/config code.
- Keep the same state and rect deterministic. Guard zero-size panes and use saturating coordinate, wrap, and scroll arithmetic.
- Keep transcript projection windowed. Card formatting belongs in `../transcript_cards/`; selection-aware orchestration belongs in `../transcript_projection.rs`.
- Use shared display roles/helpers for markdown, code, diff, activity, and transcript text. Redact and sanitize before spans, modals, details, copied text, and snapshots.
- TestBackend tests prove layout/labels/projection only, not real TTY compatibility, throughput, or flush behavior.

## Boundaries

- Do not persist layout, focus, scroll, cursor, modal, or cache state; do not render secrets, unredacted URLs, raw control sequences, or unbounded diagnostics.
- Do not reintroduce TachyonFX or duplicate domain parsing, wrapping, card, or selection logic across panes.
