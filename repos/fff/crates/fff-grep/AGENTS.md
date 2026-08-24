<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF GREP KNOWLEDGE BASE

## OVERVIEW
`fff-grep` is a small, public line-searching library extracted for the FFF core.
It searches caller-provided byte slices with a matcher and pushes matches into a caller sink.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Public exports and scope | `src/lib.rs` | Only `search_slice` is supported; no file, reader, or mmap search. |
| Matcher contract | `src/matcher.rs` | Byte ranges, line terminators, infallible matcher support. |
| Search configuration and dispatch | `src/searcher/mod.rs` | Line-number and multi-line modes; validates terminators. |
| Line offsets and boundaries | `src/lines.rs` | Terminators belong to the line; byte-oriented ranges. |
| Result delivery | `src/sink.rs` | Begin/matched/finish push lifecycle and stop signal. |
| Search implementations | `src/searcher/core.rs`, `glue.rs` | Separate line and multi-line slice paths. |

## CONVENTIONS
- `SearcherBuilder` defaults to newline terminators, line numbers, and single-line matching.
- A matcher returning a line terminator must agree with the searcher configuration; cross-line matchers use multi-line mode.
- `Sink::matched` may stop the search by returning `false`; `finish` still receives the searched byte count.
- Match and line offsets are bytes, and line terminators are included in reported matching lines.
- `#![deny(missing_docs)]` makes public matcher, searcher, line, and sink APIs documentation-bearing.

## ANTI-PATTERNS
- Do not add file/reader/mmap I/O here; `fff-search` owns the indexed file and content paths.
- Do not silently reinterpret UTF-8 character offsets as byte offsets.
- Do not bypass line-terminator compatibility checks or report a multi-line match as separate unrelated lines.
- Do not make a sink retain borrowed buffers beyond the callback.

## COMMANDS
```bash
cargo test -p fff-grep
cargo fmt -- --check
```
