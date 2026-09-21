# Plan: Repair verified Rust code-quality findings in `src/context/`

## Objective

Create ordered implementation plan for 8 verified Rust code-quality findings around `src/context/`, with risk controls, tests, and final verification.

## Documentation decisions

- PRD: skipped. Internal code-quality repairs; no new user-facing feature or behavior scope.
- RFC: skipped. One direct implementation path per included finding; P-4 deferred because it needs separate session semantics/safety scope.
- ADR: skipped. No final architecture/persistence/API decision in included pass. New shared hash helper is crate-internal utility only.

## Scope decisions

- In scope for this implementation pass: P-1, C-1, W-1, W-2, P-2, P-3, C-3.
- Deferred from this implementation pass: P-4.
  - Why: P-4 lives in `src/sessions/mod.rs`, outside original `src/context/` audit scope, and changes tolerant session recent-read semantics/I/O bounds. Repo anti-patterns explicitly warn not to alter session semantics without safety coverage.
  - Follow-up: create separate session-read hardening task after this pass, with focused tests around valid huge JSONL files, malformed-line caps, tail retention, and provider-visible recent context.

## Observed current code

- `src/context/mod.rs` mixes replay construction, failed-turn recovery, recent-events context, and utilities.
- `src/context/tokens.rs` has duplicate structural traversal for tokenizer and fallback estimates.
- `src/context/cache.rs` duplicates `canonical_json` and FNV-1a hashing.
- `src/tui/transcript_cards.rs` duplicates same FNV-1a hashing for cache markers.
- `src/sessions/mod.rs::read_recent_events_tolerant` scans all valid JSONL lines while only retaining bounded tail; deferred.

## Sequencing rationale

Do W-1 first. It is mechanical but large; moving replay/recovery code first means P-2/P-3 edits land in final `src/context/replay.rs` location, avoiding churn inside one implementation pass. Then do small dedupe/util repairs, then P-1 highest-risk token traversal refactor last with targeted tests.

## Implementation tasks

### Task 0 — Baseline and guardrails

- What: Capture pre-change behavior and local constraints.
- Where:
  - Read before edits: `src/AGENTS.md`, `src/context/mod.rs`, `src/context/cache.rs`, `src/context/tokens.rs`, `src/context/tests/{mod,cache,replay,tokens}.rs`, `src/tui/transcript_cards.rs`, `src/lib.rs`, `Cargo.toml`.
- Why: Confirms source-edit rules, public API boundary, and current tests before refactor.
- Acceptance criteria:
  - No production code edited before reading `src/AGENTS.md`.
  - Existing context tests identified for replay/cache/token coverage.
- Guardrails:
  - Preserve public exports from `src/lib.rs`.
  - Preserve CLI behavior, JSONL schema, provider replay semantics, and cache key bytes.
- Verification:
  - Optional fast baseline: `cargo test context -- --quiet`.

### Task 1 — W-1 split replay/recovery out of `src/context/mod.rs`

- What: Extract replay builder/state machine and failed-turn recovery helpers into `src/context/replay.rs` with no behavior change.
- Where:
  - Create `src/context/replay.rs`.
  - Move `ConversationReplay`, `ConversationReplayLimits`, `build_conversation_replay`, `build_conversation_replay_with_limits`, `ConversationReplayBuilder`, `ReplayTurn`, replay helpers, failed-turn recovery helpers, `compact_historical_tool_output`, `event_line`, provider-visible/local-only predicates if replay-owned.
  - Keep `src/context/mod.rs` as module root with `mod cache; mod replay; mod tokens;`, public exports, `recent_events_context`, and shared utilities.
  - Update tests in `src/context/tests/replay.rs` only as needed for paths/visibility.
- Why: Reduces 943-line mixed module and gives later P-2/P-3 edits final home.
- Acceptance criteria:
  - `src/context/mod.rs` no longer contains replay builder structs or failed-turn recovery functions.
  - Public API surface stays unchanged: `pub mod context` exports same public names.
  - Existing replay tests pass unchanged or with only import/visibility fixes.
- Guardrails:
  - Pure move. No algorithm rewrite in this task.
  - Keep crate-private visibility minimal: `pub(crate)` only where sibling modules/tests require it.
  - Do not move session logic into context.
- Verification:
  - `cargo fmt --check`
  - `cargo test context::tests::replay -- --quiet`

### Task 2 — C-1 centralize `canonical_json`

