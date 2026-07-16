# Claude Code → Codex Replay `thinking` Item Fix Plan

## Objective

Prevent a session created with Claude Code/Anthropic thinking blocks from sending unsupported `{"type":"thinking"}` response items to Codex Responses after provider switch.

## Scope and Documentation Decision

- **PRD:** skipped. Bug fix restores existing session-switch continuity; no new user-facing surface.
- **ADR:** skipped. Provider-local replay serialization remains established architecture.
- **RFC:** skipped. Codex rejection and safe minimal handling are unambiguous.
- **In scope:** Codex request-body filtering plus regression coverage.
- **Out of scope:** session JSONL migration/rewriting, Claude Code/Anthropic parser changes, provider redesign, converting Claude signatures to Codex reasoning, retry/auth behavior.

## Evidence

### Observed

- Supplied session `/Users/magimetal/Dev/tmp/f8c7401c-4367-4a18-8523-39f099e692a8.jsonl` persists many `provider_response_item.payload.item` values shaped as `{"type":"thinking","thinking":"...","signature":"..."}` before Claude Code tool calls.
- Same session’s first Codex request fails at provider boundary with HTTP 400: `Invalid value: 'thinking'`; server identifies `input[1]` and lists `reasoning`, not `thinking`, as supported.
- `src/context/replay.rs::ConversationReplayBuilder::push_event` preserves each persisted `provider_response_item` as `ProviderConversationItem::ResponseItem`; this is correct durable replay behavior and should remain provider-neutral.
- `src/providers/anthropic.rs::anthropic_thinking_block` explicitly recognizes `thinking` and `redacted_thinking`. Claude Code reuses this Anthropic-compatible parser, so these are valid source-provider replay items.
- `src/providers/openai/bodies.rs::codex_responses_body` feeds every conversation item through `ResponseInputBuildState::append_codex_conversation_item`.
- `append_codex_conversation_item` currently forwards every response item to `sanitize_codex_replayed_response_item`; that sanitizer removes fields but never rejects `type:"thinking"`, so invalid item reaches Codex `input[]` unchanged.

### Root Cause

Codex serializer has no compatibility boundary for Anthropic-only `thinking`/`redacted_thinking` response items. It forwards them as native Codex Responses items even though Codex accepts only its own `reasoning` item type. Mapping is unsafe because Anthropic signatures have no Codex-compatible meaning.

## Implementation Tasks

### 1. Filter Anthropic-only reasoning blocks at Codex serialization boundary

**What**
- Update `ResponseInputBuildState::append_codex_conversation_item` in `src/providers/openai/bodies.rs` to omit replayed response items whose `type` is `thinking` or `redacted_thinking`.
- Keep existing `append_response_conversation_item` flow and `sanitize_codex_replayed_response_item` behavior for every supported item.
- Preserve order and payloads for messages, Codex `reasoning`, `function_call`, `function_call_output`, and `ProviderToolResult` entries.

**Where**
- `src/providers/openai/bodies.rs`: `ResponseInputBuildState::append_codex_conversation_item` and, only if needed for local clarity, `sanitize_codex_replayed_response_item`.

**Why**
- Codex must never receive Anthropic-only block discriminators, while source-provider sessions remain durable and Anthropic replay remains unchanged.

**Acceptance criteria**
- `codex_responses_body(...)["input"]` contains no item with `type == "thinking"` or `type == "redacted_thinking"`.
- An adjacent replayed Codex `reasoning` item is retained with existing `id`/`status` stripping.
- Function-call/result pairing and chat-completions behavior are unchanged.
- Session replay still preserves Claude thinking blocks for Anthropic/Claude Code continuation; filtering occurs only for Codex request construction.

**Guardrails**
- Do not mutate, rewrite, or delete historical JSONL events.
- Do not transform `thinking` into `reasoning`; source signatures and private-thinking semantics are incompatible.
- Do not alter `include: ["reasoning.encrypted_content"]`, `store: false`, Codex auth, model selection, tools, or retry flow.
- Do not apply this Codex-specific omission to Anthropic/Claude Code serializers.

**Verification**
```sh
cargo test --lib providers::openai::bodies
```

### 2. Add focused cross-provider serialization regression test

