# Friendly Session Titles Implementation Plan

## Objective
Implement AI-generated friendly session titles aligned to PRD-0033 and ADR-0022: titles are optional, generated only when `session_titles.enabled == true` and explicit non-blank title `provider` + `model` are configured, never fall back to the active assistant provider/model, persist as append-only metadata on the originating session, and display in Mission Control with short-session-ID fallback.

## Source Requirements
- PRD: `docs/prd/0033-ai-generated-friendly-session-titles.md`
- ADR: `docs/adr/0022-session-title-metadata-and-generation-boundary.md`
- Runtime constraints: blocking/synchronous Rust; do not add async runtime; preserve provider credential boundaries; keep session IDs/paths immutable.

## Current-Code Anchors
- Settings are typed in `src/config/mod.rs::Settings`; `EffectiveConfig::load` resolves the active assistant provider/model, and `load_effective_provider_selection(paths, provider, model)` already resolves an explicit provider/model without CLI fallback.
- Session persistence is append-only JSONL in `src/sessions/mod.rs`; unknown event types are currently ignored by history hydration.
- The first durable user-message point is in `src/agent.rs` immediately after `record_session_event(..., "user_input", ...)` succeeds.
- Provider construction and auth readiness are centralized in `src/agent_runner.rs::run_provider_once_streaming` and `src/providers/request.rs::ProviderSelection`.
- Mission Control currently labels sessions with `short_session_id` in `src/tui/mod.rs::session_picker_rows` and `apply_footer_context`; display state lives in `src/tui/state.rs` and events in `src/tui/events.rs` / `src/tui/mod.rs::TuiEvent`.

## Implementation Phases / Checklist

### 1. Add typed `session_titles` settings
- **What:** Add a non-secret `SessionTitleSettings` type to `src/config/mod.rs` and include it in `Settings` with serde default/skip-if-default behavior.
- **References:** `src/config/mod.rs`, `config/example.settings.json`, `README.md`, `tests/foundation.rs` only if needed for user-visible config regression.
- **Details:**
  - Fields: `enabled: bool`, `provider: Option<String>`, `model: Option<String>`.
  - Use a fixed v1 title limit constant of 50 characters unless implementation needs an internal constant; do not expose `max_chars` unless PRD/owner resolves the open question.
  - Add helper such as `SessionTitleSettings::eligible_config()` returning `None` when disabled/missing and a typed error/diagnostic when enabled with blank provider/model.
  - Preserve provider/model values when `enabled == false`.
- **Acceptance criteria:**
  - Missing settings and `enabled:false` deserialize to disabled behavior.
  - Disabled settings with provider/model deserialize and are not errors.
  - Enabled settings with blank/missing provider or model produce an actionable sanitized diagnostic at existing config-diagnostic surfaces, but do not cause generation or fallback.
- **Guardrails:**
  - Do not store secrets in settings.
  - Do not let title provider/model default from `EffectiveConfig.provider`, CLI flags, `MC_PROVIDER`, or active model.
- **Future verification:** targeted config tests for default, disabled-with-provider/model, valid enabled config, blank provider, blank model, and serialization preserving fields.

### 2. Add session title metadata contract and sanitization
- **What:** Add append/read helpers for `session_title` events and title sanitization.
- **References:** `src/sessions/mod.rs`, `src/output.rs` redaction utilities, `src/persistence.rs` only if helper needs atomic semantics beyond current append path.
- **Details:**
  - Event type: `session_title`.
  - Payload: `{ "title": <sanitized>, "provider": <provider id>, "model": <model id> }`.
  - Do not include raw prompt, raw response, credentials, auth headers, account IDs, bearer/API tokens, or failure bodies.
  - Add helpers along these lines:
    - `sanitize_session_title(raw: &str) -> Option<String>` enforcing trim, quote stripping, control-character/newline removal or whitespace collapse, rejection of empty/control-only output, and `<= 50` chars at char boundaries.
    - `record_session_title(session: &Session, cwd: &Path, title: &str, provider: &str, model: &str) -> anyhow::Result<()>`.
    - `latest_session_title(session: &Session) -> anyhow::Result<Option<String>>`, latest valid event wins.
    - `session_user_input_count` or `has_prior_user_input` helper for trigger eligibility.
