# Issue #220 Provider Stream Trace Implementation Plan

## Objective
Add local-only structured `provider_stream_trace` capture for incomplete Anthropic streaming `tool_use` failures, especially `message_stop` while `tool_use` content block remains pending. Persist forensic metadata only: recent event order, `message_delta.stop_reason`, pending tool id/name/index, byte counts, SHA256 hashes. Never persist raw partial tool args. Keep unsafe-progress safety unchanged.

## Documentation Decision
- PRD: skipped. Internal diagnostic persistence for existing provider failure mode; no new user-facing command, setting, or product surface.
- RFC: skipped. One concrete path: parser attaches structured trace to provider error; agent writes local-only session event.
- ADR: skipped. Uses existing session event/replay architecture; no new subsystem, dependency, config format, public contract, or runtime architecture change.

## Observed Context
- `src/providers/anthropic.rs:28-30` has SSE buffer and tool argument caps plus recent event limit 5.
- `src/providers/anthropic.rs:432-446` defines `AnthropicStreamParser` and `PendingAnthropicTool { id, name, arguments_text }`.
- `src/providers/anthropic.rs:499-518` parses SSE JSON and records `recent_event_types`.
- `src/providers/anthropic.rs:537-567` starts pending `tool_use`; `src/providers/anthropic.rs:575-596` appends partial JSON to in-memory args and marks unsafe progress.
- `src/providers/anthropic.rs:600-617` emits successful tool call only after `content_block_stop`.
- `src/providers/anthropic.rs:620-627` calls `ensure_no_pending_tools("message_stop")`; primary issue insertion point.
- `src/providers/anthropic.rs:674-705` builds current pending-tool error text with indexes, recent events, id/name, arg bytes.
- `src/providers/error.rs:16-20` has `ProviderError { kind, message }` only; no structured trace carrier.
- `src/providers/openai_stream.rs:279-299` wraps semantic-progress parser errors into `stream_failed_incomplete`; wrapper must preserve trace.
- `src/agent/provider_stream.rs:37-47` has `ProviderStreamFailure`; `src/agent/provider_stream.rs:288-308` builds it from stream errors.
- `src/sessions/event.rs:7-90` defines event kind parsing and local-only list. Unknown event kinds are provider-visible legacy notes through `src/context/replay.rs:291-294`.
- `src/context/mod.rs:59-64` and `src/context/replay.rs:281-294` skip only parsed local-only events.
- `src/agent/session_persistence.rs:84-90` has `record_abort_recovery`; mirror for trace.
- `src/agent/mod.rs:1108-1129` persists failed terminal status and abort recovery.
- `src/sessions/write.rs:162-182` recursively redacts payloads; `src/sessions/write.rs:268-294` redacts before JSONL append.
- `src/agent/tests/mod.rs:285-328` has Anthropic scripted transport pattern.
- `src/agent/tests/session_replay.rs:264-299` has unsafe Anthropic hidden-tool regression anchor.
- `Cargo.toml:42` already includes `sha2`; `src/hex.rs:1` has `crate::hex::lower_hex`. No new dependency needed.

## Target Data Shape
Implement crate-private structs in `src/providers/error.rs` near `ProviderError`:

```rust
#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ProviderStreamTrace {
    pub(crate) schema_version: u64,
    pub(crate) provider: String,
    pub(crate) failure_context: String,
    pub(crate) message_delta_stop_reason: Option<String>,
    pub(crate) recent_events: Vec<ProviderStreamTraceEvent>,
    pub(crate) pending_tool_count: usize,
    pub(crate) pending_tools_truncated: bool,
    pub(crate) pending_tools: Vec<ProviderStreamTracePendingTool>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ProviderStreamTraceEvent {
    pub(crate) seq: u64,
    pub(crate) event_type: String,
    pub(crate) index: Option<u64>,
    pub(crate) content_block_type: Option<String>,
    pub(crate) delta_type: Option<String>,
    pub(crate) message_delta_stop_reason: Option<String>,
    pub(crate) usage: Option<ProviderStreamTraceUsage>,
    pub(crate) partial_json_bytes: Option<usize>,
    pub(crate) partial_json_sha256: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ProviderStreamTraceUsage {
    pub(crate) input_tokens: Option<u64>,
    pub(crate) output_tokens: Option<u64>,
    pub(crate) cache_read_input_tokens: Option<u64>,
    pub(crate) cache_creation_input_tokens: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub(crate) struct ProviderStreamTracePendingTool {
    pub(crate) index: u64,
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) argument_bytes: usize,
    pub(crate) argument_sha256: String,
}
```

