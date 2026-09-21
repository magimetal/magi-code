# Implementation Plan: OpenAI Codex Dynamic Model Catalog, Cache, and `/model` UX

## Objective

Implement PRD-0015 and ADR-0011 for OpenAI Codex only: discover account-available `openai-codex` models from the authenticated provider surface, cache non-secret catalog data under `MC_HOME`/`~/.mc/cache`, optionally enrich display metadata from `models.dev`, and add `/model` direct switching plus a Mission Control TUI modal picker.

## Constraints and Source Requirements

- Product scope: `docs/prd/0015-openai-codex-dynamic-model-discovery-model-selection.md`.
- Architecture constraints: `docs/adr/0011-dynamic-provider-model-catalog-discovery.md`.
- Required project guidance read before implementation: root `AGENTS.md`, `AGENTS_CUSTOM.md`, `docs/AGENTS.md`, `src/AGENTS.md`, `src/providers/AGENTS.md`, `src/cli/AGENTS_CUSTOM.MD`, `src/tui/AGENTS.md`, and any newly discovered child AGENTS files in touched trees.
- Rust 2021, synchronous/blocking runtime. Do not introduce Tokio or async catalog fetching.
- Ratatui observed version: `ratatui = 0.30`, `crossterm = 0.29`; use APIs compatible with these versions.
- Do not implement dynamic model discovery for `openai` or any other provider in this iteration.
- Do not persist OAuth access tokens, refresh tokens, API keys, authorization headers, account IDs, JWT payloads, raw credential-bearing provider responses, or raw provider error bodies in the cache, logs, tests, or docs.
- Provider selection remains as-is. `/model openai-codex/<model-name>` changes only the active model for the current selected provider; reject other provider IDs for this PRD.
- Persistence decision for this plan: every successful classic CLI direct switch and every successful TUI direct/modal selection updates the active interactive session model and persists `settings.model` by default through existing `read_settings`/`write_settings` semantics. Preserve unrelated settings and do not change provider, credentials, session ID, transcript contents, tool state, cwd, or TUI display state. Existing CLI/env precedence for the current process remains unchanged except that the active interactive session model is updated immediately.
- ADR-0011 no-cache fallback is mandatory: when live discovery fails and no usable cache exists, `/model` listing/selection must return an actionable diagnostic and cannot validate new choices; normal provider submission continues through the current configured/default model path. Do not rewrite settings, provider config, or active model solely because discovery failed.
- TUI responsiveness is mandatory: no-argument `/model` must not block the render/input loop on network I/O. Use a fresh cache immediately, or start discovery through an existing/new background worker event path, show loading/status, and open or update the modal when results or failure arrive.
- Documentation governance is mandatory: PRD-0015 must be moved from Draft to Active by a separate `DOCUMENT_AUTHORING` dispatch before code execution starts, and moved to Completed/complete only after verified implementation.

## Current Code Anchors

- Provider constants/exports/tests: `src/providers/mod.rs`.
- OpenAI/Codex transport and headers: `src/providers/openai.rs`.
- HTTP abstraction: `src/providers/transport.rs`.
- Provider/model selection: `src/providers/request.rs`, `src/config/mod.rs`.
- Runtime paths/settings: `src/config/mod.rs`, `src/persistence.rs`.
- Slash command registry: `src/commands/mod.rs`.
- Classic interactive shell command flow: `src/shell.rs`, `src/cli/interactive.rs`.
- TUI app command flow: `src/tui/mod.rs`.
- TUI display state/input/rendering: `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/render.rs`, `src/tui/render_prompt.rs`, `src/tui/keybindings.rs`, `src/tui/autocomplete.rs`.
- User docs: `README.md`.
- Integration smoke tests: `tests/foundation.rs`; module-local unit tests are preferred for most of this change.

## Phase 1 — Research provider and metadata endpoints

### Task 1.1: Identify the OpenAI Codex model discovery endpoint and schema

