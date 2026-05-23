# Full Structured Conversation History Replay Implementation Plan

## Objective
Implement PRD-0041 and ADR-0023: resumed/continued sessions must send full ordered structured provider-visible history plus current user prompt, never a silently truncated recent flattened context block. If full request exceeds configured context threshold, fail locally with clear remediation. Compaction/summarization stays out of scope.

## Scope
- Implementation touches Rust request assembly, replay mapping, provider serialization, token/cache diagnostics, focused tests, README/config docs.
- No async runtime, provider thread state, summarization, compaction, transcript editing, or new user controls.
- Preserve blocking runtime, append-only JSONL sessions, secret redaction, tool continuation semantics, and existing provider/tool safety checks.

## Source Requirements
- PRD: `docs/prd/0041-full-structured-conversation-history-replay.md`
- ADR: `docs/adr/0023-use-full-structured-conversation-replay-for-session-continuity.md`

## Evidence Read During Planning
- `AGENTS.md`, `AGENTS_CUSTOM.MD`, `src/AGENTS.md`, `src/providers/AGENTS.md`, `docs/AGENTS.md`
- `docs/prd/0041-full-structured-conversation-history-replay.md`
- `docs/adr/0023-use-full-structured-conversation-replay-for-session-continuity.md`
- `src/agent.rs`, `src/context/mod.rs`, `src/sessions/mod.rs`, `src/providers/request.rs`, `src/providers/openai.rs`, `src/providers/stream.rs`, `src/providers/mod.rs`, `src/agent/util.rs`
- `README.md`, `tests/foundation.rs`, `config/example.settings.json`

## Existing Behavior Summary
- `AgentSession::build_messages` in `src/agent.rs` builds only `[system, current user]` and appends `session_context_block(...)` text into system prompt.
- `session_context_block` / `recent_events_context` in `src/context/mod.rs` reads bounded recent session events and truncates by `keep_recent_tokens`.
- `ProviderRequest` in `src/providers/request.rs` separates `messages`, `response_items`, and `tool_results`; serializers in `src/providers/openai.rs` append response/tool items after all messages, which cannot preserve arbitrary old user/assistant/tool interleaving.
- `ProviderEvent::ResponseItem` values are used only in-memory during current tool continuation and are not persisted for later replay.

## Implementation Tasks

### 1. Baseline discovery before editing
**What**
- Run searches to locate every flattened-context and request-shape dependency before edits.

**References**
- `src/agent.rs`
- `src/context/mod.rs`
- `src/providers/request.rs`
- `src/providers/openai.rs`
- `src/providers/stream.rs`
- `README.md`
- `config/example.settings.json`
- `tests/foundation.rs`

**Commands**
```sh
rg -n "session_context_block|recent_events_context|keep_recent_tokens|ContextBudget|estimate_messages_tokens|ContextCache::key" src tests README.md config
rg -n "ProviderRequest::new|with_response_items|with_tool_results|response_items|tool_results|ChatMessage::system|ChatMessage::user" src tests
rg -n "user_input|assistant_chunk|assistant_output|tool_call|tool_result|context_cache|hook_diagnostic|session_title|ProviderEvent::ResponseItem" src tests
```

**Acceptance criteria**
- All production call sites of recent flattened session continuity are identified.
- Provider request constructors/serializers needing ordered input support are identified.
- Session event shapes used by current code/tests are listed before replay mapping work starts.

**Guardrails**
- Do not edit code during this task except if search reveals generated docs are stale; update only as later tasks require.
- Do not treat historical docs/plans as shipped behavior when source and README disagree.

**Verification**
- Save search findings in implementation notes or commit message; no build/lint required for this discovery step.

### 2. Add ordered provider input data model
**What**
- In `src/providers/request.rs`, add an ordered provider-visible input enum used by serializers:
  - `ProviderConversationItem::Message(ChatMessage)` for system/user/assistant/tool messages with plain content.
  - `ProviderConversationItem::ResponseItem(Value)` for provider-native items such as Responses `function_call` and `reasoning` items, and chat tool-call assistant records emitted by the stream parser.
  - `ProviderConversationItem::ToolResult(ProviderToolResult)` for tool output tied to a call id.
  - `ProviderConversationItem::LegacyReplayNote { event_type: String, content: String }` for explicit lossy legacy fallbacks that cannot be reconstructed as exact provider-native records.
