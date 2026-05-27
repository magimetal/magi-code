# Issue 27 Session Recovery Implementation Plan

## Objective

Recover actionable session context after provider request/response body errors without changing normal full structured replay semantics. When a historical turn was skipped because provider activity failed before assistant completion, synthesize one bounded, redacted recovery summary from persisted JSONL evidence so `resume` / `--continue` can see last objective, useful tool/subagent results, verification, diagnostics, and next action.

## Evidence Snapshot

- **Observed:** GitHub issue #27 is open bug: after provider body error, continue lost actionable state although JSONL contained subagent PASS, verification, and next action.
- **Observed:** `src/context/mod.rs::finalize_active_turn` skips failed historical provider-activity turns and records only `skipped_failed_historical_turn`; tool/subagent outputs inside skipped turn are not provider-visible.
- **Observed:** `src/context/mod.rs::diagnostic_is_provider_failure` detects stream failure strings (`response.failed`, `response.incomplete`) but not explicit request/response body-error wording from issue #27.
- **Observed:** `src/agent.rs::build_initial_conversation` prepends replay items before current user prompt and discards `legacy_lossy_events`; fix can stay inside replay construction if recovery is represented as provider-visible replay item.
- **Observed:** `src/sessions/mod.rs` already redacts persisted session payloads and tolerant readers avoid leaking malformed-line contents in diagnostics.
- **Authority:** PRD-0041 and ADR-0023 require full structured replay, no silent truncation, local-only diagnostics excluded, and explicit best-effort handling for lossy/legacy replay.

## Scope

### In

- Focused `src/context/mod.rs` replay-builder change.
- Tests for failed provider/body turn recovery, malformed/tolerant replay, redaction, and unchanged normal replay.
- Diagnostic matching for request/response body errors recorded as `diagnostic` events.

### Out

- New PRD/ADR; this restores PRD-0041 / ADR-0023 behavior.
- Session persistence schema changes.
- Provider transport redesign.
- New dependencies.
- User docs unless implementation exposes new CLI flags or durable user-facing contract beyond bugfix behavior.

## Implementation Tasks

### 1. Add regression tests before fix

- **What:** Add failing tests in `src/context/mod.rs` that reproduce issue #27 with persisted JSONL evidence: prior objective, tool/subagent result containing PASS and verification, provider body diagnostic, then latest continue prompt.
- **References:** `src/context/mod.rs` tests near existing failed-turn replay tests; GitHub issue #27 acceptance criteria.
- **Acceptance criteria:**
  - Test fixture with `user_input` + `tool_call` + `tool_result` for `parallel_subagents`/subagent output + `diagnostic` containing request/response body error + later `user_input` produces replay material containing latest objective, PASS verdict, verification summary, next action, and current continue prompt.
  - Existing current behavior fails this test because skipped failed turn drops subagent/tool output.
  - Add separate tests proving malformed/truncated JSONL still recovers valid events via tolerant reader and reports sanitized `SessionReadDiagnostic` without raw malformed content.
- **Guardrails:**
  - Do not assert exact full prose if not needed; assert key actionable markers and absence of secret markers.
  - Do not add brittle wall-clock/session-id assumptions.
- **Verification:**
  - `cargo test context::tests::conversation_replay_recovers_failed_provider_body_turn_as_summary`
  - `cargo test context::tests::conversation_replay_recovery_summary_tolerates_malformed_jsonl`

### 2. Build bounded failed-turn recovery summary

- **What:** In `src/context/mod.rs`, when `finalize_active_turn` sees an uncommitted historical turn with provider activity plus provider/body failure evidence, append one provider-visible recovery message instead of dropping all actionable content.
- **References:** `ConversationReplayBuilder`, `ReplayTurn`, `finalize_active_turn`, `push_tool_result_item`, `pending_user_only_items`, `compact_historical_tool_output`.
- **Acceptance criteria:**
  - Failed historical turn remains marked lossy/non-exact with wording like `Session recovery summary for failed historical turn; not exact structured replay`.
  - Recovery summary includes bounded sections for user objective(s), tool/subagent results (`tool_name`, `success`, selected output), and sanitized diagnostic category/snippet.
  - Summary is inserted at failed turn position before later user prompts so chronological continuity remains understandable.
  - Summary has hard char caps: total cap plus per-tool/per-diagnostic caps; oversized outputs are compacted or metadata-only, never replayed raw.
  - `replay_diagnostics` records recovery creation with original char count and summary char count.
- **Guardrails:**
  - Do not replay failed turn as exact `ResponseItem`/`ToolResult` pair; provider may reject orphaned/incomplete tool state.
  - Do not include raw encrypted provider payloads, bearer/API/OAuth tokens, auth codes, account ids, or credential-like JSON fields.
  - Do not change committed/successful turn behavior.