- What: Keep one canonical JSON helper in context module root and remove cache duplicate.
- Where:
  - `src/context/mod.rs`: make `canonical_json(value: &serde_json::Value) -> String` `pub(crate)`.
  - `src/context/cache.rs`: delete local `canonical_json`; import/use `super::canonical_json` or `crate::context::canonical_json`.
  - `src/context/replay.rs`: import shared helper for `replay_item_visible_chars` if moved in Task 1.
- Why: Avoids identical private helpers diverging and protects cache material stability.
- Acceptance criteria:
  - Only one `fn canonical_json` remains under `src/context/`.
  - Cache material output for `ResponseItem` remains byte-for-byte stable.
- Guardrails:
  - Do not alter serialization format or fallback string (`"null"`).
  - Do not change `conversation_cache_material` field ordering.
- Verification:
  - `cargo test context::tests::cache -- --quiet`
  - Existing cache key stability tests still pass.

### Task 3 — W-2 move FNV-1a hash to shared crate utility

- What: Replace duplicate `stable_hash` implementations with one crate-private helper.
- Where:
  - Add `src/hash.rs` with `pub(crate) fn stable_hash(bytes: &[u8]) -> u64` using same FNV-1a constants/algorithm.
  - `src/lib.rs`: add `mod hash;` as private module.
  - `src/context/cache.rs`: import `crate::hash::stable_hash`; delete local function.
  - `src/tui/transcript_cards.rs`: import `crate::hash::stable_hash`; delete local function.
- Why: Prevents cache fingerprint and TUI marker implementations from drifting.
- Acceptance criteria:
  - `FileFingerprint::content_hash` values unchanged for same bytes.
  - Transcript card cache marker behavior unchanged.
  - No public API export added.
- Guardrails:
  - Use exact existing FNV offset basis and prime values; formatting may differ, numeric value must not.
  - Do not change `hash_combine` in TUI.
- Verification:
  - `cargo test context::tests::cache -- --quiet`
  - `cargo test tui::transcript_cards -- --quiet` if filter resolves; otherwise run `cargo test transcript_cards -- --quiet`.

### Task 4 — P-2 remove double allocation in diagnostic categorization

- What: Lowercase diagnostic payload in place after JSON serialization.
- Where:
  - After W-1: `src/context/replay.rs::diagnostic_provider_failure_category`.
  - If W-1 is not done first: `src/context/mod.rs::diagnostic_provider_failure_category`.
- Why: Avoids `to_string()` plus `to_ascii_lowercase()` double allocation in provider-failure detection.
- Acceptance criteria:
  - Code uses `let mut text = event.payload.to_string(); text.make_ascii_lowercase();`.
  - Existing provider failure categories remain identical.
- Guardrails:
  - Do not change needles/categories.
  - Do not include raw diagnostic payload in replay diagnostics.
- Verification:
  - `cargo test context::tests::replay::conversation_replay_detects_provider_body_diagnostics -- --quiet`
  - `cargo test context::tests::replay::conversation_replay_recovers_stream_idle_timeout_turn_as_summary -- --quiet`

### Task 5 — P-3 replace double-reverse suffix compaction

- What: Compute suffix byte split directly, then slice `&str` instead of reversing chars twice.
- Where:
  - After W-1: `src/context/replay.rs::compact_historical_tool_output`.
  - If W-1 is not done first: `src/context/mod.rs::compact_historical_tool_output`.
- Why: Reduces allocation and simplifies UTF-8-safe suffix extraction for large historical tool output.
- Acceptance criteria:
  - Use `char_indices().nth_back(edge_chars.saturating_sub(1))` or equivalent UTF-8-safe split.
  - Output keeps same header, prefix, omission marker, and suffix semantics.
  - Add/keep test with multibyte suffix to prove valid UTF-8 boundary.
- Guardrails:
  - Do not change `REPLAY_TOOL_RESULT_OUTPUT_CHAR_LIMIT`.
  - Do not leak omitted oversized output into replay diagnostics.
- Verification:
  - Add focused replay test in `src/context/tests/replay.rs` for oversized tool output with multibyte chars near suffix boundary.
  - `cargo test context::tests::replay -- --quiet`

### Task 6 — C-3 document `usage_input_tokens` saturation

- What: Add intentional simplification comment for 32-bit `usize` saturation.
- Where:
  - `src/context/tokens.rs::usage_input_tokens`.
- Why: Makes existing `usize::try_from(...).unwrap_or(usize::MAX)` ceiling explicit.
- Acceptance criteria:
  - Comment starts with `// ponytail:` and names 32-bit ceiling plus upgrade path if exact >usize accounting becomes required.
- Guardrails:
  - No behavior change.
  - Keep function public signature unchanged.
- Verification:
  - `cargo test context::tests::tokens::token_estimator_uses_usage_or_chars_fallback -- --quiet`

