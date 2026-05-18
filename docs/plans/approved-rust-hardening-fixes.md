# Approved Rust Hardening Fixes Implementation Plan

## Scope

Implement the approved Rust hardening fixes from the audit without broad refactors, dependency churn, public error migration, `syntect` changes, or `thiserror` changes unless a task proves them necessary. Source and README behavior are authoritative over older plans.

## Key assumptions

- Rust 2021 single crate `magi-code`; runtime remains synchronous/blocking.
- Shell execution is **not** an OS sandbox. The implementation must document and phrase it honestly, keep existing conservative cwd/path preflight checks, and must not attempt OS sandboxing.
- Credential-bearing values must not appear in diagnostics, `Debug` output, tests, README examples, failed provider bodies, TUI metadata, or session payloads.
- Tests should be targeted module/unit tests where possible; integration tests stay in `tests/foundation.rs` only if public crate behavior is involved.
- OAuth expiry hardening is mandatory for `openai-codex` readiness diagnostics if the existing `expires` field is already parsed/trusted; do not implement refresh or file-format changes.

## Cross-cutting implementation rules

- **Red/green ownership:** Each implementation task below owns its focused failing tests. For bug fixes, add the focused regression test, run it and confirm it fails for the expected reason, implement the fix, then re-run it and related checks.
- **Preflight discovery:** Before each task, re-read applicable `AGENTS.md` files and the referenced source/tests for that task. Search for existing helpers before adding new constants, parsers, redactors, or test fixtures.
- **Centralized resource bounds:** Define resource-bound constants in the closest shared tool module rather than scattering literals. At minimum cover bash stdout/stderr capture limits, filesystem read byte/line limits, write/edit content byte limits, and edit count limits. README text, provider tool schema/descriptions, diagnostics, and tests must use or assert the same limits and must remain consistent.
- **Shared-file coordination:** `src/agent.rs`, `src/sessions/mod.rs`, `src/config/mod.rs`, and `src/providers/transport.rs` are shared across multiple tasks. Coordinate edits and test placement to avoid conflicting changes, duplicated helpers, and inconsistent diagnostics.
- **No contract drift:** Keep no-OS-sandbox wording, no broad dependency/public API churn, no new auth file format, and no tool name/order changes unless a task explicitly requires it.

## Dependency-ordered tasks

### 1. Preflight discovery and test placement map

**What**
- Re-read scoped rules and relevant modules before implementation edits.
- Identify the exact focused test location for each hardening task, preferring existing module tests near the behavior under change.
- Confirm shared helpers/constants/redactors already available before creating new ones.

**References**
- Rules: `AGENTS.md`, `src/AGENTS.md`, `src/providers/AGENTS.md`, `src/tools/AGENTS.md`, `src/tui/AGENTS.md` as needed.
- Test locations to inspect: `src/agent.rs`, `src/providers/stream.rs`, `src/providers/transport.rs`, `src/config/mod.rs`, `src/tools/mod.rs`, `src/tools/bash.rs`, `src/tools/fs.rs`, `src/tools/capability.rs`, `src/sessions/mod.rs`, `src/tui/mod.rs`, `tests/foundation.rs`.

**Acceptance criteria**
- Each implementation task has an identified focused regression-test location before production edits begin.
- Existing helpers for redaction, provider schema assertions, environment locking, bounded process output, and session append behavior are reused where suitable.
- No broad baseline/failing regression suite is added as a standalone task.

**Guardrails**
- Do not edit production behavior in this task.
- Do not add broad catch-all tests; each later task owns only its directly relevant red/green tests.
- Do not run build/lint/format as part of this planning/preflight step.

**Verification**
- Manual readback during implementation: list chosen test files/functions before editing each task.

### 2. Provider tool-loop and continuation budget bounds

**What**
- Add a small explicit max provider/tool continuation iteration budget in the agent loop.
- Add a focused failing test for continuous tool-call emission before implementation.
- When the budget is exceeded, return a clear diagnostic before issuing another provider continuation request.
- Preserve existing duplicate-tool suppression and response-item/tool-output ordering.

**References**
- `src/agent.rs` loop around `iteration`, `conversation_items`, `continuation_results`, and `seen_tool_calls`.
- `src/agent/util.rs` for request token estimate helpers if diagnostics need request-size context.
- Existing tests near `agent_supports_multiple_tool_iterations` and `agent_continues_past_eight_tool_iterations`.

**Acceptance criteria**
- Normal multi-step tool use still works up to the configured cap.
- A provider that continuously emits tool calls is stopped with a deterministic error after the cap.
- No extra provider request is made after the cap is reached.
- Session/tool event ordering for completed iterations remains unchanged.

