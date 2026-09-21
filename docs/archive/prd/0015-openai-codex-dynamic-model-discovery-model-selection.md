# PRD-0015: OpenAI Codex Dynamic Model Discovery and /model Selection

- **Status:** Completed
- **Date:** 2026-05-18
- **Author:** Magi Metal
- **Related:** [PRD-0001](0001-magi-code-cli-coding-agent-mvp.md), [PRD-0013](0013-slash-command-parity-clean-slate.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md), [ADR-0011](../adr/0011-dynamic-provider-model-catalog-discovery.md)
- **Supersedes:** N/A

## Problem Statement

`magi-code` currently supports provider/model selection, but OpenAI Codex model information is treated as static product knowledge. That forces maintainers to manually hardcode available model names and model metadata, while users may have account-specific Codex model access that changes independently of this repository.

Users need model selection to reflect the models available to their authenticated OpenAI Codex account. They also need a discoverable `/model` interaction that works in both interactive surfaces: direct typed switching everywhere, plus a keyboard-navigable Mission Control TUI picker when no model is supplied.

## User Stories

- As an OpenAI Codex user, I want `magi-code` to discover the models my account can use so that I am not limited to stale hardcoded model lists.
- As an interactive CLI user, I want to type `/model openai-codex/<model-name>` so that I can switch models without restarting the session.
- As a Mission Control TUI user, I want `/model` to open a modal listing available models and the current selection so that I can choose with arrow keys and Enter.
- As a user with many available models, I want the TUI model list to scroll so that all eligible models remain reachable.
- As a maintainer, I want model metadata cached under user runtime state so that repeated model selection is fast and avoids unnecessary provider calls.

## Scope

### In Scope

- OpenAI Codex (`openai-codex`) only for the first iteration; provider selection remains as-is.
- Fetch the account-available OpenAI Codex model list from the provider API using existing OpenAI Codex OAuth/access-token authentication.
- Cache discovered OpenAI Codex models and metadata under the user's `~/.mc` runtime data, using `MC_HOME` when set.
- Define cache behavior for successful refresh, stale reads, and provider/API failures so the user receives actionable feedback instead of silent fallback.
- Stop relying on manually hardcoded OpenAI Codex model names and model information as the source of truth for selection UI.
- Optionally enrich discovered models with non-secret metadata from `models.dev`, including context window, cost, and related descriptive details when available.
- Add `/model` as a supported slash command in both classic interactive CLI and Mission Control TUI.
- Support `/model openai-codex/<model-name>` in classic interactive CLI and Mission Control TUI, switching directly when the model is valid and available.
- Support `/model` with no argument in Mission Control TUI by opening a modal that lists available OpenAI Codex models, displays the currently selected model, supports arrow-key navigation, selects with Enter, and scrolls when the list exceeds the modal height.
- Support `/model` with no argument in classic non-TUI interactive mode by returning an actionable usage/error message rather than opening a modal or submitting the text to the provider.
- Persist the selected model through the existing non-secret settings path when the user's action is intended to update durable model configuration.
- Add focused tests for model discovery/cache behavior, slash-command parsing/dispatch, direct switching, invalid input, and TUI modal state/reducer behavior where practical.

### Out of Scope

- Dynamic model discovery for providers other than `openai-codex`.
- Changing the default provider, provider precedence, auth file format, OAuth acquisition flow, or API-key behavior for the standard `openai` provider.
- Creating a generalized provider catalog architecture beyond what OpenAI Codex needs for this PRD.
- Implementing `/login`, `/logout`, `/session`, `/resume`, `/skill:<name>`, or other slash commands removed by PRD-0013.
- Adding a model picker to one-shot `--print` mode or non-interactive trailing prompt execution.
- Storing API keys, OAuth access tokens, refresh tokens, account ids, authorization headers, or raw credential-bearing responses in the model cache.
- Requiring `models.dev` enrichment for the feature to work; provider-discovered model identity and availability are authoritative.

## Acceptance Criteria