- Add `ProviderRequest::from_conversation(model, Vec<ProviderConversationItem>)` and keep `ProviderRequest::new(...)` as compatibility constructor by converting `Vec<ChatMessage>` into `Message` items.
- Keep existing `messages`, `response_items`, and `tool_results` fields only if needed for internal compatibility/tests, but make provider serializers consume ordered conversation items as source of truth.
- Add helper methods:
  - `ProviderRequest::conversation_items(&self) -> &[ProviderConversationItem]`
  - `ProviderRequest::with_conversation_items(...)` if implementation ergonomics require it.
  - `ChatMessage::assistant(...)` and `ChatMessage::tool(...)` constructors if tests/replay builder need them.

**References**
- `src/providers/request.rs`: `ChatMessage`, `ProviderToolResult`, `ProviderRequest`
- `src/providers/mod.rs`: re-export only if Rust visibility requires it inside private provider module; do not expand public `src/lib.rs` compatibility surface unless compiler requires and `tests/foundation.rs` covers it.
- `tests/foundation.rs`: update only if public API re-export changes are intentional.

**Acceptance criteria**
- Ordered conversation input can represent: system prompt, prior user, assistant text, function call, function output, later user, later assistant, current user in exact order.
- Existing constructors still compile for current provider/title/tests that use simple messages.
- No new dependency, unsafe code, or async abstraction is introduced.

**Guardrails**
- Do not encode tool calls/results as prose when exact provider-native fields are available.
- Do not expose new public crate API from `src/lib.rs` unless needed and backed by foundation import coverage.
- Do not remove compatibility fields until all internal callers are migrated and tests prove no dead exports remain.

**Verification**
```sh
cargo test providers::request
```
Expected: request model unit tests pass after implementation adds focused tests for constructor compatibility and ordered item preservation.

### 3. Update provider serialization to respect ordered conversation
**What**
- In `src/providers/openai.rs`, change serializers to iterate ordered conversation items in sequence.
- For OpenAI-compatible chat completions:
  - `Message(System/User/Assistant/Tool)` -> chat `messages[]` with role/content.
  - `ResponseItem(function_call)` -> assistant message with `tool_calls[]`, preserving call id, function name, and JSON arguments.
  - `ResponseItem(function_call_output)` or `ToolResult` -> tool message with `tool_call_id` and content.
  - `ResponseItem` with chat-style `{role, content, tool_calls}` -> sanitized chat message using existing `append_chat_response_item` logic.
  - `LegacyReplayNote` -> user message with explicit prefix `Legacy session replay fallback (event_type=...): ...`.
- For OpenAI Codex Responses:
  - System messages become `instructions` in original order joined by blank lines.
  - Non-system `Message` items become `input[]` role/content records in original order.
  - `ResponseItem` values are appended into `input[]` exactly at their ordered position.
  - `ToolResult` becomes `function_call_output` at its ordered position.
  - `LegacyReplayNote` becomes an explicit user input item with the same fallback prefix.
- Retain existing de-duplication for duplicate response/tool items only where needed to avoid invalid duplicate continuation payloads; do not reorder to deduplicate.

**References**
- `src/providers/openai.rs`: `openai_compatible_chat_completions_body`, `codex_responses_body`, `append_chat_response_item`, `provider_tool_result_item`, `chat_tool_result_message`, `message_json`
- `src/providers/stream.rs`: emitted `ResponseItem` shapes for function calls, reasoning, and chat tool calls.

**Acceptance criteria**
- Chat completions body preserves relative order across replayed messages/tool calls/tool outputs/current user.
- Codex body preserves relative order in `input[]` while keeping system prompt in `instructions`.
- Existing tool-call continuation request tests still pass.
- New serializer tests cover both chat-completions and Codex Responses for mixed replay history.

**Guardrails**
- Do not drop `include: ["reasoning.encrypted_content"]`, `store: false`, Codex headers, tool schemas, `tool_choice`, or `parallel_tool_calls`.
- Do not serialize authorization headers/account ids into test fixtures or logs.
- Do not make provider parsing depend on tool runtime internals.

