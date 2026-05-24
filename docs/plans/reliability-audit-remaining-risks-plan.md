# Reliability Audit Remaining Risks Implementation Plan

## Objective
Fix reliability audit findings except the two user-excluded top risks. Keep Rust blocking/synchronous runtime, provider/tool safety boundaries, and credential separation intact.

## Explicit Exclusions
Do not implement or modify these risks in this plan:
1. Agent tool-continuation cap: no changes to `src/agent.rs` continuation-loop limit/removal behavior.
2. Subagent timeout/output cap: no changes to `src/subagents/` task timeout, task output caps, nesting, concurrency, or limits.

## Scope Evidence
- Observed: `src/providers/stream.rs` splits SSE events only on `"\n\n"`; CRLF-delimited events can remain buffered until EOF.
- Observed: `src/providers/transport.rs` reads non-2xx provider bodies through `response.text()`, which is unbounded.
- Observed: `src/login.rs` accepts OAuth callback `TcpStream` then calls `read()` without a per-connection read timeout.
- Observed: `src/sessions/mod.rs` appends JSONL through `writeln!` without explicit flush/sync; `try_record_session_event` drops persistence errors silently; strict JSONL replay fails on the first malformed line.
- Observed: `src/tui/mod.rs` uses bounded critical sends and separate completion events; worker state can be cleared by handle polling, but missed final status needs deterministic reconciliation.
- Observed: `src/tui/activity.rs` appends activity previews without a byte/line cap.
- Observed: `src/tools/process.rs` marks output truncated when `bytes.len() >= max_bytes`, so exact-limit output can be falsely reported as truncated.
- Observed: `src/skills/mod.rs` reads discovered `SKILL.md` files with unbounded `fs::read_to_string`.
- Observed: `src/rendering/markup.rs` and `src/tui/render_transcript.rs` render Markdown deterministically; TUI has a transcript cache, but active streaming assistant text invalidates full transcript rendering on every delta.

## Phase 1 — Provider, auth, and OAuth reliability

### Task 1.1: Fix SSE CRLF framing and preserve early parser errors
- What: Make `StreamParser` handle `\r\n\r\n`, mixed line endings, and chunk boundaries without delaying valid CRLF events until EOF. Keep existing malformed JSON and incomplete-buffer errors observable.
- References: `src/providers/stream.rs`, `src/providers/openai.rs` (`stream_with_transport` / `stream_attempt`).
- Acceptance criteria:
  - CRLF-delimited `data:` events parse as soon as delimiter arrives.
  - Mixed `\n\n` and `\r\n\r\n` streams parse in order.
  - Malformed JSON still returns an error before `finish()`.
  - `[DONE]` still emits exactly one `ProviderEvent::Done`.
  - Diagnostics remain redacted/truncated through `diagnostic_snippet`.
- Guardrails:
  - Do not log raw provider payloads, headers, tokens, account ids, or request bodies.
  - Do not break multi-line `data:` joining.
  - Do not change tool execution or agent continuation semantics.
- Verification:
  - `cargo test providers::stream::tests::stream_parser_accepts_crlf_framed_events`
  - `cargo test providers::stream::tests::stream_parser_accepts_mixed_line_endings`
  - `cargo test providers::stream::tests::stream_parser_reports_malformed_json`
  - `cargo test providers::stream::tests::stream_parser_accepts_done_event`
  - `cargo test providers::openai::tests::stream_with_transport_returns_stream_parser_errors`

### Task 1.2: Bound non-2xx provider response body reads
- What: Replace unbounded failed-body reads with a bounded redacted read helper for streaming requests and model-catalog requests.
- References: `src/providers/transport.rs`, `src/providers/openai.rs` (`fetch_model_catalog_response_text`), `src/providers/error.rs` if error classification needs no schema change.
- Acceptance criteria:
  - Non-success streaming response body read is capped by a named byte constant.
  - Non-success model-catalog response body read is also capped or omitted with status-only diagnostic.
  - Error text includes status and sanitized endpoint, never query/userinfo/fragment.
  - Truncated body diagnostics include a short truncation marker.
  - Redaction coverage for API keys, bearer tokens, JWT-like values, OAuth fields, and account ids remains passing.
