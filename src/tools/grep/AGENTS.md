<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tools/grep KNOWLEDGE BASE

## OVERVIEW
Bounded literal/regex search engine used by the grep tool. It owns matcher setup, file reading, path filtering, hit limits, and truncation metadata.

## STRUCTURE
```text
src/tools/grep/
├── mod.rs      # tool-facing facade and result types
├── engine.rs   # traversal/search orchestration
├── matcher.rs  # literal/regex matcher behavior
└── reader.rs   # bounded file/line reading
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Search flow | `engine.rs` | Paths, traversal, match collection, caps. |
| Pattern behavior | `matcher.rs` | Literal/regex compilation and matching. |
| File input | `reader.rs` | Binary/encoding/line limits and safe reads. |
| Tool contract | `mod.rs` | Provider result and display summary shape. |

## CONVENTIONS
- Resolve search roots through the parent tool runtime; respect ignore/hidden/binary/path policies already selected by the caller.
- Bound files, lines, matches, bytes, and scan work. Return explicit truncation status rather than pretending a partial result is complete.
- Keep provider-visible hits concise and sanitized; local display data may carry bounded context/details.
- Cancellation must interrupt traversal and reading. Preserve stable ordering where the caller/schema expects it.
- Add focused tests for regex errors, binary files, ignored paths, caps, cancellation, and empty results.

## ANTI-PATTERNS
- Do not scan outside allowed roots, follow unsafe write/path policies, or return unbounded file content.
- Do not hide matcher/reader errors, treat truncation as a full result, or log raw sensitive matches.
- Do not add alternate dispatch names or bypass the canonical grep schema.