**Verification**
```sh
cargo test providers::tests::request_construction_preserves_function_call_before_tool_output
cargo test openai_compatible_chat_body_converts_response_tool_items_to_chat_messages
cargo test codex_ordered_conversation_replay_preserves_tool_boundaries
cargo test chat_ordered_conversation_replay_preserves_tool_boundaries
```
Expected: old provider tests plus new ordered replay serializer tests pass.

### 4. Build full session replay from JSONL events
**What**
- In `src/context/mod.rs`, add crate-private replay builder, e.g.:
  - `pub(crate) struct ConversationReplay { pub items: Vec<ProviderConversationItem>, pub legacy_lossy_events: Vec<String> }`
  - `pub(crate) fn build_conversation_replay(session: Option<&Session>) -> anyhow::Result<ConversationReplay>`
- Read full session history with `Session::read_events()` in chronological JSONL order for active provider replay. Keep `read_recent_events` only for UI/listing/bounded non-provider use.
- Provider-visible event mapping:
  - `user_input.payload.text` -> `Message(User)`.
  - `provider_response_item.payload.item` -> `ResponseItem(item)` for new persisted exact provider-native items.
  - `tool_call.payload.{id,name,arguments}` -> `ResponseItem(function_call)` when no exact `provider_response_item` for same call id already exists.
  - `tool_result.payload.call_id + payload.result` -> `ToolResult { call_id, tool_name, success, output: result.content }`.
  - `assistant_chunk.payload.text` -> accumulate assistant text segment.
  - `assistant_output.payload.text` -> use only when no assistant chunks were available for that assistant turn; otherwise treat as metadata/usage to avoid duplicating text already reconstructed from chunks.
- Flush pending assistant chunks before any following provider-visible event that is not another assistant chunk/assistant_output, so `assistant text -> tool_call -> tool_result -> assistant text` stays ordered.
- Exclude local-only events from replay:
  - `hook_diagnostic`, `context_cache`, `session_title`, `diagnostic`, slash-command diagnostics, cache metadata, title metadata, and other local telemetry.
- Legacy fallback handling:
  - Text-only old sessions with `user_input` + `assistant_output` replay best-effort as structured user/assistant messages.
  - Tool result events missing `call_id`, malformed tool calls, or unknown provider-visible event shapes become `LegacyReplayNote` with explicit event type and sanitized/compact payload text, or fail clearly if serializer validity would be compromised.
  - Tests must make this lossiness visible; never call it exact replay.

**References**
- `src/context/mod.rs`: replace provider-continuity use of `recent_events_context` / `session_context_block`; keep token estimation/cache helpers.
- `src/sessions/mod.rs`: `Session::read_events`, event redaction, current event shapes.
- `src/agent/tool_continuation.rs`: reuse or move `function_call_item` / `function_call_output_item` helpers if needed. Prefer placing provider-item constructors near provider request model to avoid agent-only coupling.

**Acceptance criteria**
- Full session JSONL is read in order for provider replay.
- Current session event shapes replay without flattened transcript block.
- Legacy session behavior is explicit and tested.
- Local-only telemetry never appears in replay items.

**Guardrails**
- Do not remove `read_recent_events`; bounded session listing/TUI paths still need it.
- Do not invent exact tool structure when legacy data lacks call id/name/arguments.
- Do not add raw credential capture; session append redaction remains in `Session::append`.

**Verification**
```sh
cargo test full_conversation_replay_reads_all_provider_visible_events_in_order
cargo test full_conversation_replay_excludes_local_only_session_events
cargo test legacy_text_only_session_replays_best_effort
cargo test legacy_lossy_tool_event_is_marked_not_exact
```
Expected: replay builder tests prove ordered structured items and explicit legacy handling.

### 5. Persist provider-native response items for future exact replay
**What**
- In `src/agent.rs`, when `ProviderEvent::ResponseItem(item)` is received, persist it as a new event type before it is needed for continuation:
  - `try_record_session_event(run.session, run.cwd, "provider_response_item", json!({"item": item.clone()}))`
- Keep existing `tool_call` and `tool_result` events for readability/backward compatibility.
- Ensure response item persistence is best-effort like assistant chunks/tool telemetry and does not abort an in-flight provider run.
- Avoid persisting duplicate response items if the stream parser already de-duplicates and agent adds synthetic fallback function calls; only persist the provider/synthetic item actually sent in continuation.

