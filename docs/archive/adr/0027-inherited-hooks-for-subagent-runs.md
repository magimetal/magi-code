# ADR-0027: Inherited Hooks for Subagent Runs

- **Status:** Accepted
- **Date:** 2026-05-26
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0045](../prd/0045-subagent-hook-inheritance.md); [ADR-0005](0005-subagent-parity-and-tool-safety-boundaries.md); [ADR-0021](0021-configurable-tool-call-bash-hooks.md); [ADR-0023](0023-use-full-structured-conversation-replay-for-session-continuity.md); [ADR-0026](0026-session-persisted-hook-activity.md); [`src/hooks/mod.rs`](../../src/hooks/mod.rs); [`src/subagents/mod.rs`](../../src/subagents/mod.rs); [`src/agent/runner.rs`](../../src/agent/runner.rs)
- **Supersedes:** None

## Context

`parallel_subagents` starts child agent sessions with isolated message history, cwd context, and child session JSONL artifacts. ADR-0005 established subagent parity with main-agent capabilities unless task context narrows them. ADR-0021 established configurable local hooks around tool dispatch. ADR-0026 made sanitized hook lifecycle records durable local session metadata and explicitly noted that child sessions should use the same rules if explicit child hook runtime support is added.

Current hook behavior is incomplete for subagent parity: parent hooks can wrap the parent `parallel_subagents` tool call, but child subagent tool calls do not inherit or execute the parent hook runtime/settings. Users who configure hooks for audit, policy, or local automation expect delegated child work to run under the same local hook policy as main-agent work.

This decision records that subagent child `AgentRunRequest` construction should receive inherited hook runtime/settings from the parent, rebuilt for child cwd and child session context. Child hook lifecycle records remain local to child session JSONL. Parent provider-visible output and `parallel_subagents` results must not expose child hook internals.

## Decision Drivers

- Preserve subagent parity from ADR-0005 for local execution policy, not only provider/tool availability.
- Keep hook execution configured once at the parent runtime/settings boundary and apply it consistently to delegated child work.
- Preserve provider isolation from ADR-0021 and ADR-0026: hook output and lifecycle metadata remain local-only.
- Keep child session artifacts authoritative for child hook lifecycle records.
- Preserve synchronous/blocking runtime and avoid new dependencies.
- Avoid widening shell permissions, cwd access, root access, or subagent result visibility.
- Make concurrent subagent hook execution explicit because multiple child sessions may run hooks at the same time.

## Options Considered

### Option A: Keep hooks parent-only for subagent work

- Pros: Simplest runtime model; avoids additional child hook construction and concurrency concerns.
- Cons: Violates subagent parity for hook policy; delegated tool calls bypass user-configured hook automation; audit/policy coverage differs between main and child sessions.

### Option B: Inherit parent hook runtime/settings into child runs with child context

- Pros: Preserves hook policy parity; keeps one user configuration surface; records child hook lifecycle in child session logs; maintains parent provider isolation by not aggregating hook internals into `parallel_subagents` results.
- Cons: Requires careful runtime construction so hook cwd/session context is child-specific; increases chance of concurrent hook processes when several subagents run in parallel.

### Option C: Let each subagent rediscover hooks independently from global settings

- Pros: Child sessions could build hooks without parent runtime plumbing.
- Cons: Risks drift from parent effective settings; complicates tests and overrides; makes parent-to-child execution policy less explicit.

### Option D: Aggregate child hook lifecycle details into parent `parallel_subagents` results

- Pros: Parent session would show all hook activity in one place.
- Cons: Breaks provider/result isolation; exposes child-local automation internals to parent provider context; duplicates records already stored in child session JSONL.

## Decision

Chosen: **Inherit parent hook runtime/settings into child runs with child context**.

When `parallel_subagents` constructs each child `AgentRunRequest`, it should pass an inherited hook configuration/runtime derived from the parent effective hook settings. The inherited runtime must be bound to the child execution context: child cwd, child tool activity identifiers, child session recorder, and child-local diagnostics. Hook commands and policies come from the same parent effective settings unless the delegated task or future explicit settings override narrows them.

Child hooks run around child tool dispatch exactly like main-agent hooks. They remain hook-specific local process execution, not calls through the public `bash` tool. Inheritance must not widen shell permissions, cwd/root access, absolute-path policy, or tool safety checks. The child cwd/runtime context decides where the hook process runs and where child lifecycle metadata is recorded.

