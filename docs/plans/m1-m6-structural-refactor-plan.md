# M1-M6 Structural Refactor Plan

## Objective

Split six oversized Rust modules into focused submodules while preserving behavior and public API surface. M1-M4 and M6 are mechanical extraction. M5 introduces a local TUI action reducer seam, so it gets separate branch/gate and extra characterization tests.

## Documentation Decisions

- PRD: skipped. Refactor-only; no new user-facing behavior.
- RFC: skipped. Target architecture is prescribed by audit; no unresolved competing approach.
- ADR: skipped. M5 changes internal TUI controller organization only; runtime remains blocking/synchronous and no cross-package contract changes.

## Global Guardrails

- Preserve `pub` vs `pub(crate)` visibility exactly unless compiler requires narrower private helper placement.
- Keep runtime blocking/synchronous. No async runtime, channel, or thread model changes.
- Move code first, rename only when needed for module clarity.
- Rust file-to-directory module conversions must be atomic: `src/output.rs -> src/output/mod.rs` and `src/providers/stream.rs -> src/providers/stream/mod.rs` happen in the same edit that removes the old file path. Do not run `cargo check` with both file and directory module present.
- Keep session JSONL, provider stream, CLI output, and TUI render behavior byte/interaction compatible.
- Do not change `src/rendering/` while splitting `src/output.rs`; boundary stays separate.
- No new dependencies.
- Remove unused imports/exports after each slice.
- After each refactor, run full gate:

```sh
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

If baseline is red, stop and record exact failing command before editing.

## Sequencing

### Recommended order

1. **M1 CLI split** — low risk, validates module convention.
2. **M6 TUI render modal split** — mechanical TUI extraction before M5 reducer work.
3. **M3 output split** — renderer/redaction API boundary used by CLI, TUI, tools.
4. **M4 provider stream split** — protocol-sensitive, keep isolated.
5. **M2 sessions split** — largest mechanical move, persistence-sensitive.
6. **M5 TUI action reducer** — only architectural change; do last after render split is stable.

### Parallelization

Safe parallel batches if different implementers coordinate through separate branches:

- Batch A: M1, M6 can run in parallel.
- Batch B: M3, M4 can run in parallel after baseline.
- Batch C: M2 alone due large file and public exports.
- Batch D: M5 alone after M6; do not parallelize with other TUI controller/render work.

Merge order should follow recommended order to reduce conflict churn.

## Baseline Task

### What
Record clean baseline before extraction.

### Where
Whole crate.

### Why
Separates pre-existing failures from refactor regressions.

### Acceptance Criteria
- All four commands pass or pre-existing failures are documented before code moves.
- No production code changed.

### Verification
```sh
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

## M1 — Split `src/cli/mod.rs`

### Extraction Map

Create:
- `src/cli/output.rs`
- `src/cli/validation.rs`

Modify:
- `src/cli/mod.rs`

Move:
- `src/cli/mod.rs:25-69` `CliOutputSink` and `AgentOutputSink` impl -> `src/cli/output.rs`.
- `src/cli/mod.rs:293-481` `validate_subcommand_launch`, `validate_update_launch`, `validate_dump_prompt_launch`, `validate_tui_launch` -> `src/cli/validation.rs`.
- Keep `src/cli/mod.rs:71-152` `CliArgs`, `CliCommand`, `McpCommand` and `src/cli/mod.rs:154-273` `run` in `mod.rs`.
- Keep `src/cli/mod.rs:484-523` `print_summary` in `mod.rs` unless imports become cleaner in `output.rs`; if moved, preserve private call path.
- Keep tests in `src/cli/mod.rs:526+` initially; optionally move validation-only tests into `validation.rs` after compile passes.

Module declarations:
```rust
mod output;
mod validation;
use output::CliOutputSink;
use validation::{
    validate_dump_prompt_launch, validate_subcommand_launch, validate_tui_launch,
    validate_update_launch,
};
```

### Risk
Low. Main risk is missing imports for `OutputMode`, `CliRenderer`, `OutputEvent`, `OutputRenderer`, `Write`, and `Result`, or private test access to validation functions.

### Acceptance Criteria
- CLI parser and subcommand launch behavior unchanged.
- Existing CLI tests still compile without making private helpers public.
- No duplicate output or session header behavior changes.