**References**
- `src/agent.rs`: provider event match arm for `ProviderEvent::ResponseItem(item)`; `append_tool_call_event`; `conversation_items.extend(turn_response_items)`
- `src/providers/stream.rs`: `ProviderEvent::ResponseItem` values are already filtered to `function_call` and `reasoning` plus chat tool-call response item.

**Acceptance criteria**
- New sessions have durable provider-native response items sufficient to replay function calls/reasoning items after resume.
- Existing readable `tool_call`/`tool_result` events remain append-only.
- No credentials, bearer headers, OAuth tokens, account ids, or auth bodies are introduced into session events.

**Guardrails**
- Do not persist raw HTTP request/response bodies.
- Do not expose hidden reasoning text; only persist existing filtered `ResponseItem` values emitted by the parser.
- Do not make provider response item persistence required for successful streaming.

**Verification**
```sh
cargo test provider_response_items_are_persisted_for_replay
cargo test redacted_session_events_remain_readable_for_resume
```
Expected: response items appear in JSONL, redaction tests still pass.

### 6. Integrate replay into agent request assembly
**What**
- Replace `AgentSession::build_messages` with request-building that returns ordered conversation:
  - `build_initial_conversation(prompt, session)` loads `build_conversation_replay(session)`, appends current `Message(User(prompt))`, and prepends/keeps stable `Message(System(self.system_prompt.clone()))` outside historical replay.
  - Do not append `Session context for continuity:` to system prompt.
- In `run_print_with_tools_streaming_output_inner`:
  - Build initial `base_conversation` before recording current `user_input`, so resumed session does not duplicate current prompt.
  - Create `ProviderRequest::from_conversation(self.model.clone(), base_conversation.clone())` for initial request.
  - During tool continuation, append current-run `ResponseItem` and `ToolResult` items to an ordered `current_turn_items` vector and build each continuation request from `base_conversation + current_turn_items`.
  - Keep duplicate tool-call checks, cancellation checks, sink ordering, assistant chunk batching, and hook behavior unchanged.
- Remove provider-visible use of `session_context_block`, `recent_events_context`, and `keep_recent_tokens` from active assistant request construction.

**References**
- `src/agent.rs`: `run_print_with_tools_streaming_output_inner`, `build_messages`, `ensure_context_fits`, `record_context_cache`
- `src/agent/util.rs`: `estimate_provider_request_input_tokens`
- `src/context/mod.rs`: new replay builder.

**Acceptance criteria**
- Initial provider request includes full prior replay before current prompt.
- Current prompt remains last in initial request.
- Continuation requests include previous request history plus new function calls/tool outputs in order.
- Existing tool loop behavior and output/session ordering regressions still pass.

**Guardrails**
- Do not record current user input before building replay, or current prompt may duplicate.
- Do not broaden tool execution permissions or hook payload behavior.
- Do not change session-title generation except preserving current trigger after durable first user input.

**Verification**
```sh
cargo test resumed_session_replays_prior_history_before_current_prompt
cargo test old_plan_before_recent_slice_remains_provider_visible
cargo test streaming_tool_turn_preserves_session_event_order
cargo test context_usage_emits_again_before_tool_continuation_request
```
Expected: replayed history order is visible in captured `ScriptedProvider` requests; existing streaming/tool ordering tests still pass.

### 7. Replace truncation policy with full-request context failure
**What**
- Replace `ensure_context_fits(&[ChatMessage])` with `ensure_request_context_fits(&ProviderRequest)` using `estimate_provider_request_input_tokens` so messages, response items, tool results, and legacy notes count.
- Call context preflight before every `provider.stream(...)` call, including continuation requests after tool outputs are added.
- Error copy must name estimated size, threshold, max/reserve, and remediation:
  - `full session history request is estimated at {estimated_tokens} tokens, exceeding threshold {threshold} tokens (max_tokens={...}, reserve_tokens={...}); no history was omitted; start a new session or use a future explicit compaction feature`
- Preserve current `context.enabled` semantics only as local preflight toggle: when false, do not truncate and do not drop replay; provider may still reject. Document this if README keeps the field.
- Remove active-provider dependence on `keep_recent_tokens`. Keep config field deserializable for now only if removing it would be a broader settings migration; mark as legacy/not used for provider replay in docs.

