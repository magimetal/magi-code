<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../AGENTS_CUSTOM.MD

# PROJECT KNOWLEDGE BASE

## OVERVIEW
ast-grep is a Rust 2024 workspace for AST-based search, lint, and rewriting with tree-sitter.
The CLI, YAML rule engine, language registry, LSP, outline extractor, and native bindings share the core AST API.

## STRUCTURE
```text
ast-grep/
├── crates/       # runtime libraries, CLI, LSP, and language bindings
│   ├── cli/       # ast-grep and sg binaries
│   ├── core/      # documents, traversal, matching, and edits
│   ├── config/    # YAML rules, transforms, fixers, and rewriters
│   ├── language/  # built-in parsers, aliases, extensions, injections
│   ├── dynamic/   # runtime tree-sitter library loading
│   ├── lsp/       # tower-lsp backend
│   ├── outline/   # YAML-driven code outlines
│   ├── napi/       # Node/NAPI binding
│   ├── pyo3/       # Python binding
│   └── wasm/       # WASM binding
├── schemas/       # generated rule and language schemas
├── fixtures/      # platform-limited dynamic-language libraries
├── npm/           # published CLI wrapper and platform packages
└── xtask/         # schema generation and release automation
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| CLI routing and project setup | `crates/cli/src/lib.rs`, `crates/cli/src/config.rs` | Clap commands, default `run`, and `sgconfig` discovery. |
| AST matching and edits | `crates/core/src/` | Documents, nodes, patterns, relational rules, and replacements. |
| YAML rule behavior | `crates/config/src/` | Rule graph, transforms, rewriters, suppressions, and schemas. |
| Built-in languages | `crates/language/src/` | Parser features, aliases, extensions, and metavariable preprocessing. |
| LSP and outlines | `crates/lsp/src/`, `crates/outline/src/` | Diagnostics/actions and shared YAML outline extraction. |
| Bindings and packages | `crates/napi/`, `crates/pyo3/`, `crates/wasm/`, `npm/` | Generated native artifacts and platform publication. |
| Schema/release tasks | `xtask/src/` | `schema` is safe generation; version args run release automation. |

## CODE MAP
| Symbol | Type | Location | Role |
|--------|------|----------|------|
| `execute_main` | fn | `crates/cli/src/lib.rs` | Binary entry and command execution. |
| `AstGrep` / `Node` | types | `crates/core/src/` | Document ownership, traversal, matching, and edits. |
| `RuleConfig` / `RuleCollection` | types | `crates/config/src/` | YAML rule representation and executable collection. |
| `SupportLang` | enum | `crates/language/src/lib.rs` | Built-in language, alias, and file-type registry. |
| `Backend` | struct | `crates/lsp/src/lib.rs` | Versioned LSP documents, diagnostics, and fixes. |
| `CombinedExtractors` | struct | `crates/outline/src/combined_extractor.rs` | Shared item/member outline traversal. |

## CONVENTIONS
- Workspace packages use Rust 1.85+; `rust-toolchain.toml` supplies stable, rustfmt, and clippy.
- Rust formatting is two-space; Python files use four-space indentation; YAML is the rule/config format.
- Parser feature sets are deliberate: full CLI defaults differ from reduced NAPI/WASM binding features.
- `sgconfig.yml`/`.yaml` owns rule dirs, test configs, utility rules, custom languages, globs, and injections.

## ANTI-PATTERNS (THIS PROJECT)
- Do not hand-edit `Cargo.lock`, `schemas/*.json`, generated binding artifacts, or generated package output; run the owning generator.
- Do not run `cargo xtask <version>` for normal validation: it bumps versions, changelog, lockfile, commit, and tag.
- Do not remove language-specific expando preprocessing or parser-feature distinctions when changing language support.
- Do not assume checked-in dynamic fixtures work on every platform or that bindings contain the full built-in language registry.

## UNIQUE STYLES
- `$A`, `$$A`, and `$$$A` patterns are rewritten through an expando character for grammars that reject `$` identifiers.
- Built-in and user outline rules share the same YAML item/member extraction path.
- NAPI, Python, and WASM expose the shared AST model through separate generated runtimes, not separate matching implementations.

## COMMANDS
```bash
cargo check
cargo test
cargo fmt --all -- --check
cargo clippy --all-targets --all-features --workspace --locked -- -D clippy::all
cargo xtask schema
```

## NOTES
- Binding tests need their own package setup: Yarn/NAPI, a maturin Python environment, or wasm-pack and Node dependencies.
- Release CI maps Rust targets to CLI archives, NAPI artifacts, Python wheels, WASM bundles, and published npm platform packages.