### Verification
```sh
cargo fmt --check
cargo check
cargo test --quiet cli::
cargo test --quiet
cargo clippy -- -D warnings
```

## M6 — Split `src/tui/render/mod.rs` modal hub

### Extraction Map

Create:
- `src/tui/render/modals/mod.rs`
- `src/tui/render/modals/sessions.rs`
- `src/tui/render/modals/skills.rs`
- `src/tui/render/modals/mcp.rs`
- `src/tui/render/modals/tools.rs`
- `src/tui/render/modals/subagents.rs`
- `src/tui/render/modals/auth.rs`
- `src/tui/render/modals/model.rs`
- `src/tui/render/modals/system_prompt.rs` if needed to keep system prompt separate from auth/model.

Modify:
- `src/tui/render/mod.rs`

Move:
- `src/tui/render/mod.rs:113-221` shared modal geometry/types/helpers (`ModalSpec`, `ModalHeight`, modal constants, `modal_rect`, `modal_text_area`, `draw_modal_panel`, `block_inner`, `picker_modal_list_area`, overlay helpers) -> `modals/mod.rs` or `modals/shared.rs` re-exported inside `modals`. If local `src/tui/render/AGENTS.md` requires geometry in `mod.rs`, keep geometry in `mod.rs` and move only modal draw bodies.
- `src/tui/render/mod.rs:222-260` `system_prompt_text_area` and `draw_system_prompt_modal` -> `modals/system_prompt.rs`.
- `src/tui/render/mod.rs:262-420` `SessionModalAreas`, session area helpers, `draw_sessions_modal`, `draw_session_list` -> `modals/sessions.rs`.
- `src/tui/render/mod.rs:421-520` `skills_modal_list_area`, `draw_skills_modal` -> `modals/skills.rs`.
- `src/tui/render/mod.rs:520-600` `mcp_modal_list_area`, `draw_mcp_modal` -> `modals/mcp.rs`.
- `src/tui/render/mod.rs:600-680` `tools_modal_list_area`, `draw_tools_modal` -> `modals/tools.rs`.
- `src/tui/render/mod.rs:680-760` `subagents_modal_list_area`, `draw_subagents_modal` -> `modals/subagents.rs`.
- `src/tui/render/mod.rs:760-840` `model_picker_list_area`, `draw_model_picker` -> `modals/model.rs`.
- `src/tui/render/mod.rs:840-1120` `auth_picker_list_area`, `draw_login_picker`, `draw_logout_confirmation`, custom provider setup/replacement, `draw_active_login`, `wrapped_prefixed_lines` -> `modals/auth.rs`.
- Keep `draw_toast`, hotkey/block/text-area helpers, `draw()`, `draw_right_tabs`, `right_tab_at_column`, and composition-only imports in `src/tui/render/mod.rs` unless a child module needs them as `pub(super)` helpers.

Module declarations:
```rust
mod modals;
pub(crate) use modals::{
    auth_picker_list_area, mcp_modal_list_area, model_picker_list_area,
    sessions_modal_areas, sessions_modal_list_area, sessions_modal_preview_area,
    skills_modal_list_area, subagents_modal_list_area, system_prompt_text_area,
    tools_modal_list_area,
};
```
Use `modals::draw_*` from `draw()`.

### Risk
Medium. Modal area helpers are used by input/mouse tests; visibility must remain `pub(crate)` where currently externally referenced. Render imports can become noisy.

### Acceptance Criteria
- `draw()` only composes panels and modals; modal internals live under `render/modals/`.
- Existing render tests pass unchanged.
- Public crate-visible modal area helpers remain reachable at previous path if call sites expect `render::sessions_modal_areas`.

### Verification
```sh
cargo fmt --check
cargo check
cargo test --quiet tui::render
cargo test --quiet
cargo clippy -- -D warnings
```

## M3 — Split `src/output.rs`

### Extraction Map

Create:
- `src/output/mod.rs` by atomically moving current `src/output.rs` to that path.
- `src/output/redaction.rs`
- `src/output/events.rs`
- `src/output/renderers/mod.rs`
- `src/output/renderers/plain.rs`
- `src/output/renderers/rich.rs`
- `src/output/renderers/cli.rs`