**What**
- Add a unit test in existing `src/providers/openai/bodies.rs` test module. Construct a `ProviderRequest::from_conversation(...)` containing, in order:
  1. normal user message;
  2. synthetic Claude-compatible `thinking` item with placeholder signature;
  3. synthetic `redacted_thinking` item;
  4. valid Codex `reasoning` item;
  5. valid `function_call` and matching `ProviderToolResult`/`function_call_output`;
  6. later user message.
- Build with `codex_responses_body` and assert unsupported source-provider items are absent, supported items survive in order, and tool call/result identifiers remain paired.

**Where**
- `src/providers/openai/bodies.rs` tests.

**Why**
- Reproduces failure class without embedding friend session content, credentials, or provider network calls. It guards both malformed value removal and continuity of neighboring history.

**Acceptance criteria**
- Test fails against current implementation because `thinking` appears in Codex `input[]`.
- Test passes after Task 1 and asserts `thinking`/`redacted_thinking` absence by discriminator, not brittle array index alone.
- Test uses synthetic placeholder values only; no session content, tokens, IDs, or account details from supplied JSONL enter repository.

**Guardrails**
- Do not add live Codex or Claude Code tests.
- Do not weaken existing replay test `context::tests::replay::conversation_replay_ignores_reasoning_summary_but_keeps_reasoning_item`; Codex-native reasoning must remain replayable.
- Do not add a test fixture file for this one provider-body regression.

**Verification**
```sh
cargo test --lib providers::openai::bodies
cargo test --lib context::tests::replay::conversation_replay_ignores_reasoning_summary_but_keeps_reasoning_item
```

### 3. Validate surgical scope and Rust checks

**What**
- Re-read changed serializer and test. Confirm filtering is limited to Codex input construction and no dead imports/helpers were introduced.
- Run focused tests before repository checks.

**Where**
- `src/providers/openai/bodies.rs`.

**Why**
- Provider request JSON is an external protocol boundary; compile and formatting checks catch accidental request-shape or unused-code fallout.

**Acceptance criteria**
- Focused regression and existing replay reasoning test pass.
- `cargo fmt --check` and `cargo check` pass.
- No network credentials required or used.

**Guardrails**
- Do not claim live provider recovery without a user-authorized credentialed manual run.
- Report any unrelated verification failure verbatim and separately from this fix.

**Verification**
```sh
cargo test --lib providers::openai::bodies
cargo test --lib context::tests::replay::conversation_replay_ignores_reasoning_summary_but_keeps_reasoning_item
cargo fmt --check
cargo check
```

## Manual Regression Scenario

After automated checks, optional credentialed validation may resume a copied/non-sensitive Claude Code-origin session using Codex. Submit one harmless prompt. Expected: request reaches Codex without `Invalid value: 'thinking'`; prior user/tool/assistant history remains available except provider-private thinking blocks. Do not use or log supplied friend-session contents during this check.

## Risks

- **Over-filtering Codex-native items:** mitigate with explicit retention assertions for `reasoning`, function calls, results, and later user input.
- **Provider-private data leakage:** mitigate by no session fixture and no conversion of source thinking/signatures into prompt text.
- **Future unsupported source item types:** out of scope. This fix targets observed Anthropic `thinking` and `redacted_thinking` discriminators only; unexpected provider item types should remain visible to existing protocol validation rather than silently broad-dropping them.

## Ready for Implementation

YES. Smallest change is Codex-only omission of two Anthropic-specific replay item types, with one body-construction regression test.

## Follow-up Addendum: Codex → Claude Code Replay Regression

### Objective

Add one Claude Code request-body regression test proving Codex-private `reasoning` response items are omitted while user/assistant-visible history and canonical tool continuation remain intact after a provider switch.

### Scope and Documentation Decision

- **PRD:** skipped. Test-only regression coverage for existing serialization behavior; no user-facing surface changes.
- **ADR:** skipped. Claude Code already delegates request-body construction to Anthropic serialization.
- **RFC:** skipped. Current serializer behavior and test seam are unambiguous.
- **In scope:** one test plus required existing-test import reuse in `src/providers/claude_code/tests.rs`.
- **Out of scope:** production serializer changes, replay-builder changes, new fixtures/helpers, live provider calls, and changes to Anthropic/Codex behavior.

### Evidence

#### Observed