- **Acceptance criteria:**
  - Existing sessions without `session_title` events remain readable and return `None`.
  - Multiple title events resolve to the latest valid sanitized title.
  - Invalid/empty/control-only output is ignored/rejected.
  - Session IDs and JSONL filenames are unchanged.
- **Guardrails:**
  - Keep append-only compatibility; do not rename sessions.
  - Validate event session ID still matches the `Session` before append.
- **Future verification:** `sessions` unit tests for round-trip, latest-wins, old-session no-title, sanitization boundaries, and no credential-like payload fields.

### 3. Implement provider-backed title-generation service
- **What:** Create a small title-generation module, likely `src/session_titles.rs`, that owns eligibility, prompt construction, provider call, response sanitization, and originating-session persistence.
- **References:** `src/session_titles.rs` (new), `src/lib.rs` module wiring if needed, `src/providers/`, `src/providers/request.rs`, `src/agent_runner.rs`, `src/config/mod.rs`.
- **Details:**
  - Build title config only from `Settings.session_titles`; when enabled, use `load_effective_provider_selection(config.paths.clone(), title_provider, title_model)` or equivalent explicit-provider path.
  - Reuse existing provider construction rules from `agent_runner.rs`: Codex OAuth only; custom provider API-key/no-auth only from its configured custom-provider auth; no active-run/CLI/env fallback for title provider/model.
  - Send a no-tools request with only:
    - System instruction: return one concise title, maximum 50 characters, no quotes, no markdown, no explanation.
    - User content: bounded first user message context only.
  - Stream `ProviderEvent::TextDelta` into one string; ignore tool-call-like events for this no-tool request and treat unexpected provider behavior as non-fatal failure.
  - On valid sanitized title, append `session_title` to the captured originating `Session { id, path }`.
  - Return a result object containing `session_id` and `title` for optional UI notification; provider/persistence failures should return sanitized diagnostics but not panic.
- **Acceptance criteria:**
  - Tests prove title request uses configured title provider/model only and does not fall back to assistant provider/model.
  - Provider/auth failures are non-fatal and sanitized.
  - Prompt and context are bounded and title-specific.
- **Guardrails:**
  - Do not add async runtime.
  - Do not make title generation available as a provider-callable tool.
  - Do not duplicate auth logic in a way that routes `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`.
- **Future verification:** unit tests with fake provider/transport for prompt content, model selection, text-delta concatenation, invalid output skip, and Codex API-key refusal/custom-provider auth boundaries.

### 4. Trigger at most once after first durable user input
- **What:** Wire title-generation scheduling immediately after successful `user_input` persistence while keeping the main assistant turn unaffected.
- **References:** `src/agent.rs`, `src/agent_runner.rs`, `src/cli/print.rs`, `src/tui/mod.rs`, new `src/session_titles.rs`.
- **Details:**
  - Extend `AgentRunRequest` or `ProviderRunOptions` with an optional title-generation hook/scheduler rather than making low-level `agent.rs` load global settings directly.
  - Determine eligibility after the durable `user_input` append succeeds:
    - session exists;
    - settings enabled;
    - explicit non-blank title provider/model present;
    - this is a new/untitled session with no existing valid title and no prior user input before the current append.
  - Spawn a bounded best-effort `std::thread` task with cloned `McPaths`, originating `Session` (`id` and `path`), `cwd`, title config, and first prompt.
  - Use persisted session state plus a small in-memory guard in TUI if needed to prevent duplicate jobs during rapid event handling.
- **Acceptance criteria:**
  - New persisted session triggers at most one title job after first user message.
  - Resumed sessions with prior user input or existing valid title do not auto-regenerate.
  - Disabled/no-session/misconfigured settings do not start a job.
  - Main provider turn proceeds whether title generation succeeds, fails, or is slow.
