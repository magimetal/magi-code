<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# OUTLINE KNOWLEDGE BASE

## OVERVIEW
`ast-grep-outline` extracts a compact, serializable code outline from data-driven YAML rules, with top-level items and direct members.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Public exports/default rules | `src/lib.rs`, `src/default_rule.rs` |
| YAML rule parsing and compilation | `src/extractor.rs` |
| Shared traversal/indexing | `src/combined_extractor.rs` |
| Output model and JSON shape | `src/model.rs` |
| Compile/extract filters | `src/options.rs` |
| Bundled language rules | `src/default_rules/*.yml` |
| Outline behavior coverage | `tests/` |

## CONVENTIONS
- `Item` rules produce file/module entries; `Member` rules attach direct children through `parentRuleIds`.
- Built-in Rust, TypeScript, JavaScript, Python, Go, Kotlin, Java, and Swift rules are YAML and use the same path as user `--outline-rules` files.
- `CombinedExtractors` uses one cursor-backed traversal with node-kind indexes; member matching is scoped to a matched item.
- Filtering prunes serializable rules before compilation, then filters concrete items/members after extraction.
- `SymbolType`, positions/ranges, names, signatures, and item/member flags are the output contract; keep camelCase stable.

## ANTI-PATTERNS
- Do not put language-specific extraction logic in traversal when a YAML rule expresses it.
- Do not treat members as an unrestricted second file-wide pass; parent scope and direct-child semantics are intentional.
- Do not change default rule YAML without updating language-specific outline tests.
- Do not conflate the outline model with LSP numeric symbol kinds or scan renderer internals.

## COMMANDS
```bash
cargo test -p ast-grep-outline
```