- **What:** Determine the exact authenticated Codex provider endpoint, HTTP method, headers, request body (if any), response schema, pagination behavior, and error shapes needed to list account-available models. Capture evidence in implementation notes or code comments near the provider implementation.
- **References:** `src/providers/openai.rs`, `src/providers/transport.rs`, `docs/prd/0015-openai-codex-dynamic-model-discovery-model-selection.md`, `docs/adr/0011-dynamic-provider-model-catalog-discovery.md`.
- **Acceptance criteria:**
  - Implementation uses an endpoint/schema verified by source inspection, captured traffic supplied by the maintainer, or authoritative documentation.
  - Codex model discovery uses the existing `openai-codex` OAuth/access-token auth semantics: bearer token, `chatgpt-account-id`, `originator: pi`, and required Codex beta headers if the discovered endpoint requires them.
  - Discovery does not use `OPENAI_API_KEY`, `MC_API_KEY`, `--api-key`, or `https://api.openai.com/v1/responses`.
- **Guardrails:**
  - Do not guess the endpoint. If it remains unknown, stop implementation and report the blocker.
  - Do not add real response fixtures containing account IDs or credentials.
- **Verification:**
  - Add provider unit tests with synthetic sanitized responses proving URL/method/header/body construction and response parsing.
  - Run targeted tests later: `cargo test providers::tests::codex_model_catalog` (or the exact test names added).

### Task 1.2: Research optional `models.dev` enrichment shape

- **What:** Determine the stable non-secret fields available from `models.dev` for OpenAI/Codex model metadata and how to map them by model ID/name.
- **References:** new catalog/enrichment module from Phase 2, `README.md`, PRD-0015 acceptance criteria.
- **Acceptance criteria:**
  - Implementation treats provider-discovered availability as authoritative.
  - Enrichment is optional and failure-tolerant.
  - Cached/displayed metadata is conservative when a field is absent or ambiguous.
- **Guardrails:**
  - Do not block model selection on `models.dev` availability.
  - Do not display cost/context claims unless the source field is clearly mapped.
- **Verification:**
  - Add unit tests where enrichment succeeds, is absent, and fails while provider models remain selectable.

## Phase 2 — Catalog domain types and cache

### Task 2.1: Add typed model catalog records and IDs

- **What:** Introduce a small provider-neutral catalog domain module for stable IDs (`provider/model-name`), provider name, unqualified model name, fetched timestamp, freshness status, and optional display metadata. Keep the implementation OpenAI Codex-only at the provider capability boundary.
- **References:** likely new `src/providers/catalog.rs` or `src/model_catalog.rs`; exports in `src/providers/mod.rs` or `src/lib.rs` only if external callers require them; `src/providers/request.rs` for current provider/model conventions.
- **Acceptance criteria:**
  - `ModelId` parsing accepts exactly one non-empty provider segment and one non-empty model segment separated by `/`.
  - `openai-codex/<model-name>` parses to provider `openai-codex` and model `<model-name>`.
  - Unsupported providers and malformed strings return typed/actionable errors.
  - No public export is added unless another file imports it; any new export has at least one outside-file import.
- **Guardrails:**
  - Do not change the unqualified model string passed to provider request bodies.
  - Do not generalize provider discovery beyond what OpenAI Codex needs.
- **Verification:**
  - Unit tests for valid IDs, missing slash, empty provider, empty model, extra unsupported provider, and display formatting.
  - Run targeted tests later: `cargo test model_catalog` or exact module test names.

### Task 2.2: Implement versioned, non-secret cache storage

- **What:** Add cache helpers for `McPaths.cache/model-catalog/`, with one provider-scoped JSON file such as `openai-codex.json`. Store a schema version, provider, sanitized entries, fetched timestamp, expiry/freshness metadata, optional enrichment metadata, and no secrets. Use existing atomic writes.
- **References:** `src/config/mod.rs`, `src/persistence.rs`, `docs/adr/0011-dynamic-provider-model-catalog-discovery.md`.
- **Acceptance criteria:**
  - Cache path is derived from `McPaths.cache` and respects `MC_HOME`.
  - Cache write uses `persistence::atomic_write` or an equivalent atomic helper.
  - Cache read validates schema version, provider match, and entry shape.
  - Corrupt/unreadable cache fails gracefully without replacing a usable in-memory result.
  - Serialized cache text does not contain `authorization`, `access`, `refresh`, `api_key`, `accountId`, `chatgpt-account-id`, or raw provider response payloads.
