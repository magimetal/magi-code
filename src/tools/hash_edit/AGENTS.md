<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tools/hash_edit KNOWLEDGE BASE

## OVERVIEW
Hashline edit engine: parse anchored patch input, validate blocks/ranges, apply safe replacements, recover from stale anchors, and preserve edit snapshots.

## STRUCTURE
```text
src/tools/hash_edit/
├── mod.rs        # tool boundary and result flow
├── input.rs      # incoming patch envelope
├── parser.rs     # operation/range parsing
├── tokenizer.rs  # hashline/token recognition
├── model.rs      # typed patch operations and anchors
├── normalize.rs  # line/range normalization
├── block.rs      # syntax-block selection
├── apply.rs      # checked mutation application
├── recovery.rs   # stale/failed anchor recovery
├── snapshots.rs  # bounded before/after context
├── format.rs     # diagnostics/formatting
└── tool.rs       # provider tool adapter
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Syntax | `parser.rs`, `tokenizer.rs`, `model.rs` | Operations, hashes, ranges, block anchors. |
| Apply | `apply.rs`, `normalize.rs` | Overlap/order/containment and write handoff. |
| Recovery | `recovery.rs`, `snapshots.rs` | Stale anchors and bounded context. |
| Provider seam | `tool.rs`, `format.rs` | Typed result, safe diagnostics, display summary. |

## CONVENTIONS
- Parse the complete patch before mutation. Reject malformed, missing, ambiguous, overlapping, or out-of-range anchors explicitly.
- Apply changes through the parent filesystem/write lock and containment policy; never bypass symlink checks or atomic write semantics.
- Preserve source line endings/anchors as required by the hashline contract and make recovery suggestions bounded and factual.
- Do not apply later operations against shifted coordinates from the same original snapshot; operation addressing follows the tool contract.
- Add focused cases for block selection, multi-hunk edits, stale hashes, overlaps, recovery, and failed writes.

## ANTI-PATTERNS
- Do not silently fuzzy-match a stale anchor, partially apply a malformed patch, or hide an overlap/write failure.
- Do not follow final symlink targets, mutate outside the configured root, or emit unbounded source snapshots.
- Do not change hashline tokens, operation syntax, or recovery markers without updating prompt/schema tests.
