# Mission Control Compaction Summary + Activity Plan

## Objective

Show generated compaction summary text in Mission Control transcript completion card, and add Activity Tree lifecycle nodes for compaction start/finish.

## Documentation Decisions

- PRD: skipped. Existing `/compact` feature behavior; request is TUI visibility polish, not new product surface.
- ADR: skipped. Uses existing transcript and ActivityEvent pipeline; no architecture or persistence decision.
- RFC: skipped. Single obvious path: emit existing `ActivityEvent` from compaction worker and render existing `CompactionResult.summary` in existing transcript row.

## Observed Source References

- TUI start path: `src/tui/controller/app/compaction.rs::start_compaction` records `compact: started`, spawns blocking worker, and owns `Sender<TuiEvent>`.
- TUI finish path: `src/tui/controller/drain.rs::apply_control_event_to_state` handles `TuiEvent::CompactionFinished` and calls `record_compaction_complete_transcript()` without summary.
- Alternate finish reducer: `src/tui/worker.rs::apply_worker_final_event` handles `WorkerFinalEvent::CompactionFinished` status only.
- Transcript helpers: `src/tui/state/output_events.rs::{record_compaction_started_transcript,record_compaction_complete_transcript}`.
- Activity model: `src/output.rs::{ActivityKind,ActivityEvent,ActivityMetadata,ActivityStatus}`.
- Activity render/mapping arms: `src/tui/activity.rs`, `src/tui/state/activity_state.rs`, `src/tui/render/activity.rs`, `src/tui/theme.rs`, `src/tui/sessions/history.rs`.
- Regression tests: `src/tui/tests.rs` compaction tests around lines 2125-2198.

## Assumptions

- Summary source is `crate::compaction::CompactionResult.summary`.
- Transcript should show redacted/sanitized summary text, not raw provider body.
- Activity Tree needs one top-level compaction node with started/running state and finished success/failed/canceled state; no nested children needed.
- Empty-summary result remains a completed compaction attempt but no checkpoint; transcript may keep completion card with no summary or explicit empty-summary note.
- Shell output change is optional unless implementation chooses shared formatting; user requested Mission Control TUI.

## Phase 1 — Transcript Summary Card

### Task 1.1 — Pass successful summary into completion transcript helper
- **What:** Change `MissionControlState::record_compaction_complete_transcript()` to accept optional summary text, then update `src/tui/controller/drain.rs` successful `Ok(Some(result_value))` path to pass `result_value.summary`.
- **Where:** `src/tui/state/output_events.rs`, `src/tui/controller/drain.rs`.
- **Why:** Completion transcript card currently says only `compact: complete`; user cannot see generated summary after compaction finishes.
- **Acceptance criteria:** Successful compaction transcript includes `compact: complete` plus visible summary text from `CompactionResult.summary`.
- **Guardrails:** Redact sensitive text with existing `crate::output::redact_sensitive_text` and sanitize preview/line handling with existing transcript helpers. Do not store extra TUI-only state in JSONL sessions. Do not change compaction persistence semantics.
- **Verification:** Update `compaction_finished_event_sets_success_status_with_complete_transcript` to assert summary appears in transcript and status remains success message.

### Task 1.2 — Preserve empty/error transcript behavior
- **What:** Decide and encode empty-summary rendering: either keep `compact: complete` for `Ok(None)` or render explicit `compact: complete` with `empty summary` detail; keep error path without completion card.
- **Where:** `src/tui/controller/drain.rs`, `src/tui/state/output_events.rs`, `src/tui/tests.rs`.
- **Why:** Existing tests expect empty summary still records completion and errors do not create compact rows.
- **Acceptance criteria:** `Ok(None)` still records a completion transcript row; `Err(_)` records error transcript only; no duplicate completion rows.
- **Guardrails:** Do not show stale prior summary on `Ok(None)`. Do not add completion card on provider/network/config errors.
- **Verification:** Update `compaction_finished_event_empty_summary_still_records_complete_transcript` and keep `compaction_finished_error_does_not_record_complete_transcript` passing.