Persist payload under session event type `provider_stream_trace`. Example shape:

```json
{
  "schema_version": 1,
  "provider": "anthropic",
  "failure_context": "message_stop",
  "message_delta_stop_reason": "tool_use",
  "recent_events": [
    {"seq": 1, "event_type": "content_block_start", "index": 1, "content_block_type": "tool_use"},
    {"seq": 2, "event_type": "content_block_delta", "index": 1, "delta_type": "input_json_delta", "partial_json_bytes": 13, "partial_json_sha256": "..."},
    {"seq": 3, "event_type": "message_delta", "message_delta_stop_reason": "tool_use", "usage": {"output_tokens": 7}},
    {"seq": 4, "event_type": "message_stop"}
  ],
  "pending_tool_count": 1,
  "pending_tools_truncated": false,
  "pending_tools": [
    {"index": 1, "id": "toolu_...", "name": "read", "argument_bytes": 13, "argument_sha256": "..."}
  ]
}
```

## Single-Pass Execution Sequence

### 1. Add trace carrier to provider error
- What: Add optional `ProviderStreamTrace` to `ProviderError` and helpers to attach/extract it across `anyhow` boundaries.
- Where:
  - `src/providers/error.rs:16-20`: add `stream_trace: Option<ProviderStreamTrace>`.
  - `src/providers/error.rs:22-49`: all constructors set `stream_trace: None`.
  - `src/providers/error.rs:51-83`: add `with_stream_trace(mut self, trace: ProviderStreamTrace) -> Self` and `stream_trace(&self) -> Option<&ProviderStreamTrace>`.
  - After existing error helper functions (`src/providers/error.rs:94-110`): add `pub(crate) fn provider_stream_trace_from_error(error: &anyhow::Error) -> Option<ProviderStreamTrace>` walking `error.chain()` and cloning first trace from `ProviderError`.
- Why: Anthropic parser trace must survive parser error, shared stream wrapper, and agent failure normalization without changing displayed error text.
- Acceptance criteria:
  - `Display` remains message-only; trace never printed automatically.
  - Existing retry/http helpers still behave from `kind` and `message` only.
  - `provider_stream_trace_from_error` finds trace on direct or wrapped provider error.
- Guardrails:
  - Keep all new trace types/helpers `pub(crate)`.
  - Do not add `pub use` in `src/lib.rs`.
  - Do not store raw provider event JSON or partial args.
- Verification:
  - Add unit test in `src/providers/error.rs`: `provider_error_stream_trace_is_carried_without_display_leak`.

### 2. Capture bounded Anthropic structured event ring
- What: Add bounded structured trace ring to `AnthropicStreamParser`; record event metadata for parsed Anthropic SSE events.
- Where:
  - `src/providers/anthropic.rs:1-20`: import `ProviderStreamTrace*`, `ProviderError`, `sha2::{Digest, Sha256}`.
  - `src/providers/anthropic.rs:28-31`: add `ANTHROPIC_STREAM_TRACE_EVENT_LIMIT: usize = 16` and `ANTHROPIC_STREAM_TRACE_PENDING_TOOL_LIMIT: usize = 16`.
  - `src/providers/anthropic.rs:432-439`: add fields `trace_sequence: u64`, `trace_events: VecDeque<ProviderStreamTraceEvent>`, `message_delta_stop_reason: Option<String>`.
  - `src/providers/anthropic.rs:509-518`: after `event_type` extraction, call `self.record_trace_event(&value, event_type)` before `ping`/`error` early returns.
