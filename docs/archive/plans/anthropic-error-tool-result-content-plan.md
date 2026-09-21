# Anthropic Error Tool Result Content Plan

> **Historical compression references:** Production curated compression has been removed. The compression module and setting references below describe the original implementation boundary; failed-tool diagnostics remain a separate concern.

## Objective
Fix Anthropic continuation payloads so failed tool results never serialize empty `tool_result.content`, while preserving raw tool/session metadata and surfacing useful `ffgrep` diagnostics when `rg` fails.

## Documentation decision
- PRD: skipped. Bugfix restores provider payload validity; no new user-facing feature.
- RFC: skipped. One clear boundary fix plus narrow diagnostic enhancement; no unsettled technical approach.
- ADR: skipped. No new subsystem, persistence model, config format, dependency, or architecture boundary.

## Evidence
- Observed: `src/providers/anthropic.rs::AnthropicBodyBuildState::append_tool_result` serializes `"content": result.output` and `"is_error": !result.success` with no empty-output guard.
- Observed: `src/agent/tool_lifecycle.rs::execute_tool_call` records raw `ToolResult` before computing provider-visible output, so provider output can be fixed without changing raw session record.
- Observed: `src/tools/grep.rs::ffgrep_rg_with_bin` stores `rg` stderr in `metadata.stderr`, while failed `rg` runs can leave `content` empty.
- Observed: `src/agent/tool_output_compression.rs::provider_visible_tool_output` is current boundary converting raw `ToolResult` into `ProviderToolResult.output`.
- Inferred: best two-layer fix is Anthropic payload normalization for all failed empty provider outputs, plus ffgrep-specific provider-visible stderr extraction before Anthropic serialization.

## Task 1 — Add Anthropic failed-output normalization
- What: add a small helper in `src/providers/anthropic.rs`, e.g. `anthropic_tool_result_content(result: &ProviderToolResult) -> String`, returning `"Tool failed with no output."` when `!result.success && result.output.trim().is_empty()`, otherwise returning `result.output.clone()`.
- Where: `src/providers/anthropic.rs`, near `text_from_value` or `AnthropicBodyBuildState::append_tool_result`; call helper in `append_tool_result` for `"content"`.
- Why: Anthropic provider boundary becomes final safety net; any failed tool result reaching Anthropic gets valid, non-empty content.
- Acceptance criteria: Anthropic request body never contains empty `content` for `tool_result` blocks with `is_error: true`; successful empty outputs stay unchanged.
- Guardrails: do not mutate `ProviderToolResult`; do not alter `ProviderRequest`; do not normalize OpenAI/custom providers; do not change session persistence.
- Verification: targeted unit tests in `src/providers/anthropic.rs` pass with `cargo test anthropic_request_failed_tool_result_empty_output_uses_fallback anthropic_request_successful_tool_result_empty_output_stays_empty`.

## Task 2 — Surface ffgrep rg stderr in provider-visible output
- What: extend `src/agent/tool_output_compression.rs::provider_visible_tool_output` so failed `ffgrep` results with empty `content` return actionable diagnostics from metadata before provider continuation is built. Priority: non-empty `metadata.stderr`, then non-empty `metadata.stdout` if present, then leave empty for provider fallback. This check must run before the `!settings.enabled || call.name != "bash"` early return so it is not gated by bash compression settings.
- Where: `src/agent/tool_output_compression.rs`; add helper such as `failed_tool_diagnostic_output(call, result)` before bash compression branch.
- Why: invalid `rg` regex should tell model actual regex error instead of generic fallback; session raw `ToolResult.content` and `metadata.stderr` remain untouched because only provider-visible output changes after persistence.
- Acceptance criteria: failed `ffgrep` `ProviderToolResult.output` contains `rg` stderr when raw `content` is empty and stderr exists; empty stdout/stderr still reaches Anthropic fallback deterministically.
- Guardrails: do not change `src/tools/grep.rs` unless tests prove agent-layer extraction cannot satisfy requirement; do not remove stderr from metadata; do not apply bash compression to non-bash tools; do not synthesize provider fallback here unless test explicitly targets provider-visible boundary outside Anthropic.
- Verification: targeted tests in `src/agent/tests/tools_continuation.rs` or `src/agent/tool_output_compression.rs` pass with `cargo test invalid_ffgrep_regex_provider_output_includes_diagnostic`.

