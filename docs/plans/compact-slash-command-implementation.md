# /compact Session Compaction Implementation Plan

## Objective

Implement manual `/compact` session compaction for magi-code. `/compact` runs a separate no-tools AI request over the current provider-visible replay state, persists an append-only compaction checkpoint event, and makes future provider replay use the latest valid summary plus events after that checkpoint boundary.

## Source of Truth

- Product scope: `docs/prd/0050-session-compaction-slash-command.md`
- Architecture decision: `docs/adr/0030-session-compaction-checkpoints.md`
- Existing replay/session code: `src/context/mod.rs`, `src/sessions/mod.rs`, `src/agent.rs`
- Existing no-tools secondary AI pattern: `src/session_titles.rs`
- Existing commands: `src/commands/mod.rs`, `src/shell.rs`, `src/tui/submit_command.rs`, `src/tui/mod.rs`, `src/tui/autocomplete_sources.rs`

## Assumptions

- Manual only: no automatic compaction by budget, provider error, or turn count.
- Prompt filename is authoritative: bundled and override path is `prompts/compact.md` only.
- Compaction requires an active persisted session. `--no-session`/no active session fails locally before provider call.
- Default compaction provider/model inherits active assistant provider/model. Optional `compaction.provider` + `compaction.model` overrides only when both are non-blank.
- Repeated `/compact` uses current provider-visible replay state: latest valid prior summary plus post-boundary events, not raw pre-previous-checkpoint history.
- No build/lint/format work belongs in this plan-creation task; implementation must run listed verification later.

## Phase 1 — Prompt + Settings Surface

### Task 1.1 — Add bundled compaction prompt
- **What:** Add `prompts/compact.md` with instructions for concise operational continuity: objectives, hard constraints, decisions, files touched, commands/results, failures, verification status, blockers, next steps, and secret exclusion.
- **References:** `prompts/compact.md`, `src/agent/prompt.rs`, `docs/adr/0013-runtime-markdown-prompt-templates.md`.
- **Acceptance criteria:** Bundled prompt exists; user override at `$MC_HOME/prompts/compact.md` can be loaded; prompt text forbids credentials/secrets and asks for continuation-ready summary only.
- **Guardrails:** Do not embed session history in prompt file. Do not include real tokens/API keys/account IDs in examples. Do not mutate main system prompt. Do not create or reference alternate prompt filenames.
- **Verification:** Unit test default load and `$MC_HOME/prompts/compact.md` override; assert unreadable override returns actionable path error; `rg 'prompts/compactio[n][.]md|compactio[n][.]md' .` returns no matches.

### Task 1.2 — Add compaction settings schema
- **What:** Add `CompactionSettings { provider: Option<String>, model: Option<String> }` to `src/config/settings.rs`; expose `CompactionConfig` resolver where absent/absent inherits active provider/model, present/present trims and overrides, partial/blank errors.
- **References:** `src/config/settings.rs`, `src/config/mod.rs`, `config/example.settings.json`, `docs/features/configuration.md`, `README.md`.
- **Acceptance criteria:** `settings.json` accepts optional `compaction.provider` and `compaction.model`; absent config defaults to current assistant selection; partial or blank override fails before provider call.
- **Guardrails:** Store provider/model ids only. Preserve unknown top-level fields. Do not add env/CLI overrides unless explicitly requested. Do not copy session title `enabled` behavior; `/compact` itself is trigger.
- **Verification:** Config tests for absent, full override, missing provider, missing model, blank field, unknown-field preservation, and serialized example without credentials.

## Phase 2 — Session Event + Replay Barrier

### Task 2.1 — Add compaction session event kind and helpers
- **What:** Add `SessionEventKind::Compaction` with event type `compaction`; add helpers to sanitize/validate summary, append checkpoint, find latest valid checkpoint, and emit sanitized diagnostics for ignored malformed/mismatched checkpoints.
- **References:** `src/sessions/mod.rs`, `src/output.rs` redaction helpers, `docs/adr/0030-session-compaction-checkpoints.md`.
- **Acceptance criteria:** Successful checkpoint appends one JSONL line containing `summary`, `provider`, `model`, `schema_version`, `cutoff_event_count`, and timestamp from `SessionEvent`; raw provider response body and credentials absent. `cutoff_event_count` is metadata/audit only and is not used as replay slice boundary.
- **Guardrails:** Append-only only. Do not rewrite/delete older JSONL. Do not store bearer headers, OAuth tokens, API keys, auth codes, account IDs, or raw response payloads. Do not trust checkpoint metadata over observed event position.
- **Verification:** Session tests for append/read round-trip, redaction, invalid empty summary rejection, malformed checkpoint ignored, mismatched checkpoint ignored with sanitized diagnostic, previous valid checkpoint fallback, latest valid checkpoint wins.

