# Exact Model Thinking Levels Plan

## Objective

Replace boolean reasoning-effort support with exact per-model thinking-level lists so model selectors, runtime clamping, and provider request bodies expose/emit the right vocabulary:

- `openai-codex/gpt-5.5`: `default`, `low`, `medium`, `high`, `xhigh`.
- `zai/glm-5.2`: `default`, `high`, `max`.
- Existing `openai-codex` `gpt-5*` and `o*` models except `gpt-5.5`: preserve current `default`, `low`, `medium`, `high` behavior.

## Observed Context

- `src/thinking.rs` currently defines only `Default`, `Low`, `Medium`, `High`; parsing rejects `xhigh` and `max`.
- `src/thinking.rs` currently resolves support through `supports_explicit_reasoning(provider, model) -> bool` and `available_thinking_levels_for_support(bool)`.
- `src/model_catalog.rs` stores `ModelCatalogEntry::supports_reasoning_effort: Option<bool>` and collapses `/reasoning/efforts` arrays to a boolean.
- `src/agent/runner.rs` reads cached boolean support or falls back to the built-in boolean helper, then clamps selected thinking level.
- `src/tui/state/mod.rs` uses boolean support to compute visible/cyclable levels.
- `src/providers/openai/bodies.rs` emits provider body effort strings from `ThinkingLevel::explicit_effort()`.
- `zai/glm-5.2` currently comes from configured `extra_models` using `ModelCatalogEntry::new`, so it has no explicit reasoning capability metadata unless built-in rules add it.
- `docs/features/configuration.md` and `docs/prd/0040-model-thinking-level-control.md` document the old four-value vocabulary.

## Documentation Decision

- PRD: existing `docs/prd/0040-model-thinking-level-control.md`; no new PRD. This is a capability-correctness update to existing model-thinking behavior. Implementation should update or add a note to PRD-0040 because accepted vocabulary changes from four values to model-specific values.
- ADR: skipped. No new subsystem, dependency, persistence format class, or provider architecture if implementation stays within exact-level metadata and resolver changes.
- RFC: skipped. Target behavior and design constraint are fixed; no open approach decision remains.

## Implementation Tasks

### 1. Extend `ThinkingLevel` vocabulary

**What**

Update `src/thinking.rs`:

- Add enum variants `XHigh` and `Max`.
- Expand `ThinkingLevel::ALL` from 4 to 6 entries in stable base order: `Default`, `Low`, `Medium`, `High`, `XHigh`, `Max`.
- Update `as_str()` to return `xhigh` and `max`.
- Update `label()` to return user-facing labels, suggested `XHigh` and `Max`.
- Update `explicit_effort()` so `XHigh -> Some("xhigh")` and `Max -> Some("max")`.
- Update `FromStr` to accept exactly `default`, `low`, `medium`, `high`, `xhigh`, `max`; update error text.
- Confirm existing `Display`, serde snake_case, schemars schema derive, and settings parsing include new variants without custom serializers.

**Where**

- `src/thinking.rs`: `ThinkingLevel`, `ALL`, `as_str`, `label`, `explicit_effort`, `FromStr`, tests.

**Why**

`xhigh` and `max` cannot be selected, persisted, parsed, displayed, or serialized until the core enum knows them. Provider body builders also depend on `explicit_effort()`.

**Acceptance criteria**

- `"xhigh".parse::<ThinkingLevel>() == Ok(ThinkingLevel::XHigh)`.
- `"max".parse::<ThinkingLevel>() == Ok(ThinkingLevel::Max)`.
- `ThinkingLevel::XHigh.to_string() == "xhigh"` and `ThinkingLevel::Max.to_string() == "max"`.
- Serde/settings can deserialize `"xhigh"` and `"max"` through existing derives.
- Existing `default|low|medium|high` behavior remains unchanged.

**Guardrails**