- **Guardrails:**
  - Do not store account IDs even if required for live request headers.
  - Do not reuse private auth-file permission logic as a substitute for cache redaction.
  - Do not allow path traversal through provider names.
- **Verification:**
  - Unit tests with temporary `McPaths::from_root` for `MC_HOME`/cache placement, atomic write/read round trip, schema mismatch, corrupt JSON, freshness calculations, provider path sanitization, and serialized secret-string absence.
  - Run targeted tests later: `cargo test config::tests::model_catalog_cache` or exact names.

### Task 2.3: Define freshness and fallback semantics

- **What:** Implement a catalog service result type that distinguishes fresh live data, stale cached data used after live failure, cache-only fallback, and no usable catalog, including ADR-0011 behavior when discovery fails and no cache is available.
- **References:** new catalog service module; `src/config/mod.rs`; ADR-0011 invalidation/offline behavior.
- **Acceptance criteria:**
  - Default provider availability TTL is 24 hours unless implementation research produces a stronger reason.
  - Live success replaces the cache.
  - Network/timeout/rate-limit/offline failures use last valid cache if present and mark it stale for CLI/TUI diagnostics.
  - Auth failures do not replace the cache and return an actionable provider-specific diagnostic; use cache only if the UX explicitly accepts stale fallback for that command path.
  - Live failure with no cache returns an actionable error naming `openai-codex`, the failed discovery condition, and a next step.
  - With no usable cache, `/model` listing/selection cannot validate new choices and must not switch or persist a newly requested model.
  - With no usable cache, normal provider submission remains available through the current configured/default model path, without rewriting settings/provider/active model solely because discovery failed.
- **Guardrails:**
  - Do not silently fall back without surfacing staleness.
  - Do not rewrite settings when the configured model is absent from a fresh catalog.
  - Do not rewrite settings, provider selection, or active session model solely because live discovery failed.
- **Verification:**
  - Unit tests for fresh live success, live failure with stale cache, live failure without cache/no validation allowed, corrupt cache plus live failure, auth failure, configured-current-model absent from fresh catalog, and normal provider submission path remaining unchanged after no-cache discovery failure.

## Phase 3 — OpenAI Codex discovery and optional enrichment

### Task 3.1: Add OpenAI Codex catalog discovery capability

- **What:** Implement a discovery method/service that uses `ProviderCredential::OAuth` for `openai-codex`, builds the researched HTTP request, dispatches via blocking `HttpTransport`, and parses sanitized catalog entries.
- **References:** `src/providers/openai.rs`, `src/providers/transport.rs`, `src/config/mod.rs`, `src/providers/mod.rs`.
- **Acceptance criteria:**
  - Discovery only accepts `AuthState::Ready`/`ProviderCredential::OAuth` for `openai-codex`.
  - Discovery request preserves Codex auth/header separation from standard OpenAI Responses API.
  - Parser extracts model names/IDs into sanitized entries and ignores secret-adjacent fields.
  - Error messages are actionable and redacted.
- **Guardrails:**
  - Do not route OAuth tokens to `OPENAI_RESPONSES_URL`.
  - Do not log raw failed response bodies if they may contain secret-bearing details; use existing redaction patterns in `transport.rs`.
  - Keep transport synchronous.
- **Verification:**
  - Provider unit tests with a capturing/fake transport for request construction.
  - Parser unit tests with synthetic sanitized JSON covering success, empty list, unknown extra fields, malformed entries, and provider errors.

### Task 3.2: Add optional `models.dev` enrichment

- **What:** Add a small enrichment fetch/merge path that augments provider entries with context window, cost, modality, or description when available.
- **References:** new catalog/enrichment module; `src/providers/transport.rs` if reusing HTTP abstraction; `README.md` for user-facing statement.
- **Acceptance criteria:**
  - Provider availability remains authoritative.
  - Enrichment data is cached separately or clearly marked independently stale in the same provider cache schema.
  - Enrichment failure leaves ID/name-only model selection functional.