### Task 7 — P-1 deduplicate token structural traversal

- What: Extract one shared traversal over `ProviderConversationItem` and response JSON fields, parameterized by token-count strategy.
- Where:
  - `src/context/tokens.rs`.
  - Replace duplicate trees: tokenizer functions around BPE path and fallback functions around estimate path.
- Why: Both paths parse same JSON structure; shared traversal removes lockstep maintenance risk.
- Proposed shape:
  - Add small trait or closure-backed helper, e.g. `trait TokenCounter { fn text_tokens(&self, text: &str) -> usize; }` with `FallbackCounter` and `BpeCounter<'a>`.
  - Shared functions: `count_json_value_tokens(counter, value)`, `count_response_item_tokens(counter, item)`, `count_conversation_item_tokens(counter, item)`.
  - Keep public wrappers `estimate_text_tokens`, `project_text_tokens`, and test-only `estimate_provider_request_input_tokens` behavior stable.
- Acceptance criteria:
  - Only one structural traversal remains for response item variants: `function_call`, `function_call_output`, `reasoning`, role/content/tool_calls/tool_call_id fallback, unknown item string fallback.
  - Fallback output equals old estimates for all existing test fixtures.
  - Tokenizer path still reports `ContextUsageSource::TokenizerEstimate` for OpenAI Codex models.
  - Add tests proving both strategies traverse identical fields by comparing a deterministic field-hit/logging counter or by using fixtures that exercise every branch and asserting nonzero contribution from the same fields.
- Guardrails:
  - Do not change fallback formula: `chars().count().div_ceil(4).max(1)`.
  - Do not change `tokenizer_for_provider_model` behavior.
  - Do not change source enum values or provider/model routing.
- Verification:
  - Extend `src/context/tests/tokens.rs` with branch-complete conversation item fixture covering message, tool result, legacy note, function call, function output, reasoning, role/content/tool_calls, and unknown object.
  - `cargo test context::tests::tokens -- --quiet`

### Task 8 — P-4 deferred follow-up plan item: bound `read_recent_events_tolerant` scan

- What: Do not implement in this pass. Record follow-up repair scope for `src/sessions/mod.rs::read_recent_events_tolerant`.
- Where:
  - Future task: `src/sessions/mod.rs`, tests in inline `#[cfg(test)] mod tests`.
- Why: Current code scans entire valid JSONL even when only retaining `max_events`/`max_bytes`; repair affects session read semantics and needs dedicated safety coverage.
- Acceptance criteria for follow-up:
  - Define whether hard cap is file-size precheck, tail-seek by bytes, or bounded reverse/tail reader.
  - Preserve tolerant behavior for malformed tail lines and diagnostics cap.
  - Preserve recent context behavior in `src/context/mod.rs::recent_events_context`.
- Guardrails for follow-up:
  - Do not change JSONL format.
  - Do not widen session reads or skip redaction boundaries.
  - Do not silently ignore over-limit files without diagnostic/error contract.
- Verification for follow-up:
  - Tests with valid JSONL > `max_bytes` proving no full-file parse when only tail is needed, or explicit error if contract chooses hard file-size cap.
  - Tests with malformed lines proving diagnostic cap still works.
  - `cargo test sessions -- --quiet`

## Final verification strategy

Run after included implementation tasks:

```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test
```

Focused checks before full suite:

```bash
cargo test context::tests::replay -- --quiet
cargo test context::tests::cache -- --quiet
cargo test context::tests::tokens -- --quiet
cargo test transcript_cards -- --quiet
```

## Risk assessment

- Highest risk: P-1 token traversal refactor. Risk is silent token estimate drift. Mitigation: do last, add branch-complete token tests, keep formula/router untouched.
- Medium risk: W-1 file split. Risk is visibility/import mistakes or accidental behavior edit. Mitigation: move first as mechanical patch, run replay tests immediately, avoid algorithm changes in same task.
- Medium risk: W-2 shared hash. Risk is cache key/fingerprint drift if constants change. Mitigation: exact constants and cache key tests.
- Low risk: C-1, P-2, P-3, C-3. Mitigation: focused tests around cache material, replay diagnostics, UTF-8 suffix, usage fallback.
- Deferred risk: P-4 can affect session continuity and recent context. Mitigation: separate session-focused implementation with safety tests.

## Implementation handoff checklist

- Read `src/AGENTS.md` before source edits.
- Keep commits/patches task-sized; run focused tests after W-1 and P-1.
- Remove dead imports/functions after each task.
- Preserve `src/lib.rs` public exports.
- Preserve cache key stability and session JSONL format.
