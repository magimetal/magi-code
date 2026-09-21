# PRD-0040 Implementation Plan: Model Thinking Level Control

## Objective

Implement PRD-0040 by adding a user-controllable, persisted "Thinking" / reasoning-effort selection that is resolved consistently for CLI, shell, print, and Mission Control TUI runs, serialized only for supported provider/model combinations, and displayed/cycled in the TUI with `Alt-T`.

## Observed Context

- PRD: `docs/prd/0040-model-thinking-level-control.md` defines settings persistence, provider fallback, TUI display, `Alt-T` cycling, README, and automated/manual verification requirements.
- Config surface: `src/config/mod.rs` owns `Settings`, `EffectiveConfig`, settings read/write, and unknown-field-preserving updates.
- Model/capability surface: `src/model_catalog.rs` owns `ModelCatalogEntry`, selected-model persistence, model switching, and cached context-window lookup.
- Provider request surface: `src/providers/request.rs` owns typed `ProviderRequest`; `src/providers/openai.rs` currently hard-codes Codex reasoning to `{"effort":"medium"}` when `supports_reasoning_effort(model)` is true and omits it for custom OpenAI-compatible chat-completions requests.
- Agent/runtime surface: `src/agent.rs` creates `ProviderRequest::new(...)` for each provider turn and continuation.
- TUI surface: `src/tui/state.rs` stores display-only Mission Control state; `src/tui/input.rs` maps key events to `InputAction`; `src/tui/keybindings.rs` owns default bindings/help; `src/tui/mod.rs` owns command handling, model switching, provider runs, and status updates; `src/tui/render_header.rs` owns prompt-border text.
- Tests are mostly colocated module tests, with broader user-visible integration regressions in `tests/foundation.rs`.

## Design Decisions for v1

1. Use a normalized project vocabulary: `default`, `low`, `medium`, `high`.
   - `default` means do not send an explicit provider reasoning field.
   - `low` / `medium` / `high` map to provider-native `reasoning.effort` where supported.
2. Persist one global non-secret setting in `~/.mc/settings.json`, e.g. `"thinking_level": "medium"`.
   - No CLI flag in v1 unless implementation discovers an existing settings-command pattern that needs parity; environment/flag expansion should be a follow-up because PRD accepts settings and TUI interaction.
3. Keep capability rules deterministic and local: support explicit reasoning only for `openai-codex` models matching the existing `supports_reasoning_effort` rule (`gpt-5*` and `o*`) unless source inspection during implementation reveals catalog metadata for reasoning support.
   - Custom providers and unsupported/unknown models omit reasoning fields.
4. Resolve an effective level per provider/model before each run and after model changes.
   - Invalid persisted values fail settings parsing or fall back with a bounded diagnostic; choose one behavior and document it. Prefer strict parse for unknown strings and safe `default` when the level is valid but unsupported by the active model.
5. Do not expose hidden reasoning, summaries, encrypted reasoning payloads, or raw provider payloads. This feature controls effort only.

## Task 1 — Add typed thinking-level domain and capability helpers

### What

Add a small typed model for thinking levels and provider/model support rules, then use it as the single source of truth for settings, provider requests, and TUI cycling.

Suggested shape:

- `ThinkingLevel`: `Default`, `Low`, `Medium`, `High` with serde snake_case, display labels, parse/`as_str`, stable cycling order.
- `ThinkingSupport` or helper functions:
  - `available_thinking_levels(provider, model) -> Vec<ThinkingLevel>`
  - `resolve_thinking_level(provider, model, selected) -> EffectiveThinkingLevel`
  - `supports_explicit_reasoning(provider, model) -> bool`
- Put the type where it will not create circular dependencies. Good candidates:
  - `src/model_catalog.rs` if capabilities are model-centric, or
  - a new internal module `src/thinking.rs` referenced by config/model_catalog/providers/TUI.

### References

- `src/model_catalog.rs`
- `src/config/mod.rs`
- `src/providers/openai.rs` existing `supports_reasoning_effort`
- `src/lib.rs` only if a new internal module must be declared; avoid public exports unless external-use evidence appears.

### Acceptance Criteria

- The v1 vocabulary is exactly `default`, `low`, `medium`, `high` and has deterministic display labels.
- Supported Codex reasoning models expose `default`, `low`, `medium`, `high` in stable order.
- Unsupported providers/models expose only `default` or no configurable choices; implementation chooses one representation and uses it consistently.
- Existing hard-coded provider support logic is not duplicated with divergent behavior.

