# ADR-0042: after_assistant and after_reasoning Hook Phases

- **Status:** Accepted
- **Date:** 2026-06-14
- **Decision Maker:** Magi Metal
- **Related:** [Issue #143](https://github.com/magimetal/magi-code/issues/143); [ADR-0041](0041-opt-in-hook-provider-context-injection.md); [ADR-0021](0021-configurable-tool-call-bash-hooks.md); [ADR-0026](0026-session-persisted-hook-activity.md); [ADR-0027](0027-inherited-hooks-for-subagent-runs.md); [ADR-0028](0028-versioned-hook-context-envelope-and-payload-capture.md); [`src/hooks/mod.rs`](../../src/hooks/mod.rs); [`src/agent/mod.rs`](../../src/agent/mod.rs); [`src/agent/provider_stream.rs`](../../src/agent/provider_stream.rs); [`src/agent/tool_lifecycle.rs`](../../src/agent/tool_lifecycle.rs)
- **Extends:** ADR-0041
- **Supersedes:** None

## Context

ADR-0041 established opt-in provider-visible context injection for `after_tool` hooks. The `context_items` JSON stdout contract lets trusted local scripts append bounded user-role messages to the conversation after a tool result, visible in the next provider request.

Issue #143 requires two additional injection points for the magi-memory system:

1. **`after_assistant`** — fires after the assistant produces a complete message. This lets the memory router correct or augment the agent's stated intent before tools execute.
2. **`after_reasoning`** — fires after a complete reasoning summary. This lets the memory router steer the agent's next action by surfacing relevant memories during the reasoning phase, not just after tool execution.

Both phases need the same provider-context injection capability as `after_tool`: same `context_items` JSON stdout contract, same failure policies, same config structure, same session JSONL audit, same subagent isolation.

The existing `HookRuntime::build_payload` assumes a `ToolCall` and optional `ToolResult`. For assistant/reasoning hooks there is no tool call. The issue's implementation note suggests constructing a synthetic `ToolCall` with `name: "assistant"` or `name: "reasoning"` and placing the text in `arguments: {"text": "..."}`. This reuses the entire existing payload pipeline without changes.

## Decision Drivers

- Reuse the entire existing hook payload, execution, filtering, and injection pipeline.
- Preserve backward compatibility for all existing hook configurations.
- Keep provider visibility explicit and opt-in.
- Maintain conversation ordering: assistant/reasoning message first, injected context next, then next provider request.
- Keep local audit metadata separate from provider-visible content.
- Preserve child/parent subagent isolation from ADR-0027.
- Bound injected content so hook output cannot flood provider context.

## Options Considered

### Option A: Synthetic `ToolCall` reusing existing pipeline

- Pros: Zero changes to `build_payload`, `run_command`, `parse_provider_context_stdout`, lifecycle records, or injection records. The synthetic call carries `name` + `call_id` + `arguments.text`, flowing through `envelope_value` naturally.
- Cons: The lifecycle/injection audit records show `target_tool: "assistant"` or `target_tool: "reasoning"`, which is semantically a tool name. This is acceptable since the `tool` field in the stdin envelope already uses `{"name": "assistant", "call_id": "..."}`.

### Option B: Separate payload path for message phases

- Pros: Cleaner type model; no synthetic tool call.
- Cons: Duplicates the entire payload construction, execution, filtering, lifecycle, and injection pipeline. Significantly more code surface for the same behavior.

### Option C: Generic `include_phases` / `exclude_phases` filtering

- Pros: Finer control over which phases a hook runs in.
- Cons: Over-engineered for v1. `after_assistant` and `after_reasoning` have no tool to filter on, so `include_tools`/`exclude_tools` are simply ignored for these phases. Phase-specific config arrays already provide phase selection.

## Decision

Chosen: **Synthetic `ToolCall` reusing existing pipeline**.

Add `HookPhase::AfterAssistant` and `HookPhase::AfterReasoning` variants. Both support `provider_context_injection` via `phase.supports_context_injection()`, same as `HookPhase::After`. Both reject `failure_policy: "block"` — the event already happened, so blocking is nonsensical.

Add `after_assistant: Vec<HookDefinition>` and `after_reasoning: Vec<HookDefinition>` to `HookSettings`. These arrays use the same `HookDefinition` type and the same `deserialize_after_hook_definitions` validation (rejects `block`).

The `HookRuntime::run_phase` method is generalized: `phase.uses_tool_filter()` returns `false` for the new phases, so `include_tools`/`exclude_tools` are skipped. The `phase.is_after_event()` method replaces `result.is_some()` for `target_ran` semantics — `true` for all phases except `Before`.

### `after_assistant` insertion point

In `src/agent/mod.rs`, after `SessionEventKind::AssistantOutput` is recorded and before the turn loop continues, run `after_assistant` hooks with the full assistant message text. The synthetic `ToolCall` uses `name: "assistant"`, `call_id: "assistant-turn-<iteration>"`, `arguments: {"text": "<full assistant text>"}`.

### `after_reasoning` insertion point

In `src/agent/provider_stream.rs`, `ReasoningSummaryComplete` events are collected into a returned `Vec<String>`. In `src/agent/mod.rs`, after `collect_provider_events` returns, fire `after_reasoning` for each reasoning summary. The synthetic `ToolCall` uses `name: "reasoning"`, `call_id: "reasoning-turn-<iteration>"`, `arguments: {"text": "<full reasoning text>"}`.

### Injection ordering

Injected context items from `after_assistant` and `after_reasoning` are appended to `turn_state.current_turn_items` via `append_provider_context_items`, the same path as `after_tool` injection. They appear in the next provider request after the assistant/reasoning message.

## Consequences

- **Positive:** Memory router gets two additional injection points without duplicating hook machinery.
- **Positive:** Existing hook configs remain unchanged; new phases are opt-in arrays that default to empty.
- **Positive:** Conversation/session replay proves exactly what provider-visible content was injected at each phase.
- **Negative:** `target_tool` in lifecycle/injection audit records uses `"assistant"`/`"reasoning"` rather than a real tool name.
- **Negative:** Provider-visible hook context is deliberate prompt injection surface; docs must make trust boundary explicit for these phases too.
- **Follow-on constraints:** Raw stdout/stderr, hook diagnostics, hook lifecycle records, hook stdin envelopes, payload refs, and local audit records remain provider-invisible.

## Verification

- **Automated:** Config validation tests proving `after_assistant` and `after_reasoning` arrays accept valid definitions and reject `failure_policy: "block"`.
- **Automated:** Hook firing tests proving lifecycle records are written for both new phases.
- **Automated:** Injection tests proving valid `context_items` stdout appends `ProviderConversationItem` for both new phases.
- **Automated:** Backward-compat test proving disabled-injection message-phase hooks do not inject.
- **Automated:** Fail-policy test proving `fail` policy records `hook_failed` without injecting context.
- **Automated:** `is_inert` test proving hooks are not inert when only message-phase hooks are configured.
- **Manual:** In isolated `MC_HOME`, configure an `after_assistant` hook that prints `context_items` JSON; run a turn; inspect session JSONL and provider request to confirm injected context appears after the assistant message.

## Status History

- 2026-06-14: Accepted
