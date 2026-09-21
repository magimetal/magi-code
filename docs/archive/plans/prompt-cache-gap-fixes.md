# Prompt Cache Gap Fixes Plan

## Objective
Make `scripts/audit_prompt_cache.py --repo .` report `Overall: PASS` with `WARN=0 FAIL=0` for openai-codex and custom providers by adding real request/body/usage support first, preserving custom-provider compatibility, then refining audit checks only if static criteria become stale. Keep `docs/features/prompt-cache-audit-scripts.md` fresh after the fix so feature documentation describes the final PASS state, not the pre-fix audit failure baseline.

## Evidence
- `scripts/audit_prompt_cache.py` currently requires evidence for `ProviderRequest` cache scope, `prompt_cache_key` in Responses/Codex request bodies, Chat Completions `stream_options.include_usage`, and both `input_tokens_details.cached_tokens` plus `prompt_tokens_details.cached_tokens` usage parsing.
- `src/providers/request.rs` has no cache scope field/accessor.
- `src/agent/mod.rs::request_from_conversation` builds every provider request without session-derived cache metadata.
- `src/providers/openai.rs::{openai_compatible_responses_body,codex_responses_body}` omit `prompt_cache_key`; `openai_compatible_chat_completions_body` omits `stream_options.include_usage`.
- `src/providers/stream.rs::parse_usage` reads `input_tokens_details.cached_tokens` but not Chat Completions `prompt_tokens_details.cached_tokens`.
- OpenAI docs say `prompt_cache_key` improves cache routing, and streaming usage for Chat Completions requires `stream_options: {"include_usage": true}`.
- `Cargo.toml` already includes `sha2 = "0.10"`, so bounded hashed session keys need no new dependency.
- `docs/features/prompt-cache-audit-scripts.md` currently documents the pre-fix audit state (`FAIL=4 WARN=1`); after implementation it must be updated to describe the passing post-fix feature behavior and remove stale expected-failure wording.

## Non-goals
- No new CLI flags, slash commands, auth behavior, provider credentials, PRD, or ADR.
- No broad provider refactor or async changes.
- No Chat Completions `prompt_cache_key` unless explicitly configurable later; custom chat providers may reject unknown prompt-cache fields.
- No provider-specific fallback or compatibility flag for `stream_options` in this change; if a custom chat provider rejects streaming usage options, add a separate user-visible setting with README/docs and focused tests.

## Custom provider compatibility policy
- Custom Responses providers (`use_responses_endpoint: true`) may receive `prompt_cache_key` because they opt into Responses-compatible request shape.
- Custom Chat Completions providers must not receive `prompt_cache_key`; that field is Responses/Codex-only in this plan.
- Streaming custom Chat Completions requests should receive `stream_options.include_usage = true` so usage telemetry can report cached tokens; non-streaming chat requests should omit `stream_options`.
- If a provider rejects `stream_options`, do not silently disable telemetry or add broad fallback behavior here. Treat that as a separate compatibility feature requiring README/docs and focused tests.

## Task 1 — Add failure-first tests for current gaps

### What
Add focused tests before production edits so current behavior fails for expected reasons:
1. `src/providers/request.rs`
   - Test `ProviderRequest` defaults to no prompt cache key.
   - Test `with_prompt_cache_key` stores stable key and preserves it through existing builder-style metadata setters.
   - Test the planned agent key format is bounded and hashed: `magi-code-session-{first_32_hex_sha256(session.id())}`, never raw `session.id()`.
2. `src/agent/tests.rs`
   - Test a session-backed run sends the same non-empty `prompt_cache_key` on initial request and tool-continuation request.
   - Test that session key equals `magi-code-session-{first_32_hex_sha256(session.id())}` and does not contain raw session ID, cwd, account data, timestamps, random values, or prompt content.
   - Test a sessionless run keeps `prompt_cache_key()` as `None`.
3. `src/providers/openai.rs`
   - Test custom Responses body includes `prompt_cache_key` when request has one and omits it when absent.
   - Test Codex Responses body includes `prompt_cache_key` when request has one.
   - Test Chat Completions body includes `stream_options.include_usage == true` only when `request.stream` is true.
   - Test Chat Completions body does not emit `prompt_cache_key`.
4. `src/providers/stream.rs`
   - Test `parse_usage` maps `usage.prompt_tokens_details.cached_tokens` into `Usage.cache_read`.
   - Keep existing `input_tokens_details.cached_tokens` coverage, or add explicit test if current coverage is indirect.
