# Plan: Provider Upstream Failure Retry Hardening

## Objective
Improve provider upstream failure handling so transient request failures (for example Codex HTTP 503 upstream reset before headers) and retryable failed/incomplete streaming responses do not unnecessarily stop a user workflow, while preserving existing synchronous provider/session/tool contracts and not swallowing non-retryable errors.

## Evidence Collected
- `src/providers/transport.rs`: `ReqwestHttpTransport::stream_json` currently sends once and bails on any non-2xx response with a redacted body; no retry/backoff exists.
- `src/providers/stream.rs`: `StreamParser` currently bails on `response.failed`, `response.incomplete`, and `status: failed|incomplete` with a redacted diagnostic snippet.
- `src/providers/openai.rs`: `stream_with_transport` owns parser lifecycle and passes parsed `ProviderEvent`s directly to callers.
- `src/agent.rs`: `AgentSession::run_print_with_tools_streaming_output` persists user input before provider run, streams assistant deltas as they arrive, executes tool calls, and currently returns immediately on provider stream errors. Automatic retries must avoid duplicated persisted assistant/tool output.

## Retry Policy Proposal
- Add a small provider retry helper around `stream_with_transport` attempts, not around tool execution or agent continuation loops.
- Default attempts: 3 total attempts (initial + 2 retries).
- Backoff: short bounded exponential sleep with jitter-free deterministic durations for testability, e.g. 250ms then 750ms. Keep this blocking/synchronous.
- Retryable request failures:
  - HTTP 408, 425, 429, 500, 502, 503, 504.
  - reqwest transport/connect/body-read errors that occur before any provider event is emitted.
  - provider stream idle timeout or clean EOF/missing terminal completion only if no provider event has been emitted to the agent.
- Retryable stream failures:
  - `response.failed` / `response.incomplete` / whole-response `status: failed|incomplete` only if no provider event has been emitted to the agent for that attempt.
- Non-retryable:
  - HTTP 400, 401, 403, 404 and other clear client/auth/config failures.
  - malformed JSON, invalid UTF-8, malformed tool arguments, conflicting tool call IDs, duplicate tool calls.
  - any failure after text, response items, usage, or tool calls have already been emitted to `AgentSession` for that attempt. Retrying then risks duplicated visible output, session events, or tool execution.
- Final error should include concise retry context, e.g. `provider request failed after 3 attempts ...`; preserve redaction and avoid full credential-bearing request/response payloads.

## Tasks

### 1. Introduce typed provider error classification
- **What:** Add a local typed error in provider code that can mark errors as retryable/non-retryable and distinguish HTTP status failures, transport failures, stream terminal failures, and parser/data failures. Avoid adding dependencies unless existing dependencies already provide the needed type ergonomics.
- **References:**
  - `src/providers/transport.rs`
  - `src/providers/stream.rs`
  - `src/providers/openai.rs`
- **Acceptance criteria:**
  - HTTP non-success errors carry status, URL, redacted body snippet, and retryability.
  - `response.failed` / `response.incomplete` can be classified separately from malformed provider data.
  - Existing error messages remain user-useful and secret-redacted.
- **Guardrails:**
  - Do not log or store authorization headers, tokens, account ids, or raw credential-bearing payloads.
  - Do not route Codex auth differently or alter request bodies/headers.
  - Do not convert every error to retryable string matching at the agent layer.
- **Verification:**
  - Add/adjust focused provider unit tests proving 503 is retryable and 401 is not retryable.
  - Add/adjust stream parser tests proving `response.failed`/`response.incomplete` produce the intended retryable classification.

### 2. Add bounded retry orchestration at the provider stream seam
- **What:** Modify `stream_with_transport` (or a narrowly scoped helper it calls) to perform up to 3 attempts for retryable failures when no provider event has escaped to the agent for that attempt. Rebuild a fresh `StreamParser` on every attempt.
- **References:**
  - `src/providers/openai.rs` (`stream_with_transport`)
  - `src/providers/transport.rs` (`HttpTransport` test fakes)
  - `src/providers/mod.rs` tests with `CapturingTransport`
- **Acceptance criteria:**
  - A transport returning HTTP 503-like retryable error twice and then a valid SSE response succeeds.
  - A retryable stream failure before any emitted event is retried and can succeed on a later attempt.
  - A retryable-looking failure after any event has been emitted returns an error without retrying.
  - Retry count is bounded; no unbounded provider loops are introduced.
