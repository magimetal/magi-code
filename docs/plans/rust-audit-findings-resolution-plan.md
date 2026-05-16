# Rust Audit Findings Resolution Plan

## Objective
Resolve the highest-value Rust code-quality audit findings in bounded implementation phases, without PRD/ADR changes. Preserve the synchronous runtime and existing tool safety behavior; do not introduce an OS sandbox rewrite.

## Scope Evidence
- Observed: Rust 2021 CLI crate in `Cargo.toml` with synchronous `reqwest::blocking`, `crossbeam-channel`, TUI, session, context, skills, subagents, and tools modules.
- Observed target files: `src/providers/transport.rs`, `src/providers/stream.rs`, `src/providers/openai.rs`, `src/tools/mod.rs`, `src/config/mod.rs`, `src/context/mod.rs`, `src/tui/mod.rs`, `src/agent.rs`, `src/output.rs`, `src/tool_display.rs`, `src/sessions/mod.rs`, `src/subagents/mod.rs`, `src/skills/mod.rs`, `tests/foundation.rs`.
- Constraint: implementation should add targeted regression tests before/with fixes where practical, then run final full Rust verification.
- Planning constraint for this revision: only this plan file may be edited; no source edits and no build/lint/format commands.

## Phase 1 — Provider reliability and diagnostics

### Task 1.1: Add streaming-safe provider HTTP timeouts
- What: Replace `reqwest::blocking::Client::new()` with a configured blocking client that has a provider connect timeout and read-idle timeout suitable for SSE streaming. Keep sync transport and avoid any short total request timeout that would terminate long-running valid SSE responses.
- References: `src/providers/transport.rs`; `src/providers/openai.rs`; tests in module-local `#[cfg(test)]`.
- Acceptance criteria:
  - Transport construction sets an explicit connect timeout.
  - Transport sets an explicit read-idle timeout/read timeout policy that bounds stalled reads without imposing a short total SSE response deadline.
  - No short total `ClientBuilder::timeout(...)` is used for streaming requests unless it is effectively long enough not to cap valid streaming sessions and is justified in code comments.
  - HTTP non-success errors remain redacted.
  - A test or direct unit seam proves timeout configuration path is used without network dependence.
- Guardrails:
  - Do not add async runtime dependencies.
  - Do not remove invalid UTF-8 handling or response-body redaction.
  - Do not introduce a global total timeout that breaks legitimate long-running provider streams.
- Verification:
  - Add/run exact targeted tests: `cargo test providers::transport::tests::provider_client_uses_connect_and_read_idle_timeouts` and `cargo test providers::transport::tests::redact_response_body_removes_failed_response_secrets`.
  - Final checklist below.

### Task 1.2: Surface SSE parse errors and terminal validation
- What: Change stream parsing so malformed JSON/data and unterminated/incomplete terminal state return contextual errors instead of silent drops. Preserve tolerated `[DONE]` behavior.
- References: `src/providers/stream.rs`, `src/providers/openai.rs` (`stream_with_transport`).
- Acceptance criteria:
  - `StreamParser::push_chunk`/`finish` or equivalent parser API returns `Result` so callers cannot ignore malformed SSE data.
  - Malformed SSE `data:` JSON produces an error containing event/source context and secret-safe truncation.
  - `finish()` reports incomplete buffered events and pending incomplete tool arguments where appropriate.
  - Existing valid streaming, tool call delta, usage, and response-item tests still pass.
- Guardrails:
  - Do not log full provider payloads if they may contain secrets; truncate/redact diagnostics.
  - Do not break valid multi-line SSE data events or `[DONE]` handling.
- Verification:
  - Add/run exact targeted tests: `cargo test providers::stream::tests::stream_parser_reports_malformed_json`, `cargo test providers::stream::tests::stream_parser_reports_incomplete_event_buffer`, `cargo test providers::stream::tests::stream_parser_accepts_done_event`, `cargo test providers::stream::tests::stream_parser_reports_incomplete_tool_call_arguments`, and `cargo test providers::openai::tests::stream_with_transport_returns_stream_parser_errors`.