- Do not add aliases like `extra_high`, `x-high`, or `maximum` unless provider/catalog evidence requires them.
- Do not expose hidden reasoning content; only effort labels change.
- Do not add dependencies.

**Verification**

- Add/update `src/thinking.rs` unit test for parse/display/serde/order.
- Targeted command: `cargo test thinking_levels_parse_display_and_cycle_in_stable_order`.

### 2. Replace boolean support helpers with exact-level resolver

**What**

Refactor `src/thinking.rs` away from boolean capability as source of truth:

- Add `pub(crate) fn built_in_thinking_levels(provider: &str, model: &str) -> Option<&'static [ThinkingLevel]>`.
- Add `pub(crate) fn default_thinking_levels() -> Vec<ThinkingLevel>` returning `[Default]` or equivalent.
- Add `pub(crate) fn available_thinking_levels(provider: &str, model: &str, catalog_levels: Option<&[ThinkingLevel]>) -> Vec<ThinkingLevel>` as the single resolver used by runtime/TUI. If signature must avoid slice lifetimes, use `Option<Vec<ThinkingLevel>>`; keep one resolver boundary.
- Resolver precedence: catalog exact levels when present and non-empty; otherwise built-in rules; otherwise `[Default]`.
- Built-in rules:
  - `openai-codex` + exact `gpt-5.5` => `[Default, Low, Medium, High, XHigh]`.
  - `zai/glm-5.2` capability => `[Default, High, Max]`. Match both likely representations if present in current selection/catalog path: provider `zai`, model `glm-5.2`; and provider/model pairs that store model as `zai/glm-5.2` only if existing model-id parsing permits it.
  - `openai-codex` + `gpt-5*` or `o*` except `gpt-5.5` => `[Default, Low, Medium, High]`.
- Add `resolve_thinking_level(available: &[ThinkingLevel], selected: ThinkingLevel) -> ThinkingLevel` returning selected when present, otherwise `Default`.
- Add `next_thinking_level(available: &[ThinkingLevel], selected: ThinkingLevel) -> Option<ThinkingLevel>` cycling only within model-allowed levels.
- Remove or shrink `supports_explicit_reasoning`, `available_thinking_levels_for_support`, `resolve_thinking_level_for_support`, and `next_thinking_level_for_support`. If a temporary bool wrapper is unavoidable for a narrow call site, make it derived from exact levels and delete it before completion.

**Where**

- `src/thinking.rs` helpers and tests.
- All callers currently using boolean helpers.

**Why**

A boolean cannot represent `gpt-5.5` allowing `xhigh` but not `max`, or `glm-5.2` allowing `high|max` but not `low|medium|xhigh`. One resolver prevents TUI/runtime/provider drift.

**Acceptance criteria**

- `available_thinking_levels(openai-codex, gpt-5.5, None)` returns exactly `[Default, Low, Medium, High, XHigh]`.
- `available_thinking_levels(zai, glm-5.2, None)` or the repository's selected representation returns exactly `[Default, High, Max]`.
- Existing `openai-codex/gpt-5`, `gpt-5-nano`, `o3`, `o4-mini` return exactly `[Default, Low, Medium, High]`.
- Unsupported provider/model returns exactly `[Default]`.
- Selected unsupported value clamps to `Default`.

**Guardrails**

- Do not change selected-model persistence semantics.
- Do not broaden arbitrary custom providers to all six levels.
- Do not let catalog boolean legacy values re-expand to all six levels.

**Verification**

- Add `src/thinking.rs` tests for built-in exact lists, fallback, resolve, and next-level cycling.
- Targeted command: `cargo test thinking`.

### 3. Store and read catalog exact reasoning efforts

**What**

Update `src/model_catalog.rs` so catalog/cache metadata carries exact effort lists:

- Replace or augment `ModelCatalogEntry::supports_reasoning_effort: Option<bool>` with `reasoning_efforts: Option<Vec<ThinkingLevel>>` or similarly named exact-level field.
- Prefer replacing the bool if all internal uses can migrate in one patch; only keep the bool as a serde-compat read shim if existing cache compatibility is required by current tests.
- Update `ModelCatalogEntry::new` to default exact efforts to `None`.
- Replace `explicit_reasoning_effort_supported(model) -> Option<bool>` with `explicit_reasoning_efforts(model) -> Option<Vec<ThinkingLevel>>`.
- Parse `/reasoning/efforts` arrays by mapping known strings through `ThinkingLevel::from_str`, dropping unknowns, de-duplicating, and normalizing into canonical `ThinkingLevel::ALL` order so TUI cycling stays stable even if catalog array order changes; ensure `Default` is prepended if any explicit effort exists.
- Interpret `/reasoning/effort: true` or `/reasoning: true` as legacy generic support only for known current generic levels `[Default, Low, Medium, High]`, not `[Default, Low, Medium, High, XHigh, Max]`.
- For configured extra model `zai/glm-5.2`, set exact efforts via built-in resolver if catalog does not provide metadata; do this through the central resolver rather than hand-written TUI/runtime branches.
- Rename `cached_model_supports_reasoning_effort` to `cached_model_thinking_levels` returning `Option<Vec<ThinkingLevel>>`.
- Bump cache schema only if serialized field rename/removal requires stale cache invalidation; otherwise support reading old cache safely and write new exact field going forward.

**Where**

- `src/model_catalog.rs`: `ModelCatalogEntry`, `ModelCatalogEntry::new`, `enrich_with_models_dev_namespace`, `explicit_reasoning_effort_supported`, `cached_model_supports_reasoning_effort`, tests near model-catalog metadata parsing/cache.

**Why**

Catalog metadata is the only dynamic provider/model capability source. Collapsing `reasoning.efforts` to bool loses exact allowed levels and causes wrong TUI options/provider payloads.

**Acceptance criteria**

- Catalog entry can serialize/deserialize exact efforts including `xhigh` and `max`.
- `reasoning.efforts: ["high", "max"]` yields `[Default, High, Max]`.
- `reasoning.efforts: ["low", "medium", "high"]` yields `[Default, Low, Medium, High]`.
- Legacy `reasoning.effort: true` and `reasoning: true` preserve old generic four-level behavior.
- Unknown effort strings are ignored without panicking; empty result is treated as no metadata.
- Cached metadata plus built-in fallback feed the same `available_thinking_levels` resolution used by runtime and TUI.

**Guardrails**

- Do not serialize secrets or provider payloads into model cache.
- Do not make live catalog fetch required for offline fallback.
- Do not use string matching in runner/TUI when catalog parser can produce typed levels.

**Verification**

- Add/update model catalog tests for exact `reasoning.efforts`, legacy boolean behavior, cache read/write if covered, and `zai/glm-5.2` built-in fallback path.
- Targeted commands: `cargo test model_catalog reasoning` or exact test filters added by implementation.

### 4. Route exact levels through runner and agent config

**What**

Update runtime selection and request config:

- In `src/agent/runner.rs`, replace boolean `reasoning_supported` lookup with exact levels:
  - read `crate::model_catalog::cached_model_thinking_levels(&config.paths, &selection.provider, &selection.model)`;
  - pass cached levels into `crate::thinking::available_thinking_levels(&selection.provider, &selection.model, cached.as_deref())`;
  - resolve `thinking_level` with `resolve_thinking_level(&available, config.thinking_level)`.
- Update `AgentSessionConfig` and `ProviderRequest` plumbing if they still store `explicit_reasoning_supported: bool`:
  - preferred: store only effective `ThinkingLevel`; provider bodies omit explicit effort when `Default`.
  - if provider still needs a gate to include `reasoning: {"summary":"auto"}` for default supported Codex responses, do not keep a model-support bool; use a behavior-specific name such as `send_default_reasoning_summary`, derived from exact levels.