**Guardrails**
- Do not introduce async runtime or unbounded queues.
- Do not reduce existing legitimate support below the current tested nine iterations unless the cap is intentionally higher than that.
- Do not alter provider request body construction except as needed by continuation bounds.
- Coordinate `src/agent.rs` edits with session durability work.

**Verification**
- `cargo test agent_supports_multiple_tool_iterations -- --nocapture`
- `cargo test agent_continues_past_eight_tool_iterations -- --nocapture`
- `cargo test provider_tool_loop_stops_at_continuation_budget -- --nocapture`

### 3. Provider protocol edge hardening

**What**
- Add focused failing parser tests for malformed non-empty tool arguments and conflicting duplicate call ids/items before implementation.
- Reject malformed non-empty tool argument JSON instead of wrapping it as `{ "raw": ... }`.
- Detect conflicting duplicate call ids/items where the same stream key/call id receives incompatible name or call id data.
- Keep empty argument text mapping to `{}` for provider compatibility.

**References**
- `src/providers/stream.rs`: `PendingToolCall`, `collect_tool_call`, `arguments_as_text`, `parse_arguments_text`, `finish`.
- Existing parser tests in `src/providers/stream.rs`.

**Acceptance criteria**
- Non-empty invalid arguments produce an error with a redacted diagnostic snippet.
- Empty/whitespace arguments continue to produce empty object arguments.
- Duplicate identical fragments do not break valid streams, but conflicting call id/name data returns a clear error.
- Existing response item and terminal completion parsing tests still pass.

**Guardrails**
- Do not make parser depend on tool execution internals.
- Do not log raw SSE or credentials.
- Preserve split UTF-8 buffering behavior in transport.

**Verification**
- `cargo test stream_parser_reports_incomplete_tool_call_arguments -- --nocapture`
- `cargo test stream_parser_rejects_malformed_non_empty_tool_arguments -- --nocapture`
- `cargo test stream_parser_rejects_conflicting_duplicate_call_ids -- --nocapture`
- `cargo test stream_parser_parses_terminal_response_completed_payload_before_done -- --nocapture`

### 4. Credential redaction hardening

**What**
- Add focused failing tests proving credential-bearing `Debug` output and failed provider bodies do not leak secrets.
- Implement redacted `Debug` for credential-carrying config/auth types or remove derived `Debug` where not required.
- Strengthen failed provider body redaction to cover bearer tokens, auth-like JSON fields, account ids where applicable, and existing `sk-`/JWT-like values.

**References**
- `src/config/mod.rs`: `Auth`, `AuthProviderRecord`, `ProviderCredential`, `AuthState`, `EffectiveConfig` debug surfaces.
- `src/providers/transport.rs`: `redact_response_body`.
- `src/output.rs` and `src/sessions/mod.rs` for existing redaction helpers/patterns.

**Acceptance criteria**
- `format!("{:?}", ...)` for credential-bearing config/auth values does not include API keys, access tokens, refresh tokens, bearer tokens, or account ids.
- Failed provider body redaction preserves useful status/error context while removing secret values.
- Existing session payload redaction remains intact.

**Guardrails**
- Do not add new dependencies for redaction unless standard library/existing helpers are demonstrably insufficient.
- Do not redact so aggressively that all diagnostics become useless; status codes and non-secret error labels should remain.
- Do not store real credentials in fixtures.
- Coordinate `src/config/mod.rs`, `src/sessions/mod.rs`, and `src/providers/transport.rs` edits with config/session/provider tasks.

**Verification**
- `cargo test redact_response_body_removes_failed_response_secrets -- --nocapture`
- `cargo test credential_debug_output_is_redacted -- --nocapture`
- `cargo test session_append_redacts_sensitive_payload_values -- --nocapture`

### 5. Tool resource bounds and honest shell contract

**What**
- Add focused failing tests for bounded bash output, filesystem read/write/edit limits, provider schema limits/descriptions, and README/tool-description consistency.
- Bound `bash` stdout/stderr captured output and report truncation in metadata/content.
- Add filesystem tool bounds for `read` bytes/lines, `write` content bytes, `edit` file size/content bytes, and edit count.
- Update provider tool descriptions/schema and README so shell is explicitly **not sandboxed**, and filesystem bounds are clear.

**References**
- `src/tools/bash.rs`, `src/tools/process.rs` for bounded pipe patterns.
- `src/tools/fs.rs`, `src/tools/args.rs`, `src/tools/capability.rs`.
- `README.md` tool and limitations sections.
- Existing tool tests in `src/tools/mod.rs`; provider schema tests in `src/providers/mod.rs`.