## Task 3 — Provider serialization regression tests
- What: add Anthropic unit tests covering failed empty output fallback and successful empty output preservation.
- Where: existing test module in `src/providers/anthropic.rs` near `anthropic_request_converts_canonical_function_call_and_tool_result`.
- Why: directly locks provider-boundary contract independent of tool runtime behavior.
- Acceptance criteria:
  - `ProviderToolResult { success: false, output: "" }` serializes `content == "Tool failed with no output."` and `is_error == true`.
  - `ProviderToolResult { success: true, output: "" }` serializes `content == ""` and `is_error == false`.
  - Existing `boom` test still proves non-empty failed output preserved.
- Guardrails: keep assertions on exact JSON paths under `body["messages"][2]["content"][0]`; avoid snapshots.
- Verification: `cargo test anthropic_request_` or exact new test names.

## Task 4 — ffgrep invalid regex/provider-continuation regression test
- What: add regression test proving an invalid `ffgrep` regex failure produces non-empty provider-facing output with useful diagnostic text.
- Where: prefer `src/agent/tests/tools_continuation.rs` if exercising full tool continuation; otherwise unit-test `provider_visible_tool_output` in `src/agent/tool_output_compression.rs` with a `ToolCall { name: "ffgrep" }` and `ToolResult` matching `rg` invalid-regex shape.
- Why: locks original bug chain: `ToolResult.success=false`, raw `content=""`, `metadata.stderr` non-empty, provider-visible output non-empty.
- Acceptance criteria: test fails before Task 2 and passes after; expected output contains stderr substring such as `regex parse error` or fake-rg stderr text.
- Guardrails: avoid depending on host `rg` availability for unit coverage; use fake metadata or fake `rg` binary where necessary. If adding an integration-style dispatch test, allow Rust fallback path because it already returns non-empty parse error.
- Verification: `cargo test invalid_ffgrep_regex_provider_output_includes_diagnostic`.

## Task 5 — Empty stdout/stderr failed-result fallback regression
- What: add a deterministic test for a failed provider tool result with empty output and no diagnostics.
- Where: `src/providers/anthropic.rs` unit tests.
- Why: locks required fallback `Tool failed with no output.` for the worst-case empty failure.
- Acceptance criteria: serialized Anthropic tool result `content` exactly equals `Tool failed with no output.`.
- Guardrails: fallback string must be stable; do not include tool name/call id unless requirement changes.
- Verification: same Anthropic targeted test from Task 3.

## Task 6 — Existing behavior guard
- What: prove successful empty-output tool results remain unchanged.
- Where: `src/providers/anthropic.rs` unit test from Task 3.
- Why: prevents broad normalization that could alter legitimate empty success semantics.
- Acceptance criteria: serialized `content` remains `""`; `is_error` remains `false`.
- Guardrails: do not convert success empty content to single space; do not reuse `text_from_value` for `ProviderToolResult` success output.
- Verification: exact success-preservation test.

## Final verification
Run:

```bash
cargo fmt --check
cargo test anthropic_request_failed_tool_result_empty_output_uses_fallback
cargo test anthropic_request_successful_tool_result_empty_output_stays_empty
cargo test invalid_ffgrep_regex_provider_output_includes_diagnostic
cargo test anthropic_request_converts_canonical_function_call_and_tool_result
```

If touched code area causes nearby fallout, run broader focused checks:

```bash
cargo test anthropic_request_
cargo test tools_continuation
cargo test grep_search
cargo check
```

## Risks / unknowns
- Unknown: exact final test placement for ffgrep provider-visible helper depends on current module visibility; implementation can expose `pub(crate)` test-only helper or place tests inside same module.
- Risk: changing `ToolResult.content` in `src/tools/grep.rs` would alter session/tool records. Preferred plan avoids that by using `provider_visible_tool_output`.
- Risk: normalizing whitespace-only failed output may replace intentionally whitespace-only errors. Impact minimal; failed tool whitespace output is not useful provider context.

## Ready for implementation
YES
