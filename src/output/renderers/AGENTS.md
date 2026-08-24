<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/output/renderers KNOWLEDGE BASE

## OVERVIEW
CLI transcript projections. These render normalized output events into plain, rich, or CLI-specific terminal text without changing runtime/session/provider contracts.

## STRUCTURE
```text
src/output/renderers/
├── mod.rs    # renderer facade, labels, pending summaries
├── cli.rs    # interactive CLI event projection
├── plain.rs  # minimal/non-color transcript
└── rich.rs   # styled markdown/status projection
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Renderer selection | `mod.rs` | Status labels and pending tool/activity summaries. |
| CLI stream | `cli.rs` | Normalized event-to-terminal flow. |
| Plain output | `plain.rs` | Stable low-format transcript. |
| Rich output | `rich.rs` | Styled markdown/code/diff and status display. |

## CONVENTIONS
- Render only normalized events and local display metadata; provider request bodies, session append shape, and tool dispatch stay elsewhere.
- Keep labels terse, factual, bounded, and stable enough for CLI tests. Preserve event order and terminal completion visibility.
- Redact sensitive text before styling or writing. Treat streaming deltas as stateful and flush hard boundaries through the redaction layer.
- Keep plain output usable without terminal color/capability assumptions; formatting must not alter semantic content.
- Add focused snapshots/assertions for changed labels, markdown/code roles, redaction, and truncation.

## ANTI-PATTERNS
- Do not leak keys, tokens, auth codes, account ids, bearer headers, raw tool output, or unredacted URLs.
- Do not persist renderer labels or terminal control sequences into sessions or provider context.
- Do not call providers, tools, config writers, workers, or TUI reducers from renderer code.