- Helper details:
  - `record_trace_event(&mut self, value: &Value, event_type: &str)` increments `trace_sequence` with `saturating_add(1)`.
  - Extract `index`, `/content_block/type`, `/delta/type`, `/delta/stop_reason`, usage from top-level `usage` or `/message/usage`.
  - If `/delta/partial_json` exists, store `partial_json_bytes = len` and `partial_json_sha256 = sha256_hex(delta)` only.
  - Push into `trace_events`; pop front while `len() > 16`.
  - Update `self.message_delta_stop_reason` when `/delta/stop_reason` exists.
  - Add `fn sha256_hex(text: &str) -> String` using `Sha256::digest(text.as_bytes())` and `crate::hex::lower_hex`.
- Why: Need exact event order near malformed terminal event without keeping raw data beyond existing in-memory pending tool args.
- Acceptance criteria:
  - Trace ring includes `content_block_start`, `content_block_delta`, `message_delta`, `message_stop` in parse order for issue script.
  - `message_delta.stop_reason` captured both per event and top-level latest field.
  - No `partial_json` raw value appears in serialized trace.
  - Ring length never exceeds 16.
- Guardrails:
  - Keep existing `recent_event_types` and human error string; do not regress issue #218 diagnostics.
  - Do not add parser validation of partial args.
- Verification:
  - Add `src/providers/anthropic.rs` test: `anthropic_stream_trace_snapshot_on_pending_tool_message_stop`.
  - Add `src/providers/anthropic.rs` test: `anthropic_stream_trace_bounds_recent_events_and_omits_raw_partial_json`.

### 3. Attach trace when Anthropic pending tool fails
- What: Convert `ensure_no_pending_tools` failure into traced `ProviderError`.
- Where:
  - `src/providers/anthropic.rs:674-705`: replace final `anyhow::bail!` with message string + `Err(ProviderError::stream_terminal(message).with_stream_trace(self.provider_stream_trace(context)).into())`.
  - Add `provider_stream_trace(&self, context: &str) -> ProviderStreamTrace` near `ensure_no_pending_tools`.
- Helper details:
  - `provider = "anthropic"`, `schema_version = 1`, `failure_context = context.to_string()`.
  - `recent_events = self.trace_events.iter().cloned().collect()`.
  - `pending_tool_count = self.pending_tools.len()`.
  - `pending_tools = self.pending_tools.iter().take(16)`; `BTreeMap` preserves index order.
  - Each pending tool stores full `index`, `id`, `name`, `argument_bytes = arguments_text.len()`, `argument_sha256 = sha256_hex(&arguments_text)`.
  - `pending_tools_truncated = self.pending_tools.len() > 16`.
- Why: Primary failure is `message_stop` with pending `tool_use`; trace belongs to that terminal parser error.
- Acceptance criteria:
  - `message_stop` with pending tool returns provider error with trace.
  - `stream finish` with pending tool also carries trace; extra benefit with same safety logic.
  - Successful `content_block_stop` path at `src/providers/anthropic.rs:600-617` unchanged.
- Guardrails:
  - No partial tool execution.
  - No raw `arguments_text` in trace payload; only byte count + SHA256.
  - Full tool id OK; existing error text already includes it and issue requests metadata.
- Verification:
  - Parser tests from task 2 assert trace exists and pending tool fields match.

### 4. Preserve trace through shared incomplete-stream wrapper
- What: Keep parser trace when `openai_stream` wraps semantic-progress errors into `StreamFailedIncomplete`.
- Where:
  - `src/providers/openai_stream.rs:1-6`: import `provider_stream_trace_from_error`.
  - `src/providers/openai_stream.rs:279-299`: before wrapper construction, `let stream_trace = provider_stream_trace_from_error(&error);`; attach with `with_stream_trace` when present.
