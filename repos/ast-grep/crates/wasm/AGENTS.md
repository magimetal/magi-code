<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# WASM KNOWLEDGE BASE

## OVERVIEW
`crates/wasm` is a wasm-bindgen `cdylib`/`rlib` exposing ast-grep documents, nodes, matching, edits, rules, and runtime language registration to JavaScript.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| JS exports and parser registration | `src/lib.rs`, `src/wasm_lang.rs` |
| WASM document/node wrappers | `src/doc.rs`, `src/sg_node.rs` |
| TypeScript-facing helper types | `src/ts_types.rs` |
| Rust/WASM tests | `tests/`, `__test__/` |
| Build and package patching | `package.json`, `scripts/patch-pkg.mjs` |

## CONVENTIONS
- Default features are empty; JavaScript callers register tree-sitter parser bytes/paths at runtime rather than receiving `SupportLang` parsers.
- `wasm-pack` produces `pkg/`; `build:pkg` builds the release bundler package and patches it for publication.
- Rust tests use `wasm-bindgen-test`; JS tests build a Node-target package and run AVA. Direct Rust commands need `NODE_PATH=$PWD/node_modules`.
- Binding conversions are WASM-specific for strings, bytes, JS values, ranges, and tree-sitter lifetimes while behavior mirrors core/config.

## ANTI-PATTERNS
- Do not assume built-in `SupportLang` parsers are available in WASM.
- Do not hand-edit `pkg/` or other generated package output.
- Do not change JS value/range conversion without both Rust/WASM and AVA coverage.
- Do not bypass package scripts when validating the generated bundle.

## COMMANDS
```bash
yarn install
yarn test
yarn test:js
yarn build:pkg
```
