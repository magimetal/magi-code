# Rust Maintainability Resolutions Implementation Plan

## Objective

Implement the prior audit's maintainability fixes for `src/` in the recommended order while preserving current CLI behavior, provider request shape, session persistence semantics, and tool runtime behavior.

## Constraints

- Preserve observable behavior unless a change is required to encode existing semantics more clearly.
- Keep changes small, mechanical, and independently verifiable after each major step.
- Add or preserve characterization tests before moving code that currently owns behavior.
- Do not introduce new dependencies unless an implementation step proves the standard library and existing crates are insufficient.
- Do not redact by logging secrets; avoid adding secret values to tests, diagnostics, or plan examples.
- Do not hide compiler or clippy failures with `as any`-style suppression equivalents, broad `allow` attributes, or panic-based shortcuts.

## Verification Baseline

Before editing implementation files, run and record the current baseline:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

If any baseline command fails, stop and capture the failure as pre-existing before refactoring. Do not refactor through a red baseline unless the failure is explicitly isolated and unrelated.

## Ordered Tasks

### Task 0 — Add/confirm characterization coverage before moving code

**What**
- Identify behavior that will be moved or split in later tasks and ensure tests pin the current contract before mechanical extraction.
- Prefer extending existing module tests over creating broad integration tests unless the behavior crosses crate boundaries.

**References**
- `src/providers/mod.rs`
- `src/tools/mod.rs`
- `src/agent.rs`
- `src/config/mod.rs`
- `src/cli/mod.rs`
- `src/shell.rs`
- `src/commands/mod.rs`
- `src/sessions/mod.rs`
- `src/subagents/mod.rs`
- `tests/foundation.rs`

**Acceptance criteria**
- Existing provider tests still assert request body shape for OpenAI and Codex, stream parser behavior, response item continuation, and tool schema count/order.
- Tool runtime tests still assert dispatch names, argument aliases such as `bash`/`shell` and `oldText`/`newText`, cwd confinement, mutation locking, and result metadata.
- Config/auth tests still assert provider precedence and OpenAI vs Codex credential isolation.
- Session tests still assert append/read round trip, unsafe ID rejection, mismatched event rejection, and most-recent ordering.
- Slash command tests still assert all MVP command names and skill command registration.
- Subagent tests still assert ordering, concurrency cap, session artifact creation, changed-file reporting, cwd confinement, and nesting cap.

**Guardrails**
- Do not rewrite implementation to make tests easier in this task.
- Do not remove existing assertions that pin API shape or error behavior.
- Do not use real credentials in tests.

**Verification**
```sh
cargo test
```

---

### Task 1 — Create a single tool schema/spec source shared by providers and `ToolRuntime`

**What**
- Introduce one internal source of truth for built-in tool names, aliases, descriptions, and JSON schema definitions.
- Replace duplicated/string-coupled provider schema construction and runtime dispatch name matching with lookups from that source.
- Keep provider JSON output identical, including current tool order and schemas.

**References**
- Primary: `src/tools/mod.rs`
- Primary: `src/providers/mod.rs`
- Tests: provider tests in `src/providers/mod.rs`; tool runtime tests in `src/tools/mod.rs`; `tests/foundation.rs`

**Implementation notes**
- Add a `ToolSpec`/`ToolName` representation in `src/tools/mod.rs` or a new `src/tools/spec.rs` submodule when splitting is needed.
- Include canonical names: `read`, `bash`, `edit`, `write`, `ffgrep`, `parallel_subagents`.
- Preserve accepted alias: `shell` dispatches to `bash`.
- Provide a provider-facing function such as `mvp_tool_definitions_json()` that builds the same `serde_json::Value` currently produced by `mvp_tool_definitions()`.
- Make `ToolRuntime::dispatch_inner` canonicalize names via the spec before matching.

**Acceptance criteria**
- Provider request bodies contain the same six tools in the same order with the same required fields and `additionalProperties` values.
- `ToolRuntime::dispatch("shell", ...)` still executes the bash path and reports the canonical `tool_name` currently expected by tests.
- No independent copy of built-in tool descriptions or JSON parameter schemas remains in `src/providers/mod.rs`.
- Unknown tool names still produce an error containing the unknown name.

**Guardrails**
- Do not change provider API body shape.
- Do not rename public tool names.
- Do not make provider code depend on `ToolRuntime` execution internals; share only spec/schema data.