- Why: `stream_attempt` wraps parser `message_stop` error after semantic progress; without this, agent never sees trace.
- Acceptance criteria:
  - Wrapped incomplete error retains original trace.
  - Unsafe suffix logic (`unsafe tool-call progress observed`) unchanged.
  - Retry gate remains unchanged: retries only happen when `!made_semantic_progress` in `src/providers/openai_stream.rs:137-140`.
- Guardrails:
  - Do not change auto-recovery eligibility or retry policy.
  - Do not make trace imply retry or continuation.
- Verification:
  - Add unit test in `src/providers/openai_stream.rs`: `incomplete_stream_error_preserves_provider_stream_trace`.

### 5. Carry trace in `ProviderStreamFailure`
- What: Add trace field to normalized agent stream failure and expose JSON payload conversion.
- Where:
  - `src/agent/provider_stream.rs:7-13`: import `ProviderStreamTrace` and `provider_stream_trace_from_error`.
  - `src/agent/provider_stream.rs:37-47`: add `provider_stream_trace: Option<ProviderStreamTrace>`.
  - `src/agent/provider_stream.rs:49-78`: add `provider_stream_trace_payload(&self) -> Option<serde_json::Value>` using `serde_json::to_value(trace).ok()`.
  - `src/agent/provider_stream.rs:80-95`: in `From<anyhow::Error>`, clone trace before moving error into struct.
  - `src/agent/provider_stream.rs:288-308`: clone trace before moving `error` into failure.
  - `src/agent/provider_stream.rs:310-327`: set `provider_stream_trace: None` for pure cancellation branch.
- Why: Agent persistence receives `ProviderStreamFailure`, not parser internals.
- Acceptance criteria:
  - Failure from traced Anthropic parser has `provider_stream_trace.is_some()`.
  - Cancellation-only failure does not synthesize trace.
  - Existing `recovery_payload` remains limited to abort-recovery diagnostics.
- Guardrails:
  - Do not include trace in provider-visible output events.
  - Do not mix trace into `abort_recovery` payload.
- Verification:
  - Covered by end-to-end test in task 8; add local unit only if failure isolation is needed.

### 6. Register `provider_stream_trace` as local-only session event
- What: Add parsed session event kind and local-only classification.
- Where:
  - `src/sessions/event.rs:7-27`: add `ProviderStreamTrace` variant near `AbortRecovery`.
  - `src/sessions/event.rs:29-50`: `as_str()` maps to `"provider_stream_trace"`.
  - `src/sessions/event.rs:53-74`: `parse()` recognizes `"provider_stream_trace"`.
  - `src/sessions/event.rs:77-90`: `is_local_only()` includes `ProviderStreamTrace`.
- Why: Unknown event kinds fall through to provider-visible `LegacyReplayNote`; trace must be parsed and local-only.
- Acceptance criteria:
  - `SessionEventKind::parse("provider_stream_trace") == Some(SessionEventKind::ProviderStreamTrace)`.
  - `SessionEventKind::ProviderStreamTrace.is_local_only()` is true.
- Guardrails:
  - Do not change visibility of existing session kinds.
  - Do not change local-only status of provider-visible events.
- Verification:
  - Add unit test in `src/sessions/event.rs`: `provider_stream_trace_event_kind_is_local_only`.

### 7. Persist trace on provider failure
- What: Add session persistence method and call it during provider stream failure handling.
- Where:
  - `src/agent/session_persistence.rs:84-90`: add `record_provider_stream_trace(payload, output_sink)` mirroring `record_abort_recovery`, using `SessionEventKind::ProviderStreamTrace`.
  - `src/agent/mod.rs:1108-1129`: after `record_terminal_status(...)`, persist `failure.provider_stream_trace_payload()` when present; then persist `abort_recovery` as today.
- Why: Trace belongs to failed turn, durable local JSONL, excluded from replay.
- Acceptance criteria:
  - Traced Anthropic failure appends exactly one `provider_stream_trace` event.
  - Event ordering: `turn_status` then `provider_stream_trace` then `abort_recovery` when abort recovery exists.
  - Trace persistence failure is best-effort and does not mask original provider error.