**Acceptance criteria**
- Central constants define bash stdout/stderr capture limits, filesystem read byte/line limits, write/edit content byte limits, and edit count limits.
- Long bash stdout/stderr cannot allocate unbounded memory; metadata includes truncation flags and the same limits documented in README/schema descriptions.
- `read`, `write`, and `edit` reject or truncate according to explicit constants and error messages.
- `edit` rejects too many edits before reading/applying content.
- Provider schema descriptions and README state bash is cwd-preflighted but not sandboxed; no OS sandbox is claimed.
- Provider schema tests account for any added max/min constraints without changing tool names/order.

**Guardrails**
- Do not implement or imply OS sandboxing.
- Do not widen cwd/root access or loosen symlink/path escape checks.
- Keep limits centralized as constants and avoid overengineering config knobs unless already present.
- Keep README/schema/descriptions/diagnostics/tests synchronized with the constants.

**Verification**
- `cargo test bash_output_is_bounded -- --nocapture`
- `cargo test read_rejects_or_truncates_oversized_files -- --nocapture`
- `cargo test write_and_edit_enforce_content_and_edit_count_bounds -- --nocapture`
- `cargo test mvp_tool_specs_define_provider_order_and_bash_alias -- --nocapture`
- `cargo test assert_tool_schema_contract -- --nocapture`
- Manual consistency check: `rg -n "sandbox|not sandbox|limit|bounded|truncat|max" README.md src/tools src/providers`

### 6. Session/state integrity improvements

**What**
- Add focused failing tests for required user-input append failure and preserved streaming/tool event ordering before implementation.
- Make required user-input session append durable where user-visible session continuity depends on it, instead of best-effort swallowing append failures.
- Improve diagnostics for durable/session failures without aborting purely internal telemetry where best-effort is intended.
- Confirm TUI prompt submission/session diagnostics remain display-only and do not persist UI state.

**References**
- `src/agent.rs`: current `try_record_session_event(..., "user_input", ...)`.
- `src/sessions/mod.rs`: `record_session_event`, `try_record_session_event`, `Session::append`.
- `src/tui/mod.rs`: prompt submission, `/new`, run worker completion/diagnostic paths.
- `src/cli/mod.rs`, `src/cli/interactive.rs`, `shell.rs` for classic/session diagnostics if touched.

**Acceptance criteria**
- Failure to append required `user_input` to an active session returns a clear error before provider/tool execution when appropriate.
- Best-effort telemetry remains best-effort for assistant chunks, tool telemetry, context cache, and automatic diagnostics.
- TUI critical event/session diagnostics remain bounded and do not serialize focus/layout/render state.

**Guardrails**
- Do not persist TUI display state into JSONL sessions or provider payloads.
- Do not make internal telemetry failures abort in-flight provider/tool runs.
- Keep error changes local; avoid broad public error migration.
- Coordinate `src/agent.rs` and `src/sessions/mod.rs` edits with provider-loop and redaction work.

**Verification**
- `cargo test required_user_input_append_failure_blocks_provider_run -- --nocapture`
- `cargo test streaming_tool_turn_preserves_session_event_order -- --nocapture`
- `cargo test tui_records_prompt_or_reports_session_diagnostic_without_persisting_ui_state -- --nocapture`

### 7. CLI/TUI/config targeted fixes

**What**
- Add focused failing tests for unsupported `openai-codex` API-key diagnostics and env-isolated config behavior.
- Add/strengthen unsupported `--api-key` for `openai-codex` diagnostics so users are told to use provider-keyed OAuth instead.
- Add OAuth expiry readiness check using the existing `expires` field if that field is already parsed/trusted; if not feasible without refresh/file-format work, explicitly leave expiry work out and keep expiry-specific tests out of the final verification list.
- Make config tests deterministic by fully isolating/restoring environment variables under the existing env lock.

**References**
- `src/config/mod.rs`: `resolve_provider_credential`, `AuthProviderRecord::OAuth { expires }`, `ProviderCredential`, `AuthState`, config tests.
- `src/cli/interactive.rs`, `shell.rs`, `src/cli/mod.rs` for user-facing auth diagnostics.
- `README.md` authentication sections.

**Acceptance criteria**
- `openai-codex` with `--api-key`/`MC_API_KEY` does not become ready and emits an actionable OAuth diagnostic.
- If expiry readiness is implemented, expired OAuth is not considered ready and diagnostics say import/refresh provider-keyed OAuth auth.
- If expiry readiness is not implemented, the plan handoff/final notes state why it was skipped and no expiry-specific test is claimed.
- Config tests clean up `MC_PROVIDER`, `MC_MODEL`, `MC_API_KEY`, `OPENAI_API_KEY`, `MC_HOME`, and `NO_COLOR` deterministically even on assertion failures.

**Guardrails**
- Do not route API keys to Codex transport.
- Do not implement OAuth refresh unless already supported by a minimal existing path; readiness/diagnostic is enough.
- Do not change auth file format except to read existing `expires` semantics.
- Coordinate `src/config/mod.rs` edits with credential redaction work.