Modify:
- Ensure old `src/output.rs` no longer exists before first compile gate; Rust rejects simultaneous `output.rs` and `output/mod.rs`.

Move:
- `src/output.rs:20-164` `redact_sensitive_text`, `StreamingRedactor`, regex helpers, `is_credential_like_key` -> `redaction.rs`.
- `src/output.rs:176-523` event DTOs and context types (`ContextUsageSource`, `ProviderContextInjectionDisplay`, `OutputEvent`, `ToolDisplaySummary`, `ToolStatus`, `ActivityId`, `ActivityKind`, `ActivityStatus`, `ActivityMetadata`, `ActivityEvent`, `ActivitySender`, `InvocationMode`, `HookContextMetadata`, `ToolDispatchContext`, `OutputMode`, `RichStyle`, `output_mode`, marks) -> `events.rs`. If mark helpers are renderer-only, keep private in `renderers/mod.rs` but preserve summary fields.
- `src/output.rs:536-746` `OutputRenderer`, `PlainOutputRenderer` -> `renderers/plain.rs`.
- `src/output.rs:747-1076` `RichSection`, `RichTranscriptRenderer` -> `renderers/rich.rs`.
- `src/output.rs:1078-1207` `CliRenderer`, pending/summary helpers -> `renderers/cli.rs`.
- Tests from `src/output.rs:1214+` should move beside owned modules: redaction tests to `redaction.rs`, renderer tests to matching renderer files, summary tests to `renderers/cli.rs` or `events.rs`.

`src/output/mod.rs` re-exports:
```rust
pub(crate) use crate::tool_display::tool_display_label;
pub(crate) use events::*;
pub(crate) use redaction::{StreamingRedactor, is_credential_like_key, redact_sensitive_text};
pub(crate) use renderers::{CliRenderer, OutputRenderer, PlainOutputRenderer, RichTranscriptRenderer};
```

Boundary note:
- Do not move anything from `src/rendering/`.
- `src/output/` owns event DTOs, redaction, and terminal output renderers.
- `src/rendering/` remains markdown/code/diff/plain projection.

### Risk
Medium-high. Many crate modules import `crate::output::*`; re-export shim must preserve paths. Directory/file name swap can conflict with `mod output;` resolution if old file remains.

### Acceptance Criteria
- Existing `crate::output::{...}` imports still compile.
- Redaction tests still prove split-secret handling and credential-key behavior.
- CLI rich/plain output snapshots/behavior unchanged.

### Verification
```sh
cargo fmt --check
cargo check
cargo test --quiet output::
cargo test --quiet
cargo clippy -- -D warnings
```

## M4 — Split `src/providers/stream.rs`

### Extraction Map

Create:
- `src/providers/stream/mod.rs` by atomically moving current `src/providers/stream.rs` to that path.
- `src/providers/stream/openai_responses.rs`
- `src/providers/stream/chat_completions.rs`
- `src/providers/stream/reasoning.rs`
- `src/providers/stream/inline_tools.rs`

Modify:
- Ensure old `src/providers/stream.rs` no longer exists before first compile gate; Rust rejects simultaneous `stream.rs` and `stream/mod.rs`.
- Check `src/providers/mod.rs` has `mod stream;` or equivalent unchanged.

