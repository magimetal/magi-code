<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# LANGUAGE KNOWLEDGE BASE

## OVERVIEW
`ast-grep-language` registers built-in tree-sitter grammars, aliases, file extensions, parser features, and language-specific pattern preprocessing.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Language enum, aliases, file types | `src/lib.rs` |
| One grammar's wrapper/tests | `src/<language>.rs` |
| Parser dependency wiring | `Cargo.toml` and `src/parsers.rs` |
| Embedded-language injections | `../cli/src/lang/injection.rs`, `../cli/src/lang/mod.rs` |
| Language-specific preprocessing | `impl_lang_expando!` declarations in `src/lib.rs` |

## CONVENTIONS
- `SupportLang` is the built-in registry; aliases are case-insensitive and extensions feed ignore-walk file types.
- `impl_lang!` handles grammars that parse metavariables directly. `impl_lang_expando!` rewrites `$A`, `$$A`, and `$$$A` through a grammar-safe identifier.
- Parser crates are optional dependencies collected under features; `builtin-parser` is the default, while NAPI/WASM features select smaller sets.
- Each language module owns grammar-specific behavior and tests; keep the common registry, parser wiring, and wrappers synchronized.

## ANTI-PATTERNS
- Do not add a parser only to `Cargo.toml`; update feature lists, parser functions, aliases, extensions, wrappers, and tests together.
- Do not replace an expando character with `$` without checking the target grammar's identifier/interpolation rules.
- Do not change aliases or extension mappings casually: CLI inference, YAML values, schemas, and bindings depend on them.
- Do not enable all built-in parsers in reduced NAPI/WASM configurations by accident.

## COMMANDS
```bash
cargo test -p ast-grep-language
cargo test -p ast-grep-language --all-features
```