- Guardrails:
  - Do not weaken `sanitize_provider_error_url`.
  - Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
  - Do not add async runtime or unbounded buffering.
- Verification:
  - `cargo test providers::transport::tests::non_success_body_read_is_bounded_and_redacted`
  - `cargo test providers::transport::tests::provider_error_url_redacts_userinfo_query_and_fragment`
  - `cargo test providers::transport::tests::redact_response_body_removes_failed_response_secrets`
  - `cargo test providers::openai::tests::model_catalog_failure_body_is_bounded`

### Task 1.3: Add OAuth callback per-connection read timeout
- What: Set read and write timeouts on accepted OAuth callback streams before reading/writing HTTP response.
- References: `src/login.rs` (`capture_loopback_or_manual_code`, `handle_callback_stream`).
- Acceptance criteria:
  - A connected but silent callback client cannot block login for the whole 5-minute outer login window.
  - Timeout error is user-actionable and secret-free.
  - Manual fallback path remains usable when loopback bind fails or user pastes redirect/code.
  - Successful callback parsing and browser response behavior remain unchanged.
- Guardrails:
  - Do not shorten `LOGIN_WAIT_TIMEOUT`.
  - Do not expose authorization codes or state values in errors.
  - Do not remove manual fallback.
- Verification:
  - `cargo test login::tests::callback_stream_read_timeout_is_bounded`
  - `cargo test login::tests::callback_parser_validates_state_and_redacts_failures`
  - `cargo test login::tests::manual_fallback_parses_redirect_url_and_validates_state`

### Task 1.4: Make auth status accuracy explicit
- What: Split provider auth status display from auth-read failures so corrupt/unsafe `auth.json` is not misreported as normal `needs re-login`.
- References: `src/login.rs`, `src/config/auth.rs`, TUI login/logout picker call sites in `src/tui/mod.rs` if display rows need error text.
- Acceptance criteria:
  - Missing provider remains `missing`.
  - Incomplete OAuth record remains `needs re-login`.
  - Corrupt JSON, unsafe permissions, symlink rejection, or read failure displays/report a distinct auth store error.
  - Login/logout picker status is secret-free.
  - CLI `/login` provider list reports custom provider env-var readiness accurately.
- Guardrails:
  - Do not relax auth file owner-only/symlink checks.
  - Do not include access/refresh tokens or account ids in status text.
- Verification:
  - `cargo test login::tests::provider_status_reports_auth_store_errors_distinctly`
  - `cargo test login::tests::provider_status_missing_and_needs_relogin_remain_distinct`
  - `cargo test login::tests::logout_provider_status_propagates_auth_read_errors`

### Task 1.5: Harden custom provider settings validation
- What: Validate all persisted custom provider records at load time: provider id keys, label bounds, normalized base URL, optional env var name, and secret-looking env var mistakes.
- References: `src/config/custom_provider_config.rs`, `src/config/settings.rs`, `src/config/mod.rs`, `src/login.rs` custom provider setup.
- Acceptance criteria:
  - Settings with invalid custom provider ids fail load with provider id context.
  - Settings with endpoint URLs, non-loopback HTTP, query/fragment/userinfo, or missing `/v1` fail load.
  - Settings with invalid or secret-looking `api_key_env_var` fail load.
  - Valid no-auth custom providers still load and omit Authorization headers.
  - Unknown top-level settings fields remain preserved during settings updates.
- Guardrails:
  - Do not store secret values in settings.
  - Do not add fallback from custom providers to global OpenAI/Codex credentials.
- Verification:
  - `cargo test config::tests::custom_provider_settings_reject_invalid_ids`
  - `cargo test config::tests::custom_provider_settings_reject_secret_like_env_var`
  - `cargo test config::tests::custom_provider_settings_reject_endpoint_urls`
  - `cargo test providers::openai::tests::custom_no_auth_requests_omit_authorization_headers`
  - `cargo test providers::openai::tests::custom_env_backed_requests_include_bearer_header`

## Phase 2 — Session persistence durability and replay tolerance

