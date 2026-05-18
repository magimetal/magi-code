# Remove Automatic Context Compaction Implementation Plan

## Objective

Remove automatic context compaction entirely from shipped source, README documentation, and tests while preserving normal session context assembly, context budget checking, clear fail-fast overflow behavior, context cache key hardening, and the synchronous Rust 2021 runtime.

## Observed Current State

- `src/context/mod.rs` owns token estimation, context cache, recent session context assembly, and all remaining compaction helpers (`latest_compaction_summary`, `compact_session`, extractive summary helpers, and `context_compaction` handling).
- `src/agent.rs` imports `compact_session`; `AgentSession::ensure_context_fits` invokes it automatically when assembled messages exceed the context threshold and records an `auto_compacted` `context_cache` event.
- `src/agent.rs` and `src/context/mod.rs` contain tests asserting compaction summaries/events and automatic compaction behavior.
- `README.md` still advertises automatic compaction and says overflow attempts compaction/summarization.
- `src/sessions/mod.rs` has a comment naming manual context compaction as a user-visible append path.
- `src/AGENTS.md` has a stale source-area note: `Token estimates, compaction, JSONL append...`.
- `src/commands/mod.rs` and `src/shell.rs` already show `/compact` is not a built-in command; preserve that state.
- `Cargo.toml` does not appear to need dependency changes for this removal.

## Scope Guardrails

- Do not reintroduce `/compact`, a hidden slash command, or any provider/model-driven summarization fallback.
- Do not silently truncate context.
- Do not disable context budgeting or session context assembly.
- Do not weaken provider-aware context cache keys or cache read/write diagnostics.
- Do not change provider request shape, tool continuation order, streaming behavior, session persistence format, or settings schema unless required by this removal.
- Do not edit historical PRDs/ADRs/RFCs/old plan files in this implementation pass; they are governance/archive artifacts and the user explicitly requested no PRD/ADR work. Treat `README.md`, `src/**`, `tests/**`, and current behavior as authoritative.

## Task 1 — Remove Compaction Code From `src/context/mod.rs`

### What

Delete the internal compaction mechanism and leave only bounded recent-session context assembly.

### References

- `src/context/mod.rs`
  - Remove `latest_compaction_summary`.
  - Remove `compact_session`.
  - Remove `extractive_summary`.
  - Remove `safe_prefix`.
  - Remove `safe_suffix`.
  - Remove `context_compaction` filtering/stop behavior from `recent_events_context`.
  - Simplify `session_context_block` so it only prepends `Recent session events:` when recent events exist.
  - Remove now-unused imports: `record_session_event`, `json`, and any other dead imports introduced by the deletion.

### Acceptance Criteria

- `src/context/mod.rs` contains no `compact_session`, `latest_compaction_summary`, `extractive_summary`, `safe_prefix`, `safe_suffix`, `context_compaction`, `Latest compacted session summary`, or `compacted session summary` references.
- `recent_events_context` still reads bounded recent events and respects `keep_recent_tokens`.
- `session_context_block(Some(...), budget)` still includes recent session events for continuity.
- Context cache structs/functions and token estimation APIs remain intact.

### Guardrails

- Do not remove `ContextBudget`, `estimate_text_tokens`, `estimate_messages_tokens`, `usage_input_tokens`, `FileFingerprint`, `ContextCache`, or cache key validation.
- Do not replace compaction with truncation of already assembled provider messages.

### Verification

- `cargo test context::tests::bounded_context_reads_keep_recent_events -- --nocapture`
- `rg -n "compact_session|context_compaction|extractive_summary|Latest compacted|compacted session summary|auto_compacted" src/context/mod.rs`
  - Expected: no matches.

## Task 2 — Change Agent Budget Overflow to Fail Fast in `src/agent.rs`

### What

Remove the automatic compaction path from `AgentSession::ensure_context_fits`. Keep budget measurement before provider execution, but return a clear error when assembled context exceeds `ContextBudget::threshold_tokens()`.

### References

