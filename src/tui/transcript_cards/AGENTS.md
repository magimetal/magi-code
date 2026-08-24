<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/transcript_cards KNOWLEDGE BASE

## OVERVIEW
Transcript-card projection: visual lines, copy mapping, activity links, wrapping, and selectable display regions for Mission Control.

## STRUCTURE
```text
src/tui/transcript_cards/
├── mod.rs          # card model/facade
├── projection.rs   # transcript rows → cards/visual regions
├── visual_lines.rs # wrapped display lines and roles
└── copy_mapping.rs # visible selection → copyable text mapping
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Card model | `mod.rs` | Card kinds, row identity, shared projection types. |
| Projection | `projection.rs` | Transcript/activity rows into bounded cards. |
| Wrapping | `visual_lines.rs` | Width-aware lines and display roles. |
| Copy | `copy_mapping.rs` | Visible columns/rows to source text. |

## CONVENTIONS
- Cards are display projection only; preserve source/activity ids for navigation without making card state durable.
- Keep wrapping deterministic for a given width, respect grapheme/display-column boundaries, and window large transcript histories.
- Sanitize/redact before visual lines and copy mapping. Keep markdown/code/diff roles supplied by shared rendering helpers.
- Selection/copy operations return local UI actions; provider/session/tool/controller policy stays outside this directory.
- Add focused coverage for wrapping, empty/tiny widths, long lines, selection ranges, and activity-link mapping.

## ANTI-PATTERNS
- Do not mutate transcript state while projecting, persist card/layout/selection caches, or duplicate renderer/domain parsing logic.
- Do not expose raw control sequences, credentials, unredacted URLs, or hidden provider/tool metadata through copied text.
- Do not treat dropped preview cards as durable data loss; final/critical events rebuild the projection.
