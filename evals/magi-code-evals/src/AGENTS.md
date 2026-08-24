<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# evals/magi-code-evals/src KNOWLEDGE BASE

## OVERVIEW
Eval implementation boundary: load RON cases, assemble the prompt fixture and provider-visible schemas, call adapters, score responses, and write local reports.

## STRUCTURE
```text
src/
├── main.rs        # CLI flags and single/matrix dispatch
├── lib.rs         # crate exports
├── runner.rs      # case execution and report writing
├── matrix.rs      # matrix config and comparisons
├── cases.rs       # RON loading and expectations
├── fixture.rs     # prompt/tool fixture extraction
├── agent.rs       # eval agent wrapper
├── skill_bench.rs # benchmark execution and strict baseline/candidate gate
├── upload.rs      # optional upload metadata configuration
├── error.rs       # typed harness/provider errors
├── mock_exa.rs    # deterministic local HTTP fixture server
└── providers/     # transport-specific adapters; child guide applies
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Run setup | `main.rs`, `runner.rs` | Parse paths, provider/model, cases, and report. |
| Fixture contract | `fixture.rs`, `agent.rs` | Include each prompt/schema source once. |
| Case scoring | `cases.rs`, `runner.rs` | Parse expectations and record case outcomes. |
| Skill bench gate | `skill_bench.rs` | Compare baseline/candidate skills; accept only a strictly greater score. |
| Upload behavior | `upload.rs` | Configure optional `RunMeta` upload metadata from project id/key. |
| Errors and mock HTTP | `error.rs`, `mock_exa.rs` | Typed harness/provider errors and deterministic local server fixtures. |
| Provider adapters | `providers/` | Transport-specific request/response behavior; child guide applies. |

## CONVENTIONS
- Keep adapter calls injectable and default tests deterministic; no production tool runtime or shell execution.
- Preserve RON case syntax, stable case names, bounded response/report data, and explicit expectation variants.
- Treat local reports as the result boundary. Remote upload is a follow-up, never the source of truth.
- Keep provider-visible prompt/schema assembly separate from local scoring, diagnostics, and report metadata.
- Keep strict baseline/candidate acceptance in `skill_bench.rs`; a candidate equal to baseline is not accepted.
- Keep optional upload metadata in `upload.rs`; missing id/key disables upload and never replaces the local report.

## ANTI-PATTERNS
- Do not duplicate prompt/tool sources through multiple fixture paths.
- Do not accept equal scores, auto-adopt candidates, or weaken expectations after a miss.
- Do not make network/upload failure erase or replace a local report.
- Do not execute tools, shell, or scoring code from a model-selected eval case.