- **Guardrails:**
  - Do not use `models.dev` as the allowed-model list.
  - Do not display stale/ambiguous pricing as exact billing truth.
- **Verification:**
  - Unit tests for matching by model name, missing metadata, stale metadata, and enrichment network failure.

## Phase 4 — Slash command parsing and classic interactive CLI behavior

### Task 4.1: Reintroduce `/model` in the command registry

- **What:** Extend `BuiltInCommand`/`CommandKind` so `/model` is a supported slash command with help/autocomplete only after its behavior exists in both classic interactive CLI and TUI.
- **References:** `src/commands/mod.rs`, `src/shell.rs`, `src/tui/mod.rs`, `src/tui/autocomplete.rs`, `src/tui/keybindings.rs`.
- **Acceptance criteria:**
  - Registry lists `new`, `quit`, and `model` in stable order.
  - `/model` is not treated as an unknown command.
  - Removed commands (`/login`, `/logout`, `/session`, `/resume`, `/skill:*`) remain unsupported.
- **Guardrails:**
  - Do not reintroduce unrelated removed slash commands.
  - Do not send invalid `/model` input to the provider as a prompt.
- **Verification:**
  - Update command registry tests and shell line-handler tests.

### Task 4.2: Implement direct model switch in classic interactive CLI

- **What:** In `handle_builtin` or a narrow command handler, support `/model openai-codex/<model-name>` by validating against the live-or-cached catalog, updating `ShellState.model`, and persisting `settings.model` by default through existing settings read/write semantics. For no argument, return usage guidance.
- **References:** `src/shell.rs`, `src/cli/interactive.rs`, `src/config/mod.rs`, catalog service module.
- **Acceptance criteria:**
  - `/model openai-codex/<available-model>` switches the active model for subsequent prompts.
  - `/model` with no argument in classic non-TUI returns usage text including `provider/model-name` and an `openai-codex/<model-name>` example shape.
  - Malformed IDs, unsupported providers, and unavailable models return diagnostics and are recorded as session diagnostic events.
  - Successful direct switch updates the active interactive session model for subsequent prompts and persists only `settings.model` by default.
  - Settings writes use existing `read_settings`/`write_settings`, preserve unrelated settings, and do not change CLI/env precedence for the current process except active interactive session state.
  - Direct switch does not change provider selection, credentials, session ID, transcript contents, tool state, cwd, or any TUI state.
  - If live discovery fails and no usable cache exists, direct switch returns the ADR-0011 diagnostic, does not validate the requested new choice, does not update active model, and does not write settings.
- **Guardrails:**
  - Do not validate against hardcoded Codex model names.
  - Do not perform provider fetches inside rendering code or prompt submission paths unrelated to `/model`.
  - Do not require TUI for classic CLI behavior.
- **Verification:**
  - Unit tests for no-argument usage, valid switch updating `ShellState.model`, valid switch persisting only `settings.model`, unrelated settings preservation, invalid shape, unsupported provider, unavailable model, stale-cache warning text, no-cache discovery failure/no validation/no persistence, no prompt submission, and provider/credentials/session/transcript/tool-state/cwd invariants.
  - Integration/foundation coverage if public behavior warrants it.

## Phase 5 — Mission Control TUI `/model` behavior and modal

### Task 5.1: Route TUI `/model` commands before provider submission

