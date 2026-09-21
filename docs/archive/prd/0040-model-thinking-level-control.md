# PRD-0040: Model Thinking Level Control

- **Status:** Completed
- **Date:** 2026-05-23
- **Author:** Magi Metal
- **Related:** [PRD-0004](0004-opt-in-mission-control-tui.md), [PRD-0015](0015-openai-codex-dynamic-model-discovery-model-selection.md), [PRD-0021](0021-custom-provider-login-and-multi-provider-model-selection.md), [ADR-0007](../adr/0007-opt-in-ratatui-mission-control-tui.md)
- **Supersedes:** N/A

## Problem Statement

Users can select the provider/model that powers an assistant turn, but they cannot explicitly control the model's thinking or reasoning level when a provider/model supports that capability. That leaves cost, latency, and answer-depth tradeoffs implicit and forces users to change models or provider settings when they only want to adjust reasoning effort for the current model.

Mission Control users also need to see the currently selected thinking level and quickly cycle through levels without opening a modal, matching the existing keyboard-first model/agent selection style.

## User Stories

- As a coding-agent user, I want to choose a thinking/reasoning level for supported models so that I can trade off latency/cost against deeper reasoning for difficult tasks.
- As a Mission Control TUI user, I want the current thinking level visible in the prompt border so that I know what will be used before I submit a prompt.
- As a keyboard-first Mission Control user, I want `Alt-T` to cycle the selected model's available thinking levels so that I can adjust reasoning level quickly during a session.
- As a maintainer, I want unsupported providers/models to degrade clearly and safely so that reasoning configuration does not send invalid provider payloads.

## Scope

### In Scope

- Add a user-facing thinking/reasoning level setting for assistant turns, scoped to providers/models that support explicit reasoning effort.
- Define the supported level vocabulary for v1 and map it to provider request fields only where the active provider/model supports those fields.
- Preserve provider/model selection behavior while deriving the available thinking levels from the currently selected model/provider capability metadata or deterministic built-in capability rules.
- Show the currently selected thinking level in Mission Control prompt-border text whenever it is relevant to the active model.
- Add a Mission Control `Alt-T` keybinding that cycles through the current model's available thinking levels and updates the visible selection without submitting the prompt.
- Persist the selected thinking level in non-secret settings when appropriate, with safe fallback if the stored level is not valid for the current model.
- Keep classic shell and `--print` behavior configurable through settings and/or CLI-compatible configuration surfaces without requiring TUI use.
- Automated coverage for settings parsing, capability fallback, provider request serialization, TUI cycling/state display, and unsupported-model behavior.
- README and TUI help/status documentation for the setting, visible value, `Alt-T` cycling, supported levels, fallback behavior, and provider support limits.

### Out of Scope

- Displaying or exposing hidden chain-of-thought, raw reasoning summaries, encrypted reasoning payloads, or provider-internal reasoning traces.
- Automatically choosing thinking level from prompt content, repository size, task type, model price, or historical success.
- Adding a new model-selection architecture, replacing `/model`, or changing model discovery semantics beyond optional capability metadata needed for reasoning levels.
- Implementing per-command, per-skill, per-subagent, or per-session-title reasoning levels in v1.
- Adding a dedicated modal for thinking-level selection unless implementation proves cycling/status alone is insufficient.
- Sending unsupported reasoning fields to custom providers or OpenAI/Codex transports that do not advertise or define support.
- Creating an ADR unless implementation introduces a significant provider capability architecture, persistent schema reversal, or new external dependency.

## Acceptance Criteria

- [ ] Users can configure a thinking/reasoning level for assistant turns through non-secret configuration and Mission Control interaction.
- [ ] The v1 level vocabulary is documented and deterministic; unsupported or unknown active models fall back to a documented default/no-explicit-reasoning behavior.
- [ ] Provider requests include the correct reasoning parameter only for supported provider/model combinations and omit it for unsupported combinations.
- [ ] Changing the active model recomputes the valid thinking levels for that model and handles an invalid previously selected level with a visible, safe fallback.
- [ ] Mission Control displays the currently effective thinking level next to the existing model/provider prompt-border text when the prompt is idle and while a prompt is running.
- [ ] Pressing `Alt-T` in Mission Control cycles through the currently selected model's valid thinking levels, updates visible selection immediately, and does not submit or mutate the prompt.
- [ ] `Alt-T` is ignored or produces a clear bounded diagnostic when the active model has no configurable thinking levels.
- [ ] `Alt-T` does not regress existing shortcuts, including `Shift-Tab` primary-agent cycling, prompt editing, cancellation, layout shortcuts, autocomplete, modals, or transcript/activity navigation.
- [ ] Selected thinking level persistence uses settings only; no API keys, OAuth tokens, account ids, bearer headers, hidden reasoning, or raw provider payloads are written to settings or sessions.
- [ ] JSONL sessions record only normal user/assistant/tool events and do not serialize transient TUI focus/cycling state; any persisted thinking configuration is non-secret and intentional.
- [ ] Classic shell and `--print` runs use the configured thinking level/fallback consistently with TUI runs.
- [ ] README and TUI help document the configuration key, `Alt-T` behavior, supported/unsupported model behavior, and that this controls reasoning effort rather than exposing hidden reasoning.
- [ ] Automated tests cover settings read/write, valid/invalid level fallback, model-change recomputation, provider request bodies, TUI prompt-border rendering, `Alt-T` cycling, unsupported-model diagnostics, and shortcut coexistence.
- [ ] Manual real-TTY verification confirms `Alt-T` delivery, prompt-border rendering, cycling order, unsupported-model behavior, and no conflict with `Shift-Tab` in `magi-code --tui`.

