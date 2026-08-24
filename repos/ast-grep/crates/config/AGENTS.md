<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# CONFIG KNOWLEDGE BASE

## OVERVIEW
`ast-grep-config` turns YAML rule/config documents into executable matcher collections, fixes, rewriters, transforms, and combined scans.

## WHERE TO LOOK
| Task | Location |
|------|----------|
| Public parsing/exports | `src/lib.rs` |
| Serializable and runtime rule shapes | `src/rule/`, `src/rule_config.rs`, `src/rule_core.rs` |
| Global/local utility references | `src/rule/referent_rule.rs`, `src/rule/deserialize_env.rs` |
| Composite scans and suppressions | `src/combined.rs` |
| Fixers, rewriters, labels | `src/fixer.rs`, `src/rewriter.rs`, `src/label.rs` |
| Transform semantics | `src/transform/` |
| Rule collection and config tests | `src/rule_collection.rs`, module tests |

## CONVENTIONS
- YAML is parsed through `from_str`/`from_yaml_string`; rules may be atomic, relational, composite, or utility-backed.
- Global utilities and parameterized rules form a dependency graph; deserialize/validate order and cycle errors are contract behavior.
- Matcher environments carry metavariables, labels, transforms, and rewriters. Branches must preserve environment isolation.
- `CombinedScan` owns suppression checks, including unused-suppression and no-suppress-all diagnostics.
- Rule schemas come from `cargo xtask schema`, using serializable types and language grammar metadata.

## ANTI-PATTERNS
- Do not hand-edit `schemas/*.json`; regenerate after changing serializable rule types and inspect the diff.
- Do not silently change YAML field names, aliases, defaults, severity, or error ordering.
- Do not accept cyclic utilities/transforms or undefined metavariables merely to make deserialization pass.
- Do not let `not` or alternate matcher branches leak captures into their parent environment.

## COMMANDS
```bash
cargo test -p ast-grep-config
cargo xtask schema
```