Move:
- Keep shared public structs/enums in `stream/mod.rs`: `ToolCall` (`10-14`), `Usage` (`17-24`), `ProviderEvent` (`30-39`), `StreamParseOutcome` (`42-46`), `StreamParser` (`49-64`), `PendingToolCall` (`67-76`), `ToolCallSource` (`78-82`), buffer constants (`26-27`).
- Keep coordinator methods in `stream/mod.rs`: `push_chunk` (`86-88`), `push_chunk_outcome` (`90-119`), `finish` (`121-152`), `parse_data_event` (`154-262`), `done_event` (`264-284`), shared pending-tool helpers `pending_for_key` (`600-628`), `migrate_pending_tool_call` (`630-646`), `ensure_event_buffer_within_limit` (`896-904`), `push_tool_arguments_delta` (`906-922`), `set_tool_arguments_text` (`924-940`), `merge_pending_tool_call` (`942-987`), `source_priority` (`989-997`).
- `openai_responses.rs`: `text_delta_from_event` (`346-364`), `parse_response_items` (`462-483`), `collect_response_item` (`485-499`), Responses portions of `parse_tool_calls` (`501-598`) and `collect_tool_call` (`762-894`), `is_final_text_event` (`1005-1010`), `is_whole_response_completion` (`1012-1014`), `is_whole_response_failure` (`1016-1019`), `response_status` (`1021-1035`), `response_item_key` (`1037-1046`).
- `reasoning.rs`: `reasoning_summary_delta_from_event` (`286-304`), `reasoning_summary_done_from_event` (`306-314`), `reconcile_reasoning_summary_complete` (`316-337`), `process_chat_content_delta` (`366-386`), `flush_pending_chat_content` reasoning/text buffer flow (`388-412`), `reasoning_summary_text` (`1048-1062`).
- `inline_tools.rs`: `parse_gemma_inline_tool_calls` (`414-429`), `parse_gemma_single_tool_call` (`431-460`), `normalize_extra_quoted_tool_arguments` (`1139-1158`), `normalize_gemma_inline_argument_text` (`1160-1170`), `fix_unquoted_json_keys` (`1172-1210`).
- `chat_completions.rs`: `chat_content_delta_from_event` (`339-344`), Chat Completions portions of `parse_tool_calls` (`501-598`) and `collect_tool_call` (`762-894`), `complete_pending_chat_tool_calls` (`648-682`), `emit_completed_chat_tool_calls` (`684-696`), `collect_legacy_function_call` (`698-760`), `chat_finish_reason` (`999-1003`), `chat_tool_call_response_item` (`1064-1083`).
- Generic parse helpers stay in `stream/mod.rs` unless one child owns all callers: `arguments_as_text` (`1085-1090`), `parse_arguments_text` (`1092-1104`), `parse_arguments_json_value` (`1106-1124`), `trailing_is_empty_json_objects` (`1126-1137`), `parse_usage` (`1212-1260`).
- Child-module helpers called from `stream/mod.rs` must be `pub(super)`; no crate-public helper widening.
- Existing tests under `src/providers/stream.rs:1262-1450` and `src/providers/tests.rs:1196-1613` stay initially; add module-local unit tests only if extraction creates private helpers with no coverage.

Module declarations:
```rust
mod chat_completions;
mod inline_tools;
mod openai_responses;
mod reasoning;
```

### Risk
High. Provider stream parsing is protocol-sensitive; subtle ordering of `ReasoningSummaryDelta`, `ResponseItem`, `ToolCall`, `Usage`, `Done` must not change. `unsafe_recovery_progress` semantics must stay identical.

### Acceptance Criteria
- Event order unchanged for OpenAI Responses, Chat Completions, Qwen/vLLM reasoning, and Gemma inline tool calls.
- Existing provider stream tests pass unchanged.
- `StreamParser` remains shared coordinator; dialect modules do not own transport/retry logic.

### Verification
```sh
cargo fmt --check
cargo check
cargo test --quiet providers::tests::stream_parser_emits_text_and_usage_events_without_double_done
cargo test --quiet providers::tests::stream_parser_emits_chat_completion_tool_calls_and_continuation_item
cargo test --quiet providers::tests::responses_endpoint_provider_streams_reasoning_summary_events
cargo test --quiet providers::tests::responses_endpoint_provider_streams_function_call_events
cargo test --quiet providers::tests::stream_parser_buffers_split_sse_data_events_across_chunks
cargo test --quiet
cargo clippy -- -D warnings
```

## M2 — Split `src/sessions/mod.rs`

### Extraction Map

Create:
- `src/sessions/event.rs`
- `src/sessions/manager.rs`
- `src/sessions/metadata.rs`
- `src/sessions/read.rs`
- `src/sessions/write.rs`
- `src/sessions/prune.rs`

Modify:
- `src/sessions/mod.rs` becomes exports plus `pub(crate) mod titles;`.

