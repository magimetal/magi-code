<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# LSP KNOWLEDGE BASE

## OVERVIEW
`ast-grep-lsp` implements the tower-lsp backend over the shared rule/config and AST APIs. It keeps versioned document state and turns rule matches into diagnostics and code actions.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Backend state and LSP methods | `src/lib.rs` |
| Diagnostic/code-action conversion | `src/utils.rs` |
| CLI stdio server startup | `../cli/src/lsp.rs` |
| JSON-RPC and behavior tests | `tests/basic.rs` |

## CONVENTIONS
- `Backend<L>` stores parsed documents in a concurrent map, rule collections behind a lock, and a rule-finder closure for reloads.
- Initialization advertises full document sync, hover, code actions, and `ast-grep.applyAllFixes`; capability checks affect registration.
- Configuration watchers reload rules and report failures through the LSP client.
- Tests use in-memory Tokio duplex streams and JSON-RPC framing rather than a real editor process.
- `LSPLang` requires the tree-sitter language extension plus equality, parsing, `Send`, `Sync`, and `'static`.

## ANTI-PATTERNS
- Do not duplicate CLI rule discovery in the backend; use the rule-finder closure so reloads retain project semantics.
- Do not apply edits against stale document versions or lose the URI/version association in `VersionedAst`.
- Do not assume every client supports literal code-action capabilities; preserve the fallback behavior.
- Do not mix protocol framing tests with terminal/CLI output tests.

## COMMANDS
```bash
cargo test -p ast-grep-lsp
```