**Verification**
```sh
cargo fmt --check
cargo test providers::tests::request_construction_targets_openai_responses_streaming
cargo test providers::tests::codex_compatible_request_construction_targets_chatgpt_backend
cargo test tools::tests::bash_captures_stdout_stderr_and_exit_code
cargo test slash_command_registry_contains_mvp_and_skill_commands
cargo test
```

---

### Task 2 — Split `providers` into request, transport, stream parser, and tool schema integration

**What**
- Mechanically split the oversized `src/providers/mod.rs` into focused submodules without changing public behavior.
- Keep existing public types available through `crate::providers::*` where current call sites require them.

**References**
- Primary: `src/providers/mod.rs`
- New likely files:
  - `src/providers/request.rs`
  - `src/providers/transport.rs`
  - `src/providers/stream.rs`
  - `src/providers/openai.rs` or `src/providers/responses.rs`
- Tool schema source from Task 1: `src/tools/mod.rs` or `src/tools/spec.rs`
- Call sites: `src/agent.rs`, `src/cli/mod.rs`, `src/subagents/mod.rs`, `tests/foundation.rs`

**Acceptance criteria**
- `ProviderRequest`, `ProviderEvent`, `ToolCall`, `ProviderToolResult`, `Usage`, provider constants, providers, and `ReqwestHttpTransport` remain importable by existing call sites unless Task 3 intentionally narrows external exports.
- OpenAI and Codex request construction tests pass unchanged or with only import-path updates inside provider module tests.
- Stream parser tests pass with identical emitted event sequences.
- Error redaction behavior for failed HTTP responses remains covered by existing or added unit tests.

**Guardrails**
- Move code first; rename only where necessary for module clarity.
- Do not combine this with auth/config changes.
- Do not change transport URLs, headers, reasoning defaults, continuation item order, or stream parsing tolerance.

**Verification**
```sh
cargo fmt --check
cargo check
cargo test providers::tests
cargo test
```

---

### Task 3 — Narrow public API from `src/lib.rs` while preserving needed re-exports

**What**
- Reduce broad `pub mod` exposure to the minimum needed by binaries and integration tests.
- Preserve stable crate-facing imports needed by `src/bin/*.rs`, `tests/foundation.rs`, and any public API intentionally kept for MVP behavior.

**References**
- Primary: `src/lib.rs`
- Binaries: `src/bin/mc.rs`, `src/bin/magi-code.rs`
- Integration tests: `tests/foundation.rs`
- Modules currently exported: `src/agent.rs`, `src/cli/mod.rs`, `src/commands/mod.rs`, `src/config/mod.rs`, `src/context/mod.rs`, `src/instructions/mod.rs`, `src/providers/**`, `src/sessions/mod.rs`, `src/shell.rs`, `src/skills/mod.rs`, `src/subagents/mod.rs`, `src/tools/**`

**Acceptance criteria**
- `run_from_env()` remains public and binaries still compile.
- Integration tests compile using either preserved public modules or explicit re-exports chosen for test-supported public surface.
- Internal-only modules become `mod` where possible.
- Any exported item has at least one import outside its defining file or is intentionally documented as public crate API.

**Guardrails**
- Do not break binary behavior to make the library cleaner.
- Do not move implementation while narrowing exports unless required by Rust visibility.
- Avoid re-exporting entire modules only to keep old broad exposure unless tests/binaries require it.

**Verification**
```sh
cargo fmt --check
cargo check
cargo test
```

---

### Task 4 — Centralize auth/config read-write and replace `api_key_configured` with an auth-state enum

**What**
- Centralize config/auth file loading and runtime auth readiness decisions behind typed APIs.
- Replace shell boolean `api_key_configured` with an enum that represents provider auth state accurately for API key and OAuth providers.
- Preserve existing precedence: CLI API key, `MC_API_KEY`, provider-specific env/file rules, OpenAI legacy compatibility only for `openai`, and Codex OAuth isolation.

**References**
- Primary: `src/config/mod.rs`
- Primary: `src/shell.rs`
- Primary: `src/cli/mod.rs`
- Tests: `tests/foundation.rs`; CLI tests in `src/cli/mod.rs`
- ADR context: `docs/adr/0006-*` if implementation needs rationale only; do not modify ADRs for this refactor.

