<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# FFF QUERY PARSER KNOWLEDGE BASE

## OVERVIEW
`fff-query-parser` turns one query string into fuzzy text plus structured constraints. It is shared by file, directory, mixed, grep, AI-grep, Lua, MCP, Node, and Bun paths.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Tokenization, escaping, negation, `FFFQuery`/`FuzzyQuery` | `src/parser.rs` |
| Frontend-specific parsing behavior | `src/config.rs` |
| Constraint and git-status types | `src/constraints.rs` |
| Wildcard classification | `src/glob_detect.rs` |
| `file:line[:column]` and range parsing | `src/location.rs` |
| Parser regression tests and benchmarks | `src/lib.rs`, `src/parser.rs`, `benches/parse_bench.rs` |

## CONVENTIONS
- Parsing preserves fuzzy text while extracting extensions, globs, path segments, file paths, exclusions, type filters, git status, and optional locations.
- Choose the right `ParserConfig`: file search detects filenames; grep keeps code characters literal and disables git/location parsing; AI, directory, and mixed modes have separate rules.
- Escapes and incomplete patterns are deliberate. A path segment can become fuzzy text, and a bare word without a valid extension is not automatically a filename constraint.
- Keep `Location` parsing separate from grep text. Frontends consume structured results rather than reparsing suffixes.
- This crate is the single constraint-detection authority; special cases belong in a parser config or tested parser rule.

## ANTI-PATTERNS
- Do not classify every wildcard-looking source expression as a glob; grep detection is intentionally conservative.
- Do not make bare words, version numbers, or trailing-slash paths filename constraints without mode-specific tests.
- Do not share one config blindly across file, grep, AI, directory, and mixed searches.
- Do not change token ownership, escaping, or location semantics without parser and frontend coverage.

## COMMANDS
```bash
cargo test -p fff-query-parser
cargo bench -p fff-query-parser --bench parse_bench
```