- **What:** Extend `MissionControlApp::submit` to handle `/model` specially. With an argument, perform the same validation/direct switch as the classic shell, update `MissionControlState.model/status`, and persist `settings.model` by default. With no argument, open from fresh cache immediately when available or start catalog discovery through a background worker/event path so render/input remain responsive.
- **References:** `src/tui/mod.rs`, `src/tui/state.rs`, `src/shell.rs`, catalog command helper from Phase 4.
- **Acceptance criteria:**
  - `/model openai-codex/<available-model>` switches directly without opening the modal or creating a provider worker, updates the active session model, and persists only `settings.model` by default.
  - `/model <bad-value>` reports a command diagnostic via `TuiEvent::Error`/session diagnostic and does not submit to provider.
  - `/model` no-argument never performs blocking provider discovery on the render/input loop.
  - `/model` no-argument uses a fresh cache immediately if present; otherwise it sets loading/status state and dispatches discovery through a background worker/event path.
  - Background discovery success opens or updates the modal with results; background failure with stale cache marks the list stale; background failure with no usable cache shows an actionable diagnostic instead of an empty modal.
  - No-cache discovery failure cannot validate a newly requested model and must not update active model or settings, while normal provider submission remains available with the current configured/default model.
  - Active runs reject model switching/opening with a clear status/error if changing the model during a provider call would be unsafe.
- **Guardrails:**
  - Do not put provider fetch/auth/cache logic in TUI render or reducer code.
  - Do not run blocking network discovery in submit/render/input paths that would freeze drawing or keystrokes; use the worker/event mechanism.
  - Do not persist TUI modal state to sessions/provider payloads or settings.
- **Verification:**
  - TUI app tests proving direct switch creates no modal/provider chat worker, persists only `settings.model`, invalid model creates diagnostic, no-arg fresh-cache opens modal immediately, no-arg cache-miss starts background discovery and leaves input/render responsive, loading/status state is shown, discovery success updates/opens modal, discovery failure without cache shows actionable diagnostic/no empty modal/no persistence, active-run rejection, and state model/status update.

### Task 5.2: Add display-only modal state and input reducer behavior

- **What:** Add a `ModelPickerState` or equivalent inside `MissionControlState` with entries, selected index, scroll offset, current model ID, stale/error notice, and optional metadata display strings. Add reducer methods for open, close, up/down, select, and scroll clamping.
- **References:** `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/keybindings.rs`.
- **Acceptance criteria:**
  - Up/Down moves selection and keeps it visible.
  - Enter selects the highlighted model and returns an action that `MissionControlApp` can apply.
  - Escape cancels without changing the active model.
  - Selection/scroll clamps correctly for empty, one-item, and many-item lists.
  - Current model is visually/statefully marked.
- **Guardrails:**
  - Render code must not mutate business state.
  - Do not let autocomplete consume Up/Down/Enter while the model modal is active.
  - Preserve existing prompt/autocomplete/help behaviors when no modal is active.
- **Verification:**
  - Unit tests for reducer methods and `input::handle_key_with_viewports` modal priority: Up, Down, Enter, Escape, small terminal/visible height clamping, empty list behavior.

### Task 5.3: Render the modal

- **What:** Add a centered overlay in the TUI draw path showing title, current provider/model, stale/cache notice if applicable, a scrollable list of model IDs/names, and concise metadata such as context/cost when available.
- **References:** `src/tui/render.rs`, `src/tui/render_prompt.rs` or a new `src/tui/render_model_picker.rs`, `src/tui/theme.rs`, `src/tui/layout.rs`.
- **Acceptance criteria:**
  - Modal overlays existing UI with `Clear` and project Matrix styling.
  - Current model is obvious.
  - Highlighted row is obvious.
  - List scrolls when entries exceed visible height.
  - Very small terminals degrade without panics.
- **Guardrails:**
  - Do not print raw provider payloads or secrets.
  - Do not require mouse-only interactions.
  - Keep render deterministic and full-frame.
- **Verification:**
  - Unit/render tests using Ratatui `TestBackend` patterns already present in `src/tui/render.rs` for modal title, current model marker, selected row, stale notice, and scroll behavior.

## Phase 6 — Settings, documentation, governance, and dead-code cleanup

### Task 6.1: Preserve provider/model precedence and persistence semantics