- **Guardrails:**
  - Do not block assistant streaming on title generation.
  - Do not let title failure fail the main turn.
  - Do not use active TUI state to choose the persistence target.
- **Future verification:** trigger tests using fake scheduler/session files for first-message, second-message, existing-title, disabled, misconfigured, and no-session cases.

### 5. Route originating-session-safe TUI updates
- **What:** Add a title update event/state path that applies UI changes only to the matching active session while always persisting to the originating session.
- **References:** `src/output.rs`, `src/tui/mod.rs`, `src/tui/events.rs`, `src/tui/state.rs`.
- **Details:**
  - Add a display event such as `OutputEvent::SessionTitleUpdated { session_id, title }` or `TuiEvent::SessionTitleUpdated { session_id, title }`.
  - Treat title update as critical enough not to be silently dropped after completion if it updates active display.
  - In `drain_tui_events`, update footer/picker state only when `state`/shell active session ID matches `session_id`; for non-active sessions, leave active display unchanged because persistence already happened.
  - Keep the title event display-only; only `session_title` JSONL events are durable.
- **Acceptance criteria:**
  - If the TUI switches sessions while generation is in flight, result is appended to the original session and does not relabel the current session.
  - If active session still matches, footer/session label updates without reopening.
- **Guardrails:**
  - Do not serialize TUI focus/layout/render state.
  - Do not make TUI required for persistence.
- **Future verification:** TUI state/reducer tests for matching update, stale update ignored, and critical event routing.

### 6. Display friendly titles in Mission Control and hydrate from sessions
- **What:** Display valid friendly titles where sessions are shown, with short-ID fallback.
- **References:** `src/tui/mod.rs::session_picker_rows`, `src/tui/mod.rs::hydrate_session_history`, `src/tui/mod.rs::apply_footer_context`, `src/tui/state.rs::SessionPickerRow`, `src/tui/render.rs`.
- **Details:**
  - Update `session_picker_rows` to read `latest_session_title(&session)` and set labels to either `<title>  [<short_id>]` or `<short_id>`.
  - Update footer setup to use title for the active session when available; fallback remains `<disabled>` for no session and short ID for untitled sessions.
  - Update `hydrate_session_history` to consume `session_title` events and restore display state on switch/restart.
  - Keep session ordering based on current activity timestamp behavior; title must not sort sessions by label.
  - Ensure rendering truncation remains width-safe and deterministic.
- **Acceptance criteria:**
  - Active footer and `/sessions` picker display titles when present.
  - Untitled sessions display short session IDs.
  - Loading/switching sessions hydrates latest valid title without changing session identity/order.
- **Guardrails:**
  - Preserve short ID context in picker rows to avoid ambiguity.
  - Do not use title as a command/session identifier.
- **Future verification:** TUI tests for picker label, footer fallback/title, hydration, width truncation, and current marker preservation.

### 7. Update docs and examples
- **What:** Document the configuration schema and behavior.
- **References:** `README.md`, `config/example.settings.json`, `docs/prd/0033-ai-generated-friendly-session-titles.md` status/index only if implementation begins/completes under repo governance.
- **Details:**
  - Add `session_titles` example with `enabled`, `provider`, and `model`.
  - Document that generation requires all three: `enabled:true`, non-blank provider, non-blank model.
  - Document no fallback to active assistant provider/model, best-effort background behavior, cost/network implications, sanitization/50-char cap, and immutable session IDs.
- **Acceptance criteria:**
  - Users can configure or intentionally disable the feature from README/example.
  - Docs do not imply `magi-code` has an in-repo `mc` binary.
- **Guardrails:**
  - Do not include real credentials, account IDs, bearer headers, or API keys.
- **Future verification:** README/config review; grep examples for secret-like placeholders if adding auth-adjacent text.