- **Verification:**
  - `cargo test context::tests::conversation_replay_recovers_failed_provider_body_turn_as_summary`
  - `cargo test context::tests::conversation_replay_recovery_summary_redacts_secrets`
  - `cargo test context::tests::conversation_replay_preserves_successful_large_completed_tool_turn`

### 3. Expand provider/body failure detection safely

- **What:** Extend `diagnostic_is_provider_failure` to recognize body/transport diagnostics from issue #27 while keeping diagnostics local-only unless summarized through failed-turn recovery.
- **References:** `src/context/mod.rs::diagnostic_is_provider_failure`; diagnostic producers in `src/cli/diagnostics.rs`, `src/agent_runner.rs`, `src/shell.rs`, `src/tui/mod.rs`; provider transport body handling in `src/providers/transport.rs`.
- **Acceptance criteria:**
  - Detection covers `request or response body error`, `request body`, `response body`, `failed to read provider error body`, and existing stream failure strings.
  - Test proves body-error diagnostic triggers recovery summary.
  - Test proves unrelated shell/TUI command diagnostics still do not become provider-visible recovery context.
- **Guardrails:**
  - Avoid broad matching that treats every local error as provider failure.
  - Keep raw diagnostic event excluded from normal replay; only sanitized category/snippet may appear in recovery summary.
- **Verification:**
  - `cargo test context::tests::conversation_replay_detects_provider_body_diagnostics`
  - `cargo test context::tests::conversation_replay_uses_local_diagnostic_as_skip_evidence_without_replaying_it`

### 4. Preserve normal replay, compaction, and cache material behavior

- **What:** Ensure recovery summary only appears for failed/uncommitted provider-activity turns. Completed turns, user-only turns, compaction boundaries, local-only event filtering, and cache determinism remain unchanged.
- **References:** `src/context/mod.rs` tests for full replay, compaction, local-only filtering, cache material.
- **Acceptance criteria:**
  - Completed tool turns still replay as structured provider items, not summaries.
  - EOF uncommitted non-failure behavior stays as designed: keep pending user-only item when applicable, drop partial tool state.
  - Compaction summary remains hard boundary; recovery summary only considers events after latest valid compaction.
  - Cache material remains deterministic because summary text is deterministic from persisted ordered events.
- **Guardrails:**
  - Do not use timestamps/current time/randomness in summary text.
  - Do not modify `ProviderRequest` or provider serializers unless tests prove impossible with replay-only approach.
- **Verification:**
  - `cargo test context::tests::conversation_replay_uses_latest_valid_compaction_as_hard_boundary`
  - `cargo test context::tests::context_cache_material_has_stable_prefix_when_history_appends`
  - `cargo test context::tests::full_conversation_replay_reads_all_provider_visible_events_in_order`

### 5. Run focused then full Rust verification

- **What:** After implementation, run targeted replay tests first, then standard project checks.
- **References:** `Cargo.toml`, `src/context/mod.rs`, `src/sessions/mod.rs`.
- **Acceptance criteria:**
  - All new regression tests pass.
  - Existing replay/session tests pass.
  - Full workspace checks pass without clippy warnings.
- **Guardrails:**
  - Do not suppress lints with `#[allow]` unless narrowly justified by existing local pattern.
  - Do not leave unused helpers/imports/exports.
- **Verification:**
  - `cargo fmt --check`
  - `cargo test context::tests::conversation_replay_recovers_failed_provider_body_turn_as_summary`
  - `cargo test context::tests::conversation_replay_recovery_summary_tolerates_malformed_jsonl`
  - `cargo test context::tests::conversation_replay_recovery_summary_redacts_secrets`
  - `cargo test context::tests::conversation_replay_detects_provider_body_diagnostics`
  - `cargo test context::tests::conversation_replay`
  - `cargo test sessions::tests::tolerant_read_reports_malformed_lines_without_payload_leak`
  - `cargo test`
  - `cargo clippy -- -D warnings`

## First Shippable Slice

Implement recovery summary only for skipped failed historical turns in `src/context/mod.rs`, with tests proving issue #27 markers survive replay and secrets do not. Defer any CLI/TUI diagnostic surfacing unless replay-only fix proves insufficient.

## Risks / Unknowns

- **Observed:** Exact local incident JSONL is not committed as fixture. Tests must synthesize representative event shapes.
- **Inferred:** Subagent results arrive as tool results; recovery must treat tool outputs generically enough to preserve subagent PASS/verification text.
- **Unknown:** Exact provider body-error string may vary by transport. Detection should cover observed issue wording and nearby provider-body diagnostics without becoming generic error replay.