Child hook lifecycle records follow ADR-0026. They are sanitized local-only session records written to the child session JSONL. They must be excluded from child provider requests and structured conversation replay. They must also be excluded from parent provider-visible messages, parent `parallel_subagents` tool output, and parent result summaries. Parent hooks may still wrap the parent `parallel_subagents` dispatch as a separate parent-level tool call; child hooks are separate child-session activity.

Subagent concurrency may cause multiple child hook processes to run in parallel, bounded by existing subagent concurrency and hook timeout/output policies. The architecture accepts this parallelism but requires tests and documentation to make the behavior explicit. No new async runtime or dependency is introduced.

This ADR supplements ADR-0026 rather than superseding it. ADR-0026 set the persistence and provider-isolation rules for hook lifecycle metadata; this ADR decides that child subagent runs inherit and execute the hook runtime/settings under those same local-only rules.

## Consequences

- **Positive:** Subagent tool calls run under the same configured hook policy as main-agent tool calls.
- **Positive:** Local audit and policy hooks cover delegated work without a second configuration surface.
- **Positive:** Child hook lifecycle records stay in child session JSONL, preserving session ownership and replay filtering.
- **Positive:** Parent provider context remains clean: `parallel_subagents` results do not expose child hook internals.
- **Negative:** Multiple subagents may run hook processes concurrently, increasing local process load and making hook scripts responsible for their own external resource contention.
- **Negative:** Child run construction must correctly rebind inherited hooks to child cwd/session context instead of reusing parent recorder or parent cwd by accident.
- **Follow-on constraints:** Inherited hooks must not widen shell permissions, root/cwd access, absolute-path allowance, provider visibility, result aggregation, or hook payload redaction.
- **Follow-on constraints:** Any future need for per-subagent hook override syntax, serialized hook execution across subagents, or parent-level child hook aggregation requires a separate decision.

## Implementation Impact

- **Subagent request construction:** Extend child `AgentRunRequest` setup so each child receives inherited hook settings/runtime from the parent effective configuration, rebound to child cwd and child session recorder.
- **Hook runtime:** Reuse the existing blocking hook execution path and policy semantics from ADR-0021. Do not execute hooks through provider-visible tools or introduce async runtime/dependencies.
- **Session persistence:** Write child hook lifecycle records only to the child session JSONL using ADR-0026 sanitized local-only schema. Parent session may record the parent `parallel_subagents` hook lifecycle separately if parent hooks match that tool call.
- **Provider/replay boundary:** Exclude child hook lifecycle metadata from child provider replay, parent provider replay, parent `parallel_subagents` tool output, and parent result summaries.
- **Tool safety:** Preserve existing cwd/root/shell guards and child cwd scoping. Inheritance is policy propagation, not permission expansion.
- **Concurrency:** Treat concurrent child hooks as expected under parallel subagent execution. Existing hook timeout/output bounds and subagent concurrency limits remain the control surface.
- **Documentation:** Update hook and subagent documentation during implementation to state that subagents inherit parent hooks, records are child-local, and concurrent subagent hooks may run in parallel.

## Verification

- **Automated:** Add subagent construction tests proving child `AgentRunRequest` receives inherited hook settings/runtime when parent hooks are configured.
- **Automated:** Add child-context tests proving inherited hooks run with child cwd/session context and do not write lifecycle records to the parent session recorder.
- **Automated:** Add provider-isolation tests proving child hook stdout/stderr, diagnostics, and lifecycle records are absent from child provider requests, parent provider requests, parent `parallel_subagents` tool output, and parent result summaries.
- **Automated:** Add safety tests proving inherited hooks do not widen shell permission, cwd/root access, absolute-path policy, or tool result mutation behavior.
- **Automated:** Add concurrency tests or deterministic harness coverage proving multiple subagents may execute hooks concurrently without corrupting child session JSONL records or parent aggregation.
- **Manual:** Run with isolated `MC_HOME`, configured harmless before/after hooks, and `parallel_subagents` concurrency greater than one; inspect parent and child JSONL files to confirm parent records only parent-level hook activity and each child records only its own sanitized hook lifecycle.

## Notes

This ADR is about inherited local hook policy for child agent sessions. It does not add hook mutation middleware, per-subagent hook configuration syntax, parent-visible hook aggregation, broader shell access, or full hook payload retention.

Practical rule: parent settings decide whether hooks exist; child context decides where they run and where their local-only lifecycle records are written.

## Status History

- 2026-05-26: Accepted
