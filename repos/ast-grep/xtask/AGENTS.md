<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# XTASK KNOWLEDGE BASE

## OVERVIEW
`xtask` contains repository automation for generated rule schemas and versioned releases; it is not a runtime crate.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Task dispatch and release flow | `src/main.rs` | `schema` generates; every other argument is a release version. |
| Rule/language schema generation | `src/schema.rs` | Serializes rule types and tree-sitter grammar metadata. |
| Generated outputs | `../schemas/` | Root and per-language JSON schemas. |

## CONVENTIONS
- `cargo xtask schema` writes `schemas/rule.json` and per-language rule schemas from `schemars` and grammar metadata.
- A non-`schema` argument checks a clean tree, regenerates schemas, bumps Cargo/npm/Python versions, builds to update `Cargo.lock`, updates the changelog, commits, and tags.
- The manifest is publish-disabled and uses workspace generator inputs; schema generation must run from the workspace root for expected paths.

## ANTI-PATTERNS
- Do not run `cargo xtask <version>` as normal validation; it performs commits and tag creation.
- Do not edit generated schema JSON by hand or omit regeneration after changing serializable rule/language metadata.
- Do not assume schema generation is independent of the current built-in language list.

## COMMANDS
```bash
cargo xtask schema
cargo test -p xtask
```

## NOTES
Workspace root is required because `.cargo/config.toml`'s root-relative Cargo alias resolves `./xtask/Cargo.toml`, not because of output-path resolution.
