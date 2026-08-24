<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# evals/magi-code-evals KNOWLEDGE BASE

## OVERVIEW
Separate Rust eval crate for prompt guidance and tool-choice scoring. It builds a prompt fixture plus provider-visible tool schemas; it does not run production tools.

## STRUCTURE
```text
evals/magi-code-evals/
├── src/              # crate runner, fixture, cases, providers, reports
├── cases/            # RON tool-choice cases; data only
├── tests/            # parser/fixture/adapter/case coverage; no child guide
├── reports/          # generated local reports, created on write if absent; not source truth
├── matrix.toml       # provider/model matrix
└── README.md         # usage, authoring, credentials, and bench workflow
```

## WHERE TO LOOK
| Need | Location | Notes |
|------|----------|-------|
| CLI and report flow | `src/main.rs`, `src/runner.rs` | Single-provider and matrix runs. |
| Case parsing/scoring | `src/cases.rs` | Preserve RON expectation semantics. |
| Prompt fixture | `src/fixture.rs`, `src/agent.rs` | Source bundle and schema boundary. |
| Provider adapters | `src/providers/` | Anthropic, Codex, and compatible endpoints. |
| Matrix | `src/matrix.rs`, `matrix.toml` | Comparison configuration and output. |
| Skill bench | README and bench modules | Candidate is accepted only when score is strictly greater than baseline. |

## CONVENTIONS
- Ordinary tests are network-free. Credentialed live runs are explicit and optional.
- Scoring covers tool selection and arguments; cases never execute tools, shell commands, or scorers.
- The provider-visible bundle must have one unique source for each included prompt/schema item; avoid duplicate fixture injection.
- Upload is optional. Missing project id/key or an upload failure must leave the local report authoritative; read-only continuation may still produce the local result.
- Keep case names stable and expectations explicit: `CalledTool`, `CalledToolWith`, `ToolCallCount`, and `NoToolCalls`.
- Reports are generated artifacts. Do not treat them as current prompt source or silently loosen expectations to hide regressions.

## ANTI-PATTERNS
- Do not import production runtime internals when the fixture/schema boundary is sufficient.
- Do not require external networks or live credentials for default verification.
- Do not auto-adopt a candidate, execute eval tools, or let upload replace a local report.
- Do not commit keys, OAuth tokens, account ids, bearer headers, or credential JSON.

## COMMANDS
```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
```