5. `scripts/audit_prompt_cache.py`
   - Strengthen self-test fixture assertions to require no WARN/FAIL in good fixture.
   - If fixture scope permits without overfitting, add bad fixtures/assertions for raw session-derived cache keys, missing Chat `prompt_tokens_details.cached_tokens`, and missing custom-provider compatibility evidence.

### References
- `src/providers/request.rs`
- `src/agent/tests.rs`
- `src/providers/openai.rs`
- `src/providers/stream.rs`
- `scripts/audit_prompt_cache.py`

### Acceptance criteria
- New tests fail on current code for missing cache key, unbounded/raw session-derived key, missing body fields, missing chat stream usage, and missing chat cached-token parsing.
- Tests use existing module test patterns and no network.

### Guardrails
- Do not add public exports.
- Do not add credentials, bearer tokens, account IDs, cwd, env vars, or auth material to fixtures/snapshots.
- Do not change provider retry/cancellation/stream ordering behavior.

### Verification
- Run failing targeted tests before implementation, including `cargo test prompt_cache` and `cargo test agent_prompt_cache_key` or exact new test names with those prefixes.

## Task 2 — Add stable ProviderRequest prompt cache scope and agent propagation

### What
1. In `src/providers/request.rs`, add private field:
   - `prompt_cache_key: Option<String>`
   - accessor `pub(crate) fn prompt_cache_key(&self) -> Option<&str>`
   - builder `pub(crate) fn with_prompt_cache_key(mut self, key: impl Into<String>) -> Self`
2. Initialize field to `None` in `from_conversation_with_tool_mode` so compaction/title/manual test requests remain unchanged unless explicitly opted in.
3. In `src/agent/mod.rs`, compute one session-derived key per run:
   - source: `run.session.map(|session| session.id())`
   - algorithm: `sha2::Sha256` over the session ID bytes, hex-encoded.
   - shape: exactly `magi-code-session-{first_32_hex}`, where `first_32_hex` is the first 32 lowercase hex characters of the SHA-256 digest.
   - properties: stable, non-secret, bounded, deterministic, and independent of local environment.
   - exclude raw session ID, cwd, account ID, auth, timestamps, random values, and prompt content.
4. Thread that key into:
   - `initial_request` used for context-fit/cache diagnostics.
   - every provider request inside the tool-continuation loop.
5. Keep same key across initial and continuation requests for one session run.

### References
- `src/providers/request.rs::ProviderRequest`
- `src/providers/request.rs::from_conversation_with_tool_mode`
- `src/agent/mod.rs::run_print_with_tools_streaming_output_inner`
- `src/agent/mod.rs::request_from_conversation`
- `src/sessions/mod.rs::Session::id`

### Acceptance criteria
- `ProviderRequest` exposes cache scope evidence to body builders through `prompt_cache_key()`.
- Session-backed agent requests use same key for initial and continuation provider calls.
- Sessionless requests omit prompt cache key.
- Key is exactly `magi-code-session-{first_32_hex_sha256(session.id())}` and remains bounded to the fixed prefix plus 32 hex characters.
- Key contains only the hashed session ID namespace; no raw session ID, local path, account data, or secret data.

### Guardrails
- Do not serialize new field into session JSONL.
- Do not include prompt cache key in provider-visible message content.
- Do not change conversation item order or local `ContextCache` key material.
- Keep field crate-private unless external-use evidence exists.
- Do not add a new hashing dependency unless `sha2` is unavailable; `Cargo.toml` already includes `sha2 = "0.10"`.

### Verification
- New `src/providers/request.rs` tests pass.
- New `src/agent/tests.rs` tests pass, including `cargo test agent_prompt_cache_key`.

## Task 3 — Emit provider-supported cache/usage fields in OpenAI body builders

### What
1. In `src/providers/openai.rs::openai_compatible_responses_body`, if `request.prompt_cache_key()` is `Some`, set `body["prompt_cache_key"]` to that key.
2. In `src/providers/openai.rs::codex_responses_body`, do the same.
3. In `src/providers/openai.rs::openai_compatible_chat_completions_body`, when `request.stream` is true, set `body["stream_options"] = {"include_usage": true}`.
4. Do not add `prompt_cache_key` to Chat Completions bodies in this change; avoids unknown-field failures for custom chat providers and enforces the compatibility policy above.

