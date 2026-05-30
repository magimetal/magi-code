# Plan: Parallel Subagents Optional Identity

## Objective
Fix `parallel_subagents` so each task may omit `identity`. When absent, dispatch must run child with parent/base agent prompt only and must not append any identity-specific prompt. Explicit valid identities must keep current behavior; explicit invalid identities must still fail before child execution.

## Observed Context
- `src/tools/capability.rs` describes identity as optional and task schema requires only `intent`.
- `src/tools/args.rs` has `ParallelSubagentTaskArgs.identity: Option<String>` and validates identity only inside `if let Some(identity)`.
- `src/subagents/mod.rs` has `SubagentTask.identity: Option<String>` and `child_agent_for_task()` returns `config.parent_agent.clone()` when identity is absent.
- Existing direct subagent coverage includes `no_identity_preserves_base_child_prompt_without_profiles_or_discovery_metadata`, but `src/tools/mod.rs` does not currently prove tool-runtime dispatch calls the parallel-subagents handler when identity is omitted.

## Assumptions
- Bug is on the tool invocation/argument-validation path or a recent/target branch regression near that path, not a requested schema/API redesign.
- `agent` remains only a display/persona label and must not be treated as identity fallback.
- No README/PRD/ADR update needed because documented contract already says identity is optional.

## Tasks

### 1. Reproduce missing-identity failure at tool runtime boundary
**What**
Add a focused regression test that dispatches `parallel_subagents` through `ToolRuntime` with `tasks: [{"intent":"inspect"}]` and no `identity` field.

**References**
- `src/tools/mod.rs`
- `src/tools/args.rs`
- `src/subagents/mod.rs`

**Acceptance Criteria**
- Test uses `runtime().with_parallel_subagents(...)` to install a stub handler.
- Stub handler is called for missing identity and returns success.
- Test fails before implementation if current bug rejects missing identity.
- Test asserts no validation error mentioning `identity` occurs.

**Guardrails**
- Do not weaken invalid identity validation.
- Do not require real provider/subagent execution for this boundary test.
- Do not add dependencies or broad test harness changes.

**Verification**
- `cargo test parallel_subagents_accepts_missing_identity_before_dispatch`

### 2. Fix argument/schema handling so omitted identity is accepted
**What**
Make smallest code change needed after failing test identifies source. Likely surfaces:
- Keep `src/tools/args.rs::ParallelSubagentTaskArgs.identity` as `Option<String>`.
- Ensure conversion validates only `Some(identity)` and passes `None` through unchanged.
- Ensure `src/tools/capability.rs` task `required` array remains `['intent']`; `identity` must stay property-only, not required.
- If failure comes from another validator/normalizer, update only that validator to treat absent identity as valid while still rejecting invalid present identity.

**References**
- `src/tools/args.rs`
- `src/tools/capability.rs`
- `src/tools/mod.rs`
- `src/subagents/mod.rs`

**Acceptance Criteria**
- Missing `identity` reaches parallel-subagents dispatch as `SubagentTask { identity: None, ... }`.
- Explicit invalid identity values (`../frontend`, leading/trailing whitespace) still fail before handler execution.
- Tool definition JSON still marks only `intent` as required for each task.

**Guardrails**
- Do not change task limits, concurrency bounds, cwd/root safety, nesting depth, cancellation, scheduler behavior, or provider loop behavior.
- Do not make `agent` an identity fallback.
- Do not silently trim identity; invalid formatting must remain invalid.

**Verification**
- `cargo test parallel_subagents_accepts_missing_identity_before_dispatch`
- `cargo test parallel_subagents_rejects_whitespace_identity_before_dispatch`
- `cargo test parallel_subagents_schema_bounds_tasks_and_concurrency`

### 3. Protect child prompt behavior when identity is absent
**What**
Confirm or add direct subagent coverage that no-identity tasks use the base child system prompt and do not append discovered profile metadata or any identity-specific prompt body.

**References**
- `src/subagents/mod.rs`
- `src/subagents/profiles.rs`
- `src/agent/runner.rs` if prompt composition failure is outside subagent module

**Acceptance Criteria**
- No-identity child provider request system prompt equals base parent child prompt.
- Profile body inserted into config is absent from child system prompt.
- Explicit valid identity still appends selected profile prompt.

**Guardrails**
- Preserve explicit identity behavior and `unknown_identity_fails_without_provider_call`.
- Do not expose primary agent profile body or discovery metadata to no-identity child prompts.

**Verification**
- `cargo test no_identity_preserves_base_child_prompt_without_profiles_or_discovery_metadata`
- `cargo test selected_primary_agent_is_excluded_from_subagent_identity_child_prompt`
- `cargo test unknown_identity_fails_without_provider_call`

### 4. Run focused then standard Rust checks
**What**
After implementation and re-reading modified files, run targeted tests first, then crate-level checks appropriate to surgical Rust bug fix.

**References**
- `src/tools/mod.rs`
- `src/tools/args.rs`
- `src/tools/capability.rs`
- `src/subagents/mod.rs`

**Acceptance Criteria**
- Targeted tests pass.
- Formatting unchanged or corrected.
- Crate still type-checks.
- No dead imports/exports introduced.

**Guardrails**
- No new dependencies.
- No async/runtime model changes.
- No public API exports unless separately justified by tests/imports.

**Verification**
- `cargo fmt --check`
- `cargo test parallel_subagents_accepts_missing_identity_before_dispatch`
- `cargo test parallel_subagents_rejects_whitespace_identity_before_dispatch`
- `cargo test no_identity_preserves_base_child_prompt_without_profiles_or_discovery_metadata`
- `cargo test selected_primary_agent_is_excluded_from_subagent_identity_child_prompt`
- `cargo test unknown_identity_fails_without_provider_call`
- `cargo check`

## Risks / Unknowns
- **Observed:** Direct subagent path already appears to handle `identity: None`; runtime dispatch boundary lacks explicit missing-identity regression coverage.
- **Inferred:** Actual failure may come from generated tool schema or provider/tool-call validation outside files inspected here; if so, keep fix at schema/validation edge and preserve subagent core behavior.
- **Unknown:** Exact current failing error text was not provided; implementation should capture it in the first failing regression run before editing code.

## Self-Review
- Plan writes only this file under `docs/plans/`.
- Each task has what, references, acceptance criteria, guardrails, and verification.
- Scope stays surgical: optional identity handling, prompt omission when absent, explicit identity validation preserved.