### Task 1.3: Improve provider-specific auth diagnostics
- What: Make missing/unsupported auth messages actionable per provider (`openai` API key vs `openai-codex` OAuth/account id), while preserving credential separation.
- References: `src/config/mod.rs`, `src/providers/openai.rs`, call sites in `src/cli/mod.rs`/`src/tui/mod.rs` only if required by compilation.
- Acceptance criteria:
  - Missing OpenAI API key and missing Codex OAuth/account id produce distinct messages.
  - API keys are still rejected as ready auth for `openai-codex`.
  - Tests cover `AuthState`/`ConfigError` messages or helper output.
- Guardrails:
  - Do not re-enable legacy flat `api_key` for Codex.
  - Do not include credential values in errors.
- Verification:
  - Add/run exact targeted tests: `cargo test config::tests::openai_missing_api_key_message_is_actionable`, `cargo test config::tests::codex_missing_oauth_message_is_actionable`, and `cargo test config::tests::codex_rejects_api_key_as_ready_auth`.

## Phase 2 — Atomic persistence and path confinement

### Task 2.1: Introduce durable local atomic JSON/text write helper
- What: Add a small internal helper for same-directory temp write + file flush/sync + atomic rename + parent-directory sync where supported, then use it for config, auth, context cache, and tool `write`/`edit` whole-file replacement paths.
- References: likely `src/config/mod.rs`, `src/context/mod.rs`, `src/tools/mod.rs`; avoid new dependency unless std-only implementation is impractical.
- Acceptance criteria:
  - Helper writes to a uniquely named temp file in the target directory, flushes and `sync_all`s the temp file before rename, renames over the target, and attempts to sync the parent directory on Unix or platforms where supported.
  - On serialization/write/sync failure before rename, the previous target file remains intact in tested paths.
  - On failure, temp files created by the helper are removed best-effort; cleanup failure is reported or included as context without hiding the primary error.
  - Auth file permissions remain `0600` on Unix, including the temp file before rename.
  - Tool `write` and `edit` continue to use existing cwd confinement and per-file mutation locks.
- Guardrails:
  - Keep helper private or `pub(crate)` only if reused across modules.
  - Do not broaden tool path permissions or alter bash safety preflight.
  - Do not use cross-filesystem temp paths; temp and target must share a directory.
- Verification:
  - Add/run exact targeted tests: `cargo test config::tests::config_write_preserves_existing_file_on_serialization_failure`, `cargo test config::tests::auth_atomic_write_preserves_unix_0600_permissions`, `cargo test context::tests::context_cache_write_preserves_existing_file_on_failure`, `cargo test tools::tests::write_tool_replaces_content_atomically`, and `cargo test tools::tests::edit_tool_replaces_content_atomically`.

### Task 2.2: Validate context cache keys and root confinement
- What: Reject invalid cache keys before path construction and ensure cache paths remain under the configured root.
- References: `src/context/mod.rs`, existing context tests in same module.
- Acceptance criteria:
  - Cache keys allow only the expected generated hex shape.
  - Keys containing separators, `..`, empty string, drive-prefix/absolute-path syntax, or non-hex characters are rejected for read and write.
  - Computed cache file path cannot escape `ContextCache.root` by lexical validation before file access.
- Guardrails:
  - Preserve deterministic `ContextCache::key(...)` output unless tests intentionally update only validation around it.
  - Do not silently ignore invalid keys on write; return an error.
- Verification:
  - Add/run exact targeted tests: `cargo test context::tests::cache_accepts_valid_generated_key_round_trip`, `cargo test context::tests::cache_rejects_traversal_keys`, and `cargo test context::tests::cache_rejects_absolute_or_prefixed_keys`.

### Task 2.3: Make `Session` fields private with accessors
- What: Encapsulate `Session { id, path }`, add `id()` and `path()` accessors, and update all construction/read call sites and tests.
- References: `src/sessions/mod.rs`, `src/context/mod.rs`, `src/agent.rs`, `src/cli/mod.rs`, `src/tui/mod.rs`, `src/subagents/mod.rs`, tests that construct sessions directly.
- Acceptance criteria:
  - External modules cannot construct arbitrary `Session` with unchecked path/id fields.
  - SessionManager remains the normal construction/opening boundary.
  - Existing session read/write/resume behavior and validation tests still pass.
  - Tests needing invalid sessions use a module-local `#[cfg(test)]` constructor or helper that does not expose unchecked construction to production callers.
  - Subagent result construction uses accessors and preserves `session_id`/`session_path` output semantics.