**Implementation notes**
- Add an enum such as `AuthState::{Ready(ProviderCredential), Missing { provider }, UnsupportedForProvider { provider, credential_kind }}` or a smaller equivalent that supports current shell decisions.
- Keep `EffectiveConfig::auth` if needed by provider construction, but avoid duplicating readiness logic across CLI and shell.
- If read/write helpers are added for `settings.json` or `auth.json`, route existing reads through them, including `load_context_budget`.

**Acceptance criteria**
- Shell readiness checks no longer use an API-key-specific boolean for Codex OAuth readiness.
- Existing config precedence tests pass.
- Missing auth diagnostics remain actionable and do not reveal secret values.
- `load_context_budget` uses the same config read path as other settings loading or an explicitly shared helper.

**Guardrails**
- Do not weaken Codex OAuth vs OpenAI API-key separation.
- Do not add auth persistence mutations unless needed by existing login/logout behavior.
- Do not print or serialize secret values in diagnostics.

**Verification**
```sh
cargo fmt --check
cargo test config_precedence_cli_over_env_over_files
cargo test openai_api_key_env_precedes_provider_keyed_and_legacy_auth
cargo test openai_codex_resolves_oauth_and_ignores_openai_api_key_env
cargo test cli::tests::print_mode_missing_key_returns_actionable_diagnostic_and_persists_events
cargo test
```

---

### Task 5 — Unify session append/error policy

**What**
- Define one policy for when session append failures are ignored versus propagated.
- Apply it consistently across agent execution, CLI print mode, context cache/compaction events, and shell/provider error diagnostics.

**References**
- Primary: `src/sessions/mod.rs`
- Primary: `src/agent.rs`
- Primary: `src/cli/mod.rs`
- Related: `src/context/mod.rs`, `src/subagents/mod.rs`
- Tests: `tests/foundation.rs`; `src/agent.rs` tests; `src/cli/mod.rs` tests

**Implementation notes**
- Consider a small helper such as `record_session_event(...) -> Result<()>` for must-persist paths and `try_record_session_event(...)` for best-effort telemetry.
- Document which event categories are best effort (`assistant_chunk`, cache telemetry) and which should propagate (`user_input` in CLI-managed flows, explicit diagnostics in print mode) based on current behavior.
- Preserve currently intentional behavior where agent-internal append calls are best effort unless a test indicates the caller expects propagation.

**Acceptance criteria**
- All session event append sites use the shared helper/policy rather than ad hoc `let _ = session.append(...)` or local duplicate helpers.
- Tests cover at least one propagated append failure path and one best-effort append path if both policies remain.
- Event ordering in existing happy-path tests remains unchanged.

**Guardrails**
- Do not silently change CLI exit behavior unless the current behavior is explicitly characterized and preserved.
- Do not make high-frequency streaming chunk appends abort provider streaming unless that is already current behavior for that path.

**Verification**
```sh
cargo fmt --check
cargo test session_jsonl_append_and_read_round_trip
cargo test session_append_rejects_mismatched_or_unsafe_event_ids
cargo test agent::tests::agent_continues_after_one_tool_result_and_records_session_events
cargo test cli::tests::print_mode_successful_provider_prompt_does_not_duplicate_session_events
cargo test
```

---

### Task 6 — Implement enum-backed slash command registration and dispatch

**What**
- Replace string-coupled slash command behavior with typed built-in command identifiers.
- Keep skill command registration dynamic and preserve current command names.

**References**
- Primary: `src/commands/mod.rs`
- Primary: `src/shell.rs`
- Related: `src/cli/mod.rs`
- Tests: `tests/foundation.rs`; any shell tests in `src/shell.rs`

**Implementation notes**
- Add `BuiltInCommand` enum variants for `Model`, `Login`, `Logout`, `Session`, `New`, `Compact`, `Resume`, and `Quit`.
- Change `CommandKind::BuiltIn` to carry `BuiltInCommand`.
- Centralize name parsing/display on the enum so command strings live in one table.
- Keep `CommandRegistry::get("/name")` behavior unchanged.

**Acceptance criteria**
- MVP command names still resolve with leading slash inputs.
- Skill commands still resolve as `CommandKind::Skill { skill_name }`.
- Shell dispatch matches enum variants, not raw command strings.
- Help/list output order remains deterministic.

**Guardrails**
- Do not alter user-facing slash command names.
- Do not change skill discovery precedence.
- Do not implement new slash command behavior in this task.

**Verification**
```sh
cargo fmt --check
cargo test slash_command_registry_contains_mvp_and_skill_commands
cargo test commands::tests shell::tests
cargo test
```