### References
- `src/providers/openai.rs::openai_compatible_responses_body`
- `src/providers/openai.rs::codex_responses_body`
- `src/providers/openai.rs::openai_compatible_chat_completions_body`
- `src/providers/openai.rs` provider body tests around lines containing `request_construction_selects_custom_chat_or_responses_endpoint_mode`, `custom_responses_body_preserves_tool_continuation_and_reasoning_shape`, and `codex_responses_body_keeps_replayed_response_item_metadata`

### Acceptance criteria
- Custom Responses and Codex Responses include `prompt_cache_key` only when present on `ProviderRequest`.
- Chat Completions streaming requests include `stream_options.include_usage`.
- Chat Completions body still omits `input`, `include`, Responses-only fields, and `prompt_cache_key` for custom-provider compatibility.
- Existing auth/header separation tests still pass.
- Provider-specific compatibility remains explicit: Responses-compatible custom providers get `prompt_cache_key`; Chat Completions custom providers do not.

### Guardrails
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into openai-codex.
- Do not add Codex credentials to body, logs, tests, or errors.
- Preserve `store: false`, encrypted reasoning include, tool definitions, reasoning effort, and tool continuation shape.

### Verification
- New and existing `src/providers/openai.rs` tests pass.
- `cargo test provider` passes.

## Task 4 — Parse Chat Completions cached-token telemetry

### What
Update `src/providers/stream.rs::parse_usage` so `Usage.cache_read` reads cached tokens from either:
- `usage.input_tokens_details.cached_tokens` for Responses-compatible payloads.
- `usage.prompt_tokens_details.cached_tokens` for Chat Completions payloads.

Prefer `input_tokens_details` when both exist; otherwise fall back to `prompt_tokens_details`.

### References
- `src/providers/stream.rs::parse_usage`
- `src/providers/stream.rs` tests around `stream_parser_parses_terminal_response_completed_payload_before_done`

### Acceptance criteria
- Responses usage still maps input/output/cache_write/total exactly as before.
- Chat Completions usage maps `prompt_tokens`, `completion_tokens`, `total_tokens`, and `prompt_tokens_details.cached_tokens` into `Usage`.
- No panic or unwrap on malformed/missing usage detail objects.

### Guardrails
- Do not change stream parser terminal-event semantics.
- Do not treat absent cached tokens as error; keep default `0`.
- Do not alter tool-call parsing or duplicate suppression.

### Verification
- New stream usage tests pass.
- `cargo test provider` passes.

## Task 5 — Sync audit criteria only after production evidence exists

### What
Run the static audit after Tasks 2–4. If any FAIL/WARN remains due to stale static matching, update `scripts/audit_prompt_cache.py` narrowly to recognize the implemented production evidence.

Likely acceptable evidence after implementation:
- `ProviderRequest` struct contains `prompt_cache_key` field and agent code builds exact `magi-code-session-{first_32_hex_sha256(session.id())}` keys.
- Responses/Codex builders reference `prompt_cache_key` through accessor.
- Chat builder contains `stream_options` and `include_usage` in production code while omitting `prompt_cache_key`.
- `parse_usage` contains both `input_tokens_details` and `prompt_tokens_details` with `cached_tokens`.

### References
- `scripts/audit_prompt_cache.py::audit_sources`
- `scripts/audit_prompt_cache.py::write_fixture_repo`
- `scripts/audit_prompt_cache.py::run_self_test`

### Acceptance criteria
- `python3 scripts/audit_prompt_cache.py --repo .` prints `Overall: PASS` and `WARN=0 FAIL=0`.
- `python3 scripts/audit_prompt_cache.py --repo . --strict` exits 0.
- Audit still strips comments and `cfg(test)` before counting implementation evidence.
- Audit self-test fixtures/assertions verify the good fixture has `WARN=0 FAIL=0` and, where fixture scope permits, bad fixtures fail on raw/unbounded session cache keys or missing Chat cached-token parsing evidence.
- Audit self-test still catches bad user ordering and ephemeral prompt cases.

### Guardrails
- Do not satisfy audit with comments or test-only code.
- Do not downgrade real missing provider support to PASS.
- Keep audit offline and credential-free.

### Verification
- `python3 scripts/audit_prompt_cache.py --self-test`
- `python3 scripts/audit_prompt_cache.py --repo .`
- `python3 scripts/audit_prompt_cache.py --repo . --strict`

## Task 6 — Refresh feature documentation after audit passes