- Guardrails:
  - Use `try_record`; do not call `record_required` for trace.
  - Do not persist trace on successful stream.
  - Do not persist trace for cancellation unless underlying error already carried trace.
- Verification:
  - Covered by end-to-end test in task 8.

### 8. Add Anthropic end-to-end `message_stop` regression
- What: Add scripted Anthropic transport and agent test for pending `tool_use` followed by `message_stop`.
- Where:
  - `src/agent/tests/mod.rs:285-328`: add helper transport like `AnthropicHiddenToolProgressTransport`, e.g. `AnthropicPendingToolMessageStopTransport`.
  - `src/agent/tests/session_replay.rs:264-299`: add regression near existing unsafe hidden-tool test.
- Test name: `anthropic_pending_tool_message_stop_records_provider_stream_trace`.
- Script chunks:
  1. `content_block_start`, index `1`, `content_block.type = "tool_use"`, id `toolu_trace_full_id`, name `read`.
  2. `content_block_delta`, index `1`, `delta.type = "input_json_delta"`, `partial_json = "{\"path\":\"/tmp"`.
  3. `message_delta`, `delta.stop_reason = "tool_use"`, `usage.output_tokens = 7`.
  4. `message_stop`.
- Assertions:
  - Agent error contains `incomplete tool_use` and `unsafe tool-call progress`.
  - Session event types include `user_input`, `turn_status`, `provider_stream_trace`, `abort_recovery`.
  - Session event types do not include `tool_call` or `provider_response_item`.
  - Trace payload has `provider == "anthropic"`, `failure_context == "message_stop"`, `message_delta_stop_reason == "tool_use"`.
  - Trace `recent_events` order includes `content_block_start`, `content_block_delta`, `message_delta`, `message_stop`.
  - Pending tool metadata has `index = 1`, id `toolu_trace_full_id`, name `read`, `argument_bytes`, 64-char lowercase hex `argument_sha256`.
  - Serialized payload does not contain raw `/tmp` or raw `{"path":"/tmp`.
  - Transport request count stays `1`; no retry/auto-continue after unsafe tool progress.
- Why: Proves parser -> wrapper -> agent -> session writer path for issue #220.
- Guardrails:
  - No network or credentials.
  - Do not weaken existing auto-continue tests.
- Verification:
  - `cargo test --quiet anthropic_pending_tool_message_stop_records_provider_stream_trace`

### 9. Prove replay exclusion and recent-context exclusion
- What: Add replay/context regression for local-only event.
- Where:
  - `src/context/tests/replay.rs`: add near other local-only/replay tests.
- Test name: `provider_stream_trace_is_local_only_and_not_replayed`.
- Test outline:
  - Create session.
  - Append `user_input`, `provider_stream_trace` with marker `trace_hash_marker_123`, then another provider-visible event.
  - Call `build_conversation_replay(Some(&session))`.
  - Call `recent_events_context(&session, large_limit)`.
  - Assert replay items/debug strings/replay diagnostics/recent context do not contain `provider_stream_trace` or marker.
  - Assert `legacy_lossy_events` does not contain `provider_stream_trace`.
- Why: Prevents `provider_stream_trace` from becoming provider-visible legacy note.
- Guardrails:
  - Use `SessionEventKind::is_local_only`; avoid special-case replay skips unless parse/local-only classification fails.
  - Do not change handling of genuinely unknown event kinds.
- Verification:
  - `cargo test --quiet provider_stream_trace_is_local_only_and_not_replayed`

### 10. Prove redaction and bounds
- What: Add focused writer and parser tests for payload safety.
- Where:
  - `src/sessions/write.rs:316+` tests module: add writer redaction test.
  - `src/providers/anthropic.rs` tests module: add trace bound test from task 2.