### Task 2.2 — Make replay checkpoint-aware
- **What:** Update `build_conversation_replay` so latest valid `compaction` event position is hard boundary: emit exactly one provider-visible summary item, then replay only provider-visible events after that event position.
- **References:** `src/context/mod.rs`, `src/providers/request.rs`, `src/providers/openai.rs` if new item variant is needed.
- **Acceptance criteria:** Sessions without compaction replay unchanged; sessions with compaction omit raw pre-boundary user/assistant/tool events; post-boundary events preserve structured order; prior tool calls/results after boundary remain provider-visible; multiple compactions use latest valid checkpoint; malformed or mismatched latest checkpoint falls back to previous valid checkpoint, otherwise full structured replay.
- **Guardrails:** Do not silently recent-slice or auto summarize. Do not put summary into base system prompt. Keep local-only filtering for diagnostics/hooks/session titles/context cache. Use observed JSONL event position for replay boundary, not `cutoff_event_count`.
- **Verification:** Replay tests for no checkpoint, single checkpoint, malformed latest falls back to previous valid, mismatched latest falls back to previous valid, latest wins, post-boundary tool pairs preserved, older summaries absent, raw pre-boundary markers absent from cache material.

### Task 2.3 — Update context budget diagnostics
- **What:** Update over-budget message in `src/agent.rs` from “future explicit compaction feature” to current `/compact` remediation once feature exists.
- **References:** `src/agent.rs`, `docs/features/sessions-context-cache.md`, `README.md`.
- **Acceptance criteria:** Over-budget run fails locally with clear remediation: run `/compact`, choose larger compaction model, or start `/new`.
- **Guardrails:** Do not dispatch provider request when estimated input exceeds threshold. Do not omit history to fit.
- **Verification:** Existing context-budget test adjusted to assert new message and no provider dispatch.

## Phase 3 — Compaction Runtime Module

### Task 3.1 — Add crate-private compaction module
- **What:** Add `src/compaction.rs` and `mod compaction;` in `src/lib.rs`. Implement `CompactSessionJob`, provider/model selection, prompt load, current provider-visible replay assembly, summary collection, validation, and checkpoint append.
- **References:** `src/session_titles.rs`, `src/agent_runner.rs`, `src/providers/request.rs`, `src/config/mod.rs`, `src/config/settings.rs`, `src/context/mod.rs`, `src/sessions/mod.rs`.
- **Acceptance criteria:** Compaction uses `ProviderRequest::new_without_tools`; request has tool execution disabled and no tool definitions; request preserves all historical provider-visible replay items from current replay state, including prior tool calls/results, in chronological order; request includes dedicated `prompts/compact.md` prompt; checkpoint appends only after non-empty sanitized summary.
- **Guardrails:** Keep blocking/synchronous runtime. Reuse provider/auth readiness boundaries. Do not allow new tool execution during compaction. Do not strip historical provider-visible tool call/result replay items. Do not record `/compact` as normal `user_input`. Do not treat summary as normal assistant output.
- **Verification:** Unit tests with fake provider capturing request: model id, prompt presence, history order, prior tool calls/results preserved as replay items, tool definitions absent, `tools_enabled() == false`, cancellation before/after stream, empty summary no-op, provider error no-op, persistence error no boundary.

### Task 3.2 — Context fitting for compaction request
- **What:** Estimate compaction request input using existing context budget helpers before dispatch.
- **References:** `src/agent.rs` `ensure_request_context_fits`, `src/context/mod.rs` token estimation, `docs/prd/0050-session-compaction-slash-command.md` acceptance criteria.
- **Acceptance criteria:** If compaction request itself exceeds selected model threshold, fail locally with actionable diagnostic and no checkpoint.
- **Guardrails:** Do not drop older provider-visible replay items to fit. Do not chunk/multi-stage compact in v1.
- **Verification:** Unit test over-budget compaction returns error, fake provider not called, session event count unchanged.