### Task 2.1: Make session append durable enough for JSONL recovery
- What: After serializing one JSONL event, write bytes, flush, and `sync_data`/`sync_all` the session file. Keep append-only format.
- References: `src/sessions/mod.rs`, `src/persistence.rs` only if sharing small sync helper is useful.
- Acceptance criteria:
  - Successful `Session::append` does not return before bytes are flushed and file data sync is attempted.
  - Event payload redaction still occurs before persistence.
  - Append preserves existing events and JSONL line format.
  - Sync failures return contextual errors on strict `record_session_event` paths.
  - Tests cover flush/sync path through a small injectable writer or platform-stable seam.
- Guardrails:
  - Do not rewrite sessions into non-JSONL format.
  - Do not serialize TUI display state into sessions.
  - Do not make provider/tool runs abort on best-effort telemetry append failure.
- Verification:
  - `cargo test sessions::tests::session_append_flushes_and_syncs_event_line`
  - `cargo test sessions::tests::session_jsonl_append_and_read_round_trip`
  - `cargo test sessions::tests::redacted_session_events_remain_readable_for_resume`

### Task 2.2: Add tolerant replay/read path for damaged session tails
- What: Keep strict `read_events()` for explicit reads, but add tolerant replay/recent helpers that skip malformed trailing or isolated legacy-damaged lines and return diagnostics.
- References: `src/sessions/mod.rs`, `src/context/mod.rs` (`build_conversation_replay`, `recent_events_context`), session listing helpers.
- Acceptance criteria:
  - Strict `read_events()` still errors on malformed JSONL.
  - Conversation replay and recent context tolerate malformed lines by preserving valid events before/after where safe.
  - Tolerant path records diagnostic line numbers and does not expose secret payload fragments.
  - Truncated final line after crash does not prevent resume of prior valid turns.
  - Unknown valid event types still become legacy replay notes as today.
- Guardrails:
  - Do not silently ignore corruption in user-visible strict commands.
  - Do not include raw malformed line content if it may contain secrets.
  - Do not change provider-visible replay ordering for valid events.
- Verification:
  - `cargo test sessions::tests::tolerant_read_reports_malformed_lines_without_payload_leak`
  - `cargo test context::tests::conversation_replay_tolerates_truncated_session_tail`
  - `cargo test context::tests::recent_events_context_tolerates_malformed_legacy_line`
  - `cargo test context::tests::unknown_provider_visible_legacy_event_becomes_replay_note`

### Task 2.3: Surface best-effort persistence warnings
- What: Change best-effort session append helper to return/report failures, and wire agent/TUI/CLI output paths to show one bounded warning per run instead of silently dropping persistence failures.
- References: `src/sessions/mod.rs`, `src/agent.rs`, `src/agent_runner.rs`, `src/output.rs`, `src/tui/event_delivery.rs` if warning output classification needs coverage.
- Acceptance criteria:
  - Provider/tool execution still continues when telemetry persistence fails.
  - User sees a secret-free warning that session persistence failed and future resume may be incomplete.
  - Warning is rate-limited/deduplicated per run to avoid flooding during streaming chunks.
  - Strict user-input/session lifecycle append failures still return errors.
  - TUI classifies persistence warning as critical enough to reconcile final status.
- Guardrails:
  - Do not abort in-flight provider/tool run for best-effort telemetry failure.
  - Do not include raw session payloads or secrets in warning text.
- Verification:
  - `cargo test sessions::tests::try_record_session_event_returns_append_failure`
  - `cargo test agent::tests::session_persistence_warning_is_emitted_once_per_run`
  - `cargo test tui::event_delivery::tests::tui_delivery_keeps_persistence_warning_critical`

## Phase 3 — TUI worker and display reliability

### Task 3.1: Make TUI worker shutdown and completion reconciliation deterministic
- What: Store worker outcome in shared worker state before thread exit, and let main loop reconcile outcome when channel completion events are missed or saturated. Join finished workers exactly once.
- References: `src/tui/mod.rs`, `src/tui/events.rs`, `src/tui/event_delivery.rs`, `src/tui/state.rs`.
- Acceptance criteria:
  - `active_run` clears when worker exits even if `Done`/`Error`/`RunCanceled` send fails.
  - Final state applies exactly once from either channel event or worker outcome fallback.
  - Exiting TUI requests cancellation, drains/reconciles any finished worker outcome, and joins completed workers.
  - A still-blocked worker is reported as blocking shutdown limitation; no false claim of force-cancel.
  - Submitting while worker is still shutting down remains rejected with explicit status.
