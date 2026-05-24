# Optimization Repair Implementation Plan

## Objective

Implement the approved `src/` optimization repairs in the audited order while preserving existing agent/tool semantics. Repair #1 establishes measurement coverage only; it must **not** add production caps on tool-call count, continuation count, session length, or similar behavior-reducing limits.

## Non-Negotiable Invariant

No task in this plan may introduce, lower, or enforce a production limit on:

- provider/tool continuation iterations;
- number of tool calls returned by a provider turn;
- number of tool results replayed into a provider request;
- number of session events kept in full structured replay;
- session length or history length, except existing context-budget fit checks already present in `AgentSession::ensure_request_context_fits`.

Measurement harnesses may generate large synthetic histories and large synthetic tool-call/result counts, but those counts are test data only. They must not become runtime caps, config defaults, validation rules, or provider-loop termination conditions.

## Observed Starting Evidence

- `src/agent.rs` builds a base conversation, enters a continuation loop, collects all `ProviderEvent::ToolCall` values from each provider stream, executes them, then continues until a provider turn returns no tool calls. Existing code has no explicit tool-call-count limit; preserve that.
- `src/context/mod.rs` builds full structured replay from `session.read_events()` and materializes context-cache data separately via `conversation_cache_material`.
- `src/providers/openai.rs` builds custom chat-completions bodies by appending conversation items, then checks duplicate tool calls/results with `has_chat_tool_call` and `has_chat_tool_result`, each scanning accumulated messages.
- `src/rendering/markup.rs` renders Markdown with pulldown first, then detects unclosed fences and re-renders with `render_unclosed_fence_fallback`, causing duplicate work for unclosed code fences.
- `src/tui/render_activity.rs` rebuilds activity tree lines and selected activity detail render output during draw.
- `src/config/mod.rs`, `src/agent_runner.rs`, and `src/model_catalog.rs` read settings/auth/config at multiple runtime seams.
- `src/tools/capability.rs` rebuilds provider-visible tool schema JSON when called; `src/providers/openai.rs` creates provider structs with `ReqwestHttpTransport` rather than shared client state.
- `src/model_catalog.rs` currently loads aggregated catalogs for all configured providers before model selection/display paths can target one provider.
- `src/sessions/mod.rs` lists sessions by scanning JSONL files and computing activity time; metadata/session scan follow-ups need separate contract review before changing shipped behavior.

## Repair Batches

1. **Measurement and semantic safety:** Task 1. Prove large histories/tool-call counts remain legal test inputs, then measure hot paths without adding caps.
2. **Low-risk local hot paths:** Tasks 2-5. Fix duplicate rendering/materialization/quadratic scans/activity redraws with narrow tests.
3. **I/O and allocation consolidation:** Tasks 6-8. Consolidate config reads, reuse clients/static schemas, and target model catalog loading.
4. **Deferred contract work:** Task 9. Prepare metadata/session scan changes only after behavior contracts are reviewed.
5. **Final verification and exclusion audit:** Task 10.

## Ordered Tasks

### Task 1 — Add optimization measurement harness with no runtime limits

**What**

Create a focused measurement/regression harness for large histories, provider body construction, and TUI redraw/detail rendering. Use synthetic large sessions and synthetic large tool-call/result counts to exercise current unlimited semantics, but assert only correctness/shape invariants and optional diagnostic timing output. Do not add production limits or thresholds.

Implementation direction:

- Add a dedicated test module or integration test such as `tests/optimization_harness.rs`, or colocated `#[cfg(test)]` helpers if private APIs make integration tests too broad.
- Build synthetic `ProviderConversationItem` vectors containing many messages, response items, tool calls, and tool results.
- Exercise:
  - `src/providers/openai.rs` custom chat-completions body construction;
  - `src/context/mod.rs` replay/cache-material paths;
  - TUI activity detail/tree projection helpers in `src/tui/render_activity.rs`, `src/tui/activity.rs`, and `src/tui/state.rs` where accessible.
