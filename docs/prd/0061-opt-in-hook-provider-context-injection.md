# PRD-0061: Opt-in Hook Provider Context Injection

- **Status:** Completed
- **Date:** 2026-06-17
- **Author:** Magi Metal
- **Related:** [Issue #141](https://github.com/magimetal/magi-code/issues/141); [ADR-0041](../adr/0041-opt-in-hook-provider-context-injection.md); [PRD-0032](0032-configurable-tool-call-bash-hooks.md); [ADR-0021](../adr/0021-configurable-tool-call-bash-hooks.md); [ADR-0026](../adr/0026-session-persisted-hook-activity.md); [ADR-0027](../adr/0027-inherited-hooks-for-subagent-runs.md); [ADR-0028](../adr/0028-versioned-hook-context-envelope-and-payload-capture.md)
- **Supersedes:** N/A

## Problem Statement

Tool-call hooks are currently local automation only. Hook stdout, stderr, diagnostics, lifecycle records, and payload artifacts are intentionally excluded from provider requests except for sanitized before-hook blocking/failure results. That boundary is correct for safety, but it prevents trusted after-tool hooks from supplying fresh local context that should influence the next provider turn.

Issue #141 needs an explicit, opt-in extension: an `after_tool` hook may return structured provider-visible context items, and `magi-code` appends those items to the conversation after the tool result. Disabled hooks and hooks without the new opt-in must behave exactly as they do today.

## User Stories

- As a developer using trusted local hooks, I want an after-tool hook to append concise context to the next provider request so that external local analysis can inform the assistant without pretending to be tool output.
- As a security-conscious user, I want provider-visible hook injection disabled by default so that existing hooks keep stdout/stderr local-only unless I explicitly opt in.
- As a maintainer, I want injected context represented as normal provider conversation items and persisted in the agent conversation so that session replay, provider requests, and audits agree on what the model saw.
- As a user delegating work to subagents, I want hook context injection to stay isolated inside the child session so parent provider context and `parallel_subagents` results do not receive child hook internals.

## Scope

### In Scope

- Add settings to enable or disable provider-visible context injection globally and per hook.
- Support the preferred contract: enabled `after_tool` hooks may print stdout JSON shaped as `{"context_items":[{"role":"user","content":"..."}]}`.
- Parse only enabled `after_tool` hook stdout for provider-visible `context_items`; disabled hooks keep current local-only stdout/stderr behavior.
- Append valid context items as `ProviderConversationItem` values after the corresponding tool result and before the next provider request.
- Persist injected context in the agent conversation and session JSONL so resumed sessions replay the same provider-visible context.
- Record a separate sanitized local audit event that an after-hook injected provider-visible context; this audit event itself must remain local-only and not become a provider marker.
- Reject or ignore invalid JSON, invalid item shape, unsupported roles, empty content, and over-limit content with sanitized local diagnostics only.
- Keep `before_tool` hooks unable to inject provider-visible context.
- Enforce context injection size limits: default `4096` bytes and maximum configurable `16384` bytes.
- Preserve subagent isolation: inherited child hooks may inject only into the child provider conversation and child session; parent provider requests and parent `parallel_subagents` output do not include child hook context or audit internals.
- Add tests for enabled and disabled injection, valid and invalid JSON, limit enforcement, before-hook non-injection, backward-compatible no-config behavior, session persistence/replay, provider request inclusion, local audit event filtering, and subagent isolation.

### Out of Scope

- Letting hooks rewrite tool arguments, rewrite tool results, or mutate provider tool-call metadata.
- Making hook stderr provider-visible.
- Treating arbitrary hook stdout text as provider-visible content without the JSON wrapper.
- Allowing `before_tool` hooks to inject provider-visible context.
- Creating provider-visible markers that say content came from a hook.
- Aggregating child subagent hook context into parent provider requests or parent tool output.
- Adding remote webhook runners, long-running daemons, or a general plugin API.

## Acceptance Criteria

- [x] With no new provider-context injection configuration, existing hook behavior is unchanged: stdout/stderr remain local-only and provider requests do not gain hook content.
- [x] Global and per-hook settings can opt an `after_tool` hook into provider-visible context injection.
- [x] An enabled `after_tool` hook whose stdout is valid JSON with `context_items` appends those items as `ProviderConversationItem` values after the tool result.
- [x] Injected context appears in the next provider request and in the agent conversation/session replay as provider-visible conversation content.
- [x] A sanitized local-only audit session event records that context injection occurred without adding a provider-visible marker or raw hook stdout.
- [x] A disabled hook that prints the same JSON behaves identically to current behavior and does not inject context.
- [x] Invalid JSON, wrong shape, unsupported roles, empty content, and over-limit content do not inject provider-visible context and produce only sanitized local diagnostics/audit records.
- [x] `before_tool` hooks cannot inject context even if configured and even if stdout contains valid `context_items` JSON.
- [x] Default context-injection limit is `4096` bytes; configured values above `16384` are rejected or clamped according to settings policy with tests.
- [x] Subagent child hook injection stays inside child provider conversation and child session JSONL; parent provider requests, parent session replay, and parent `parallel_subagents` output remain free of child hook context/audit internals.
- [x] Existing tests prove backward compatibility for hook stdout/stderr local-only behavior when injection is not enabled.

## Completion Evidence

Completed on 2026-06-17 after implementation and execution review PASS.

Implementation evidence:

- Contract A implemented: successful enabled `after_tool` hook stdout shaped as `{"context_items":[{"role":"user","content":"..."}]}` injects provider-visible context.
- Global and per-hook opt-in settings implemented; defaults keep injection disabled.
- Context size limit implemented with default `4096` UTF-8 bytes and maximum `16384` UTF-8 bytes.
- Validation is all-or-nothing and accepts only `role: "user"` items.
- Injected content is represented as `ProviderConversationItem::Message(ChatMessage::user(...))` and is provider-visible.
- Local-only `hook_context_injection` audit event records injection behavior and is excluded from provider replay/cache material.
- Subagent isolation preserved: child hook injection stays child-local and does not leak through parent provider requests or `parallel_subagents` output.
- `before_tool` hooks never inject provider-visible context.
- Existing hook behavior remains backward compatible when provider-context injection is not enabled.

Verification evidence:

- `cargo fmt --check`: pass.
- `cargo check`: pass.
- `cargo test`: 1642 passed, 0 failed, 10 ignored.
- `cargo clippy -- -D warnings`: pass.
- `cargo run --bin magi-code -- --help`: pass.
- Execution review verdict: PASS after two cycles; fix loop resolved audit path and test coverage gaps.

## Technical Surface

- **Configuration (`src/config/*`):** Add non-secret hook settings for provider-context injection global default, per-hook override, and context byte limit with default `4096` and max `16384`.
- **Hook runtime (`src/hooks/*`):** Capture stdout as today, but expose parsed context items only for enabled `after_tool` hooks. Keep stderr local-only.
- **Agent tool lifecycle (`src/agent/tool_lifecycle.rs`, `src/agent/mod.rs`):** Append provider-visible context after `turn_state.append_tool_result(provider_result)` and before the next provider request.
- **Provider conversation (`src/providers/*`, `src/agent/*`):** Represent injected items as ordinary `ProviderConversationItem` entries with `role: user` and bounded content.
- **Sessions (`src/sessions/*`, `src/persistence.rs`):** Persist injected provider-visible context as conversation content and persist separate sanitized local-only audit metadata that replay excludes from provider requests.
- **Subagents (`src/subagents/*`):** Bind inherited hooks to child conversations/sessions only; preserve parent/child provider isolation.
- **Documentation:** Update README/config examples and hook feature docs during implementation to describe opt-in injection, JSON stdout contract, limits, and safety boundaries.
- **Related ADRs:** [ADR-0041](../adr/0041-opt-in-hook-provider-context-injection.md).

## UX Notes

- Configuration names should make provider visibility explicit. Avoid ambiguous names like `enabled_stdout`.
- Diagnostics should distinguish three cases: hook ran but injection disabled, hook output was invalid for injection, and hook injected bounded context successfully.
- Provider-visible context should read like user-supplied context, not tool output and not local diagnostic metadata.
- Default examples should keep injection disabled unless demonstrating the feature.

## Open Questions

- Exact settings key names are implementation details, but they must clearly separate hook execution enablement from provider-visible context injection enablement.
- Exact local audit event name may be finalized during implementation, but it must remain local-only and excluded from provider replay.

## Revision History

- 2026-06-17: Draft created for Issue #141 before implementation planning.
- 2026-06-17: Moved to Active after implementation plan review passed and work was ready to begin.
- 2026-06-17: Completed after implementation and execution review PASS; acceptance criteria met and verification evidence recorded.