### Guardrails

- Do not add a dependency.
- Do not broaden provider support for custom providers without explicit capability evidence.
- Do not expose or persist reasoning content; only level labels are handled.
- Do not make model catalog discovery required for offline fallback.

### Verification

- Add unit tests for parsing/display, support rules, cycling order, unsupported fallback, and current `gpt-5*`/`o*` support behavior.
- Targeted command: `cargo test thinking` or the exact module-test filter introduced by the implementation.

## Task 2 — Persist and resolve selected thinking level through settings/config

### What

Add a non-secret settings field and effective config plumbing so print, shell, and TUI runs all see the same selected/effective thinking level.

Implementation details to plan during coding:

- Add `thinking_level: Option<ThinkingLevel>` to `Settings` with `#[serde(default, skip_serializing_if = "Option::is_none")]`.
- Add the selected value to `EffectiveConfig` or a resolver reachable from runtime construction.
- Add a helper like `set_selected_thinking_level(paths, level)` using `update_settings_preserving_unknown_top_level_fields` so TUI cycling preserves unknown settings fields.
- Ensure `write_settings` and unknown-field-preserving update explicitly insert/remove `thinking_level`, similar to `selected_primary_agent` / `disabled_skills`.
- Define settings behavior for invalid JSON values. Prefer serde rejection with a clear config error for unsupported strings, while capability mismatch falls back safely at runtime.

### References

- `src/config/mod.rs`
- `README.md` configuration section
- Existing tests in `src/config/mod.rs` around settings defaults, preservation, and secret hygiene.

### Acceptance Criteria

- Missing setting defaults to `default` / no explicit reasoning.
- Valid setting persists and round-trips as a non-secret string.
- Unknown top-level settings survive thinking-level updates.
- Secret-like auth fields remain ignored and are not copied into settings/session output.
- `EffectiveConfig` can provide selected thinking level to all runtime modes without requiring TUI.

### Guardrails

