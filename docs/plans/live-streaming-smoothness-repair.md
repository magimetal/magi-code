# Live Streaming Smoothness Repair Plan

## Objective
Restore live streaming smoothness after recent hardening changes while preserving safety hardening, final `assistant_output` persistence, immediate `OutputEvent::AssistantDelta` delivery, and the existing synchronous runtime.

## Scope
- Minimal targeted repairs only in observed performance-sensitive paths.
- No broad async/runtime refactor.
- No new dependencies unless unavoidable; this plan expects none.
- Preserve stdout/TUI immediate delta delivery; do not over-batch rendering without evidence.

## Observed Hotspots
- `src/agent.rs`: `AgentSession::run_print_with_tools_streaming_output` records `assistant_chunk` through `try_record_session_event` for every provider text delta, causing filesystem open/write/JSON serialization in the live hot path.
- `src/tools/mod.rs`: `ffgrep_rg_with_bin` reads bounded stdout/stderr with `take(max_bytes).read_to_end`, which can stop draining while `rg` is still writing and leave the child stalled until timeout/backpressure.
- `src/sessions/mod.rs`: `SessionManager::list` calls `session_activity_time` from the sort comparator, repeatedly scanning session files.
- `src/sessions/mod.rs`: `Session::read_recent_events` streams full JSONL and reserializes every parsed event with `serde_json::to_vec` only to estimate byte size.

## Tasks

### 1. Batch/coarsen live `assistant_chunk` session persistence

**What**
- Replace per-delta `try_record_session_event(session, cwd, "assistant_chunk", json!({"text": delta}))` in `AgentSession::run_print_with_tools_streaming_output` with a tiny local batching helper.
- Keep appending every delta immediately to `output.text` and `current_assistant_segment`.
- Keep sending every `OutputEvent::AssistantDelta` to `output_sink` immediately before any persistence flush.
- Flush any pending assistant chunk batch at safe boundaries:
  - before `AssistantComplete` for a text segment,
  - inside the `ProviderEvent::ToolCall` branch, before calling `append_tool_call_event`, so any text deltas preceding the tool call remain ordered before the persisted `tool_call` event,
  - before tool execution if the provider turn emitted text then tool calls,
  - before final `assistant_output`,
  - before final provider-loop termination bookkeeping,
  - best-effort before returning a provider stream error after partial text,
  - before returning a sink error if a pending batch exists and can be flushed best-effort.
- Use coarse thresholds, not rendering batching. Suggested minimal policy: flush when accumulated text reaches a byte threshold such as 4 KiB or at turn/segment end. Do not add timers unless implementation can stay simple and synchronous.
- Keep `assistant_output` as the authoritative final persisted assistant text.

**References**
- `src/agent.rs`
  - `AgentSession::run_print_with_tools_streaming_output`
  - existing tests around `assistant_chunk` at approximately `src/agent.rs` test module references found by `grep assistant_chunk`.
- `src/sessions/mod.rs`
  - `try_record_session_event`
  - `Session::append`

**Acceptance criteria**
- For many tiny `ProviderEvent::TextDelta` values in one assistant turn, session persistence writes substantially fewer `assistant_chunk` events than deltas, ideally one event for one short turn.
- `OutputEvent::AssistantDelta` delivery count and order remain exactly one per provider text delta.
- Final `assistant_output` still contains the full assistant text and usage.
- Existing tool-call continuation behavior and final `AssistantComplete` semantics are unchanged.
- Best-effort chunk persistence failures still cannot abort the provider/tool run.

**Guardrails**
- Must not delay or batch `OutputEvent::AssistantDelta` or stdout/TUI rendering.
- Must not remove final `assistant_output` persistence.
- Must not convert the runtime to async or add background writer threads for this repair.
- Must not introduce `as any`, ignored type errors, or broad refactors.

