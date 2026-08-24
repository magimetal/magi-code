<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# CLI KNOWLEDGE BASE

## OVERVIEW
`ast-grep` and `sg` are Clap-driven binaries; `main.rs` delegates to `execute_main`, while `lib.rs` performs project setup and command routing.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Commands and default command behavior | `src/lib.rs` | `run` is implied by `-p/--pattern` or `-k/--kind`. |
| One-shot pattern search/rewrite | `src/run.rs` | Direct AST matching and replacement output. |
| YAML project scan and fixes | `src/scan.rs` | Rule loading, diagnostics, and fix application. |
| `sgconfig` discovery and rule dirs | `src/config.rs` | Custom languages, globs, injections, and test config. |
| Language and frontend adapters | `src/lang/`, `src/lsp.rs`, `src/outline/` | Keep registration in the shared setup path. |
| Output formats and diffs | `src/print/`, `src/verify.rs` | Text, JSON, SARIF, GitHub, interactive, and diff behavior. |
| CLI integration coverage | `tests/` | Help, run, scan, and verification contracts. |

## CONVENTIONS
- Commands are `run`, `scan`, `test`, `new`, `lsp`, `outline`, and `completions`; debug builds also expose an unimplemented `docs` variant.
- `ProjectConfig::setup` stays after Clap parsing so help/version do not require a valid project config.
- Output is selected by printer implementations; user-visible stdout, stderr, exit codes, and errors are tested.
- Project rules, custom language registration, file globs, and injections all flow through `ProjectConfig`.

## ANTI-PATTERNS
- Do not bypass `ProjectConfig` for a command that needs project rules.
- Do not register custom languages, globs, or injections in a second CLI path.
- Do not make `--help` or `--version` depend on project configuration.
- Do not change output or exit behavior without focused integration coverage.

## COMMANDS
```bash
cargo test -p ast-grep
cargo run -p ast-grep -- --help
cargo run -p ast-grep -- -p 'console.log($MSG)' -l js path/to/file.js
cargo run -p ast-grep -- scan path/to/src
```