- `src/agent.rs`
  - Remove `compact_session` from the `crate::context::{...}` import list.
  - Change `run_print_with_tools_streaming_output` from mutable message compaction flow to normal assembly plus fail-fast check, e.g. `let messages = self.build_messages(prompt, session)?; self.ensure_context_fits(&messages)?;`.
  - Simplify `ensure_context_fits` signature to avoid unused `session`/`cwd` inputs, e.g. `fn ensure_context_fits(&self, messages: &[ChatMessage]) -> anyhow::Result<()>`.
  - Preserve `if !self.context_budget.enabled { return Ok(()); }`.
  - If `estimate_messages_tokens(messages) > threshold`, bail before `record_context_cache`, before `user_input` persistence, and before provider streaming with an actionable message naming estimated tokens, threshold, max, reserve, and that automatic compaction is unavailable/removed.
  - Remove all `auto_compacted` `context_cache` event creation.

### Acceptance Criteria

- No automatic call path can create a summary, create a `context_compaction` event, rebuild messages after reduction, or record `auto_compacted`.
- Oversized assembled context fails before provider invocation.
- Normal in-budget requests still assemble system + current user prompt + recent session context and continue to record ordinary `context_cache` hit/miss/error events when a cache dir is configured.
- `ContextUsage` output events for provider requests remain unchanged for successful in-budget runs.

### Guardrails

- Do not persist `user_input` for an oversized request if current behavior already fails before provider execution; keep failure ordering deterministic.
- Do not remove the context cache or alter cache key inputs except as naturally caused by removal of compaction summaries from system context.
- Do not add `as any`, `#[allow]`, or ignored errors to silence compiler/clippy fallout.

### Verification

- `cargo test agent::tests::context_budget_overflow_fails_before_provider_without_reduction -- --nocapture` after adding/replacing the test in Task 4.
- `rg -n "compact_session|context_compaction|auto_compacted|context compaction|automatic compaction|compacted session summary" src/agent.rs`
  - Expected: no matches.

## Task 3 — Remove Stale Comments and Shipped Documentation Claims

### What

Update comments, local contributor notes, and README text so shipped documentation matches behavior: context is assembled within a fixed budget; overflow fails clearly instead of compacting.

### References

- `src/sessions/mod.rs`
  - In the `record_session_event` doc comment, remove the phrase about manual context compaction.
- `src/AGENTS.md`
  - Replace the stale source-area note `Token estimates, compaction, JSONL append...` with wording that does not name compaction, e.g. `Token estimates, context cache, JSONL append...`.
- `README.md`
  - Feature list: replace `Token-aware context assembly, local context cache, and automatic compaction.` with `Token-aware context assembly and local context cache.`
  - Sessions/context/cache section: replace `recent plus compacted session context` with `recent session context`.
  - Overflow paragraph: replace compaction/summarization attempt language with fail-fast language, e.g. `If assembled context exceeds budget, the request fails with an actionable diagnostic rather than silently truncating or reducing context.`

### Acceptance Criteria

- `README.md` no longer claims automatic compaction, compaction/summarization fallback, or compacted session summaries.
- `src/sessions/mod.rs` no longer names manual context compaction as a current append path.
- `src/AGENTS.md` no longer contains the stale compaction source-area reference.
- Historical PRD/ADR/RFC/old plan files are not edited in this implementation pass.

### Guardrails

- Do not remove context budget settings documentation.
- Do not imply sessions are not used for continuity; they still are, through recent-event context.

### Verification

- `rg -n "automatic compaction|manual compaction|compacted session summary|compaction/summarization|compact_session|context_compaction|auto_compacted|Token estimates, compaction" README.md src/sessions/mod.rs src/AGENTS.md`
  - Expected: no matches.

## Task 4 — Replace Compaction Tests With Fail-Fast and Recent-Context Tests

### What

Remove tests that prove compaction exists and add tests proving the new intended behavior.

### References

- `src/context/mod.rs`
  - Remove `automatic_compaction_appends_event_and_context_includes_summary`.
  - Remove `compaction_rejects_final_summary_that_is_not_reduced`.
  - Keep `bounded_context_reads_keep_recent_events`.
  - Add or update a historical-event regression test, suggested name `historical_summary_events_do_not_change_recent_context`, that writes an old event whose type is built dynamically (for example, `format!("{}_{}", "context", "compaction")`) and whose summary/banner text is also built dynamically rather than as old static literals. Assert, using dynamically constructed expected/forbidden strings, that there is no special `Latest compacted session summary` section, no scan break at that event, and the old event is treated as inert ordinary history or ignored by the generic event renderer.
  - If coverage feels thin after removal, add a test that `session_context_block` includes recent `user_input` events without any summary-specific behavior.