**Verification**
- Add/update focused tests in `src/agent.rs`:
  - A test with many tiny text deltas asserts the sink receives every delta immediately/in order while the final session JSONL has fewer `assistant_chunk` events than deltas and one complete `assistant_output`.
  - A text-then-tool test asserts persisted event order is `assistant_chunk` before `tool_call` when `ProviderEvent::TextDelta` values precede `ProviderEvent::ToolCall` in the same provider turn.
  - A partial-text-then-provider-error test asserts pending text is flushed best-effort before returning the stream error, without masking the original error.
  - Update existing tests that assert exact `assistant_chunk` counts to assert semantic persistence instead: user input exists, assistant chunk text concatenates to expected streamed text, final output exists.
- Run:
  - `cargo test agent_streaming_batches_assistant_chunk_persistence --lib` (use actual test name added)
  - full verification commands listed at the end of this plan.

### 2. Make `ffgrep` truncation stop or drain `rg` without timeout stalls

**What**
- Repair `ffgrep_rg_with_bin` so output bounding cannot leave `rg` blocked on a full pipe until timeout.
- Minimal acceptable strategies:
  1. terminate the `rg` process group as soon as the bounded stdout reader reaches the local byte cap, then collect status/stderr and report successful truncation when matches were captured; or
  2. continue draining stdout/stderr after the cap while only retaining the bounded prefix, so the child can exit naturally.
- Prefer the simpler robust option that preserves existing process-group cleanup and metadata. If terminating on cap, ensure the result is considered successful truncation when captured output has matches, even if status is SIGTERM/SIGPIPE-like.
- Keep existing timeout behavior for genuinely hung `rg`.

**References**
- `src/tools/mod.rs`
  - `ToolRuntime::ffgrep_rg_with_bin`
  - `read_bounded_pipe`
  - `terminate_child_tree`
  - existing tests `ffgrep_rg_with_fake_binary_bounds_high_output_as_successful_truncation` and `ffgrep_rg_with_fake_binary_times_out`

**Acceptance criteria**
- High-output `rg`/fake-rg returns promptly as a successful truncated result without waiting for the 5 second timeout.
- Metadata still reports `engine: "rg"`, `matches_returned`, `truncated: true`, `timed_out: false`, and stderr content.
- Timeout test for sleeping/hung process still reports `timed_out: true`.
- Fallback Rust grep behavior is unchanged.

**Guardrails**
- Do not remove cwd/path safety checks.
- Do not rely on shell-specific behavior in production code beyond existing process execution model.
- Do not make unbounded memory reads just to drain output.

**Verification**
- Strengthen/add tests in `src/tools/mod.rs`:
  - fake `rg` must emit output exceeding the stdout cap, then remain alive after stdout is closed by ignoring/handling broken pipe and sleeping long enough that the old implementation would wait for the existing 5s timeout. Assert the repaired path returns in `< 1s`, `success: true`, `truncated: true`, and `timed_out: false`.
  - existing sleeping fake `rg` still times out.
- Run:
  - `cargo test ffgrep_rg_with_fake_binary_bounds_high_output_as_successful_truncation --lib`
  - `cargo test ffgrep_rg_with_fake_binary_times_out --lib`
  - full verification commands listed at the end.

### 3. Precompute session activity time once during listing

**What**
- Change `SessionManager::list` to compute each session's activity time once before sorting.
- Sort a vector of `(Session, SystemTime)` or a small private struct by precomputed time then session id, then return only sessions.
- Preserve current ordering semantics: oldest first, `most_recent()` uses `.last()`.

**References**
- `src/sessions/mod.rs`
  - `SessionManager::list`
  - `session_activity_time`
  - `latest_event_timestamp_bounded`
- `tests/foundation.rs`
  - `continue_uses_most_recent_session_by_latest_event_timestamp`

**Acceptance criteria**
- `SessionManager::list` invokes activity-time calculation at most once per listed session.
- Existing latest-event timestamp ordering remains unchanged.
- Unsafe session id filtering remains unchanged.