- Mark expensive timing/profiling tests `#[ignore]`; keep non-ignored tests deterministic and semantic.
- Include test names/comments stating large counts are fixtures, not runtime caps.

**References**

- `src/agent.rs`
- `src/context/mod.rs`
- `src/providers/openai.rs`
- `src/tui/render_activity.rs`
- `src/tui/activity.rs`
- `src/tui/state.rs`
- `tests/`

**Acceptance criteria**

- Harness can construct and validate large synthetic histories and large synthetic tool-call/result sets without introducing a production cap.
- Tests assert no truncation, dropped tool calls, dropped tool results, or forced continuation termination in measured code paths.
- Timing output, if present, is diagnostic-only; no brittle wall-clock assertions gate normal CI.
- No new runtime setting, constant, validation rule, or provider-loop check limits tool-call count or session length.

**Guardrails**

- Do not edit `AgentSession` continuation-loop termination except to add tests around existing behavior.
- Do not add a maximum tool-call constant, session-length cap, or history-item cap.
- Do not make benchmarks network-dependent or credential-dependent.
- Do not add heavyweight benchmark dependencies unless implementation proves standard-library ignored tests are insufficient.

**Verification**

- `cargo test optimization_harness`
- `cargo test optimization_harness -- --ignored --nocapture` for local measurement runs only.
- Diff audit: inspect `src/agent.rs`, `src/agent_runner.rs`, and `src/providers/` for absence of new tool-call/continuation/session caps.

### Task 2 — Add unclosed Markdown fence fast path

**What**

Avoid double-rendering Markdown inputs with unclosed triple-backtick fences. Detect unclosed fences before invoking pulldown and route directly to the existing fallback renderer.

**References**

- `src/rendering/markup.rs`
- `src/rendering/mod.rs`
- `src/rendering/AGENTS.md`

**Acceptance criteria**

- Unclosed fenced-code input uses the fallback path without first building pulldown-rendered lines.
- Existing closed-fence Markdown behavior remains unchanged.
- Existing `DisplayRole` semantics and code-gutter output remain unchanged.
- Tests cover closed fence, unclosed fence, indented text around fences, and diff/patch unclosed fence behavior.

**Guardrails**

- Do not rewrite rendering architecture.
- Do not change syntax highlighting bounds or secret/redaction assumptions.
- Do not make rendering depend on TUI state.

**Verification**

- `cargo test rendering::`
- Add targeted tests in `src/rendering/markup.rs` for fast-path equivalence and closed-fence preservation.

### Task 3 — Remove duplicate context-cache materialization

**What**

Avoid building provider request/cache material more than necessary for the same initial conversation. Thread already-built material or a cache key helper through `AgentSession::record_context_cache` and request creation so cache-key computation does not duplicate large conversation traversal.

**References**

- `src/agent.rs`: `run_print_with_tools_streaming_output_inner`, `request_from_conversation`, `record_context_cache`.
- `src/context/mod.rs`: `ContextCache::key_for_conversation`, `conversation_cache_material`, `ContextCacheEntry`.
- `src/sessions/mod.rs`: `SessionEventKind::ContextCache` recording.

**Acceptance criteria**

- Context cache key and `ContextCacheEntry.input_material` are derived from one materialization per cached initial request.
- Cache keys remain stable for the same provider/model/system prompt/conversation/files.
- Context-cache session event payload shape remains compatible.
- Tests prove cache key stability before/after helper extraction and no duplicate material string construction in the targeted path where practical.

**Guardrails**

- Do not omit full structured replay from provider requests.
- Do not compact or truncate session history in this task.
- Do not change context-budget threshold behavior.
- Do not serialize new TUI/display state into sessions.

**Verification**

- `cargo test context::`
- `cargo test agent::`
- Targeted test proving cache material/key equivalence for a multi-tool conversation.

### Task 4 — Replace provider duplicate scans with seen sets

**What**

Replace O(n²) duplicate checks in custom chat-completions body conversion with per-body `HashSet` tracking of emitted tool-call ids and tool-result ids.

Implementation direction:

- Introduce a small body-build state inside `openai_compatible_chat_completions_body`, e.g. `ChatBodyBuildState { messages, seen_tool_calls, seen_tool_results }`.
- Record tool-call ids when appending assistant `tool_calls`.
- Record tool-result ids when appending role `tool` messages.
- Preserve existing ordering and duplicate-suppression semantics.

**References**

- `src/providers/openai.rs`: `openai_compatible_chat_completions_body`, `append_conversation_item_as_chat_message`, `append_chat_response_item`, `has_chat_tool_call`, `has_chat_tool_result`.
- `src/providers/request.rs`: `ProviderConversationItem`, `ProviderToolResult`.
- `src/providers/AGENTS.md`.

**Acceptance criteria**

- Body JSON for existing test fixtures remains unchanged.
- Duplicate function-call and tool-result ids are still suppressed.
- Large synthetic tool-call/result body build from Task 1 remains semantically complete.
- Removed scan helpers have no remaining references.

**Guardrails**

- Do not reorder prior response items and matching tool outputs.
- Do not drop encrypted reasoning or provider response-item propagation.
- Do not change `tool_choice`, `tools`, or stream settings.

**Verification**

- `cargo test providers::`
- Targeted test with duplicate and non-duplicate call ids in long interleaved conversation.
- Dead-code check with `rg "has_chat_tool_(call|result)" src/providers/openai.rs` after removal.

### Task 5 — Optimize TUI activity detail/tree rendering locally

**What**

Reduce repeated TUI activity tree/detail work without changing runtime semantics. Cache or memoize display-only projections where state mutation already provides invalidation points, especially selected activity detail text/rendered lines and visible tree line construction.

Implementation direction:

- Prefer small display-only caches on `MissionControlState` or helpers already tied to activity mutation paths.
- Cache selected activity detail render output by selected activity id plus node status/preview/detail version when feasible.
- Reuse compact metadata/redacted labels for unchanged nodes if implementation can do so without broad state churn.
- Keep selection and scroll calculations behavior-equivalent.

**References**

- `src/tui/state.rs`
- `src/tui/activity.rs`
- `src/tui/render_activity.rs`
- `src/tui/events.rs`
- `src/tui/AGENTS.md`

**Acceptance criteria**

- Activity detail rendering does not re-run `render(detail_text, ...)` for unchanged selected activity detail on every draw.
- Tree rendering avoids rebuilding unchanged expensive text fragments where practical.
- Cache invalidates when activity node metadata/status/preview changes, selected node changes, tree expansion changes, or state resets.
- Output remains visually equivalent for tested activity trees/details.

**Guardrails**

- TUI cache remains display-only and is not serialized to sessions/provider payloads.
- Do not increase event-channel capacity or change event-loss policy to make rendering easier.
- Do not weaken redaction; cache only already-sanitized display text or invalidate before sanitization risk.

**Verification**

- `cargo test tui::state::`
- `cargo test tui::activity::`
- `cargo test tui::render_activity::`
- Add tests for cache invalidation after preview append, status change, selected change, and reset.

### Task 6 — Consolidate config reads and lazy discovery

**What**

Reduce repeated settings/auth/config reads within one provider run and related UI/model flows by passing already-loaded config/settings where the value is known current. Defer discovery work until needed.

Implementation direction:

- In `src/agent_runner.rs`, avoid re-reading settings solely for session-title eligibility when `EffectiveConfig::load` already read settings; add a field to `EffectiveConfig` only if it does not widen public API unnecessarily, or pass a private loaded-settings snapshot through runner setup.
- Keep Codex OAuth refresh behavior intact.
- In model and command paths, target lazy discovery so inactive custom providers are not queried unless catalog UI needs aggregated results.

**References**

- `src/config/mod.rs`
- `src/config/settings.rs`
- `src/agent_runner.rs`
- `src/model_catalog.rs`
- `src/cli/` call sites if config loading is adjusted.
- `src/config/AGENTS.md`

**Acceptance criteria**