- [ ] For provider `openai-codex`, model discovery fetches the available model list from the provider API using the existing provider-keyed OAuth/access-token auth path and does not require `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key`.
- [ ] The discovered model cache is written under the resolved `~/.mc` runtime tree, respects `MC_HOME`, contains only non-secret model data, and can be read on a later process start.
- [ ] A successful model discovery refresh updates the cache atomically enough that a partial write cannot leave unreadable cache state as the normal outcome.
- [ ] When live discovery fails but a usable cached OpenAI Codex model list exists, interactive model selection can use the cached list and surfaces that the data may be stale.
- [ ] When live discovery fails and no usable cache exists, `/model` returns an actionable error that names the provider and next step without exposing credentials.
- [ ] Hardcoded OpenAI Codex model names and model details are not used as the authoritative available-model list for `/model` validation or display.
- [ ] `models.dev` metadata, if available, enriches displayed/cacheable non-secret fields such as context window, cost, and descriptive details, but absence or failure of `models.dev` does not block listing or selecting provider-available models.
- [ ] `/model openai-codex/<model-name>` in classic interactive CLI switches to the requested OpenAI Codex model when that model is present in the discovered or cached available-model list.
- [ ] `/model openai-codex/<model-name>` in Mission Control TUI switches to the requested OpenAI Codex model without opening the modal when that model is valid and available.
- [ ] `/model <value>` rejects values that are missing the `provider/model-name` shape, use an unsupported provider for this PRD, or name a model not available to the account, and the rejection is shown as a command diagnostic rather than sent to the provider as a prompt.
- [ ] `/model` with no argument in classic non-TUI interactive mode returns usage guidance that includes the required `provider/model-name` format and at least one example shape.
- [ ] `/model` with no argument in Mission Control TUI opens a modal over the existing UI, shows the current provider/model selection, and lists available OpenAI Codex models for the authenticated account.
- [ ] The TUI modal supports Up/Down arrow navigation, Enter selection, Escape/cancel dismissal without changing the model, and scrolls when the number of models exceeds the visible pane height.
- [ ] Selecting a model updates the active session's effective model for subsequent provider calls and updates the visible UI/status so the user can confirm the new model.
- [ ] Model switching does not change provider selection, credentials, session id, transcript contents, tool state, or active working directory.
- [ ] Slash-command autocomplete/help includes `/model` only once this PRD's behavior is implemented in both classic interactive CLI and Mission Control TUI.
- [ ] README or user-facing command documentation is updated to describe `/model`, the `provider/model-name` direct form, the TUI modal behavior, cache/staleness expectations, and OpenAI Codex-first scope.
- [ ] Verification includes focused automated coverage for cache read/write and stale fallback, command parser validation, direct switch success/failure, no-argument non-TUI usage, TUI modal navigation/selection/rejection state, and documentation examples.

## Technical Surface

- **Providers (`src/providers/`, especially `src/providers/openai.rs`, `src/providers/mod.rs`, `src/providers/request.rs`, `src/providers/transport.rs`):** Add the OpenAI Codex model discovery request/response handling and preserve existing Codex response-streaming auth/header contracts. Related ADR: [ADR-0011](../adr/0011-dynamic-provider-model-catalog-discovery.md).
- **Model cache/config (`src/config/`, `~/.mc/cache`, `~/.mc/settings.json` behavior):** Store non-secret discovered model data in the resolved user runtime tree; keep selected model in existing non-secret configuration semantics where persistence is intended; avoid credential material in cache or settings.
- **Command registry and shell (`src/commands/mod.rs`, `src/shell/mod.rs`, `src/cli/interactive.rs`):** Reintroduce `/model` as a supported command with cross-surface parity, direct `provider/model-name` parsing, actionable non-TUI no-argument usage, and unknown/invalid diagnostics.
- **Mission Control TUI (`src/tui/mod.rs`, `src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`, `src/tui/render/mod.rs`, related render modules):** Add modal state, rendering, key handling, scroll behavior, current-selection display, direct command switching, and cancellation behavior without making TUI state part of persisted sessions.
- **Docs (`README.md`, `docs/prd/README.md`):** Document the new slash command and OpenAI Codex model discovery/cache behavior when implemented.
- **Tests (`src/providers/*`, `src/config/*`, `src/commands/mod.rs`, `src/shell/mod.rs`, `src/tui/*`, integration tests if present):** Cover provider discovery parsing, cache behavior, command dispatch/validation, modal state transitions, and direct switch outcomes.

## UX Notes

- Direct command format is strict: `/model provider/model-name`; for this PRD the accepted provider is `openai-codex`.
- TUI no-argument flow: user types `/model`, presses Enter, sees a modal, navigates with arrow keys, presses Enter to select, or presses Escape to cancel.
- The modal should make the current selection obvious and should not require users to understand cache internals to choose a model.
- If metadata is available, display concise useful details such as context window and cost; do not clutter the modal with raw API payloads.
- Stale cache messaging should be terse and truthful: useful enough to explain why a newly granted model may not appear yet.
- Invalid model names should fail before provider submission. Making the model endpoint debug your typo is poor mission planning.

## Open Questions

- What is the exact OpenAI Codex models endpoint, request shape, and response schema available to this client?
- What cache freshness policy should v1 use: fixed TTL, manual refresh on `/model`, refresh-on-start, or a combination?
- Should `/model openai-codex/<model-name>` persist to `~/.mc/settings.json` by default, or only update the current interactive session unless a separate persistence flag/settings flow is added?
- Which `models.dev` fields are stable enough to show in the TUI without creating misleading cost/context claims?
- Should unavailable-but-currently-configured models be displayed as disabled entries, hidden, or surfaced as a warning row?

## Completion Note

Implementation and execution review passed for OpenAI Codex dynamic model discovery/cache and cross-surface `/model` selection UX. Verified behavior includes provider-backed model catalog discovery/cache, direct `/model openai-codex/<model-name>` switching, non-TUI no-argument usage guidance, Mission Control TUI model picker state/navigation/selection behavior, stale/cache fallback handling, and user-facing documentation. Verification evidence reported: `cargo fmt`, targeted model catalog/shell/TUI tests, full `cargo test`, and `cargo clippy --all-targets --all-features` all passed. Live credential/network smoke testing was not run because credentials/network access were unavailable in the verification environment.

## Revision History

- 2026-05-18: Draft created for OpenAI Codex dynamic model discovery/cache and `/model` selection UX.
- 2026-05-18: Status changed from Draft to Active for implementation start.
- 2026-05-18: Status changed from Active to Completed after implementation and execution review passed; automated verification passed, with live credential/network smoke testing not run due unavailable credentials/network access.