Pre-move API inventory:
- Before edits, inventory all `crate::sessions` and `sessions::{...}` references with literal search.
- Preserve every current path via `mod.rs` re-export unless symbol becomes private to its new module with no external call sites.
- Observed active exports/imports include: `Session`, `SessionManager`, `SessionEvent`, `SessionEventKind`, `SessionReadDiagnostic`, `SessionTitleMetadata`, `TolerantSessionEvents`, `latest_valid_compaction_checkpoint`, `parse_prune_sessions_days`, `validate_session_id`, `read_events`, `read_events_tolerant`, `read_recent_events`, `read_recent_events_tolerant`, `record_session_event`, `try_record_session_event`, `record_session_title`, `session_title_metadata`, `record_session_compaction`, `sanitize_session_title`, and `sanitize_compaction_summary`.

Move:
- `src/sessions/mod.rs:22-147` `SessionEventKind`, `SessionEvent` -> `event.rs`.
- `src/sessions/mod.rs:152-229` prune constants/report/candidate/diagnostics plus `parse_prune_sessions_days` -> `prune.rs`.
- `src/sessions/mod.rs:266-330` metadata record/summary/marker and `apply_event`, `activity_time` -> `metadata.rs`.
- `src/sessions/mod.rs:336-453` `SessionManager` core CRUD/list/most_recent and `Session` struct from `1209-1232` -> `manager.rs`.
- `src/sessions/mod.rs:453-585` prune methods/candidates -> `prune.rs` as `impl SessionManager` extension.
- `src/sessions/mod.rs:595-731` path/session/metadata sidecar helpers -> `metadata.rs` or `manager.rs` based on owner; keep sidecar read/write in `metadata.rs`.
- `src/sessions/mod.rs:747-1018` record helpers, title/compaction helpers, title metadata helpers -> `write.rs` if appending; metadata-only readers can go to `read.rs`.
- `src/sessions/mod.rs:1019-1512` ID validation, redaction, tolerant reads, bounded reads, streaming line reads -> split `read.rs` for reads/diagnostics and `write.rs` for durable append/lock helpers.
- `src/sessions/mod.rs:1542-2755` tests move beside owner modules:
  - event kind tests -> `event.rs`.
  - append/durable lock/write tests -> `write.rs`.
  - tolerant/recent/latest read tests -> `read.rs`.
  - metadata sidecar/list/most_recent tests -> `metadata.rs` or `manager.rs`.
  - prune parser/delete tests -> `prune.rs`.
  - compaction/title record tests -> `write.rs`.

`src/sessions/mod.rs` shape:
```rust
pub(crate) mod titles;
mod event;
mod manager;
mod metadata;
mod prune;
mod read;
mod write;

pub use event::SessionEvent;
pub use manager::{Session, SessionManager};
pub use read::validate_session_id;
pub(crate) use event::SessionEventKind;
pub(crate) use metadata::{SessionListReport, SessionMetadataSummary, SessionTitleMetadata, latest_valid_compaction_checkpoint, session_title_metadata};
pub(crate) use prune::{parse_prune_sessions_days, PruneSessionsReport, PRUNE_SESSIONS_DEFAULT_DAYS, PRUNE_SESSIONS_USAGE};
pub(crate) use read::{read_events, read_events_tolerant, read_recent_events, read_recent_events_tolerant, SessionReadDiagnostic, TolerantSessionEvents};
pub(crate) use write::{record_session_compaction, record_session_event, record_session_title, sanitize_compaction_summary, sanitize_session_title, try_record_session_event};
```
Adjust exact re-exports to match current external call sites from the pre-move inventory.

### Risk
High. Largest file, persistence-sensitive, many private helpers interdependent. Main risks: cyclic imports, changed sidecar update order, lock path normalization, redaction leaks in diagnostics, and test fixtures losing access to private helpers.

### Acceptance Criteria
- `src/sessions/mod.rs` contains declarations/re-exports only.
- `Session`, `SessionManager`, `SessionEvent` public paths unchanged.
- JSONL append, tolerant reads, metadata sidecar rebuild, prune behavior, and compaction/title events unchanged.
- Tests live with modules they cover.

### Verification
```sh
cargo fmt --check
cargo check
cargo test --quiet sessions::
cargo test --quiet
cargo clippy -- -D warnings
```

## M5 — Introduce TUI action reducer in `src/tui/controller/app/mod.rs`

### Design
Introduce a reducer seam without changing terminal/event loop ownership:

- `input::handle_key_with_all_viewports` still maps raw input to existing `input::InputAction`.
- New controller-local `TuiAction` represents side effects/state transitions needed by app loop.
- New reducer maps `InputAction` plus current app/state context into `TuiAction` values or applies direct state mutation through one function.
- Terminal loop stays responsible for drawing, timers, channel select, and worker shutdown only.

### Extraction Map

Create:
- `src/tui/controller/app/actions.rs`
- `src/tui/controller/app/reducer.rs`

Modify:
- `src/tui/controller/app/mod.rs`

Move/extract:
- `src/tui/controller/app/mod.rs:1-20` paste helpers can stay in `mod.rs` or move to `actions.rs` if reducer tests need them.
- `src/tui/controller/app/mod.rs:112-220` initialization stays in `run()` for first pass; do not combine with reducer.
- `src/tui/controller/app/mod.rs:220-430` event drain/draw/select loop remains in `run()` but delegates `InputAction` handling.
- `src/tui/controller/app/mod.rs:300-475` large `match input::InputAction` -> `reducer.rs` function, e.g. `MissionControlApp::apply_input_action(...) -> AppControlFlow`.
- `src/tui/controller/app/mod.rs:475-530` paste/mouse/resize handling stays in loop initially; optional follow-up extracts mouse handling only after reducer compiles.

Suggested types:
```rust
pub(super) enum AppControlFlow {
    Continue,
    Exit,
}

pub(super) struct ActionContext<'a> {
    pub(super) receiver: &'a Receiver<TuiEvent>,
    pub(super) autocomplete_candidates: &'a mut Vec<String>,
    pub(super) clipboard: &'a mut input::clipboard::Osc52Clipboard,
    pub(super) last_area: ratatui::layout::Rect,
}
```
Keep types private to `app` unless tests require `pub(super)`.

Required characterization before reducer extraction:
- Add or update focused coverage for `Exit` cancel+join behavior.
- Add or update focused coverage for `SelectSession` status/git refresh behavior.
- Add or update focused coverage for `SetSkillEnabled` autocomplete refresh behavior.
- Add or update focused coverage for active login copy/open/cancel behavior.
- Add or update focused coverage for custom provider cancel/replacement behavior.
- Add or update focused coverage for session-picker preview refresh after any key action.

Required behavior preservation:
- Submit still calls `self.submit(prompt, &mut state, &receiver, last_area)`.
- Session switch still refreshes git pane and status.
- Skill enable still refreshes skill autocomplete candidates.
- Login URL copy/open/cancel/logout/custom provider replacement behavior unchanged.
- Exit still cancels active worker and joins with `WORKER_EXIT_JOIN_TIMEOUT`.
- `state.session_picker_visible()` still triggers selected preview refresh after key actions.
- `redraw_intent.request_immediate()` remains in loop after reducer reports changed.

### Risk
Highest. Unlike other tasks, this introduces a seam and can affect event-loop control flow. Risks: double redraw, missed preview refresh, stale autocomplete candidates, worker not canceled on exit, or borrow conflicts causing over-broad rewrites.

### Acceptance Criteria
- `MissionControlApp::run` no longer contains the large `InputAction` side-effect match.
- Reducer/action module is private to `src/tui/controller/app/`.
- Mandatory characterization coverage above exists before or in same commit as reducer extraction.
- No TUI persistence/provider/session semantics move into reducer.
- Existing TUI tests pass; reducer tests pin exit/session/skill/login/custom-provider/session-preview side effects.

### Verification
```sh
cargo fmt --check
cargo check
cargo test --quiet tui::controller::app
cargo test --quiet tui::input
cargo test --quiet tui::state
cargo test --quiet
cargo clippy -- -D warnings
```

## Final Integration Gate

After all six refactors merge in order:

```sh
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

Manual review checklist:
- `find src -name '*.rs'` shows expected new module files.
- No old `src/output.rs` or `src/providers/stream.rs` remains after directory-module conversion.
- `src/sessions/mod.rs` is exports/declarations only.
- `src/tui/render/mod.rs` `draw()` is composition-only.
- `src/tui/controller/app/mod.rs` loop is thin; reducer owns `InputAction` dispatch.
- No broad `#[allow(...)]` added to silence dead code or clippy.
- No behavior docs/README changes unless a refactor accidentally found documented mismatch.