**References**
- `src/agent.rs`: `ensure_context_fits`, request loop before provider submission.
- `src/agent/util.rs`: `estimate_provider_request_input_tokens`.
- `src/context/mod.rs`: `ContextBudget`, `estimate_messages_tokens`, `recent_events_context`, tests.
- `config/example.settings.json`, `README.md`: docs for `keep_recent_tokens`.

**Acceptance criteria**
- No silent truncation by `keep_recent_tokens` for provider-visible history.
- Over-threshold full replay fails locally before provider submission in default `context.enabled=true` configuration.
- Error message explicitly says no history was omitted and names remediation.
- Continuation requests also fail before provider submission if tool outputs push context over threshold.

**Guardrails**
- Do not implement compaction or summarization.
- Do not reduce history to fit context.
- Do not remove settings compatibility unless a separate migration is intentionally included and tested.

**Verification**
```sh
cargo test over_window_full_history_fails_before_provider_dispatch
cargo test continuation_over_window_fails_before_provider_dispatch
cargo test bounded_context_reads_keep_recent_events
```
Expected: over-window tests show zero captured provider requests for initial over-window and no extra captured continuation request after threshold breach; bounded recent-read test still passes if kept for non-provider uses.

### 8. Rework context cache material and diagnostics
**What**
- Update context-cache keying to use stable ordered conversation material rather than flattened/recent messages:
  - Add deterministic serialization helper for provider/cache input, not `Debug` strings.
  - Include provider id, model, stable system prompt, and ordered `ProviderConversationItem` values.
  - Keep file fingerprint support unchanged.
- Update `ContextCacheEntry` to store enough sanitized diagnostics for the new request shape, e.g. `conversation_items` or stable `input_material`, while preserving old cache files as safe misses if schema changes.
- Keep `context_cache` session events local-only and excluded from replay.
- Add tests that compare stable material prefixes:
  - unchanged history -> identical prefix/key;
  - appending a new turn preserves old serialized prefix and changes only suffix-dependent material/hash.

**References**
- `src/context/mod.rs`: `ContextCache`, `ContextCacheEntry`, `ContextCache::key`, `stable_hash`.
- `src/agent.rs`: `record_context_cache`.
- `src/agent/util.rs`: token estimate for new request shape.

**Acceptance criteria**
- Cache key is deterministic and ordered for structured replay.
- Appending conversation items does not rewrite meaning through a flattened recent block.
- Cache telemetry remains excluded from provider replay.
- Old cache entries either deserialize through backward-compatible fields or miss safely without panics.

**Guardrails**
- Do not log provider credentials or raw HTTP bodies in cache entries.
- Do not promise provider-side cache hits in README; describe local diagnostics only.
- Do not use `format!("{:?}")` as canonical cache material for new ordered input.

**Verification**
```sh
cargo test context_cache_key_uses_ordered_conversation_material
cargo test context_cache_material_has_stable_prefix_when_history_appends
cargo test full_conversation_replay_excludes_local_only_session_events
```
Expected: deterministic key/material tests pass and replay exclusion remains intact.

### 9. Update tests for PRD/ADR acceptance
**What**
- Add focused module tests in existing test modules; prefer `src/agent.rs`, `src/context/mod.rs`, and `src/providers/openai.rs` over new topology.
- Required coverage:
  - Full structured replay order: user -> assistant -> tool call -> tool result -> user -> current user.
  - Old plan before former 20,000-token recent slice remains provider-visible.
  - No use of `recent_events_context` / `keep_recent_tokens` in active request construction.
  - Initial over-window failure before provider call.
  - Continuation over-window failure before next provider call.
  - Provider serialization for OpenAI-compatible chat completions and Codex Responses.
  - Legacy text-only session best-effort replay.
  - Legacy lossy tool event explicit fallback or clear failure.
  - Local-only telemetry exclusion: `hook_diagnostic`, `context_cache`, `session_title`, diagnostics.
  - Redaction guarantees remain intact.
- Update `tests/foundation.rs` only if new public compatibility exports are intentional.

**References**
- `src/agent.rs` tests: `ScriptedProvider`, captured `ProviderRequest` patterns.
- `src/context/mod.rs` tests: existing context/cache tests.
- `src/providers/openai.rs` tests: provider body construction tests.
- `src/sessions/mod.rs` tests: redaction/readability tests.
- `tests/foundation.rs`: public API compatibility.