- One provider run does not perform avoidable duplicate settings/auth reads for unchanged inputs.
- Settings unknown top-level field preservation remains intact.
- Provider readiness/auth precedence remains unchanged.
- Codex token refresh path still reads credential store when required.
- Tests cover CLI override/env/settings precedence after any config-shape change.

**Guardrails**

- Do not move secrets into settings or debug output.
- Do not route API keys into `openai-codex`.
- Do not change `MC_HOME` path resolution timing.
- Do not make config code invoke provider transport or TUI behavior.

**Verification**

- `cargo test config::`
- `cargo test agent_runner::` if module tests exist or are added.
- `cargo test model_catalog::`
- Manual diff audit for auth/secret handling in `src/config/` and `src/agent_runner.rs`.

### Task 7 — Reuse reqwest clients and static tool schemas where safe

**What**

Reduce repeated allocation/client construction by reusing blocking HTTP client state and caching provider tool schema JSON without changing provider-visible schema content.

Implementation direction:

- If `ReqwestHttpTransport` currently builds clients per request, introduce shared `reqwest::blocking::Client` storage with existing connect/read timeout behavior preserved.
- Consider `std::sync::OnceLock<Value>` or equivalent for `mvp_tool_definitions_json`/chat-completion tool schema if cloning a static `Value` is cheaper and keeps schema order stable.
- Keep schema generation tests as compatibility contracts.

**References**

- `src/providers/transport.rs`
- `src/providers/openai.rs`: `chat_completion_tools_json`.
- `src/tools/capability.rs`: `mvp_tool_definitions_json`, `MVP_TOOL_CAPABILITIES`.
- `src/tools/AGENTS.md`

**Acceptance criteria**

- HTTP timeout, redaction, retry, and blocking semantics remain unchanged.
- Provider tool schema JSON is byte/structure-equivalent to current output and preserves order.
- Static schema cache does not contain request-specific data or secrets.
- No unsafe code and no new dependency.

**Guardrails**

- Do not weaken failed-body redaction.
- Do not change provider tool names, argument schema, metadata shape, or order.
- Do not add async runtime machinery.
- Do not share mutable request bodies across runs.

**Verification**

- `cargo test providers::`
- `cargo test tools::capability::`
- Existing schema/body tests must pass; add equality test comparing cached/static schema output to expected canonical schema.

### Task 8 — Target custom model catalog loading

**What**

Avoid unnecessary custom provider model-catalog fetches when the caller needs a specific provider/model operation. Keep aggregated catalog behavior for UI surfaces that explicitly need all providers.

Implementation direction:

- Split targeted provider catalog loading from `load_aggregated_catalog` if not already available.
- Route model switch/selection paths to the targeted loader when the model id includes a provider.
- Preserve stale-cache fallback and notices for both targeted and aggregated paths.

**References**

- `src/model_catalog.rs`
- `src/cli/` model command call sites
- `src/tui/session_commands.rs` or model modal call sites if touched
- `src/providers/openai.rs`

**Acceptance criteria**

- Switching/selecting one provider/model does not fetch catalogs for unrelated custom providers.
- Aggregated model UI still lists all ready providers and reports per-provider notices.
- Stale cache behavior remains compatible.
- Diagnostics remain secret-free.

**Guardrails**

- Do not make optional `models.dev` enrichment fatal.
- Do not change catalog cache paths or credential-free cache contents.
- Do not hide custom provider readiness errors when aggregated UI asks for all providers.

**Verification**

- `cargo test model_catalog::`
- Add fake provider/fetch tests proving targeted load touches only selected provider.
- Secret audit for notices: no API keys, bearer headers, account ids, or env values in errors.

### Task 9 — Defer metadata/session scan optimizations until contract review

**What**

Do not implement session metadata/index scan changes in this repair pass unless a separate contract review defines persistence behavior. Capture follow-up requirements and tests for later work.

**References**

- `src/sessions/mod.rs`: `SessionManager::list`, `session_activity_time`, `Session::read_events`.
- `src/session_titles.rs`
- `src/cli/session_commands.rs` and TUI session history call sites if later touched.
- `docs/adr/` and `docs/prd/` only if future behavior changes require governance.