### Task 1.3 — Mirror transcript behavior in direct worker-final reducer
- **What:** Update `src/tui/worker.rs::apply_worker_final_event` compaction finish branch to record same completion transcript for successful/empty cases if this reducer path is used directly by tests or lifecycle code.
- **Where:** `src/tui/worker.rs`.
- **Why:** `drain.rs` and worker-final reducer currently diverge; direct reducer success updates status but not transcript.
- **Acceptance criteria:** Both compaction final handling paths produce same transcript/status behavior for success, empty, and error.
- **Guardrails:** Avoid double transcript rows when `RunFinished` wraps final event through `drain.rs`; only update reducer local path, do not call both paths for same event.
- **Verification:** Add or update focused worker reducer test if existing coverage does not touch `apply_worker_final_event` compaction branch.

## Phase 2 — ActivityKind::Compaction

### Task 2.1 — Add compaction activity kind and exhaustive mappings
- **What:** Add `ActivityKind::Compaction` and update every exhaustive match/render arm.
- **Where:** `src/output.rs`, `src/tui/activity.rs::activity_kind_label`, `src/tui/state/activity_state.rs::activity_kind_text`, `src/tui/render/activity.rs` icon match, `src/tui/theme.rs` color match, `src/tui/sessions/history.rs` replay handling, related tests.
- **Why:** Activity Tree needs a distinct node type for compaction lifecycle, not a diagnostic/tool masquerade.
- **Acceptance criteria:** Code compiles with new variant; Activity Tree label reads `Compaction` or style-consistent lowercase equivalent; icon/color are stable and non-error by default.
- **Guardrails:** Do not reuse `Tool` because compaction is not a tool call. Do not change existing activity ids, tree attachment rules, or session replay behavior for existing variants.
- **Verification:** `cargo check` catches all missing match arms; add/update activity label/text/icon tests if present.

### Task 2.2 — Pick deterministic per-run compaction activity id and metadata
- **What:** Generate one compaction activity id before worker spawn and move/clone it into all Started/FinalPreview/Finished emissions for that run; id format must include session id plus per-run uniqueness, e.g. `compaction:<session_id>:<monotonic_seq_or_timestamp>`.
- **Where:** `src/tui/controller/app/compaction.rs` primarily; maybe `src/tui/activity.rs` only if helper belongs with activity formatting.
- **Why:** Started and Finished events must target same node so Activity Tree changes from running to success/failure, while repeated `/compact` runs in same session must not overwrite earlier compaction nodes.
- **Acceptance criteria:** One compaction run creates one top-level Activity Tree node; finish updates same node status and metadata; two compactions in same session create two separate nodes.
- **Guardrails:** Do not use `compaction:<session_id>` as sole id because repeated compactions collide. Activity id only needs uniqueness within TUI run; do not persist new id format as session contract. Do not include summary text as metadata field if it is long; use final preview for summary.
- **Verification:** Unit test sends matching Started/Finished events and asserts one node status changes to success/failed; add repeated-run test where two compactions for same session produce two nodes and each finish updates its matching node without creating duplicate finish nodes.

## Phase 3 — Emit Compaction Lifecycle Events

### Task 3.1 — Emit started event before compact_session call
- **What:** In `start_compaction()` worker thread, send `TuiEvent::Activity(ActivityEvent::Started { kind: ActivityKind::Compaction, status: ActivityStatus::Running, ... })` before invoking `crate::compaction::compact_session()`.
- **Where:** `src/tui/controller/app/compaction.rs` worker closure.
- **Why:** Activity Tree should show compaction started while blocking provider request runs.
- **Acceptance criteria:** Starting `/compact` adds running compaction node to Activity Tree without waiting for provider completion.
- **Guardrails:** Keep runtime blocking/synchronous. Use existing `send_critical`/sender pattern; failed activity send must not abort compaction. Do not spawn extra threads or channels.
- **Verification:** TUI test around `start_compaction` or reducer-level test asserts started activity event creates running compaction node.

### Task 3.2 — Emit final preview and finished success event after successful result
- **What:** After `compact_session()` returns `Ok(Some(result))`, send `ActivityEvent::FinalPreview` containing redacted summary, then `ActivityEvent::Finished` with `ActivityStatus::Success` and metadata including provider/model/session.
- **Where:** `src/tui/controller/app/compaction.rs`; Activity state already handles `FinalPreview`/`Finished`.
- **Why:** Activity details should show summary result and lifecycle should end as success.
- **Acceptance criteria:** Activity node status becomes success; selected activity detail shows compaction summary preview.
- **Guardrails:** Redact sensitive text before preview. Do not put full unbounded summary in metadata; rely on existing preview truncation path. Preserve existing `WorkerFinalEvent::CompactionFinished` status/transcript event.
- **Verification:** Reducer test applies Started + FinalPreview + Finished and asserts selected activity text includes summary and node status success.