- Guardrails:
  - Do not remove session id validation.
  - Do not change JSONL format.
  - Do not break CLI/TUI session resume flows.
- Verification:
  - Add/run exact targeted tests: `cargo test sessions::tests::session_fields_are_constructed_through_manager`, `cargo test sessions::tests::record_session_event_propagates_append_failure`, `cargo test sessions::tests::recent_and_latest_session_reads_are_bounded_streaming_paths`, and `cargo test subagents::tests::subagent_result_preserves_child_session_metadata`.
  - Run `cargo check` in the final checklist to catch remaining direct field access.

## Phase 3 — Runtime robustness and sensitive output handling

### Task 3.1: Add TUI worker cancellation/join robustness
- What: Track the worker `JoinHandle`, introduce a cancellation flag/channel checked before/after provider run boundaries where possible, and join completed workers on run finish/exit.
- References: `src/tui/mod.rs`, `src/tui/events.rs` only if sink needs cancellation awareness.
- Acceptance criteria:
  - `active_run` is cleared even if final event send fails or worker exits with error.
  - Exiting TUI does not knowingly leak an unjoined completed worker.
  - Submitting while active remains rejected; submitting after `RunFinished` is accepted.
- Guardrails:
  - Keep synchronous provider execution; no async rewrite.
  - Do not attempt forceful thread cancellation; use cooperative cancellation and join-on-exit semantics.
- Verification:
  - Add/run exact targeted tests: `cargo test tui::tests::submit_decision_rejects_while_run_active`, `cargo test tui::tests::submit_decision_accepts_after_run_finished`, and `cargo test tui::tests::worker_handle_is_joined_after_run_finished`.

### Task 3.2: Redact sensitive output without breaking session/resume semantics
- What: Centralize redaction for secrets in tool call args/results, display output, diagnostics, and session persistence boundaries while preserving enough structured event data for session resume and recent-context reconstruction.
- References: `src/output.rs`, `src/tool_display.rs`, `src/agent.rs`, `src/sessions/mod.rs` if redaction occurs at append boundary.
- Acceptance criteria:
  - Tool display blocks and summaries do not expose API keys, bearer tokens, JWT-like values, passwords, or known secret field values.
  - Session events for tool calls/results and diagnostics are redacted before persistence, but event type, timestamp, session id, cwd, tool name, success flag, exit code, timeout/truncation flags, paths, counts, and non-sensitive text needed for resume remain intact.
  - Redaction is applied at clear boundaries: presentation (`output`/`tool_display`) and persistence (`agent` or `sessions` append path). Do not mutate in-memory provider/tool data before it has been used for control flow unless that data is specifically being persisted or displayed.
  - Resume/session reads tolerate redacted historical events and do not require original secret values to continue.
- Guardrails:
  - Do not remove useful non-sensitive command/output diagnostics.
  - Do not claim bash sandboxing; this is redaction/display/persistence hardening only.
  - Do not redact structural identifiers such as session ids, tool call ids, paths, or event names unless they match a supported secret pattern.
- Verification:
  - Add/run exact targeted tests: `cargo test tool_display::tests::tool_display_redacts_secret_values`, `cargo test output::tests::activity_renderer_redacts_secret_values`, `cargo test agent::tests::session_persistence_redacts_tool_call_secrets`, and `cargo test sessions::tests::redacted_session_events_remain_readable_for_resume`.

## Phase 4 — Skills and search fallback quality