### 8. Final implementation verification suite
- **What:** Run focused tests first, then broad checks.
- **References:** Whole crate; especially `src/config/`, `src/sessions/`, `src/session_titles.rs`, `src/tui/`, `tests/foundation.rs`.
- **Acceptance criteria:** automated checks pass; any live-provider/TUI manual smoke is explicitly reported as manual and credential/network-dependent.
- **Guardrails:** Do not claim live OAuth/provider smoke without credentials and actual run evidence.
- **Future verification commands:**
  - `cargo fmt --check`
  - Targeted tests added by implementation, for example `cargo test session_titles`, `cargo test sessions::`, `cargo test config::`, and focused TUI state/render tests by exact test name.
  - `cargo test`
  - `cargo clippy -- -D warnings`
  - Optional manual smoke with isolated `MC_HOME`: configure title provider/model, start Mission Control, send first prompt, switch sessions while generation is pending, confirm only originating session receives title.

## PRD Acceptance Mapping
- Missing/disabled settings and disabled-with-provider retained: Phase 1 tests and Phase 4 no-trigger checks.
- Enabled with blank provider/model, no fallback, actionable diagnostic: Phases 1, 3, 4.
- Valid enabled settings trigger at most once after first durable user message: Phase 4.
- Configured title provider/model only, no assistant fallback: Phase 3 tests.
- Title-specific prompt and bounded first-user context: Phase 3.
- Sanitized string, no invalid/overlong persistence/display: Phase 2 and Phase 6.
- Non-fatal failures and persistence errors: Phase 3 and Phase 4.
- Originating-session-safe persistence and stale active-session handling: Phase 5.
- TUI display and fallback/hydration: Phase 6.
- Existing no-title sessions remain readable: Phase 2 and Phase 6.
- README/config documentation: Phase 7.
- Focused automated tests: Phases 1-6 and 8.

## ADR Decision Mapping
- Append-only metadata rather than file rename: Phase 2.
- Session ID/path remain immutable internal identity: Phases 2, 5, 6.
- Explicit title provider/model boundary and no active-provider fallback: Phases 1, 3, 4.
- Provider auth boundaries preserved, including Codex OAuth/custom-provider rules: Phase 3.
- Best-effort background work cannot fail main turn: Phases 3 and 4.
- Result keyed by originating session ID/path and active TUI guarded by session ID: Phase 5.
- Credentials/raw prompts/raw responses excluded from metadata: Phases 2 and 3.

## Exact Files Likely to Change
- `src/config/mod.rs`
- `src/sessions/mod.rs`
- `src/session_titles.rs` (new)
- `src/lib.rs` or module declarations as needed for the new module
- `src/agent.rs`
- `src/agent_runner.rs`
- `src/cli/print.rs` if orchestration hooks are routed there
- `src/tui/mod.rs`
- `src/tui/events.rs`
- `src/tui/state.rs`
- `src/tui/render.rs`
- `src/output.rs`
- `src/providers/request.rs` and/or provider tests if a small no-tool request helper is factored
- `README.md`
- `config/example.settings.json`
- Existing module tests in the files above; `tests/foundation.rs` only for user-visible integration coverage if needed.

## Risks / Open Questions
- **Observed:** `ProviderSelection::from_config` defaults missing provider/model for normal runs; title generation must avoid that default path by validating explicit title settings before provider selection.
- **Observed:** `AgentSession::run_print_with_tools_streaming_output_inner` owns the durable `user_input` append, so a clean scheduler seam is needed to avoid global settings reads inside low-level agent code.
- **Inferred:** A background title thread can complete after TUI session switch; all UI application must compare `session_id` before changing active display.
- **Inferred:** Provider construction logic may need extraction to avoid duplicating auth-sensitive branches from `agent_runner.rs`; extraction should be small and covered by provider-boundary tests.
- **Unknown:** Whether title generation should run in classic print/interactive non-TUI modes when sessions are enabled. PRD says after first user message in a new persisted session; default plan supports all persisted sessions but only TUI visibly benefits.
- **Unknown:** Whether v1 should expose configurable `max_chars`. Default plan keeps 50 fixed to satisfy PRD and reduce settings surface.

## Ready for Implementation Review
Yes. The plan is scoped to implementation work, maps PRD acceptance criteria to concrete phases, preserves ADR boundaries, and identifies future verification without running build/lint/format during planning.
