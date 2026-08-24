<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# CORE KNOWLEDGE BASE

## OVERVIEW
`ast-grep-core` is the tree-sitter-independent AST API plus an optional tree-sitter adapter. It owns documents, nodes, traversal, pattern matching, metavariables, relational operations, and source edits.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Public exports and feature gate | `src/lib.rs` |
| Documents, roots, nodes, positions | `src/node.rs`, `src/source.rs` |
| Language abstraction | `src/language.rs`, `src/tree_sitter/` |
| Pattern and node matching | `src/matcher/`, `src/ops.rs` |
| Metavariable capture/environment | `src/meta_var.rs` |
| Replacements and generated source | `src/replacer.rs` |
| Core behavior tests | module-local `#[cfg(test)]` blocks |

## CONVENTIONS
- `AstGrep<D>` is the root document wrapper; `Node` carries document lineage and tree position.
- `Pattern`, `Matcher`, and `NodeMatch` are the main matching layers. `MatchStrictness` changes syntax/trivia comparison.
- Tree-sitter support is optional but enabled by default; downstream no-parser builds must remain valid.
- Positions and ranges use source offsets; preserve byte/character conversion and Unicode behavior when changing edits.
- `not`, `and`, `or`, relational constraints, and metavariable environments are semantic operations, not simple tree filters.

## ANTI-PATTERNS
- Do not detach a node from its owning document or invalidate lineage while adding traversal/edit APIs.
- Do not leak matcher environment state across branches, especially negated or alternative rules.
- Do not assume every grammar accepts `$` metavariable identifiers; preprocessing belongs in the language layer.
- Do not change replacement ordering or range handling without nested and multiple-edit coverage.

## COMMANDS
```bash
cargo test -p ast-grep-core
cargo test -p ast-grep-core --features tree-sitter
```