- **What:** Ensure every successful classic CLI direct switch, TUI direct switch, and TUI modal selection updates the active interactive session and persists `~/.mc/settings.json` `model` by default without overriding CLI/env precedence unexpectedly on the current process.
- **References:** `src/config/mod.rs`, `src/shell.rs`, `src/tui/mod.rs`, README configuration precedence section.
- **Acceptance criteria:**
  - Existing `--provider`/`--model`, `MC_PROVIDER`/`MC_MODEL`, and settings precedence tests still pass.
  - Active interactive session model changes immediately after successful selection even when the process originally used CLI/env overrides.
  - Durable persistence writes only `settings.model` through `read_settings`/`write_settings` and preserves unrelated fields such as `no_color`, `context`, provider, and any unknown/forward-compatible settings fields supported by the existing settings representation.
  - `/model` does not mutate credentials, provider auth state, provider selection, session ID, transcript contents, tool state, cwd, or TUI focus/scroll/modal state.
  - No-cache discovery failure does not write settings or change the active model.
- **Guardrails:**
  - Do not silently change provider selection.
  - Do not persist TUI-only focus/scroll/modal state.
  - Do not rewrite settings as a side effect of discovery failure, cache corruption, or an unavailable requested model.
- **Verification:**
  - Unit tests for classic CLI successful switch persistence, TUI direct switch persistence, TUI modal selection persistence, settings preservation/unrelated field retention, CLI/env precedence unchanged for process config while active session model updates, no mutation of provider/credentials/session/transcript/tool-state/cwd/TUI state, and no settings write on no-cache discovery failure.

### Task 6.2: Complete documentation governance before and after implementation

- **What:** Move PRD-0015 through its required lifecycle using a separate `DOCUMENT_AUTHORING` dispatch: Draft -> Active before any code execution, then complete/mark completed after verified implementation. Cross-link PRD-0015 and ADR-0011 as needed in their index tables.
- **References:** `docs/prd/0015-openai-codex-dynamic-model-discovery-model-selection.md`, `docs/prd/README.md`, `docs/adr/0011-dynamic-provider-model-catalog-discovery.md`, `docs/adr/README.md`.
- **Acceptance criteria:**
  - Before implementation starts, PRD-0015 status is Active and the PRD index reflects that state.
  - After implementation verification passes, PRD-0015 is completed/closed according to the PRD document-authoring workflow and the PRD index reflects closure.
  - ADR-0011 remains Accepted and is cross-linked from PRD-0015 or related indexes where the documentation workflow requires it.
- **Guardrails:**
  - Do not perform PRD status edits in `CODE_WRITING_EXECUTION`; dispatch `DOCUMENT_AUTHORING` for governance changes.
  - Do not mark PRD-0015 complete until implementation and verification evidence exist.
- **Verification:**
  - Re-read PRD-0015 and `docs/prd/README.md` after each DOCUMENT_AUTHORING dispatch and confirm status/index consistency.

### Task 6.3: Update user-facing docs

- **What:** Update README to describe dynamic OpenAI Codex discovery/cache, `/model openai-codex/<model-name>`, TUI no-argument modal, classic no-argument usage, cache/stale behavior, and OpenAI Codex-only first scope.
- **References:** `README.md`, PRD-0015, ADR-0011.
- **Acceptance criteria:**
  - README slash command list includes `/model` alongside `/new` and `/quit`.
  - Runtime files section documents `~/.mc/cache/model-catalog/` and no-secret cache guarantee.
  - Auth docs clarify Codex discovery uses provider-keyed OAuth, not API keys.
  - Examples use placeholder model names only.
- **Guardrails:**
  - Do not describe `mc` as an in-repo binary.
  - Do not document real API tokens/account IDs or exact endpoint details if unstable/credential-adjacent.
- **Verification:**
  - Read README sections after edit and check examples align with implemented behavior.

### Task 6.4: Dead-code and export cleanup

- **What:** Remove or demote obsolete hardcoded Codex model-list/details helpers if any exist, and ensure new helpers are not exported unnecessarily.
- **References:** `src/providers/mod.rs`, `src/providers/openai.rs`, `src/lib.rs`, new catalog modules, command/TUI imports.
- **Acceptance criteria:**
  - `DEFAULT_CODEX_MODEL` may remain as runtime default/fallback, but no hardcoded list is authoritative for `/model` validation/display.
  - Every public export added for catalog/model command behavior has at least one import outside its defining file.
  - No unused helper remains solely for the old hardcoded model-info path.