### Task 3.3 — Emit finished failure/canceled event for no summary and errors
- **What:** For `Ok(None)`, emit `Finished` with `ActivityStatus::Failed` or `Canceled` only if implementation can distinguish cancellation; for `Err(error)`, emit `FinalPreview` with redacted error and `Finished` with `ActivityStatus::Failed`.
- **Where:** `src/tui/controller/app/compaction.rs` worker closure.
- **Why:** Activity Tree should not leave compaction node running when compaction returns no checkpoint or fails.
- **Acceptance criteria:** Empty summary and error paths end node with non-running status and visible diagnostic preview.
- **Guardrails:** Do not duplicate error transcript behavior; Activity preview is separate from transcript error card. Do not mark provider/config errors as success.
- **Verification:** Add test for error lifecycle events: started node becomes failed and preview contains sanitized error.

## Phase 4 — Tests and Dead Code Check

### Task 4.1 — Update existing compaction transcript tests
- **What:** Update assertions in `src/tui/tests.rs` for successful summary row, empty-summary row, error no-complete behavior, and started transcript behavior if helper signature changes.
- **Where:** `src/tui/tests.rs` around current compaction tests.
- **Why:** Tests currently lock old hardcoded `compact: complete` behavior.
- **Acceptance criteria:** Tests assert new user-visible summary behavior and preserve old error/started semantics.
- **Guardrails:** Keep tests focused; no snapshots or broad TUI rendering fixtures.
- **Verification:** `cargo test --quiet tui::tests::compaction` if filter works, otherwise exact test names.

### Task 4.2 — Add Activity Tree lifecycle tests
- **What:** Add focused tests for `ActivityKind::Compaction` lifecycle: Started creates node, FinalPreview stores summary, Finished updates status, history replay handles variant.
- **Where:** Existing TUI activity/state/session-history test modules; likely `src/tui/tests.rs` or module-local tests near activity state.
- **Why:** New enum variant and event emission need coverage against future exhaustive-match or replay regressions.
- **Acceptance criteria:** Tests fail if compaction activity is missing label/icon/text/replay support or if finish creates duplicate node.
- **Guardrails:** Avoid visual pixel tests. Do not require real provider or real compaction request.
- **Verification:** Run focused TUI activity/session history tests.

### Task 4.3 — Remove related dead code and run focused checks
- **What:** Remove obsolete no-arg helper calls/imports created by signature change; ensure no unused imports from new activity emissions.
- **Where:** Files touched in phases 1-3.
- **Why:** Project rule requires removing unused imports/exports before completion.
- **Acceptance criteria:** No unused imports, dead helper overloads, or stale assertions remain.
- **Guardrails:** Do not delete unrelated compaction/session code. Verify file references before removing any file; no file removal expected.
- **Verification:** `cargo fmt --check`; `cargo check`; `cargo test --quiet compaction_finished_event_sets_success_status_with_complete_transcript`; focused activity tests; final `cargo test --quiet` if time/output budget permits.

## Final Verification Matrix

- `cargo fmt --check`
- `cargo check`
- `cargo test --quiet compaction_finished_event_sets_success_status_with_complete_transcript`
- `cargo test --quiet compaction_finished_event_empty_summary_still_records_complete_transcript`
- `cargo test --quiet compaction_finished_error_does_not_record_complete_transcript`
- Focused Activity Tree tests added in Phase 4.2
- `cargo test --quiet` before merge when feasible; project note says quiet avoids bounded-output broken pipe.

## Risks / Unknowns

- Unknown: exact session-history serialization shape for `ActivityKind`; implementation must inspect `src/tui/sessions/history.rs` before editing.
- Risk: summary may be multi-line or long. Use existing transcript sanitization/redaction and activity preview truncation rather than custom wrapping.
- Risk: duplicate finish handling between `drain.rs` and `worker.rs`. Keep event flow single-source for runtime path; direct reducer parity only for tests/local application.
- Risk: choosing status for `Ok(None)`. Treat as failed/no-checkpoint unless existing UX strongly prefers success; status text already says no checkpoint was written.
