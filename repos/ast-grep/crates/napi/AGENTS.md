<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# NAPI KNOWLEDGE BASE

## OVERVIEW
`crates/napi` is an unpublished Rust `cdylib` wrapped by NAPI-RS and a TypeScript API. It exposes shared ast-grep parsing, traversal, matching, edits, rules, and dynamic-language registration to Node.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| NAPI exports and build setup | `src/lib.rs`, `build.rs`, `Cargo.toml` |
| JS document and tree nodes | `src/doc.rs`, `src/sg_node.rs` |
| Language registration | `src/napi_lang.rs` |
| Type declarations | `types/`, `index.d.ts` |
| Generated package loader | `index.js` |
| TypeScript tests | `__test__/` |
| Type generation | `scripts/generateTypes.ts` |

## CONVENTIONS
- Rust uses the reduced `napi-lang` feature set; native packages build across the target matrix in `../../.github/workflows/napi.yml`.
- Yarn scripts combine TypeScript checking, AVA, dprint, oxlint, and NAPI-RS; `pretest` regenerates test types.
- `index.js` and declaration artifacts are generated outputs. Change source/scripts and run `yarn typegen` or the package generator.
- The crate is `publish = false`; npm publication assembles generated native artifacts and platform packages.

## ANTI-PATTERNS
- Do not manually edit generated `index.js` or generated type files.
- Do not add a language only to the full Rust registry; match NAPI feature selection and generated TypeScript API.
- Do not rely on one host target when changing native loading or packaging.
- Do not treat a network/tool installation failure in `yarn lint` as a Rust failure.

## COMMANDS
```bash
yarn install
yarn build
yarn test
yarn lint
yarn format:check
yarn typegen
```