---

### Task 7 — Encapsulate subagent scheduler state before cancellation/timeouts

**What**
- Encapsulate queue/results/worker state in a scheduler type so future cancellation and timeout support can be added safely.
- Preserve current parallel subagent semantics exactly.

**References**
- Primary: `src/subagents/mod.rs`
- Related: `src/tools/mod.rs` for `parallel_subagents` tool integration
- Related: `src/agent.rs`, `src/cli/mod.rs` for subagent runtime configuration
- Tests: subagent tests in `src/subagents/mod.rs`; agent test for `parallel_subagents`

**Implementation notes**
- Introduce a private `SubagentScheduler` struct that owns prepared tasks, queue, results, concurrency, and run config.
- Keep current thread spawning model unless a separate future plan adds cancellation/timeouts.
- Replace raw `Arc<Mutex<Vec<Option<_>>>>` and queue setup in `run_parallel_subagents` with scheduler methods.

**Acceptance criteria**
- Results preserve input order and stable IDs `g1..gN`.
- Concurrency clamp behavior remains unchanged.
- Failure isolation, session artifact creation, changed-file reporting, cwd validation, and nesting cap tests pass unchanged.
- No new cancellation or timeout semantics are exposed yet.

**Guardrails**
- Do not add async runtime or new concurrency dependencies.
- Do not change max task/depth constants.
- Do not hold mutex guards across provider execution.
- Replace mutex `.expect(...)` panic policy only if done consistently with existing error return paths and covered by tests; otherwise leave behavior for a dedicated panic-policy task.

**Verification**
```sh
cargo fmt --check
cargo test subagents::tests
cargo test agent::tests::agent_executes_parallel_subagents_tool_call_and_continues
cargo test
```

---

### Task 8 — Address mutex `expect` panic policy where behavior can be preserved

**What**
- Audit mutex lock `.expect(...)` sites and replace avoidable panic paths with typed error returns where functions already return `Result`.
- Preserve explicit crash-fast behavior only where recovering from poisoning would produce unsafe or misleading state.

**References**
- Primary: `src/tools/mod.rs`
- Primary: `src/subagents/mod.rs`
- Test-only mutex use: `src/agent.rs`, `src/subagents/mod.rs`, `tests/foundation.rs`

**Acceptance criteria**
- Production mutex lock failures in `ToolRuntime` and subagent scheduler return failed `ToolResult`/`anyhow::Error` where practical instead of panicking.
- Test helper mutex `.unwrap()` usage may remain if it is not production code.
- No lock is held across provider execution or file I/O longer than current mutation-lock intent requires.

**Guardrails**
- Do not obscure poisoned-lock errors; include enough context in the returned error.
- Do not alter file mutation serialization semantics.
- Do not broaden this into a concurrency rewrite.

**Verification**
```sh
cargo fmt --check
cargo check
cargo test tools::tests::cloned_runtimes_serialize_mutations_to_same_path
cargo test subagents::tests::scheduler_preserves_order_and_isolates_failures
cargo test
```

---

## Final Verification Sequence

Run the full verification sequence after all tasks are complete:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

If clippy reports warnings from moved code, fix the code rather than suppressing the lint unless there is a documented false positive and a narrow `#[allow(...)]` is justified.

## Key Assumptions

- Current tests are close enough to existing behavior to act as characterization coverage once gaps above are filled.
- `tests/foundation.rs` represents public crate behavior that should continue to compile after narrowing `src/lib.rs`.
- The provider/tool schema must remain JSON-compatible with the current OpenAI Responses and Codex-compatible request bodies.
- The user wants maintainability refactors only; PRD/ADR updates are intentionally skipped.

## Risks / Unknowns

- **Observed:** `src/providers/mod.rs`, `src/tools/mod.rs`, `src/agent.rs`, and `src/subagents/mod.rs` contain substantial behavior and tests in single files; mechanical splitting can cause visibility churn.
- **Observed:** Some session append sites intentionally ignore errors while CLI wrapper paths propagate diagnostics; policy must be characterized before unification.
- **Observed:** `api_key_configured` is used as a shell readiness boolean even though Codex OAuth is the default provider path.
- **Inferred:** Narrowing `src/lib.rs` may require updating integration test imports or adding intentional re-exports.
- **Unknown:** Whether downstream users outside this repository depend on the current broad library module exports.