- `src/agent.rs`
  - Remove `prompt_context_includes_compaction_summary`.
  - Replace `auto_compaction_runs_before_provider_when_threshold_exceeded` with a fail-fast test, suggested name: `context_budget_overflow_fails_before_provider_without_reduction`.
    - Create a session with large prior event text.
    - Configure a low `ContextBudget` threshold.
    - Call `run_print_with_tools`.
    - Assert error contains `estimated context` and `exceeds threshold`.
    - Assert provider received zero requests.
    - Assert no special cache status was recorded.
  - Rename/replace `auto_compaction_hard_fails_when_reduction_is_impossible` so it no longer mentions compaction and asserts the same fail-fast contract for extremely small budgets.
- `tests/foundation.rs`
  - No expected changes unless public API imports become stale.

### Acceptance Criteria

- No test names, assertions, fixtures, or string literals in `src/**` or `tests/**` mention `compact_session`, `context_compaction`, `auto_compacted`, `automatic compaction`, `manual compaction`, `compacted session summary`, or `Latest compacted session summary` as contiguous static text.
- Tests still cover:
  - Recent session events are included for continuity.
  - Historical `context_compaction` JSONL events are not interpreted specially: they do not create a `Latest compacted session summary` block, do not stop scanning newer/older ordinary events, and are inert ordinary history or ignored.
  - Context budget overflow prevents provider calls.
  - Normal context cache behavior remains provider-aware and records hit/miss/error statuses.
  - `/compact` remains unknown in shell tests.

### Guardrails

- Do not delete unrelated cache, streaming, tool continuation, session persistence, or shell tests.
- Avoid broad test rewrites; make mechanical removals/replacements around compaction only.

### Verification

- `cargo test context::tests::bounded_context_reads_keep_recent_events -- --nocapture`
- `cargo test agent::tests::context_budget_overflow_fails_before_provider_without_reduction -- --nocapture`
- `cargo test shell::tests::compact_is_not_a_builtin_command -- --nocapture`
- `rg -n "compact_session|context_compaction|auto_compacted|automatic compaction|manual compaction|compacted session summary|Latest compacted session summary" src tests README.md src/AGENTS.md`
  - Expected: no matches. Build any required historical-event regression inputs from non-contiguous string fragments so this grep stays clean.

## Task 5 — Clean Up Imports, Public Surface, and Dependency Fallout

### What

Remove dead imports and confirm no dependency or public API cleanup is needed beyond source edits.

### References

- `src/context/mod.rs`
- `src/agent.rs`
- `tests/foundation.rs`
- `Cargo.toml`

### Acceptance Criteria

- No unused imports remain after removing compaction helpers.
- `magi_code::context` public API still exposes only APIs that have tests or call sites.
- `Cargo.toml` remains unchanged unless a dependency becomes entirely unused across the crate; based on current inspection, no dependency removal is expected.

### Guardrails

- Do not remove `serde_json::Value` from `src/context/mod.rs` while `event_line` still needs it.
- Do not remove `sha2`, `serde`, or `serde_json`; they are still used by cache/session code.

### Verification

- `cargo check`
- `cargo clippy -- -D warnings`

## Final Verification Sequence

Run these after implementation, in order:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
rg -n "compact_session|context_compaction|auto_compacted|automatic compaction|manual compaction|compacted session summary|Latest compacted session summary" src tests README.md src/AGENTS.md
rg -n "Token-aware context assembly, local context cache, and automatic compaction|attempts compaction/summarization|recent plus compacted session context|Token estimates, compaction" README.md src/AGENTS.md
```

Expected results:

- All cargo commands pass.
- The targeted `rg` commands return no matches; if shell coverage still needs the removed `/compact` command string, keep that string out of the final grep patterns and avoid stale compaction terminology in test names/comments.
- Oversized context produces a clear error and no provider request.
- In-budget context still includes recent session events and proceeds normally.

## Open Risks / Unknowns

- Historical docs under `docs/prd`, `docs/adr`, `docs/rfc`, and old `docs/plans` still contain compaction language. This plan intentionally excludes those archive/governance edits to avoid PRD/ADR churn and because the caller said no PRD/ADR is needed.
- Existing user session files may contain old `context_compaction` events. The removal plan stops creating and interpreting them; it does not migrate historical JSONL files.
- Error wording should be chosen carefully so tests assert stable, useful substrings without overfitting the full sentence.