- Ensure continuation requests use the same effective thinking level as initial request.

**Where**

- `src/agent/runner.rs` around current cached bool lookup.
- `src/agent/mod.rs` / `AgentSessionConfig` if explicit support is stored there.
- `src/providers/request.rs` if `ProviderRequest` stores explicit support.

**Why**

Runtime must clamp a persisted `thinking_level` to the selected model's exact allowed list before provider serialization. Otherwise a persisted `max` could leak to `gpt-5.5`, or `xhigh` could leak to `glm-5.2`.

**Acceptance criteria**

- `openai-codex/gpt-5.5` with selected `xhigh` runs with effective `XHigh`.
- `zai/glm-5.2` with selected `max` runs with effective `Max`.
- `zai/glm-5.2` with selected `medium` clamps to `Default`.
- Existing `openai-codex/o*` and non-5.5 `gpt-5*` selected `high` remains effective `High`.
- Unsupported custom model selected `high|xhigh|max` clamps to `Default`.

**Guardrails**

- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex` while touching runner/provider setup.
- Do not change session persistence or tool-call ordering.
- Do not add public exports unless tests or external API prove need.

**Verification**

- Add focused runner/config tests if current test fakes can observe effective `ProviderRequest`; otherwise cover resolver + provider body tests and note code inspection in implementation final.
- Targeted command: `cargo test agent::runner thinking` if tests added.

### 5. Update provider body serialization for `xhigh` and `max`

**What**

Adjust provider body code to serialize new efforts from `ThinkingLevel::explicit_effort()` and remove stale built-in boolean gates:

- `src/providers/openai/bodies.rs` chat-completions path currently emits `reasoning_effort` when `request.explicit_reasoning_supported()` and explicit effort exists. Ensure `xhigh`/`max` strings are emitted when request effective level is `XHigh`/`Max` and request model allows them.
- `src/providers/openai/bodies.rs` responses path currently emits `reasoning.effort`; ensure `xhigh`/`max` serialize exactly.
- Replace `insert_default_reasoning` check at lines around 425 that calls `supports_explicit_reasoning(OPENAI_CODEX_PROVIDER, model)` with the new exact resolver or request-level effective/capability state. Avoid a second hard-coded model rule here.
- Preserve `Default` behavior: omit explicit `effort`; keep existing `reasoning: {"summary":"auto"}` only where current Codex responses behavior intentionally sends summary for supported reasoning models.

**Where**

- `src/providers/openai/bodies.rs`: `openai_compatible_chat_completions_body`, `openai_compatible_responses_body`, `insert_default_reasoning`, provider body tests.

**Why**

Provider APIs receive raw strings. If enum/resolver is correct but body code still gates by boolean or lacks mapping, target models cannot actually use `xhigh`/`max`.

**Acceptance criteria**

- Request with effective `XHigh` emits `"xhigh"` exactly in the appropriate effort field.
- Request with effective `Max` emits `"max"` exactly in the appropriate effort field.
- `Default` omits explicit effort.
- Existing `low|medium|high` serialized strings unchanged.
- No unsupported model path emits `xhigh` or `max` after runtime clamping.

**Guardrails**

- Do not add provider-specific string rewrites like `x-high`.
- Do not expose hidden chain-of-thought, reasoning summaries beyond existing `summary: auto`, or encrypted reasoning content.
- Do not change custom provider endpoint selection.

**Verification**

- Add/update provider body unit tests for `xhigh`, `max`, `default` omission, and existing `high` on old supported models.
- Targeted command: `cargo test providers::openai::bodies` or exact body test filters.

### 6. Update Mission Control TUI state to consume exact levels

**What**

Refactor `src/tui/state/mod.rs` away from boolean support:

- Replace `supports_reasoning_effort: bool` with `thinking_levels: Vec<ThinkingLevel>` as the capability source.
- Change `MissionControlState::refresh_thinking_levels` to accept selected level and available levels, or provider/model plus cached catalog levels if state owns enough data. Preferred: caller computes available levels through central resolver and passes them in.
- Change `next_thinking_level` to call new `crate::thinking::next_thinking_level(&self.thinking_levels, self.thinking_level)`.
- Keep `effective_thinking_level` as the clamped value from `resolve_thinking_level`.
- Update any model-change code in `src/tui/mod.rs` that currently sets boolean support after catalog refresh to set exact available levels instead.

**Where**

- `src/tui/state/mod.rs` around `MissionControlState` fields and `refresh_thinking_levels` / `next_thinking_level`.
- `src/tui/mod.rs` model selection/catalog refresh/TUI initialization call sites.
- Any state/input tests referencing `supports_reasoning_effort`.

**Why**

TUI cycling must show `default, high, max` for `glm-5.2` and not show unavailable `low|medium|xhigh`. Boolean support currently shows all four old levels and cannot express either target model.

**Acceptance criteria**

- TUI state for `gpt-5.5` cycles `default -> low -> medium -> high -> xhigh -> default`.
- TUI state for `glm-5.2` cycles `default -> high -> max -> default`.
- TUI state for old `o*`/non-5.5 `gpt-5*` cycles old four levels.
- TUI state for unsupported models has no next level and effective `Default`.
- Prompt/status label displays new labels without layout panic.

**Guardrails**

- Do not serialize TUI capability/display state into sessions.
- Do not change TUI focus/layout/render persistence.
- Do not introduce terminal-specific behavior for capability resolution.

**Verification**

- Add/update `src/tui/state/mod.rs` tests for exact available lists and cycling.
- Add/update TUI input tests only if `Alt-T` action behavior changes due to new available list shape.
- Targeted commands: `cargo test tui::state thinking`, `cargo test tui::input thinking` if touched.

### 7. Update docs and examples

**What**

Update user/governance docs to reflect model-specific thinking values:

- `docs/features/configuration.md`: replace old global four-value wording with accepted settings values `default`, `low`, `medium`, `high`, `xhigh`, `max`, and state that active model determines which values are selectable/effective.
- `docs/features/configuration.md`: document examples:
  - `openai-codex/gpt-5.5`: `default|low|medium|high|xhigh`.
  - `zai/glm-5.2`: `default|high|max`.
  - old `openai-codex` `gpt-5*`/`o*`: `default|low|medium|high`.
- `docs/prd/0040-model-thinking-level-control.md`: add a dated note or update acceptance docs so PRD no longer claims fixed four-value vocabulary.
- Example configs: update any `thinking_level` examples if they enumerate values; keep examples secret-free.
- README only if it repeats old thinking-level vocabulary; search during implementation and update if found.

**Where**

- `docs/features/configuration.md`.
- `docs/prd/0040-model-thinking-level-control.md`.
- README / example config files only if they contain old thinking-level value lists.

**Why**

User-visible settings/TUI behavior changes. Docs must not tell users `xhigh`/`max` are invalid or imply unsupported levels work on all models.

**Acceptance criteria**

- Docs list all parseable values.
- Docs describe per-model allowed lists and fallback to `default` for unsupported selected values.
- Docs include both target models and preservation of existing `gpt-5*`/`o*` behavior.
- PRD-0040 has explicit note/update for vocabulary expansion.

**Guardrails**

- Do not document unsupported providers as supporting `max` or `xhigh`.
- Do not add secrets, account IDs, bearer headers, or real tokens to examples.
- Do not modify generated `AGENTS.md` files.

**Verification**

- Manual read-through of updated sections.
- `rg "default, low, medium, high|low\|medium\|high|supports_reasoning_effort" docs README.md config -n` to catch stale docs/examples.

### 8. Remove related dead boolean plumbing

**What**

After call sites migrate, remove unused boolean capability fields/helpers/imports:

- Delete `available_thinking_levels_for_support`, `resolve_thinking_level_for_support`, `next_thinking_level_for_support` if no tests/callers need them.
- Delete or replace `supports_explicit_reasoning` unless it remains only as a private derived compatibility wrapper with a clear use. Preferred completion state: exact levels only.
- Delete `ModelCatalogEntry::supports_reasoning_effort` if replaced; otherwise keep only serde read-compat and do not use it as runtime source.
- Remove unused imports from `src/agent/runner.rs`, `src/tui/state/mod.rs`, `src/providers/openai/bodies.rs`, and tests.

**Where**

- `src/thinking.rs`.
- `src/model_catalog.rs`.
- `src/agent/runner.rs`.
- `src/tui/state/mod.rs`.
- `src/providers/openai/bodies.rs`.

**Why**

Dead boolean support would invite future drift and violates the hard design constraint that support is exact per-model level lists.

**Acceptance criteria**

- `rg "supports_reasoning_effort|supports_explicit_reasoning|available_thinking_levels_for_support|resolve_thinking_level_for_support|next_thinking_level_for_support" src tests` finds no live runtime boolean support, except intentional serde compatibility code if kept and named as legacy.
- `cargo clippy -- -D warnings` reports no unused code/imports.

**Guardrails**

- Do not remove backward-compatible cache deserialization if tests show old cache files must continue loading.
- Do not delete files; only remove dead fields/helpers/imports.

**Verification**

- `rg "supports_reasoning_effort|supports_explicit_reasoning|available_thinking_levels_for_support|resolve_thinking_level_for_support|next_thinking_level_for_support" src tests`.
- `cargo clippy -- -D warnings`.

## Implementation Order

1. Extend `ThinkingLevel` and unit tests.
2. Add exact-level resolver in `src/thinking.rs` and migrate helper tests.
3. Convert model catalog exact effort metadata and cache accessor.
4. Update runner/agent config/request plumbing to carry resolved exact level/capability.
5. Update provider body serialization tests for `xhigh` and `max`.
6. Update TUI state/model-change wiring and tests.
7. Update docs/examples.
8. Remove dead boolean support and run final verification.

## Verification Commands

Targeted while implementing:

```sh
cargo test thinking
cargo test model_catalog reasoning
cargo test providers::openai::bodies
cargo test tui::state thinking
```

Final required verification:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
```