- Test names:
  - `provider_stream_trace_session_event_is_redacted_before_write`
  - `anthropic_stream_trace_bounds_recent_events_and_omits_raw_partial_json`
- Assertions:
  - Appended `provider_stream_trace` payload with nested `api_key` is written/read back as `<redacted>`.
  - Numeric fields (`argument_bytes`, `seq`, token usage) remain numeric.
  - Anthropic parser trace keeps `recent_events.len() <= 16` and `pending_tools.len() <= 16`.
  - Serialized trace does not contain raw partial JSON value or raw `/tmp` marker.
- Why: Acceptance requires bounded and redacted through session writer safeguards.
- Guardrails:
  - Do not add provider-specific redaction logic to writer.
  - Bounds live in trace producer, not writer.
- Verification:
  - `cargo test --quiet provider_stream_trace_session_event_is_redacted_before_write`
  - `cargo test --quiet anthropic_stream_trace_bounds_recent_events_and_omits_raw_partial_json`

### 11. Keep public API unchanged
- What: Ensure trace stays internal.
- Where:
  - `src/lib.rs`: no export change.
  - `tests/foundation.rs`: unchanged unless a public export is accidentally introduced; if so, remove export instead.
- Why: Project convention requires public exports only with external-use evidence; this is local telemetry.
- Acceptance criteria:
  - No new public `magi_code::ProviderStreamTrace` surface.
  - Foundation test passes unchanged.
- Guardrails:
  - Do not expose provider internals for test convenience.
- Verification:
  - `cargo test --quiet --test foundation`

## Acceptance Criteria Mapping
- Anthropic incomplete `tool_use` at `message_stop` persists local-only `provider_stream_trace`: tasks 2, 3, 6, 7, 8.
- Trace records `message_delta.stop_reason` when present: tasks 2, 8.
- Trace records recent event ordering and pending tool metadata: tasks 2, 3, 8.
- Default trace does not persist raw partial args; stores byte count + SHA256 only: tasks 2, 3, 8, 10.
- Bounded + redacted through session writer safeguards: tasks 2, 7, 10.
- Excluded from provider replay: tasks 6, 9.
- Safety unchanged: no partial tool exec, no auto-retry after unsafe progress: tasks 3, 4, 8.
- Tests cover parser trace snapshot, local-only replay exclusion, redaction/bounds, `message_stop` regression: tasks 2, 8, 9, 10.

## Risks / Controls
- Observed: `message_stop` error is raised before terminal completion; trace must be recorded before `ensure_no_pending_tools` returns error.
- Observed: shared stream wrapper currently replaces parser error with new `ProviderError`; preserve trace there.
- Observed: unknown session kinds become provider-visible replay notes; parse/local-only registration is mandatory.
- Inferred: Full tool id is acceptable because current error already includes it and issue asks for pending tool metadata.
- Risk: Future trace fields may accidentally store raw args. Control: serialized-trace tests assert raw partial JSON marker absent.
- Risk: Event ring can drop earlier causal event in very long stream. Control: ring size 16 plus pending tool snapshot; bounded local forensic record.

## Verification Commands
Focused gates during implementation:

```bash
cargo test --quiet anthropic_stream_trace_snapshot_on_pending_tool_message_stop
cargo test --quiet anthropic_stream_trace_bounds_recent_events_and_omits_raw_partial_json
cargo test --quiet incomplete_stream_error_preserves_provider_stream_trace
cargo test --quiet anthropic_pending_tool_message_stop_records_provider_stream_trace
cargo test --quiet provider_stream_trace_is_local_only_and_not_replayed
cargo test --quiet provider_stream_trace_session_event_is_redacted_before_write
cargo test --quiet --test foundation
```

Final requested gate from repo root:

```bash
cargo fmt --check && cargo check && cargo test && cargo clippy -- -D warnings && cargo run --bin magi-code -- --help
```

Harness-safe full suite equivalent if stdout cap breaks plain `cargo test`:

```bash
cargo test --quiet
```

## Ready For Implementation
YES