**Guardrails**
- Do not switch to metadata-only ordering; latest JSONL event timestamp remains the primary activity time.
- Do not weaken session id validation.

**Verification**
- Add a focused unit test in `src/sessions/mod.rs` if practical by extracting a private helper that sorts already-computed entries, or keep coverage through `tests/foundation.rs` plus code inspection if no clean instrumentation exists.
- Ensure `continue_uses_most_recent_session_by_latest_event_timestamp` still passes.
- Run:
  - `cargo test continue_uses_most_recent_session_by_latest_event_timestamp`
  - full verification commands listed at the end.

### 4. Remove per-event reserialization from `read_recent_events`

**What**
- Change `Session::read_recent_events` to account for original JSONL line byte lengths instead of `serde_json::to_vec(&event)?.len()`.
- Minimal implementation path:
  - add a private iterator/helper that reads JSONL lines and yields `(SessionEvent, original_line_byte_len)` with contextual line errors;
  - make `read_events_streaming` preserve its current public behavior by mapping that helper to events only;
  - make `read_recent_events` use newline-inclusive original line byte length: `line.as_bytes().len() + 1` for each JSONL line read through `BufRead::lines`, matching the repository's newline-terminated session append format and staying conservative for hand-written fixtures.
- Do not implement a tail reader unless needed; original line byte accounting is enough for this repair.

**References**
- `src/sessions/mod.rs`
  - `Session::read_recent_events`
  - `Session::read_events_streaming`
- `src/context/mod.rs`
  - `latest_compaction_summary`
  - `recent_events_context`
  - `session_context_block`

**Acceptance criteria**
- `read_recent_events` performs no `serde_json::to_vec`/event reserialization for byte accounting.
- Returned recent events and max event count behavior are unchanged for normal JSONL.
- Byte cap behavior is based on newline-inclusive original line sizes (`line.as_bytes().len() + 1`) and remains bounded/conservative.
- Existing parse/read error messages retain path and line number.

**Guardrails**
- Do not change the public `SessionEvent` JSON schema.
- Do not make context reconstruction read unrelated files or bypass session id validation.
- Do not remove full-history `read_events` behavior used by explicit compaction.

**Verification**
- Add/update tests in `src/sessions/mod.rs`:
  - verify `read_recent_events(max_events, max_bytes)` respects byte caps using deliberately padded JSONL payloads where original line size determines retention; expected accounting is exactly `line.as_bytes().len() + 1` per JSONL line read by `BufRead::lines`.
  - include a case where compact event JSON would fit but the original padded JSONL line would not, proving accounting uses original line bytes rather than reserialized event bytes.
  - keep round-trip and latest timestamp tests passing.
- Run:
  - `cargo test recent_and_latest_session_reads_are_bounded_streaming_paths --lib`
  - full verification commands listed at the end.

## Final Verification
Run from repository root:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

## Implementation Order
1. Repair and test `ffgrep` bounded output behavior; this is isolated and protects tool responsiveness.
2. Repair `SessionManager::list`; small safe change with existing ordering coverage.
3. Repair `read_recent_events`; keep helper private and tests focused.
4. Batch/coarsen live `assistant_chunk` persistence; highest user-visible streaming impact, verify last against all session/agent tests.

## Key Assumptions
- Recent hardening should be preserved exactly unless a line is directly responsible for the performance regression.
- Final `assistant_output` is sufficient authoritative recovery data; coarse `assistant_chunk` batches are acceptable crash-useful breadcrumbs.
- The synchronous runtime is a constraint, so improvements should reduce blocking work rather than move it to async infrastructure.

## Open Risks / Unknowns
- Exact live smoothness impact of each repair is inferred from code hotspots; no runtime profile is attached.
- Coarse `assistant_chunk` batching changes exact event counts in tests and session JSONL, but should preserve semantic content.
- If `rg` termination-on-cap is chosen, status handling must carefully distinguish intentional truncation from real command failure.