**Acceptance criteria**

- Current session JSONL format and listing semantics remain unchanged in this implementation batch.
- Follow-up notes identify what contract must be decided before metadata indexes or sidecar files are added.
- No new session metadata files are written by this repair pass.

**Guardrails**

- Do not change session id validation, JSONL append semantics, or atomic persistence behavior.
- Do not serialize TUI state into session metadata.
- Do not treat docs/plans as shipped truth over source/tests.

**Verification**

- `cargo test sessions::`
- Diff audit: no new persistent session metadata sidecar writes unless separately approved.

### Task 10 — Final verification and exclusion audit

**What**

Run targeted tests after each task, then full Rust verification. Inspect the diff specifically for behavior-reducing limits and unrelated refactors.

**References**

- All modified files.
- Explicit exclusion audit: `src/agent.rs`, `src/agent_runner.rs`, `src/providers/`, `src/context/mod.rs`, `src/tools/`, `src/sessions/`.

**Acceptance criteria**

- Tasks 1-9 acceptance criteria are satisfied.
- No production tool-call, continuation, session-length, or history-length cap was added.
- No provider/tool/session safety boundary was widened.
- No unused imports, unused helpers, dead exports, or obsolete tests remain.
- README changes occur only if documented user-visible behavior changes.

**Guardrails**

- Do not broaden into unrelated maintainability refactors.
- Do not add public exports unless an existing external import need or integration test justifies it.
- Do not add dependencies without explicit implementation note and verification.

**Verification command sequence**

```bash
cargo fmt --check
cargo test optimization_harness
cargo test rendering::
cargo test context::
cargo test agent::
cargo test providers::
cargo test tui::state::
cargo test tui::activity::
cargo test tools::capability::
cargo test model_catalog::
cargo test sessions::
cargo check
cargo test
cargo clippy -- -D warnings
```

Exclusion/diff audit:

```bash
git diff -- src/agent.rs src/agent_runner.rs src/providers src/context src/tools src/tui src/rendering src/config src/model_catalog.rs src/sessions tests docs/plans/optimization-repair-plan.md
rg "max.*tool|tool.*max|continuation.*limit|limit.*continuation|session.*cap|history.*cap" src tests
```

The `rg` audit is not a ban on existing bounded file/tool-output safety constants. It is a manual review trigger to ensure no new provider/tool-call/session behavior cap was added.

## Key Assumptions

- Optimization should first remove duplicated work and algorithmic hot spots before clever micro-optimizations.
- Current blocking/synchronous runtime remains the architecture.
- Existing context-budget fit checks are acceptable and are not the same as tool-call count limits.
- Measurement harnesses can use synthetic large data to protect semantics without making CI depend on machine-specific timing.

## Open Risks / Unknowns

- **Unknown:** Exact runtime improvement until ignored measurement tests or profiler runs are executed before/after implementation.
- **Inferred:** TUI cache invalidation is the highest correctness risk for activity rendering; implementation needs narrow tests around every mutation path touched.
- **Observed:** Provider chat body duplicate suppression currently depends on accumulated JSON scans; seen-set replacement must preserve order and duplicate behavior exactly.
- **Unknown:** Session metadata scan optimization may require PRD/ADR if it changes durable files or user-visible session listing behavior; deferred until contract review.

## Implementation Handoff Criteria

Implementation can start after this plan is reviewed. Start with Task 1, and keep the no-tool-call-limit invariant visible in each implementation summary. If any task appears to require a production cap to pass tests or improve performance, stop and request a new decision instead of adding the cap.

## Self-Review Checklist

- [x] Plan written only under `docs/plans/`.
- [x] Every task includes What, References, Acceptance criteria, Guardrails, and Verification.
- [x] Repair order matches approved audit order.
- [x] Measurement harness explicitly preserves unlimited/unchanged tool-call count semantics.
- [x] No build/lint/test command is required for plan validation.
