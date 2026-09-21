# ADR-0021: Configurable Tool-Call Bash Hooks

- **Status:** Accepted
- **Date:** 2026-05-21
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0032](../prd/0032-configurable-tool-call-bash-hooks.md); [PRD-0043](../prd/0043-tui-hook-visibility.md); [ADR-0005](0005-subagent-parity-and-tool-safety-boundaries.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [ADR-0020](0020-per-tool-absolute-path-settings-default-to-allowed.md); [`src/agent/mod.rs`](../../src/agent/mod.rs); [`src/tools/mod.rs`](../../src/tools/mod.rs); [`src/tools/bash.rs`](../../src/tools/bash.rs); [`src/config/mod.rs`](../../src/config/mod.rs)
- **Supersedes:** None

## Context

`magi-code` has a central tool-call workflow: providers stream tool calls, `src/agent/mod.rs` records the call and emits local lifecycle events, `ToolRuntime` dispatches the named built-in tool, and the resulting tool output is sent back to the provider for continuation.

Users need configurable before/after hooks around tool execution so local automation can inspect, log, approve, enrich, or integrate with external systems. [PRD-0032](../prd/0032-configurable-tool-call-bash-hooks.md) defines the product scope and acceptance criteria for this work. The requested behavior is security-biased by default: hook input should be redacted unless users explicitly opt into full payloads, hook failures should warn or be ignored by default, and users should be able to configure stricter failure behavior that blocks the tool call or fails the agent turn.

This is an architecture decision because hooks affect the tool execution pipeline, local process execution, settings schema, provider visibility, and safety boundary around secrets and command execution.

## Decision Drivers

- Keep tool dispatch ordering, provider continuation semantics, and session persistence understandable.
- Avoid recursively invoking the public `bash` tool from hook execution.
- Default to redacted hook payloads so credentials, auth bodies, command text, file contents, and account identifiers are not exposed by accident.
- Allow explicit opt-in to full local hook payloads for users who accept that risk.
- Treat hook output as local diagnostics only; do not send hook stdout/stderr to the provider as tool output.
- Let users choose between non-blocking default failure handling and strict fail/block behavior.
- Reuse existing non-secret settings policy from ADR-0008 without storing credentials in settings.
- Preserve existing built-in tool safety controls from ADR-0005 and ADR-0020.

## Options Considered

### Option A: Implement hooks by issuing hidden calls to the existing `bash` tool

- Pros: Reuses existing shell execution code, cwd checks, timeouts, and bounded output.
- Cons: Blurs provider-visible tools with local lifecycle automation; risks recursive hooks; complicates transcript/session semantics; makes it harder to enforce different payload redaction and failure policies for hooks.

### Option B: Add ad hoc hook execution inside each built-in tool

- Pros: Each tool can provide highly specific context.
- Cons: Duplicates process-running logic and policy handling; risks inconsistent redaction/failure behavior; misses tool aliases or future tool additions unless every tool is updated; makes central ordering hard to audit.

### Option C: Add a dedicated `HookRuntime` invoked around central tool dispatch

- Pros: One policy boundary for redaction, stdin schema, process execution, timeout/output bounds, diagnostics, and failure handling; preserves `ToolRuntime` as the provider tool dispatcher; avoids recursion through public `bash`; applies uniformly across tools and aliases.
- Cons: Adds another runtime subsystem and settings surface; requires careful tests to prove hooks do not leak into provider-visible tool results.

## Decision

Chosen: **Add a dedicated `HookRuntime` invoked around central tool dispatch**.

`HookRuntime` should be configured from durable non-secret settings and called from the central orchestration path in or adjacent to `src/agent/mod.rs::execute_tool_call`, before and after the existing `ToolRuntime` dispatch. It must not call the public `bash` tool to execute hook commands. Instead, it owns a small local process runner or shared lower-level process helper with hook-specific policy, bounds, and diagnostics. Configured hooks are shell command strings run by the platform shell; Python is supported by invoking it shell-compatibly, for example `python3 scripts/magi-hooks/audit.py` or an executable `./scripts/magi-hooks/audit.py` with a shebang.

Hooks receive a JSON document on stdin. The default payload is a redacted schema containing enough metadata for safe automation, such as hook phase, tool name, call id/activity id, cwd, timestamp, and redacted argument/result summaries. Full arguments, full tool results, command bodies, file contents, stdout/stderr, environment-derived values, OAuth/API-key-like strings, account ids, bearer headers, auth codes, and similar sensitive material must be omitted or replaced with redaction markers by default.

Users may explicitly configure full payloads for selected hooks or globally within the hook settings surface. Full-payload mode is local-only and must be documented as potentially exposing secrets to the configured hook process.

Failure policy is configurable. The default policy is non-blocking: hook process failures, timeouts, invalid exits, and hook-output truncation should produce local diagnostics and allow the tool workflow to continue. Strict policies are available:

- **before hook block/fail:** prevent the tool from running and return a failed local tool result or agent-turn error according to the configured policy.
- **after hook fail:** fail the agent turn after the tool result is recorded locally, without rewriting the provider-visible tool result unless the policy explicitly defines a provider-visible tool failure for before-hook blocking.

Hook stdout/stderr and diagnostics are local output/session diagnostics only. They are not included in `ProviderToolResult.output`, provider continuation messages, or provider request metadata. A hook may influence execution only through configured failure policy, not by mutating tool arguments or tool results in transit.

## Consequences

- **Positive:** Hooks become a clear local lifecycle subsystem rather than hidden provider tool calls.
- **Positive:** Redaction and failure policy are centralized and testable.
- **Positive:** Existing built-in tools do not each need bespoke hook logic.
- **Positive:** Provider-visible tool results remain the output of the actual tool, not the hook process.
- **Negative:** The implementation must add a new settings schema, runtime type, process execution path, diagnostics, and regression tests.
- **Negative:** Full-payload mode creates deliberate local data-exposure risk and must remain explicit.
- **Follow-on constraints:** Hook execution must remain bounded by timeout, output capture size, process-tree cleanup where supported, and cwd/root checks appropriate to local command execution. Hook config must not store secrets; users should reference environment variables or external files if their hook command needs credentials.

## Implementation Impact

- **Config:** Add typed hook settings under `~/.mc/settings.json`, using optional fields with safe defaults. The schema should cover enabled hooks, before/after phases, command/args, timeout/output bounds, payload mode (`redacted` by default, explicit `full` opt-in), and failure policy (`warn` or `ignore` by default, strict `block`/`fail` modes by explicit configuration).
- **Agent/tool orchestration:** Invoke `HookRuntime` around the central tool dispatch path in or adjacent to `execute_tool_call`, after the tool call has been recorded and local start events have been emitted, but before the actual tool runs for before-hooks and after the actual tool returns for after-hooks.
- **Hook runtime:** Execute configured commands directly through hook-specific process handling or a shared lower-level process helper, not through `ToolRuntime::dispatch("bash", ...)`. Pass hook data through stdin JSON and keep stdout/stderr bounded.
- **Redaction:** Build a dedicated redacted payload constructor. Do not reuse debug formatting as a redaction boundary. Treat API keys, OAuth tokens, refresh tokens, bearer headers, auth codes, account ids, command bodies, file contents, and tool stdout/stderr as sensitive unless full payload mode is explicitly selected.
- **Output/session diagnostics:** Surface hook start/finish/failure diagnostics locally without adding hook output to provider continuation messages. Session records may include hook diagnostic metadata only after redaction.
- **Documentation:** Update README settings documentation when implemented, including defaults, examples, payload modes, failure policies, TUI visibility opt-in, and the warning that full payloads are local but may contain secrets. Clarify that hook commands run through the platform shell and may invoke Python through simple preflight-safe command strings.

## Verification

- **Automated:** Add config deserialization/default tests proving hooks are disabled or inert by default, payload mode defaults to redacted, failure policy defaults to non-blocking, and explicit strict/full settings are accepted.
- **Automated:** Add orchestration tests proving before hooks run before tool dispatch, after hooks run after tool dispatch, and hook failures follow warn/ignore/block/fail policy.
- **Automated:** Add provider-continuation tests proving hook stdout/stderr and diagnostics never appear in `ProviderToolResult.output` or provider request messages.
- **Automated:** Add redaction tests with representative secrets and sensitive payloads, including API-key-like strings, OAuth/access/refresh fields, bearer headers, account ids, auth codes, command bodies, file content, and tool stdout/stderr.
- **Automated:** Add process-bound tests for timeout, output truncation, cwd handling, and process-tree cleanup behavior where supported.
- **Manual:** Configure one harmless before hook and one harmless after hook in an isolated `MC_HOME`; run a read-only tool call; confirm local diagnostics appear, provider-visible tool output is unchanged, and switching a hook to strict failure changes the run outcome as documented.

## Notes

This ADR does not define a plugin API that can rewrite tool arguments or results. Hooks are local lifecycle commands with diagnostics and policy-controlled blocking only. If future work needs mutating middleware, write a new ADR. Different beast. Sharper teeth.

## Status History

- 2026-05-21: Accepted