**Acceptance criteria**
- Tests directly map to PRD-0041 acceptance criteria and ADR-0023 verification bullets.
- Tests avoid live credentials/network and use scripted providers/transports only.
- Old behavior tests expecting bounded recent context are removed or narrowed to non-provider helper behavior.

**Guardrails**
- Do not weaken duplicate tool-call, hook redaction, cancellation, or sink-error tests.
- Do not add broad snapshot tests containing secrets or provider bodies with auth headers.
- Do not add sleeps or network calls.

**Verification**
```sh
cargo test full_conversation_replay_reads_all_provider_visible_events_in_order
cargo test old_plan_before_recent_slice_remains_provider_visible
cargo test over_window_full_history_fails_before_provider_dispatch
cargo test continuation_over_window_fails_before_provider_dispatch
cargo test chat_ordered_conversation_replay_preserves_tool_boundaries
cargo test codex_ordered_conversation_replay_preserves_tool_boundaries
cargo test legacy_text_only_session_replays_best_effort
cargo test legacy_lossy_tool_event_is_marked_not_exact
cargo test provider_session_context_excludes_hook_diagnostics
cargo test redacted_session_events_remain_readable_for_resume
```
Expected: all targeted tests pass before broad suite.

### 10. Update README and example settings
**What**
- In `README.md` section `Sessions, context, and cache`:
  - State sessions replay full structured provider-visible history in order.
  - State history is not silently summarized/truncated.
  - State default local preflight fails when full request exceeds configured threshold, with remediation: start new session now; future compaction is separate.
  - Clarify `keep_recent_tokens` is legacy/non-provider-replay if retained for settings compatibility, or remove it from examples if production removes the field.
  - Do not promise provider-cache hits; describe cache keys as local diagnostics over stable ordered input.
- Update `config/example.settings.json` if `keep_recent_tokens` is removed or made legacy. If retained, add README note only; JSON cannot carry comments.

**References**
- `README.md`: `Sessions, context, and cache`, `Configuration`, troubleshooting session/context notes.
- `config/example.settings.json`: context config example.

**Acceptance criteria**
- User-facing docs match implemented full-history replay behavior.
- No mention remains that active provider continuity uses recent flattened session events.
- README references one shipped binary: `magi-code`; no in-repo `mc` binary claims.

**Guardrails**
- Do not edit PRD/ADR status in this implementation pass unless explicitly dispatched in DOCUMENT_AUTHORING mode later.
- Do not add credential examples beyond existing placeholders.

**Verification**
```sh
rg -n "recent session|keep_recent_tokens|truncate|truncat|summar|full structured|full history|session context" README.md config/example.settings.json src/context/mod.rs src/agent.rs
```
Expected: matches are either new correct documentation, retained legacy config compatibility, or non-provider helper code; no stale active-provider truncation claim remains.

### 11. Dead-code and compatibility cleanup
**What**
- Remove unused imports/functions after migration:
  - `session_context_block` import/use in `src/agent.rs`.
  - `recent_events_context` / `session_context_block` if no non-provider uses remain and no compatibility reason exists.
  - obsolete tests that assert bounded provider replay.
- If keeping `recent_events_context` for non-provider helper compatibility, rename or document as non-provider/legacy and ensure active request code cannot call it.
- If adding `ProviderConversationItem`, ensure every public/exported item has an internal use or foundation coverage.

**References**
- `src/agent.rs`
- `src/context/mod.rs`
- `src/providers/request.rs`
- `src/providers/mod.rs`
- `src/lib.rs`
- `tests/foundation.rs`

**Acceptance criteria**
- No unused imports/exports remain.
- No active provider request code references recent-only truncation helpers.
- Public API surface stays intentional.

**Guardrails**
- Do not remove session/settings fields if that creates avoidable config deserialization breakage without a migration test.
- Do not broaden `src/lib.rs` exports casually.

**Verification**
```sh
cargo check
cargo clippy -- -D warnings
```
Expected: no dead code/import warnings or clippy warnings.

### 12. Final verification sequence
**What**
- Run targeted tests first, then broader checks.

