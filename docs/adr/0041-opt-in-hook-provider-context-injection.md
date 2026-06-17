# ADR-0041: Opt-in Hook Provider Context Injection

- **Status:** Accepted
- **Date:** 2026-06-17
- **Decision Maker:** Magi Metal
- **Related:** [Issue #141](https://github.com/magimetal/magi-code/issues/141); [PRD-0061](../prd/0061-opt-in-hook-provider-context-injection.md); [ADR-0021](0021-configurable-tool-call-bash-hooks.md); [ADR-0026](0026-session-persisted-hook-activity.md); [ADR-0027](0027-inherited-hooks-for-subagent-runs.md); [ADR-0028](0028-versioned-hook-context-envelope-and-payload-capture.md); [`src/hooks/mod.rs`](../../src/hooks/mod.rs); [`src/agent/tool_lifecycle.rs`](../../src/agent/tool_lifecycle.rs); [`src/agent/mod.rs`](../../src/agent/mod.rs); [`src/sessions/mod.rs`](../../src/sessions/mod.rs)
- **Supersedes:** None

## Context

ADR-0021 established tool-call bash hooks as local lifecycle automation. It intentionally kept hook stdout/stderr out of provider continuation messages and allowed hooks to affect model-visible behavior only through configured before-hook blocking/failure. ADR-0026 kept hook lifecycle records local-only in session JSONL. ADR-0027 kept inherited subagent hook records child-local. ADR-0028 versioned the hook stdin context envelope and retained provider isolation for hook payloads and payload references.

Issue #141 changes one boundary: trusted `after_tool` hooks need an explicit opt-in path to append provider-visible context after a tool result. This is not arbitrary stdout forwarding and not hook-result mutation. It is a structured context injection contract with configuration gates, byte limits, session persistence, local audit, and subagent isolation.

This ADR records the exception to the previous local-only stdout rule. Existing hooks remain local-only unless provider-context injection is enabled. Raw hook stdout/stderr, diagnostics, lifecycle records, stdin envelopes, and payload refs remain provider-invisible.

## Decision Drivers

- Preserve backward compatibility for all existing hook configurations.
- Make provider visibility explicit and opt-in at configuration time.
- Keep `before_tool` hooks policy-only; they cannot inject provider-visible context.
- Avoid treating arbitrary stdout text as prompt content.
- Preserve provider conversation ordering: tool result first, injected context next, then next provider request.
- Keep local audit metadata separate from provider-visible content.
- Preserve child/parent subagent isolation from ADR-0027.
- Bound injected content so hook output cannot silently flood provider context.

## Options Considered

### Option A: Parse stdout JSON `context_items` from enabled `after_tool` hooks

- Pros: Simple contract for hook authors; explicit JSON shape; works with shell/Python scripts; keeps arbitrary stdout local unless enabled; supports direct conversion to `ProviderConversationItem`.
- Cons: Hook stdout gains dual meaning for opted-in after hooks, so docs/tests must prove disabled hooks keep current local-only semantics.

### Option B: Add a separate hook output file for provider context

- Pros: Avoids overloading stdout and can support larger outputs later.
- Cons: More file lifecycle and cleanup surface; harder for simple scripts; duplicates payload-ref style machinery for a small bounded context item use case.

### Option C: Let hooks mutate tool results

- Pros: Provider already sees tool results, so no new conversation item type would be needed.
- Cons: Breaks the tool-result integrity boundary; makes local automation indistinguishable from actual tool output; conflicts with ADR-0021's no-mutation design.

### Option D: Keep hooks permanently local-only

- Pros: Preserves existing architecture with no new provider-visible risk.
- Cons: Blocks Issue #141 and prevents trusted local analysis hooks from supplying useful context to the assistant.

## Decision

Chosen: **Parse stdout JSON `context_items` from enabled `after_tool` hooks**.

Add an opt-in provider-context injection setting under the hook configuration surface. The implementation may support a global default and per-hook override, but provider visibility must never be enabled implicitly by enabling hooks alone. With no new setting, hook stdout/stderr behavior remains local-only.

When an enabled `after_tool` hook exits according to existing hook policy and writes stdout, `magi-code` parses stdout as JSON using this v1 shape:

```json
{
  "context_items": [
    { "role": "user", "content": "bounded provider-visible context" }
  ]
}
```

Only `after_tool` hooks are eligible. `before_tool` output is never parsed for provider-visible context, even when configuration is present. In v1, accepted context item role is `user`; unsupported roles are invalid. `content` must be a non-empty string and must fit the configured byte limit. The default provider-visible context limit is `4096` bytes and the maximum accepted setting is `16384` bytes.

Valid context items are appended to the agent conversation as `ProviderConversationItem` values after the corresponding tool result has been appended. That ordering keeps the actual tool result intact and makes the injected context available in the next provider request. Injected context is provider-visible conversation content; it is not stored as hook diagnostic metadata and not wrapped in an extra provider-visible marker saying it came from a hook.

The runtime also records a sanitized local-only audit event for injection attempts and successes/failures. The audit event may include hook phase, label, target tool, item count, byte count, and status/category. It must not include raw stdout, full hook stdin, stderr, payload refs, tool arguments/results, credentials, or provider-visible marker text. Provider request construction and structured replay must exclude the audit event exactly like other local-only session events.

Invalid stdout JSON, missing `context_items`, malformed items, unsupported roles, empty content, and over-limit content produce no provider-visible context. They may create sanitized local diagnostics/audit records according to existing hook diagnostic rules. They must not rewrite the tool result and must not fail the turn unless existing hook failure policy already does so for the hook process itself.

Subagent behavior follows ADR-0027. Inherited child hooks may inject context only into the child agent conversation and child session JSONL. Parent provider requests, parent `parallel_subagents` tool output, parent result summaries, and parent session replay must not include child hook injected context or child audit metadata.

## Consequences

- **Positive:** Trusted local after hooks can supply timely context to the assistant without masquerading as tool output.
- **Positive:** Existing hook configs remain safe and unchanged because provider visibility is opt-in.
- **Positive:** Conversation/session replay can prove exactly what provider-visible content was injected.
- **Positive:** Local audit can record injection behavior without polluting provider context.
- **Negative:** Hook stdout semantics become more complex for opted-in after hooks.
- **Negative:** Provider-visible hook context is deliberate prompt injection surface; docs must make trust boundary explicit.
- **Follow-on constraints:** Raw stdout/stderr, hook diagnostics, hook lifecycle records, hook stdin envelopes, payload refs, and local audit records remain provider-invisible except for the parsed, validated `context_items` content.
- **Follow-on constraints:** Any future support for non-user roles, before-hook injection, tool-result mutation, larger retained context artifacts, or parent-visible child hook aggregation requires a new ADR.

## Implementation Impact

- **Config:** Extend hook settings with provider-context injection enablement and context byte limit. Defaults must keep injection disabled and limit at `4096`; accepted configured limit must not exceed `16384`.
- **Hook runtime:** Preserve bounded stdout capture. Add parsing/validation output only for enabled `after_tool` hooks. Keep stderr local-only.
- **Agent lifecycle:** After appending the provider tool result, append validated context items to the same turn conversation before the next provider request is built.
- **Provider adapters:** No provider-specific hook marker is added. Existing provider conversion should serialize injected items as ordinary user conversation items.
- **Sessions:** Persist injected context as provider-visible conversation content. Persist separate local-only audit events for injection status and exclude those events from provider replay/cache material.
- **Subagents:** Rebind inherited hook injection to child session/conversation only; preserve parent result isolation.
- **Documentation:** Update hook docs and README/config examples with the opt-in setting, stdout JSON contract, invalid-output behavior, limits, and warning that injected content is provider-visible.

## Verification

- **Automated:** No-config and disabled-config tests proving hook stdout/stderr remain local-only and provider requests are unchanged.
- **Automated:** Enabled `after_tool` test proving valid stdout JSON appends `ProviderConversationItem` after tool result and before next provider request.
- **Automated:** Invalid JSON/shape/role/empty/over-limit tests proving no context injection and only sanitized local diagnostics/audit.
- **Automated:** `before_tool` test proving valid-looking stdout JSON cannot inject provider-visible context.
- **Automated:** Limit tests proving default `4096` bytes and configured max `16384` behavior.
- **Automated:** Session tests proving injected context replays as provider-visible conversation content while local audit events are excluded from provider replay and cache material.
- **Automated:** Subagent tests proving child hook injection stays in child provider conversation/session and is absent from parent provider requests, parent `parallel_subagents` output, and parent summaries.
- **Manual:** In isolated `MC_HOME`, configure one enabled after hook that prints a small `context_items` JSON document; run a harmless read-only tool; inspect session JSONL and next provider request trace/test harness to confirm provider-visible context plus local-only audit separation.

## Notes

This ADR amends the previous hook local-only rule only for parsed, validated, opt-in `after_tool` `context_items`. It does not make hook stdout generally provider-visible. It does not weaken redaction, payload-ref isolation, session audit filtering, or subagent parent/child boundaries.

Practical rule: tool result stays tool result. Hook context is explicit user-role context, bounded, audited locally, and invisible unless user enabled the airlock.

## Status History

- 2026-06-17: Accepted