### What
After Tasks 2–5 make the audit pass, update `docs/features/prompt-cache-audit-scripts.md` so it describes the post-fix feature state:
1. Replace the stale `FAIL=4 WARN=1` / expected-failure baseline with `Overall: PASS` and `WARN=0 FAIL=0` outcomes.
2. Remove wording that says current openai-codex/custom-provider prompt-cache audit failures or warnings are expected.
3. Keep examples aligned with actual commands and outputs from the passing audit.
4. Document the supported behavior now proven by implementation and audit: session-derived bounded cache keys, Responses/Codex `prompt_cache_key`, Chat Completions `stream_options.include_usage`, and cached-token parsing for both Responses and Chat usage payloads.

### References
- `docs/features/prompt-cache-audit-scripts.md`
- `scripts/audit_prompt_cache.py`
- `src/providers/request.rs`
- `src/agent/mod.rs`
- `src/providers/openai.rs`
- `src/providers/stream.rs`

### Acceptance criteria
- Feature documentation no longer claims the audit currently fails or warns for the implemented prompt-cache gaps.
- Documentation examples show `Overall: PASS` with `WARN=0 FAIL=0` for the repo audit after implementation.
- Documentation still explains how to run self-test, repo audit, and strict mode.
- Documentation avoids credentials, live-provider smoke claims, and provider-specific secrets.

### Guardrails
- Do not update documentation before the repo audit actually passes; otherwise docs can drift from implementation.
- Do not document unsupported Chat Completions `prompt_cache_key` behavior.
- Do not remove warning/failure troubleshooting guidance entirely; keep it framed as failure handling, not expected current state.

### Verification
- Re-run docs freshness searches after editing:
```bash
! rg -n "FAIL=4|WARN=1|Overall: FAIL|expected failure|expected-failure|currently fails|currently warns|known failure|known warning" docs/features/prompt-cache-audit-scripts.md
rg -n "Overall: PASS|WARN=0 FAIL=0|--strict|--self-test" docs/features/prompt-cache-audit-scripts.md
```
- First command succeeds only when no stale post-fix wording remains; second command finds the passing examples and supported commands.

## Task 7 — Final verification gate

### What
Run targeted checks first, then required broader checks. Targeted checks must explicitly cover prompt-cache provider body tests and agent propagation tests before broader provider/foundation checks.

### References
- `scripts/audit_prompt_cache.py`
- `src/providers/request.rs`
- `src/providers/openai.rs`
- `src/providers/stream.rs`
- `src/agent/mod.rs`
- `src/agent/tests.rs`
- `tests/foundation.rs`
- `docs/features/prompt-cache-audit-scripts.md`

### Acceptance criteria
- Audit returns no FAIL/WARN.
- Relevant Rust tests pass, including targeted `prompt_cache` and `agent_prompt_cache_key` tests.
- `cargo check` passes.
- No unused imports, dead helpers, or unused exports remain.
- Feature documentation reflects the passing post-fix audit state and contains no stale expected-failure baseline wording.

### Guardrails
- Do not run live provider smoke tests; credential-free verification only.
- Do not commit or push unless separately requested.
- If any command fails, fix before completion or report exact blocker.

### Verification commands
```bash
python3 scripts/audit_prompt_cache.py --self-test
python3 scripts/audit_prompt_cache.py --repo .
python3 scripts/audit_prompt_cache.py --repo . --strict
! rg -n "FAIL=4|WARN=1|Overall: FAIL|expected failure|expected-failure|currently fails|currently warns|known failure|known warning" docs/features/prompt-cache-audit-scripts.md
rg -n "Overall: PASS|WARN=0 FAIL=0|--strict|--self-test" docs/features/prompt-cache-audit-scripts.md
cargo test prompt_cache
cargo test agent_prompt_cache_key
cargo test provider
cargo test foundation
cargo check
```

## Risks / unknowns
- **Observed:** Audit is static and intentionally ignores comments/test-only code; implementation must leave production evidence visible.
- **Inferred:** Some custom Chat Completions providers may reject `stream_options`; if reported after rollout, add provider-specific compatibility config in a separate user-visible change with README/tests rather than silently disabling usage telemetry.
- **Unknown:** Codex backend exact cache-scope contract is not locally verifiable without credentials; `prompt_cache_key` matches current OpenAI Responses API shape and satisfies static evidence.
- **Unknown:** Sessionless print runs have no durable session ID, so this plan omits `prompt_cache_key` there rather than inventing cwd/account-derived identifiers. Session-backed keys use only SHA-256(session.id()) truncated to 32 hex characters.