- Guardrails:
  - Do not add async runtime.
  - Do not force-kill Rust threads.
  - Do not increase channel capacity as the primary fix.
- Verification:
  - `cargo test tui::tests::worker_outcome_reconciles_after_saturated_completion_channel`
  - `cargo test tui::tests::worker_handle_is_joined_after_run_finished`
  - `cargo test tui::tests::finished_worker_is_joined_without_run_finished_event`
  - `cargo test tui::tests::cancel_blocked_worker_reports_blocking_call_limitation_without_joining`
  - `cargo test tui::tests::submit_decision_accepts_after_run_finished`

### Task 3.2: Bound TUI activity preview memory growth
- What: Cap accumulated `ActivityNode.preview` by bytes/chars and line count while preserving final preview replacement semantics.
- References: `src/tui/activity.rs`, `src/tui/state/activity_state.rs`, `src/tui/render_activity.rs`, `src/output.rs` activity events.
- Acceptance criteria:
  - Streaming `ActivityEvent::Delta` cannot grow preview beyond named constants.
  - Truncation keeps UTF-8 valid and sets `preview_truncated`.
  - Activity detail shows a clear truncated marker.
  - `ActivityEvent::FinalPreview` replaces prior preview and then enforces the same cap.
  - Sanitization/redaction still runs before/while storing preview.
- Guardrails:
  - Do not drop lifecycle events (`Started`, `Finished`, `FinalPreview`).
  - Do not expose raw control sequences or secret-bearing payloads.
- Verification:
  - `cargo test tui::state::tests::activity_preview_delta_is_bounded`
  - `cargo test tui::state::tests::activity_final_preview_is_bounded_and_replaces_delta`
  - `cargo test tui::state::tests::activity_detail_reports_preview_truncation`
  - `cargo test tui::event_delivery::tests::activity_delivery_keeps_final_preview_critical`

### Task 3.3: Reduce Markdown streaming reparse cost without broad renderer rewrite
- What: Add a scoped TUI transcript render optimization: cache rendered lines per transcript entry and bound active streaming assistant rendering cost with a streaming preview threshold. Full final assistant completion must render normal Markdown.
- References: `src/tui/state.rs`, `src/tui/render_transcript.rs`, `src/rendering/markup.rs`, `src/tui/transcript.rs`.
- Acceptance criteria:
  - Unchanged transcript entries are not reparsed on each assistant delta.
  - Active assistant body above threshold uses a bounded recent-preview rendering path until `AssistantComplete` arrives.
  - Final completed assistant text renders full Markdown with existing roles/fences/diff behavior.
  - Selection/copy visual text remains based on full transcript text, not the shortened render preview.
  - Existing renderer public API stays intact.
- Guardrails:
  - Do not introduce a new Markdown engine or broad rendering architecture.
  - Do not mutate session/provider/tool state from rendering code.
  - If threshold path causes unacceptable behavior in tests, stop at per-entry cache and document remaining active-entry reparse cost in implementation summary.
- Verification:
  - `cargo test tui::state::tests::cached_transcript_lines_reuses_unchanged_entry_rendering`
  - `cargo test tui::render_transcript::tests::streaming_large_assistant_uses_bounded_preview_until_complete`
  - `cargo test rendering::markup::tests::closed_fence_still_uses_pulldown_path`
  - `cargo test rendering::markup::tests::unclosed_fence_streaming_fallback_is_stable`

## Phase 4 — Tool/process and skill discovery hardening

### Task 4.1: Fix process exact-limit truncation and expose cleanup errors
- What: Change bounded pipe reading to distinguish exact-limit EOF from over-limit output, and propagate process-tree cleanup failures into tool metadata/content.
- References: `src/tools/process.rs`, `src/tools/bash.rs`, `src/tools/args.rs`, `src/tool_display.rs` if metadata display needs update.
- Acceptance criteria:
  - Output exactly equal to stdout/stderr byte limit is not marked truncated if EOF follows.
  - Output beyond the limit is marked truncated and process cleanup still runs.
  - Unix process-group cleanup reports TERM/KILL/probe command failures in metadata without hiding primary timeout/truncation reason.
  - Tool result display includes sanitized cleanup warning when cleanup did not fully verify process exit.
  - Existing cwd preflight and timeout behavior remain intact.