### Task 4.1: Improve skill traversal diagnostics additively
- What: Report unreadable traversal entries and invalid skill path shapes instead of silently filtering walker errors. Diagnostics must be additive/non-fatal: valid skills are still discovered and returned when other entries fail.
- References: `src/skills/mod.rs`, `tests/foundation.rs` skill tests or module-local tests.
- Acceptance criteria:
  - Discovery still returns valid skills when some entries are bad.
  - Diagnostics include path and reason for walker/read/frontmatter/path-shape failures.
  - WalkDir errors are captured as diagnostics instead of being dropped by `filter_map(Result::ok)`.
  - Collision priority remains repo > mc > legacy.
  - Discovery does not become all-or-nothing because of one malformed or unreadable skill.
- Guardrails:
  - Do not make one malformed skill abort all discovery.
  - Do not follow symlink escapes unless current behavior already does.
  - Do not change existing skill priority or markdown parsing semantics except for diagnostic reporting.
- Verification:
  - Add/run exact targeted tests: `cargo test skills::tests::discover_skills_reports_walkdir_errors_non_fatally`, `cargo test skills::tests::discover_skills_reports_invalid_frontmatter_non_fatally`, and `cargo test foundation::skill_priority_prefers_repo_over_mc_and_legacy` (or the existing foundation skill-priority test name if different).

### Task 4.2: Reduce `ffgrep` fallback memory use mandatorily
- What: Stream fallback search line-by-line instead of reading each file and collecting all files/lines first, while preserving context output and limits. This is mandatory, not optional/deferred.
- References: `src/tools/mod.rs` (`ffgrep_fallback`), existing ffgrep tests.
- Acceptance criteria:
  - Fallback does not read entire candidate files into memory just to search; it processes each text file incrementally with bounded context buffering.
  - Fallback does not collect all matching files or all matching lines before enforcing `limit`; it stops walking/searching once `limit` is reached.
  - Context output matches existing expectations for representative files.
  - Binary/unreadable files are skipped safely as today.
  - Ripgrep fast path behavior remains unchanged.
- Guardrails:
  - Keep ripgrep fast path unchanged except tests if needed.
  - Do not remove existing cwd confinement, hidden/ignored behavior, or output limit semantics.
  - Do not defer this item as a micro-optimization; resolve it in implementation.
- Verification:
  - Add/run exact targeted tests: `cargo test tools::tests::ffgrep_fallback_stops_at_limit_without_scanning_all_matches`, `cargo test tools::tests::ffgrep_fallback_preserves_context_output`, and `cargo test tools::tests::ffgrep_fallback_skips_binary_and_unreadable_files`.

## Implementation Order
1. Provider tests and fixes: connect/read-idle timeouts without short total SSE timeout, SSE parse/finish errors, auth diagnostics.
2. Persistence/path safety: durable atomic write helper with cleanup, config/auth/context/tool adoption, cache key validation, private session fields including subagent call sites.
3. Runtime/output hardening: TUI worker lifecycle, redaction at display/persistence boundaries while preserving session/resume semantics.
4. Quality cleanup: additive/non-fatal skill diagnostics, mandatory ffgrep fallback streaming memory reduction.

## Final Verification Checklist
Run after all phases and after re-reading modified files:
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```
Also run the exact targeted tests listed under each task immediately after that task is implemented. If an existing test name differs from a proposed name, either rename/add the test to match this plan or document the exact equivalent in the implementation summary.

## Key Assumptions
- Inferred: Test names listed here are required implementation targets; new module-local tests may be added to satisfy them.
- Inferred: Atomic write durability can be implemented with standard library primitives; any platform-specific parent-directory sync limitation should be handled with narrow `cfg` behavior and documented in code/tests.
- Inferred: Read-idle timeout support can be represented via `reqwest::blocking::ClientBuilder::read_timeout` or equivalent without imposing a short total streaming timeout.

## Risks / Unknowns
- Unknown: Existing audit details beyond caller summary; implementation should preserve any already-hardened behavior found in adjacent tests.
- Inferred: Atomic write failure injection may need a small helper seam to test without platform-specific filesystem tricks.
- Inferred: Cooperative TUI cancellation can prevent stale state and join completed workers, but cannot safely interrupt a blocking provider request without transport-level timeout support from Phase 1.
- Inferred: Some exact foundation test names may need alignment with current integration-test names; do not weaken coverage when aligning names.
