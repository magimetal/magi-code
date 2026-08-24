<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# DYNAMIC LANGUAGE KNOWLEDGE BASE

## OVERVIEW
`ast-grep-dynamic` loads tree-sitter grammars from dynamic libraries and registers them as runtime languages for the CLI and bindings.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Registration, lookup, parser loading | `src/lib.rs` |
| YAML custom-language shape | `src/custom_lang.rs` |
| Platform fixtures and tests | `../../fixtures/`, module tests |

## CONVENTIONS
- `Registration` is intended to run once; the registry keeps loaded libraries for the language lifetime.
- `CustomLang` resolves a single or target-triple-specific `libraryPath`, defaults the symbol to `tree_sitter_<name>`, and carries extensions/metavariable settings.
- ABI checks run before registration, and `Library` stays beside the language so symbol pointers remain valid.
- Dynamic languages have their own name/index and file-type mapping; they are not added to compile-time `SupportLang`.

## ANTI-PATTERNS
- Do not drop the loaded library while retaining its tree-sitter language; that creates dangling function pointers.
- Do not skip ABI checks or platform path validation.
- Do not assume `../../fixtures/*.so` works on every OS/architecture; unsupported platforms intentionally return early.
- Do not repeatedly register the global language tables in normal use.

## COMMANDS
```bash
cargo test -p ast-grep-dynamic
```

## NOTES
Checked-in dynamic fixtures are limited to macOS arm64 and Linux x86_64.