- Guardrails:
  - Do not make bash output unbounded.
  - Do not weaken cwd/root preflight.
  - Do not use destructive shell cleanup beyond current process group/direct child scope.
- Verification:
  - `cargo test tools::process::tests::read_bounded_pipe_exact_limit_not_truncated`
  - `cargo test tools::process::tests::read_bounded_pipe_over_limit_sets_truncated`
  - `cargo test tools::bash::tests::bash_result_reports_cleanup_warning_on_failed_termination_probe`
  - `cargo test tools::bash::tests::cwd_scope_preflight_detects_windows_parent_directory_components`

### Task 4.2: Bound skill discovery file reads
- What: Add metadata and byte-count bounds for discovered `SKILL.md` reads. Keep diagnostics additive/non-fatal.
- References: `src/skills/mod.rs`, `src/tools/skill.rs` only if shared constants or diagnostics need alignment, `tests/foundation.rs` if skill discovery integration coverage exists.
- Acceptance criteria:
  - Discovery rejects oversized `SKILL.md` files with path-specific diagnostics instead of reading unbounded content.
  - Non-regular files and unreadable files produce diagnostics without aborting all discovery.
  - Valid skills in other roots still load.
  - Collision priority remains repo `.agents/skills` > `~/.mc/skills` > legacy `~/.agents/skills`.
  - Skill tool reference reads remain constrained to discovered skill roots and existing tool bounds.
- Guardrails:
  - Do not allow arbitrary path reads through skill names or references.
  - Do not follow symlink escapes unless existing safe path logic explicitly allows it.
  - Do not make one malformed skill abort discovery.
- Verification:
  - `cargo test skills::tests::discover_skills_rejects_oversized_skill_file_non_fatally`
  - `cargo test skills::tests::discover_skills_reports_non_regular_skill_file_non_fatally`
  - `cargo test skills::tests::skill_collision_prefers_repo_then_mc_then_legacy`
  - `cargo test tools::skill::tests::skill_reference_read_stays_within_discovered_skill_root`

## Implementation Order
1. Provider/OAuth/auth hardening: Tasks 1.1–1.5.
2. Session durability/replay/warnings: Tasks 2.1–2.3.
3. TUI shutdown/completion and display bounding: Tasks 3.1–3.3.
4. Tool/process and skill discovery bounds: Tasks 4.1–4.2.

## Final Verification Checklist
Run targeted tests immediately after each task. After all implementation and re-read of changed files, run:
```bash
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

## Implementation Handoff Notes
- Keep changes scoped to listed files and tasks.
- Add regression tests before or with each fix; for bug fixes, confirm failing behavior first when feasible.
- Preserve blocking `reqwest::blocking`/threaded runtime.
- Preserve provider credential separation; especially no API-key path into `openai-codex`.
- Preserve filesystem/tool cwd/root guards and bounded shell output.
- Do not touch `src/agent.rs` tool-continuation cap logic except persistence-warning call-site changes needed by Task 2.3; do not change continuation limits.
- Do not touch `src/subagents/` timeout/output/concurrency limits.

## Key Assumptions
- Inferred: Exact test names may be new; if an equivalent existing test is extended instead, implementation summary should name the equivalent command.
- Inferred: TUI worker reconciliation can be done with shared outcome state and existing blocking thread model, without async or channel-capacity changes.
- Unknown: Best platform-stable way to assert file sync may require a small injectable writer/seam under `#[cfg(test)]`.

## Open Risks / Unknowns
- Markdown active-entry streaming optimization may need fallback to per-entry caching only if bounded live preview creates unacceptable UX regressions.
- Session tolerant replay must balance resume resilience with corruption visibility; strict read paths should remain strict.
- Process cleanup warning tests may need Unix-only coverage for process groups and platform-neutral coverage for direct-child cleanup.
