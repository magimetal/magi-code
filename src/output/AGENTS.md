<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/output KNOWLEDGE BASE

## OVERVIEW
Normalized output seam between runtime events and CLI/TUI presentation: event DTOs, redaction, streaming buffers, renderer projections, and bounded activity/tool summaries.

## STRUCTURE
```text
src/output/
├── mod.rs        # event/rendering facade
├── events.rs     # OutputEvent, ActivityEvent, context/hook metadata
├── redaction.rs  # sensitive-key detection and streaming redactor
└── renderers/    # CLI/plain/rich transcript projection
```

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| Event contract | `events.rs` | Agent/TUI/CLI normalized payloads. |
| Secret scrubbing | `redaction.rs` | Text/key detection and cross-delta buffering. |
| CLI display | `renderers/` | Plain/rich/CLI transcript and status labels. |

## CONVENTIONS
- Keep output events, provider payloads, session JSONL, and TUI state as separate contracts.
- Redact before terminal/TUI/snapshot display. Keep streaming redaction state across deltas and flush it at hard stream boundaries.
- Display summaries are bounded and factual; raw tool output remains local display data or capped provider result content.
- Renderer labels are presentation-only. Add focused tests for event shape, redaction, bounds, and status text changes.

## ANTI-PATTERNS
- Do not leak keys, tokens, auth codes, bearer headers, account ids, credential JSON, or unredacted sensitive URLs.
- Do not persist `OutputEvent` directly, put provider request shaping/tool dispatch here, or expose renderer labels to provider context.