- `ClaudeCodeProvider::build_http_request` calls `body::claude_code_messages_body` in `src/providers/claude_code/mod.rs`, which delegates to Anthropic body construction in `src/providers/claude_code/body.rs`.
- `AnthropicBodyBuildState::append_response_item` in `src/providers/anthropic.rs` only accepts Anthropic thinking blocks, canonical function calls/results, or response items with `role` `user`/`assistant`. A Codex `{"type":"reasoning", ...}` item has no role and is therefore dropped.
- `ProviderRequest::from_conversation` preserves supplied interleaving in `src/providers/request.rs`; it is required to represent user → Codex reasoning → visible assistant → function call → tool result → later user history accurately.
- Existing `claude_code_body_preserves_tool_continuation` covers canonical Claude Code tool continuation but not Codex reasoning omission or visible-message ordering.

#### Inferred

- Direct Claude Code provider body construction is smallest regression seam: it proves real Claude Code routing while avoiding duplicated Anthropic-only coverage or network/auth flow.

### Implementation Task

#### 4. Characterize Codex-to-Claude Code replay compatibility

**What**
- Add one test, named `claude_code_body_drops_codex_reasoning_and_preserves_visible_history_and_tool_continuation`, to `src/providers/claude_code/tests.rs`.
- Extend existing provider imports only as needed for `ProviderConversationItem`; reuse `ChatMessage`, `ProviderRequest`, `ProviderToolResult`, `json!`, `ClaudeCodeProvider`, API-key auth, and `CapturingTransport` already present in that test module.
- Construct `ProviderRequest::from_conversation("ignored", ...)` with this exact ordered input:
  1. `Message(ChatMessage::user("before"))`;
  2. Codex `ResponseItem` `{"type":"reasoning","id":"rs_codex","summary":[],"status":"completed"}`;
  3. assistant-visible `ResponseItem` `{"type":"message","role":"assistant","content":"visible reply"}`;
  4. canonical `function_call` response item with `call_id:"call_codex"`, name `read`, and synthetic arguments;
  5. `ToolResult` with same `call_id`, success, and synthetic output;
  6. `Message(ChatMessage::user("after"))`.
- Build request through `ClaudeCodeProvider::build_http_request`; assert body has no `reasoning` discriminator or `rs_codex` value, retains visible assistant text before `tool_use`, maps `call_codex` to both `tool_use.id` and following `tool_result.tool_use_id`, and retains final user text after tool result.

**Where**
- `src/providers/claude_code/tests.rs`: next to `claude_code_body_preserves_tool_continuation`.

**Why**
- Captures reverse provider-switch contract at Claude Code entry point. It prevents future Anthropic serializer changes from leaking unsupported Codex reasoning into Claude Code requests or losing adjacent visible/tool history.

**Acceptance criteria**
- One hermetic unit test executes no network I/O and uses only synthetic values.
- Serialized Claude Code `messages` contain no `reasoning` content/block and no Codex reasoning ID.
- Assistant visible text survives before canonical `tool_use` in same assistant message content.
- Tool call/result both preserve exact `call_codex` ID; later `after` user text follows result in serialized content order.
- No production files, fixtures, dependencies, or broad helpers change.

**Guardrails**
- Do not drop or transform Codex reasoning in `src/context/replay.rs`; replay stays provider-neutral.
- Do not change `src/providers/anthropic.rs`, `src/providers/claude_code/body.rs`, or `src/providers/claude_code/mod.rs` unless test compilation proves a missing test-only import; current source expresses intended behavior.
- Do not assert brittle top-level message indexes where Anthropic intentionally coalesces adjacent same-role messages; inspect ordered content blocks for visible text, tool use/result, and later user text.
- Do not include real session content, credentials, account IDs, encrypted reasoning, or live calls.

**Verification**
```sh
cargo test --lib claude_code_body_drops_codex_reasoning_and_preserves_visible_history_and_tool_continuation
cargo fmt --check
cargo check
```

### Risks / Unknowns

- **Coalesced user content:** Anthropic serializer merges adjacent user messages, so final `after` text may share message content with preceding `tool_result`; assert content sequence rather than separate message count.
- **False green from Anthropic-only coverage:** locating test in Claude Code module and calling `ClaudeCodeProvider::build_http_request` proves wrapper route, headers/body construction boundary, and delegation remain connected.
- **Unknown:** no live Claude Code provider validation is planned; request-body test is sufficient for serialization contract and remains credential-free.

### Ready for Implementation

YES. Current implementation already drops role-less Codex reasoning. Smallest follow-up is one direct Claude Code body-construction regression test.