### Task 3.3 — Repeated compaction semantics
- **What:** Ensure a later `/compact` builds its summary request from current provider-visible replay state, not from raw pre-previous-checkpoint history.
- **References:** `src/compaction.rs`, `src/context/mod.rs`, `docs/adr/0030-session-compaction-checkpoints.md`.
- **Acceptance criteria:** First compaction over an uncompacted session sees full structured replay. Later compaction sees exactly one latest valid prior summary plus post-boundary provider-visible events, then writes a new checkpoint. Future replay uses the new checkpoint only.
- **Guardrails:** Do not resurrect raw pre-previous-checkpoint turns for repeated compaction. Do not include older summary items more than once. Do not bypass replay filtering by reading raw JSONL directly into provider payload.
- **Verification:** Unit test two `/compact` runs: second fake provider request contains prior summary once plus suffix events only; raw first-era markers absent; resulting future replay contains second summary once and no older summary/raw markers.

## Phase 4 — Slash Command Wiring

### Task 4.1 — Register `/compact`
- **What:** Add `BuiltInCommand::Compact` to command registry, descriptions, `ALL`, tests, and help/autocomplete surfaces.
- **References:** `src/commands/mod.rs`, `src/tui/autocomplete_sources.rs`.
- **Acceptance criteria:** `/compact` listed with built-ins; shell and TUI autocomplete include it; unknown-command behavior still rejects unsupported slash variants.
- **Guardrails:** Keep registry deterministic sort expectations updated. Do not resurrect removed `/session`, `/resume`, or `/skill:*` commands.
- **Verification:** Command registry and autocomplete tests assert `compact` appears in sorted command names and unsupported removed commands remain absent.

### Task 4.2 — Classic shell execution
- **What:** Route `BuiltInCommand::Compact` in `src/shell.rs` to shared compaction workflow, writing status before/after if needed.
- **References:** `src/shell.rs`, `src/shell_runtime.rs`, `src/compaction.rs`.
- **Acceptance criteria:** `/compact` does not call `on_prompt`; active persisted session compacts; no-session returns local diagnostic; failures append diagnostic but no checkpoint.
- **Guardrails:** Do not prompt for provider credentials inside compaction. Do not add sensitive input to rustyline history. Do not record generated summary as assistant turn unless explicit UX later chooses display-only summary.
- **Verification:** Shell tests for `/compact` action, no `on_prompt`, active session success message, no-session error, provider/config error diagnostic.

### Task 4.3 — Mission Control execution
- **What:** Add `TuiSubmitCommand::Compact`; require idle; spawn/execute shared compaction path with running/success/failure status and critical final event handling.
- **References:** `src/tui/submit_command.rs`, `src/tui/mod.rs`, `src/tui/worker.rs`, `src/tui/state.rs`, `src/tui/autocomplete_sources.rs`.
- **Acceptance criteria:** `/compact` is blocked while prompt/worker active; idle command runs compaction, updates status (`compacting session…`, success/failure), preserves transcript/focus/layout state, and does not submit normal prompt.
- **Guardrails:** TUI state remains display-only. Do not serialize TUI focus/layout/effect state. Do not let preview events starve final success/failure.
- **Verification:** TUI command parser tests, active-run rejection test, autocomplete test, reducer/status test for success/failure using fake compaction runner or worker boundary.

## Phase 5 — Provider Request Shape + Serialization Safety

### Task 5.1 — Represent compaction summary in future requests
- **What:** Insert summary immediately after base system prompt as provider-visible continuity context, then post-boundary replay items, then current user prompt.
- **References:** `src/context/mod.rs`, `src/agent.rs`, `src/providers/request.rs`, `src/providers/openai.rs`.
- **Acceptance criteria:** Future requests contain exactly one latest summary context item in `ProviderRequest::conversation_items()` and exactly once in `conversation_cache_material`; older summaries and raw pre-boundary events are absent; current user prompt remains last; provider serializers handle summary consistently for Codex responses and custom chat completions.
- **Guardrails:** Do not mutate `system_prompt`. Do not duplicate summary in cache material. Do not include local-only diagnostics/hooks/session titles. Do not include raw pre-boundary markers or older summaries in provider request payloads.
- **Verification:** Request-shape tests inspect `ProviderRequest::conversation_items()`, `conversation_cache_material`, OpenAI responses input, and chat-completions messages for expected ordering, exactly-one summary inclusion, and absence of pre-boundary markers/older summaries.