Manual checks after automated pass:

```sh
cargo run --bin magi-code -- --tui
```

Manual TUI expectations:

- Select/use `openai-codex/gpt-5.5`; `Alt-T` cycles through `default`, `low`, `medium`, `high`, `xhigh`.
- Select/use `zai/glm-5.2`; `Alt-T` cycles through `default`, `high`, `max`.
- Select/use existing `openai-codex/o3` or non-5.5 `gpt-5*`; cycle remains `default`, `low`, `medium`, `high`.
- Unsupported model exposes only `default`.

## Risks / Unknowns

- **Observed:** `zai/glm-5.2` currently enters through `extra_models`, so no catalog metadata may exist. Built-in rule must cover this target model without live catalog fetch.
- **Observed:** Provider body code has an extra `insert_default_reasoning` hard-coded support check. If left unchanged, it can drift from runner/TUI resolution.
- **Inferred:** Legacy cache files may contain `supports_reasoning_effort: true`; implementation may need serde compatibility or schema bump to avoid stale bool semantics.
- **Unknown:** Exact selected provider/model strings for Zai in all user configs. Implementation should match existing `ModelId` / provider-selection representation rather than inventing a new id form.

## Completion Criteria

- Exact level resolver is the only runtime capability source.
- `gpt-5.5` exposes/emits `xhigh`; `glm-5.2` exposes/emits `max` and omits unavailable `low|medium|xhigh`.
- Existing `openai-codex` `o*` and non-5.5 `gpt-5*` behavior stays unchanged.
- Tests and docs cover new vocabulary and per-model allowed lists.