**Verification**
- `cargo test codex_rejects_cli_api_key_with_actionable_diagnostic -- --nocapture`
- Conditional if expiry readiness is implemented: `cargo test codex_expired_oauth_is_not_ready -- --nocapture`
- `cargo test config_precedence_cli_over_env_over_files -- --nocapture`
- `cargo test openai_codex_resolves_oauth_and_ignores_openai_api_key_env -- --nocapture`

### 8. README and user-facing contract alignment

**What**
- Update README sections for auth, built-in tools, and known limitations to match implemented hardening.
- Document shell as not sandboxed; document exact filesystem and bash output bounds from the centralized constants.
- Keep README wording aligned with provider tool descriptions and diagnostics.

**References**
- `README.md` sections around features, auth, built-in tools, subagents, troubleshooting, known limitations.
- `src/tools/capability.rs` descriptions must agree with README.
- Resource constants introduced in task 5.

**Acceptance criteria**
- README contains no claim that bash is sandboxed.
- README explicitly says bash has cwd preflight and output/timeout bounds but no OS sandbox.
- README lists filesystem read/write/edit bounds and behavior in concise user-facing terms that match schema/descriptions/tests.
- Auth docs say `--api-key`/API-key env vars are unsupported for `openai-codex`.

**Guardrails**
- Do not document unimplemented features.
- Do not include secret examples beyond placeholders.
- Do not let README limits diverge from constants or provider schema descriptions.

**Verification**
- Manual grep checks:
  - `rg -n "sandbox|not sandbox|api-key|openai-codex|bounded|limit|truncat" README.md src/tools/capability.rs`

### 9. Final targeted and broad verification

**What**
- Run targeted tests first, then standard Rust verification.
- Fix failures within approved scope only; report anything requiring out-of-scope refactors.

**References**
- Entire crate.

**Acceptance criteria**
- All new and existing relevant tests pass.
- Formatting, check, and clippy pass.
- No new dependencies or public exports unless justified by an actual import/use outside defining file.
- OAuth expiry test is included only if expiry readiness was implemented.

**Guardrails**
- Do not hide type errors with broad `allow`, ignored clippy warnings, or equivalent suppressions.
- Do not commit/branch/stash.
- Do not expand into OS sandboxing, auth refresh implementation, dependency churn, or public API migration.

**Verification**
- Required targeted tests:
  - `cargo test provider_tool_loop_stops_at_continuation_budget stream_parser_rejects_malformed_non_empty_tool_arguments stream_parser_rejects_conflicting_duplicate_call_ids bash_output_is_bounded write_and_edit_enforce_content_and_edit_count_bounds credential_debug_output_is_redacted codex_rejects_cli_api_key_with_actionable_diagnostic -- --nocapture`
- Conditional targeted test if expiry readiness is implemented:
  - `cargo test codex_expired_oauth_is_not_ready -- --nocapture`
- Broad checks:
  - `cargo test`
  - `cargo fmt --check`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `cargo run --bin mc -- --help`
  - `cargo run --bin magi-code -- --help`

## Suggested split boundaries

- **Implementer A: provider/agent hardening** — tasks 1-3 and related tests in `src/agent.rs`, `src/providers/stream.rs`, `src/providers/transport.rs`.
- **Implementer B: tools/docs hardening** — tasks 5 and 8 in `src/tools/*`, `src/providers/mod.rs` schema assertions, and `README.md`.
- **Implementer C: config/session/TUI integrity** — tasks 4, 6, and 7 in `src/config/mod.rs`, `src/sessions/mod.rs`, `src/tui/mod.rs`, CLI/shell diagnostics, and redaction tests.
- Run task 9 once branches/patches are combined; avoid parallel edits to `README.md`, shared test modules, `src/agent.rs`, `src/sessions/mod.rs`, `src/config/mod.rs`, and `src/providers/transport.rs` without coordination.

## Open risks / unknowns

- **Observed:** `bash` currently waits for `wait_with_output`, which captures full stdout/stderr; bounding may require switching to existing bounded pipe readers or equivalent thread joins without changing timeout cleanup.
- **Observed:** `parse_arguments_text` currently wraps malformed non-empty arguments as raw text; rejecting this may surface provider incompatibilities if a provider sends non-JSON tool args.
- **Inferred:** OAuth expiry readiness can be implemented only if existing `expires` semantics are trusted; refresh is out of scope unless a minimal path already exists.
- **Inferred:** Making `user_input` append mandatory can change behavior for sessions on unwritable storage; diagnostic clarity is required to make the failure actionable.
- **Unknown:** Exact resource limit values should be chosen from current behavior and UX tolerance during implementation; keep them conservative, centralized, and documented consistently.