### Task 5.2 — Preserve session title and cache boundaries
- **What:** Ensure compaction does not trigger session title generation and context-cache event recording remains local-only.
- **References:** `src/session_titles.rs`, `src/context/mod.rs`, `src/agent.rs`, `src/sessions/mod.rs`.
- **Acceptance criteria:** `/compact` checkpoint does not count as user input for title trigger; `session_title` and `context_cache` stay excluded from provider replay.
- **Guardrails:** Do not change friendly title semantics. Do not make compaction background/best-effort.
- **Verification:** Tests for `session_user_input_count`, title-trigger behavior, and provider replay exclusion.

## Phase 6 — Documentation

### Task 6.1 — Update user docs
- **What:** Document `/compact`, settings, prompt override path, hard replay cutoff, failure modes, and difference from `/new`.
- **References:** `README.md`, `docs/features/commands-and-interfaces.md`, `docs/features/configuration.md`, `docs/features/sessions-context-cache.md`, `docs/features/instructions-prompts-skills-and-agents.md`, `config/example.settings.json`.
- **Acceptance criteria:** Docs explain manual-only behavior, current-provider/model default, optional override validation, append-only raw history, latest-checkpoint boundary, no tool execution or tool definitions in compaction request, historical tool replay preservation, repeated compaction semantics, and no credential storage.
- **Guardrails:** Do not claim automatic compaction. Do not show real secret-looking examples. Do not mention `mc` as Cargo binary. Do not document alternate prompt filenames.
- **Verification:** Manual doc read-through; `rg 'future explicit compaction|prompts/compactio[n][.]md|compactio[n][.]md' README.md docs/features config/example.settings.json prompts` returns no matches; `rg "prompts/compact\.md|/compact" README.md docs/features config/example.settings.json prompts` confirms expected references.

## Phase 7 — Final Verification Matrix

- **Targeted tests:**
  - `cargo test commands::tests::command_registry_registers_mvp_builtins`
  - `cargo test shell::tests::line_handler_supports_parity_slash_commands`
  - `cargo test tui::submit_command`
  - `cargo test tui::autocomplete_sources`
  - `cargo test config::tests::compaction`
  - `cargo test sessions::tests::compaction`
  - `cargo test context::tests::conversation_replay`
  - `cargo test compaction::tests`
  - `cargo test providers::request`
- **Broader checks:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`
- **Manual smoke:**
  - Use isolated `MC_HOME`; run persisted shell session with tool turns; run `/compact`; confirm JSONL has one `compaction` event and old events remain.
  - Resume same session; inspect fake/debug-safe request path or test instrumentation to confirm summary plus post-boundary events only.
  - Repeat `/compact`; confirm second request uses prior provider-visible summary plus suffix events only, not raw pre-previous-checkpoint history.
  - Repeat in Mission Control; confirm `/compact` status, idle gating, autocomplete, and terminal restoration.
- **Naming drift check:**
  - `rg 'prompts/compactio[n][.]md|compactio[n][.]md' .` returns no matches.

## Acceptance Mapping

- Registry/discovery: Phase 4.1, 4.3.
- Shell/TUI command routing: Phase 4.2, 4.3.
- No active session/no persistence local failure: Phase 4.2, 4.3.
- Dedicated prompt and override: Phase 1.1, 3.1.
- Separate no-tools AI request with current provider-visible replay state: Phase 3.1, 3.2, 3.3.
- Provider/model default and override validation: Phase 1.2, 3.1.
- Append-only checkpoint event with sanitized metadata: Phase 2.1.
- Future replay cutoff and latest valid checkpoint wins: Phase 2.2, 5.1.
- Failure/cancel/no-op behavior: Phase 3.1, 3.2, 4.2, 4.3.
- Mission Control safe status behavior: Phase 4.3.
- Documentation and examples: Phase 6.1.
- Secret exclusion: Phase 1.1, 2.1, 3.1, 6.1.
- Repeated compaction semantics: Phase 3.3, 5.1, final manual smoke.

## Risks / Unknowns

- Summary role mapping can affect provider behavior. Prefer existing `ChatMessage` path unless tests show Codex/custom serializers need a dedicated `ProviderConversationItem` variant.
- Very large current provider-visible replay state may be too large to compact in one request. V1 must fail clearly; chunked compaction is out of scope.
- Generated summaries are lossy. Raw JSONL remains canonical audit trail.
- TUI compaction worker should reuse existing worker/cancellation patterns without introducing another event channel or persisted display state.