- Do not store provider credentials, account IDs, bearer headers, raw provider request bodies, or hidden reasoning in settings.
- Do not add a CLI flag unless a small local pattern makes it necessary; if added, update README and tests for config precedence.
- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` while touching config.

### Verification

- Add config unit tests for default parse, valid parse, invalid value error, persistence, unknown-field preservation, and no-secret behavior.
- Targeted command: `cargo test config::tests::thinking` or matching exact test filters.

## Task 3 — Carry effective thinking level through agent/provider requests

### What

Extend typed request plumbing so each assistant turn carries the effective thinking level and providers serialize it only when supported.

Implementation outline:

- Add an optional/effective field to `ProviderRequest`, e.g. `thinking_level: Option<ThinkingLevel>` where `None`/`Default` means no explicit provider field.
- Add a builder method like `with_thinking_level(...)`.
- Add a field to `AgentSession` or `AgentRunRequest` so runtime code can resolve the selected level before provider calls.
- Update `AgentSession` constructors and call sites from CLI/TUI/session-title paths carefully; tests may require defaults.
- In `src/providers/openai.rs`, replace `insert_default_reasoning(&mut body, model)` with conditional serialization from `request.thinking_level` and capability check:
  - Codex supported + `low|medium|high` => `"reasoning": {"effort": "..."}`.
  - Codex supported + `default`/none => omit `reasoning`.
  - Unsupported => omit `reasoning`.
- Keep OpenAI-compatible chat-completions/custom provider bodies free of reasoning fields unless explicit support is later added.

### References

- `src/agent.rs`
- `src/agent_runner.rs`
- `src/providers/request.rs`
- `src/providers/openai.rs`
- Provider tests in `src/providers/*`.
- `src/session_titles/*` if it constructs agent/provider requests for title generation.

### Acceptance Criteria

- `--print`, classic shell, and TUI assistant runs use the same effective thinking resolution.
- Provider request bodies include `reasoning.effort` only for supported `openai-codex` models and selected `low|medium|high`.
- Provider request bodies omit reasoning for `default`, custom providers, unsupported models, and continuation requests where the effective level is default/unsupported.
- Existing encrypted reasoning include/continuation behavior remains unchanged.
- No raw reasoning content is exposed or persisted.

### Guardrails

- Preserve blocking/synchronous runtime; do not introduce async.
- Preserve provider continuation ordering and `reasoning.encrypted_content` propagation.
- Do not change tool-call, session, or context safety boundaries.
- Avoid widening public crate exports.

### Verification

- Add provider body unit tests for supported `low`, `medium`, `high`, `default` omission, unsupported model omission, and custom provider omission.
- Add agent/request tests that the selected/effective level is attached for initial and continuation requests if existing test doubles make that practical.
- Targeted command: `cargo test providers::` plus any exact agent tests added.

## Task 4 — Integrate TUI display, `Alt-T` cycling, and persistence

### What

Add Mission Control display-only state for selected/effective thinking level, render it next to the prompt-border provider/model text, and implement `Alt-T` cycling that persists to settings without submitting or mutating the prompt.

Implementation outline:

- Add fields to `MissionControlState` for selected/effective thinking display, available levels, and optionally a non-secret fallback notice.
- Initialize these fields in `MissionControlApp::new` from `EffectiveConfig` and capability helpers.
- Add `TuiAction::CycleThinkingLevel` in `src/tui/keybindings.rs` with `KeyCode::Char('t')` plus `KeyModifiers::ALT`; do not accept plain lowercase `t` or uppercase `T` because those remain prompt text.
- Add `InputAction::ThinkingLevelSelectionChanged(ThinkingLevel)` or handle directly if state can persist through `mod.rs`.
- In `src/tui/mod.rs`, persist the selected level via the config helper, update state immediately, and show a bounded status/toast diagnostic when unsupported or only `default` is available.
- Recompute effective/available thinking levels after `/model` selection and settings persistence succeeds.
- Decide whether a running prompt locks the level displayed for that run. Recommended: provider run captures the effective level at submit time; TUI may allow cycling for the next run but status should distinguish current running level if practical. Simpler guarded v1: reject cycling while a prompt is running with a clear status (`cannot change thinking while a prompt is running`) unless PRD acceptance requires running display plus next-run cycling.
- Update `src/tui/render_prompt.rs` to include `Thinking: <label>` next to the existing prompt-border provider/model text; keep provider/model/thinking out of the footer.
- Update help text to document `Alt-T`.

### References

- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/keybindings.rs`
- `src/tui/mod.rs`
- `src/tui/render_header.rs`
- `src/tui/render.rs`
- Ratatui/crossterm versions: `Cargo.toml` uses `ratatui = 0.30`, `crossterm = 0.29`.

### Acceptance Criteria

- Mission Control shows the effective thinking level while idle and while a prompt is running.
- `Alt-T` cycles through valid levels in stable order, updates visible selection immediately, persists to settings, and does not submit or edit prompt text.
- Unsupported/no-configurable models produce a bounded diagnostic and do not fake a state change.
- Model changes recompute valid levels and visibly fall back if the prior selected level is invalid/unsupported.
- `Alt-T` does not conflict with `Shift-Tab`, autocomplete, modals, prompt editing, cancellation, or layout shortcuts.
- TUI state remains display-only and is not serialized into JSONL sessions.

### Guardrails

- Do not make TUI required for print/shell/provider/session behavior.
- Do not persist focus/layout/render state or transient cycling UI into sessions.
- Do not increase channel capacity/event-drain loops for this feature.
- Do not print raw control sequences or secret-bearing payloads.

### Verification

- Unit tests for keybinding uniqueness including new `Alt-T`.
- Input tests proving `Alt-T` returns the expected action, does not alter prompt text, is ignored or diagnostic under modals/unsupported states, and coexists with `Shift-Tab`.
- State tests for cycling, model-change recomputation, invalid persisted fallback, and diagnostics.
- Render/TestBackend tests for prompt-border containing `Thinking: ...`.
- Manual later: `cargo run --bin magi-code -- --tui`, press `Alt-T`, verify terminal delivery, cycling order, unsupported diagnostic, no prompt mutation, and no conflict with `Shift-Tab`.

## Task 5 — Keep context/cache/session behavior intentional

### What

Ensure reasoning level affects provider output deterministically without leaking into unintended durable artifacts.

Implementation outline:

- Inspect context cache key construction and include effective thinking level if cached context/provider-output assumptions depend on provider request input. If the cache only stores repository context independent of model output, document no change with a test if feasible.
- Inspect session JSONL writes in `src/agent.rs` and `src/sessions/*`; do not serialize transient TUI state.
- If adding any run metadata, persist only non-secret selected/effective level and only if there is an explicit source-of-truth need. Preferred v1: settings only, no session event additions.

### References

- `src/context/*`
- `src/sessions/*`
- `src/agent.rs` `record_context_cache` and session event calls.
- `src/tui/AGENTS.md` session/display-state anti-patterns.

### Acceptance Criteria

- JSONL sessions continue to contain normal user/assistant/tool events only.
- Settings remains the only persistence location for selected thinking level.
- Cache behavior is reviewed and adjusted only if technically necessary.

### Guardrails

- Do not serialize TUI focus/cycling/layout state.
- Do not persist provider payloads, hidden reasoning, or encrypted reasoning content beyond existing provider continuation/session behavior.

### Verification

- Add or update tests only if code changes in cache/session paths.
- Otherwise include code-inspection evidence in implementation final response.

## Task 6 — Documentation updates

### What

Document the setting, vocabulary, TUI display/cycling behavior, provider support limits, fallback behavior, and hidden-reasoning boundary.

### References

- `README.md` configuration section and Mission Control TUI section.
- `docs/prd/0040-model-thinking-level-control.md` only if implementation completes PRD status later; not part of this implementation unless requested.

### Acceptance Criteria

- README example settings includes `thinking_level`.
- README documents `default`, `low`, `medium`, `high`; `default` means no explicit provider reasoning parameter.
- README documents current v1 support as `openai-codex` reasoning-capable models only; custom providers omit unsupported fields.
- Mission Control docs mention `Alt-T` and prompt-border display.
- Docs explicitly state this does not expose chain-of-thought or hidden reasoning.

### Guardrails

- Do not document unsupported providers/models as supported.
- Do not mention an in-repo `mc` binary; use `magi-code` only.
- Do not expose secrets or example credentials.

### Verification

- Read README sections after edit for consistency and binary naming.
- `cargo fmt --check` is unaffected by docs but remains part of full verification.

## Task 7 — Full verification and regression checks

### What

Run targeted checks first, then broader repository verification.

### References

- `Cargo.toml`
- `tests/foundation.rs`
- Module tests touched above.

### Acceptance Criteria

- All new and existing relevant unit tests pass.
- Formatting passes.
- Full test suite passes or failures are documented as unrelated with evidence.
- No clippy-only changes are required unless `cargo clippy -- -D warnings` is explicitly included by implementer; project command list recommends it but user verification commands here are fmt/check/test.

### Verification Commands

Recommended sequence:

1. Targeted tests while implementing:
   - `cargo test thinking`
   - `cargo test config::tests::thinking`
   - `cargo test providers::`
   - `cargo test tui::`
2. Full requested verification:
   - `cargo fmt --check`
   - `cargo check`
   - `cargo test`
3. Optional quality gate if time permits:
   - `cargo clippy -- -D warnings`
4. Manual TUI smoke after automated checks:
   - `cargo run --bin magi-code -- --tui`
   - Verify prompt-border `Thinking`, `Alt-T` cycling, unsupported diagnostic, model-change fallback, and no conflict with `Shift-Tab`.

## ADR Recommendation

No ADR is recommended if implementation stays within this plan: a new enum/settings field, deterministic model capability helper, provider request plumbing, and TUI keybinding/status changes. Create an ADR only if implementation introduces a significant provider capability architecture, changes the persistent settings schema in a non-forward-compatible way, adds external dependencies, or redesigns model discovery/selection semantics.

## Risks and Open Questions

- **Provider field shape risk:** Existing Codex request code uses `reasoning.effort`; confirm against current provider behavior during provider body tests. Custom OpenAI-compatible chat-completions should omit reasoning in v1.
- **Crossterm Alt-T delivery:** Tests must confirm `Alt-T` maps to the thinking-cycle action while plain lowercase `t` and uppercase `T` remain prompt text; real-TTY smoke should verify terminal delivery.
- **Running prompt behavior:** PRD wants status while running; decide whether cycling during a run affects next run or is blocked. Safer v1 is to block changes while running unless acceptance is interpreted as requiring next-run cycling.
- **Global vs per-model persistence:** PRD leaves this open. Plan chooses global setting with per-model fallback for smallest implementation.
- **Invalid persisted value behavior:** Prefer strict serde error for unknown strings; safe fallback applies when a valid selected level is unsupported by the current model.

## Self-Review

- The plan modifies exactly the expected surfaces from PRD-0040: settings/config, model capability, provider serialization, agent request plumbing, TUI state/input/render/help, README, and tests.
- It avoids production-code implementation and preserves repository constraints: blocking runtime, no new dependencies, no widened safety boundaries, no TUI state serialization, no hidden reasoning exposure, no `mc` binary references.
- Verification is objective and includes automated module/full commands plus the required manual real-TTY smoke.