- **Guardrails:**
  - Keep runtime blocking/synchronous; do not introduce async.
  - Do not retry tool execution or continuation results independently.
  - Do not buffer or replay already-emitted assistant deltas/tool calls unless the implementation deliberately changes streaming semantics and has tests covering that behavior.
- **Verification:**
  - Focused unit tests in `src/providers/openai.rs`/`src/providers/mod.rs` using deterministic fake transports.

### 3. Preserve user workflow and output clarity in `AgentSession`
- **What:** Let successful provider-level retries remain transparent to `AgentSession`, and ensure final provider failures still return clear errors. If adding retry notifications, route them through existing output/event surfaces only if there is an existing appropriate event; otherwise keep the first implementation silent except final error context.
- **References:**
  - `src/agent.rs`
  - `src/output.rs`
  - `src/agent_runner.rs`
- **Acceptance criteria:**
  - Existing agent loop behavior (tool call continuation, session event ordering, assistant chunk batching) remains unchanged on successful streams.
  - A transient first-attempt failure followed by success does not persist duplicate user input, assistant chunks, tool calls, or tool results.
  - Final errors are concise and include attempt count without secret leakage.
- **Guardrails:**
  - Do not move `record_session_event(user_input)` inside retry attempts.
  - Do not serialize retry/TUI display state into JSONL sessions unless explicitly required and tested.
  - Do not expand public crate exports unless an external call site or integration test needs them.
- **Verification:**
  - Existing agent tests should continue to pass.
  - Add an agent-level regression only if provider-level tests cannot prove no duplicated emitted events.

### 4. Add regression tests for reported failures
- **What:** Encode the two reported classes as automated tests: HTTP 503 upstream reset body and `response.failed` SSE payload.
- **References:**
  - `src/providers/transport.rs` tests for status classification/redaction.
  - `src/providers/stream.rs` tests for failed/incomplete response classification.
  - `src/providers/mod.rs` or `src/providers/openai.rs` tests for retry sequencing.
- **Acceptance criteria:**
  - HTTP 503 with body text like `upstream connect error or disconnect/reset before headers. reset reason: connection termination` is retried and succeeds when a later attempt returns `data: [DONE]\n\n` or `response.completed`.
  - `data: {"type":"response.failed", ...}\n\n` before any emitted event is retried and succeeds when a later attempt completes.
  - HTTP 401 and malformed JSON are not retried.
  - Error snippets remain redacted and bounded.
- **Guardrails:**
  - Use fake transports; no network or credentials in tests.
  - Do not fixture real account ids, bearer tokens, API keys, auth codes, or full sensitive provider payloads.
- **Verification:**
  - `cargo test providers::`
  - If test names are module-private and filtering is awkward, run `cargo test provider` or `cargo test` as the fallback.

### 5. Run minimal implementation verification
- **What:** Verify formatting, targeted provider tests, and compile correctness.
- **References:**
  - `Cargo.toml`
  - Provider modules touched above.
- **Acceptance criteria:**
  - Formatting is clean.
  - Targeted tests pass.
  - The crate compiles after changes.
- **Guardrails:**
  - Keep verification credential-free and network-free.
  - Do not run live OAuth/provider smoke tests by default.
- **Verification:**
  - `cargo fmt --check`
  - `cargo test provider`
  - `cargo check`

## Risks / Unknowns
- **Observed:** Current streaming emits events directly into `AgentSession`, where assistant deltas may be persisted and tool calls may eventually execute. Retrying after any emitted event is unsafe without a larger replay/rollback design.
- **Inferred:** Most `response.failed` payloads from the reported class likely arrive before useful assistant/tool events, so the scoped retry should improve the common transient failure without changing streaming UX.
- **Unknown:** Whether the upstream sometimes emits partial text before a terminal `response.failed`. This plan treats that case as non-retryable for safety.
- **Unknown:** Whether custom providers use nonstandard status/body signals for retryability. Start with standard HTTP status classes and explicit stream terminal failures.

## Mode Boundary Notes
No PRD/ADR appears required for this scoped bugfix/behavior hardening. If implementation requires changing public provider APIs, session persistence semantics, or user-visible retry controls/flags, stop and consider a separate planning/governance dispatch.
