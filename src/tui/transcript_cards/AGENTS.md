# src/tui/transcript_cards agent guide

## Overview

This directory provides transcript-card primitives: card projection rows, wrapped visual lines, copy mapping, activity links, and selectable display regions.

## Where to look

| Need | File | Signal |
| --- | --- | --- |
| Card model and facade | `mod.rs` | Card kinds, row identity, and shared projection types. |
| Card projection | `projection.rs`, `projection/` | Facade maps transcript/activity rows; private children handle span caching, subagent aggregation, and tool adapters. |
| Wrapping and roles | `visual_lines.rs` | Width-aware lines, display roles, and copy boundaries. |
| Copy mapping | `copy_mapping.rs` | Visible rows/columns to copyable source text. |
| Selection-aware window | `../transcript_projection.rs` | Coordinates visible rows and overlays active selection using these primitives. |

## Local conventions

- Cards are display-only. Preserve source/activity ids for navigation without making card state durable.
- Keep wrapping deterministic for a width, respect grapheme/display-column boundaries, and window large transcript histories.
- Sanitize and redact before visual lines and copy mapping. Keep markdown/code/diff roles supplied by shared rendering helpers.
- Selection/copy operations expose local UI results; provider, session, tool, controller, and persistence policy stays outside this directory.
- Keep final/critical events able to rebuild the projection; dropped preview cards are not durable data loss.

## Boundaries

- Do not mutate transcript state while projecting, persist card/layout/selection caches, duplicate renderer/domain parsing, or expose raw control sequences, credentials, unredacted URLs, or hidden provider/tool metadata through copied text.