**Commands**
```sh
cargo test full_conversation_replay_reads_all_provider_visible_events_in_order
cargo test old_plan_before_recent_slice_remains_provider_visible
cargo test over_window_full_history_fails_before_provider_dispatch
cargo test continuation_over_window_fails_before_provider_dispatch
cargo test chat_ordered_conversation_replay_preserves_tool_boundaries
cargo test codex_ordered_conversation_replay_preserves_tool_boundaries
cargo test legacy_text_only_session_replays_best_effort
cargo test legacy_lossy_tool_event_is_marked_not_exact
cargo test provider_response_items_are_persisted_for_replay
cargo test provider_session_context_excludes_hook_diagnostics
cargo test redacted_session_events_remain_readable_for_resume
cargo test
cargo fmt --check
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

**Acceptance criteria**
- Targeted replay/provider/cache/session tests pass.
- Full test suite passes.
- Formatting and clippy pass.
- Help command still runs through shipped `magi-code` binary.

**Guardrails**
- Do not run live provider/network smoke tests by default.
- Do not hide failures; report exact command/output if unrelated failures block completion.

**Verification**
- Implementation final report must list commands run and actual results.

## Data Model Details

### Ordered provider conversation item
Use one canonical ordered vector for provider-visible input. `messages`, `response_items`, and `tool_results` can remain as compatibility projections/builders, but providers must serialize from ordered conversation items to preserve interleaving.

Required examples represented exactly:
```text
Message(System("...stable prompt..."))
Message(User("old request"))
Message(Assistant("I'll inspect."))
ResponseItem({"type":"function_call","call_id":"call_1","name":"read",...})
ToolResult({"call_id":"call_1","tool_name":"read","output":"..."})
Message(Assistant("Found issue."))
Message(User("current request"))
```

### Replay event mapping contract
| Session event | Replay behavior |
| --- | --- |
| `user_input` with `text` | Exact `Message(User)` |
| `assistant_chunk` | Accumulate assistant text segment |
| `assistant_output` | Exact/best-effort assistant text only when chunks are absent; otherwise metadata only to prevent duplication |
| `provider_response_item` | Exact `ResponseItem` |
| `tool_call` | Reconstruct `ResponseItem(function_call)` when exact provider item absent |
| `tool_result` with `call_id` + `result` | Exact `ToolResult` |
| `tool_result` missing call id | Explicit lossy legacy fallback or clear replay error |
| `hook_diagnostic`, `context_cache`, `session_title`, diagnostics | Excluded |

### Token budget contract
- Full replay is estimated as one complete `ProviderRequest`, including ordered message contents, response items, and tool outputs.
- Default enabled context budget fails locally over threshold.
- No provider-visible history is dropped, summarized, or recent-sliced to satisfy budget.

### Cache contract
- Cache material is deterministic ordered structured input.
- Appending history appends material; old prefix stays byte-stable.
- Cache diagnostics are local-only and excluded from replay.

## Risks / Unknowns
- **Observed:** Current JSONL has `assistant_chunk` plus final `assistant_output`; replay must avoid duplicating assistant text.
- **Observed:** Current `ProviderEvent::ResponseItem` is not persisted; exact replay for future sessions requires new `provider_response_item` events.
- **Observed:** Existing provider serializers append `response_items` after messages; ordered item serialization is required before agent integration.
- **Inferred:** Some legacy tool-heavy sessions cannot be reconstructed exactly when event payload lacks call ids or provider-native response items; explicit fallback/error tests are mandatory.
- **Unknown:** Whether `context.enabled=false` should remain a local preflight opt-out long term; implementation should preserve current config semantics for this feature and document if retained.

## Definition of Done
- Provider request construction replays full ordered structured history before current user prompt.
- `keep_recent_tokens`, `recent_events_context`, and `session_context_block` do not decide active provider-visible history.
- Over-window full replay fails locally with clear diagnostic and no truncation.
- Provider serializers preserve replay order for chat completions and Codex Responses.
- New sessions persist provider-native response items for exact future replay.
- Legacy sessions remain readable with explicit lossy handling where exact reconstruction is impossible.
- Cache keys/material use stable ordered structured input and local diagnostics stay excluded from replay.
- README documents full-history replay behavior and over-window failure.
- Targeted tests, full suite, fmt, clippy, and `magi-code --help` pass or blockers are reported with exact evidence.