## Technical Surface

- **Configuration (`src/config/*`, `src/model_catalog.rs`, README settings docs):** Add a non-secret selected thinking/reasoning setting and any model capability metadata/fallback rules needed to validate it for the active provider/model.
- **CLI/runtime selection (`src/cli/*`, `src/agent/mod.rs`, `src/agent/runner.rs`):** Resolve the effective thinking level before each assistant turn and pass it through typed request state without making TUI required.
- **Provider request boundary (`src/providers/request.rs`, `src/providers/openai.rs`, provider tests):** Serialize provider-specific reasoning fields only when supported; keep unsupported providers free of unknown request fields.
- **Model catalog/capabilities (`src/model_catalog.rs`):** Surface available thinking levels for the selected model if provider discovery or known model rules can supply them; invalidate or default safely when model selection changes.
- **Mission Control state/input (`src/tui/state/mod.rs`, `src/tui/input/mod.rs`, `src/tui/input/keybindings.rs`):** Store display-only current/effective thinking level state, implement `Alt-T` cycling, and preserve existing prompt/modal/autocomplete behavior.
- **Mission Control rendering/help (`src/tui/render/*`, `src/tui/input/mod.rs` help text):** Show the current thinking level in compact prompt-border text and document the keybinding without leaking hidden reasoning.
- **Sessions/cache (`src/sessions/*`, `src/context/*`):** Ensure transient TUI cycling state is not serialized; include only intentional non-secret configuration inputs in cache keys if reasoning level affects provider output.
- **Related ADRs:** [ADR-0007: Opt-in Ratatui Mission Control TUI](../adr/0007-opt-in-ratatui-mission-control-tui.md). A new ADR is not expected for straightforward settings, TUI, and provider request plumbing.

## UX Notes

- Use the label "Thinking" in Mission Control for user clarity, with documentation noting that providers may call this "reasoning level" or "reasoning effort." Dead simple. Fewer syllables, same bill.
- The status value should distinguish an explicit selected level from an unsupported/default state, for example `Thinking: Medium` versus `Thinking: default` or `Thinking: unsupported`.
- Cycling order should be stable and easy to predict, such as lowest-to-highest effort and then back to default/lowest, with the exact order documented.
- If a selected model has only one valid level, `Alt-T` should not pretend to change state; show a small toast/status diagnostic instead.
- The feature controls provider reasoning effort only. It must not display chain-of-thought or imply access to hidden reasoning content.

## Open Questions

- What exact v1 level names should be exposed: provider-native names such as `low`/`medium`/`high`, a `default` sentinel, or a normalized project vocabulary?
- Which providers/models currently support explicit reasoning controls, and should support be discovered dynamically or encoded as known capability rules?
- Should there be a CLI flag or environment variable in addition to settings for one-shot thinking-level overrides?
- Should the selected thinking level be global, per provider/model, or global with per-model fallback in v1?
- Should a running prompt lock the displayed thinking level for that run if the user cycles the setting while provider work is active?

## Completion Notes

Implemented user-controllable model thinking/reasoning level selection across settings, runtime request plumbing, provider serialization, and Mission Control. The shipped behavior adds the normalized `default`/`low`/`medium`/`high` thinking-level vocabulary, persists the selected level as non-secret settings, resolves safe per-model fallbacks, sends `reasoning.effort` only for supported OpenAI Codex models and explicit `low`/`medium`/`high` levels, omits unsupported/default reasoning fields, displays the effective Thinking value in Mission Control, and supports `Alt-T` cycling with immediate persistence and bounded unsupported-model diagnostics. README and TUI help/status documentation were updated. No ADR was created or needed.

2026-06-20 update: exact per-model vocabularies expanded the parseable setting values to `default`/`low`/`medium`/`high`/`xhigh`/`max`. Effective lists are model-specific: `openai-codex/gpt-5.5` supports `default|low|medium|high|xhigh`, `zai/glm-5.2` supports `default|high|max`, older `openai-codex` `gpt-5*`/`o*` models keep `default|low|medium|high`, and unsupported models remain `default` only. Runtime, catalog metadata, provider bodies, and Mission Control now use one exact-level resolver instead of boolean reasoning support.

Verification reported by implementation and execution review passed: `cargo fmt --check`, `cargo check`, `cargo test -q`, and `cargo clippy -- -D warnings`. Manual real-TTY Mission Control smoke for `Alt-T` terminal delivery, prompt-border rendering, cycling order, unsupported-model behavior, and `Shift-Tab` coexistence was not performed in the non-interactive environment and remains a maintainer follow-up caveat.

## Revision History

- 2026-06-20: Expanded thinking-level vocabulary and capability resolution to exact per-model lists: `gpt-5.5` adds `xhigh`, `zai/glm-5.2` adds `max`, older Codex `gpt-5*`/`o*` behavior remains four-level, and unsupported models remain default-only.
- 2026-05-23: Follow-up correction changed Mission Control thinking-level cycling from the unreliable prior terminal chord to `Alt-T`; completed status is preserved, with real-TTY smoke still a maintainer follow-up caveat.
- 2026-05-23: Status changed from Active to Completed after implementation and execution review PASS; delivered non-secret thinking-level settings, provider-safe OpenAI Codex reasoning-effort serialization, Mission Control Thinking display and initial cycling hotkey, docs/tests, and preserved the manual real-TTY smoke caveat.
- 2026-05-23: Draft created.
