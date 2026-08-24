<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# evals/magi-code-evals KNOWLEDGE BASE

## OVERVIEW
Separate Rust eval crate for magi-code prompt-guidance/tool-choice scoring; distinct from production runtime.

## STRUCTURE
- `Cargo.toml` — crate metadata; `publish = false`; Rust 2024; eval-core dependency.
- `Cargo.lock` — eval crate lockfile.
- `README.md` — harness usage, provider credentials, case authoring rules.
- `matrix.toml` — default model/provider matrix config.
- `src/lib.rs` — public eval harness exports.
- `src/main.rs` — CLI entry; single-provider run plus matrix mode.
- `src/runner.rs` — loads cases, builds agent, writes report.
- `src/matrix.rs` — matrix config and multi-model comparison runner.
- `src/cases.rs` — RON case loading and eval-core case mapping.
- `src/agent.rs` — magi-code prompt fixture + tool schema agent wrapper.
- `src/fixture.rs` — prompt fixture extraction/loading.
- `src/providers/` — Anthropic API-key, OpenAI Codex, and OpenAI-compatible/custom endpoint adapters.
- `src/mock_exa.rs` — local mock for Exa-shaped responses.
- `cases/` — tool-specific `.ron` eval cases.
- `tests/` — parser, fixture, adapter, and case coverage tests.
- `reports/` — generated reports; do not treat as source truth.

## WHERE TO LOOK
- CLI flags: `src/main.rs`.
- Single eval execution: `src/runner.rs`.
- Matrix execution: `src/matrix.rs` and `matrix.toml`.
- Case parsing/scoring: `src/cases.rs`.
- Provider request shaping: `src/providers/`.
- Prompt fixture behavior: `src/fixture.rs` and `src/agent.rs`.
- Tool case examples: `cases/<tool>/basic.ron`.
- Default parse/score verification: `tests/all_tool_cases.rs`.
- Network-free provider tests: `tests/anthropic_adapter.rs`, `tests/mock_exa.rs`.
- Live credentialed smoke tests: `tests/live_anthropic.rs`; not default expectation.

## CONVENTIONS
- Default tests stay network-free.
- Live evals may need credentials; never require them for ordinary CI/local test pass.
- Runner scores model tool choice and args only; it does not execute magi-code tools.
- Matrix config lives under `evals/magi-code-evals/matrix.toml`.
- Matrix CLI: `--matrix`, `--matrix-config`, `--matrix-cases`, `--matrix-report`.
- Single run CLI: `--provider`, `--model`, `--cases`, `--report`.
- Preserve eval-core RON expectation syntax exactly.
- Valid expectation examples: `CalledTool(tool: "read")`, `CalledToolWith(tool: "read", args: {...})`.
- Tool call count syntax: `ToolCallCount(tool: Some("read"), min: Some(1), max: Some(1))`.
- No-call syntax: `NoToolCalls`.
- Keep case names descriptive and stable; reports depend on readable names.
- Use realistic instructions; ambiguity can be intentional signal.
- After case edits, run `cargo test --manifest-path evals/magi-code-evals/Cargo.toml`.

## ANTI-PATTERNS
- Do not import production runtime internals when fixture/schema boundary is enough.
- Do not make default tests call external networks or real providers.
- Do not commit API keys, OAuth tokens, account ids, bearer headers, or credential JSON.
- Do not rewrite RON expectations into tuple/JSON-like syntax.
- Do not silently loosen expectations to hide prompt regressions.
- Do not execute tools from eval cases; scoring is selection/parameterization only.
- Do not treat missing live credentials as harness failure.
- Do not place matrix config outside this eval crate without explicit CLI path.