- **Guardrails:**
  - Do not remove the runtime default unless product scope changes.
  - Do not hide warnings with `#[allow(dead_code)]` unless narrowly justified for test-only scaffolding.
- **Verification:**
  - Search checks: `grep -R "DEFAULT_CODEX_MODEL\|hardcoded\|gpt-5.5\|/model" -n src README.md tests` and inspect results.
  - `cargo clippy --all-targets --all-features -- -D warnings` in final verification.

## Phase 7 — Verification sequence for implementation TARS

Run targeted checks first, then broader checks. Exact module test filters may change with final names.

1. `cargo fmt --check`
2. `cargo test providers::tests::codex_model_catalog`
3. `cargo test model_catalog`
4. `cargo test commands::tests`
5. `cargo test shell::tests`
6. `cargo test tui::state::tests`
7. `cargo test tui::input::tests`
8. `cargo test tui::render::tests`
9. `cargo test config::tests`
10. `cargo test --test foundation`
11. `cargo test`
12. `cargo clippy --all-targets --all-features -- -D warnings`
13. Manual online smoke with isolated `MC_HOME` and Codex OAuth credentials:
    - Start classic interactive shell; run `/model openai-codex/<known-available-model>`; verify active session model changes, `settings.model` persists, unrelated settings remain unchanged, and provider/credentials/session/transcript/tool state/cwd remain unchanged; send a prompt and verify subsequent request uses the selected model.
    - Start Mission Control TUI; run `/model`; verify fresh cache opens immediately or cache miss shows loading while render/input remain responsive; verify modal opens/updates, current model is marked, arrows scroll, Enter selects and persists `settings.model`, Escape cancels without changing/persisting.
    - Restart and verify selected model persists through settings while CLI/env precedence still wins when explicitly supplied.
14. Manual no-cache fallback smoke:
    - In isolated `MC_HOME` with no model catalog cache, disable network or force discovery failure.
    - Verify classic `/model openai-codex/<new-model>` and TUI `/model` report an actionable `openai-codex` diagnostic, do not validate/switch/persist the new model, do not rewrite provider/settings/active model solely because discovery failed, and normal prompt submission still uses the current configured/default model path.
15. Manual stale-cache smoke:
    - In isolated `MC_HOME`, populate cache with a successful discovery.
    - Disable network or force discovery failure.
    - Verify `/model` uses stale cached entries with a clear stale diagnostic and no secret output.

## Likely Files Changed

- `src/providers/mod.rs`
- `src/providers/openai.rs`
- `src/providers/transport.rs` if a non-streaming JSON helper is needed
- New `src/providers/catalog.rs` or `src/model_catalog.rs`
- `src/config/mod.rs`
- `src/persistence.rs` only if cache atomic helper needs adjustment
- `src/commands/mod.rs`
- `src/shell.rs`
- `src/cli/interactive.rs` if shell command context needs catalog service injection
- `src/tui/mod.rs`
- `src/tui/state.rs`
- `src/tui/input.rs`
- `src/tui/keybindings.rs`
- `src/tui/render.rs`
- New `src/tui/render_model_picker.rs` if keeping modal rendering separate is cleaner
- `src/tui/render_prompt.rs` if autocomplete overlay behavior needs coordination
- `README.md`
- `tests/foundation.rs` if integration-visible behavior is added there

## Key Risks and Blockers

- **Unknown:** Exact OpenAI Codex model discovery endpoint/schema. This is a hard blocker until researched or supplied; do not guess.
- **Inferred:** Auth/account-ID handling may be credential-adjacent even when account ID is not a token. Keep it out of caches/logs.
- **Inferred:** TUI no-argument `/model` may trigger blocking network work. Mitigation is mandatory: use fresh cache immediately or background worker/event discovery with loading/status so render/input remain responsive.
- **Observed:** Persistence semantics are decided in this plan: successful CLI/TUI selections update active interactive session state and persist only `settings.model` by default through existing settings read/write, preserving unrelated settings and all non-model runtime state.
- **Observed:** Existing tests assert `/model` is unsupported. These must be updated in the same changeset that implements full CLI/TUI behavior.
