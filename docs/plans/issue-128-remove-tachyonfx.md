# Issue #128 — Remove current TachyonFX implementation and usages plan

## Status

Planning only. No implementation performed.

## Issue context

- **Issue:** #128 — Remove current TachyonFX implementation and usages
- **URL:** https://github.com/magimetal/magi-code/issues/128
- **State:** Open
- **Labels:** enhancement
- **Observed summary:** Current Mission Control TachyonFX dependency, effect manager, settings/docs/governance references, and current shipped effect behavior must be removed. No replacement effects, no new animation dependency, no provider/session/tool/hook/subagent semantic changes.

## Prerequisite evidence

- `git rev-parse --is-inside-work-tree` returned `true` in `/Users/magimetal/.herdr/worktrees/magi-code/issue-128`.
- `gh auth status` succeeded for `github.com` with token value redacted by CLI output.
- `gh issue view 128 --json number,title,body,labels,state,author,url,comments` returned issue metadata, body, no comments.

## Observed TachyonFX surface

### Source/config

- `Cargo.toml` declares `tachyonfx = { version = "0.25", default-features = false, features = ["std"] }`.
- `Cargo.lock` contains `tachyonfx` package and `magi-code` dependency entry.
- `src/tui/effects.rs` owns `TuiEffects`, `TuiEffectFrame`, `TuiFxKey`, TachyonFX imports, effect constructors, target tracking, running prompt animation, focus border flash, prompt submit pulse, activity completion/movement effects, transcript card effects, active transcript-card border, assistant reveal, and tests.
- `src/tui/mod.rs` exports `pub(crate) mod effects`, imports `TuiEffectMode`, defines `EFFECT_FRAME_INTERVAL`, and has tests asserting effect-related drain triggers/redraw pacing.
- `src/tui/controller/app.rs` constructs `TuiEffects`, triggers effect batches and focus/prompt effects, syncs running prompt, drives `begin_frame/process_after_draw`, and includes effects in polling/redraw decisions.
- `src/tui/controller/app_support.rs::configured_tui_effect_mode` reads `settings.tui.effects`.
- `src/tui/controller/pacing.rs` carries `effects_active`, `running_status_animation_active`, and `should_draw_frame(... effects_need_redraw ...)` behavior.
- `src/tui/render/mod.rs` imports `TuiEffectFrame`, exposes `draw_with_effects`, and passes effect frame data into transcript/prompt renderers.
- `src/tui/render/prompt.rs` accepts `running_status` from effects and renders it in prompt status title.
- `src/tui/render/transcript.rs` imports `TuiEffectFrame` and calls `crate::tui::effects::transcript_effects_visible` for card/reveal target helpers.
- `src/tui/state/mod.rs` re-exports `ActivityCompletionTrigger` and `ActivityMovementTrigger`; reveal baseline fields exist for assistant reveal behavior.
- `src/tui/state/activity_state.rs` defines effect trigger DTOs and transition helpers used by drain/effects.
- `src/tui/controller/drain.rs` emits `activity_completions`, `activity_movements`, `assistant_reveal`, and `transcript_card_arrival` only to drive effects.
- `src/test_support/profile_harness.rs` imports and benchmarks `TuiEffects` through `profile_cpu_tui_effects`.
- `src/config/settings.rs` defines `TuiEffectMode` and `TuiSettings { effects }` with parsing/default/serialization.
- `src/config/mod.rs` publicly re-exports `TuiEffectMode` and `TuiSettings` and tests `tui.effects` parsing/persistence.
- `config/example.settings.json` includes `"tui": { "effects": "standard" }`.
- `repos/tachyonfx/` is tracked by git (64 files observed via `git ls-files repos/tachyonfx`) and contains TachyonFX source/docs/images/examples. Implementation must delete it if it exists only for the removed implementation, or explicitly document why it is archival/out-of-scope with issue-approved rationale.

### Docs/governance

- `docs/features/configuration.md` documents `tui.effects` and TachyonFX shipped behavior.
- `docs/features/mission-control-tui.md` says copied transcript text excludes TachyonFX artifacts.
- `docs/features/cpu-hotspot-profiling.md` documents `tui_effects` profiling and TachyonFX manager samples.
- `docs/adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md` is still Accepted and explicitly selects TachyonFX architecture.
- `docs/adr/README.md` lists ADR-0029 as Accepted.
- `docs/prd/0048-configurable-mission-control-tui-effects.md`, `docs/prd/0049-mission-control-advanced-tui-effects.md`, and `docs/prd/0058-mission-control-transcript-card-timeline.md` contain active/completed TachyonFX/current effects language.
- `docs/prd/README.md` indexes those PRDs with current shipped-effect wording.
- `CHANGELOG.md` historical entries mention TachyonFX and current effect behavior.
- Historical plans under `docs/plans/` mention TachyonFX; these may remain only if clearly historical/archival.
- `tui-demo.html` references effects and `src/tui/effects.rs`; issue verification search includes docs/src/CHANGELOG, not `tui-demo.html`, but implementation should update if kept as current visual artifact.

## Documentation decisions

- **PRD:** No new PRD needed. Issue scope removes an existing feature/dependency and restores a no-TachyonFX baseline; implementation should update existing PRD status/body/index entries where they currently imply shipped TachyonFX behavior.
- **RFC:** Skipped. One obvious approach: remove current implementation; issue explicitly says no replacement design.
- **ADR:** Required during implementation: create a new ADR recording removal of the TachyonFX dependency/effects/settings as the accepted cleanup decision, mark ADR-0029 `Superseded by ADR-00XX`, and update `docs/adr/README.md`. This is explicit because issue #128 materially reverses ADR-0029’s accepted external dependency and TUI effects architecture.

## Key assumptions

- **Observed:** `tui.effects` exists only for TachyonFX-backed Mission Control effects in current code.
- **Inferred:** Removing `tui.effects` entirely is cleaner than keeping an inert config key because issue says remove or simplify settings/schema/tests if it only exists for this TachyonFX implementation.
- **Inferred:** Existing non-effect Mission Control running/cancel status must remain through `MissionControlState::running_prompt_cancelable()` and status text, but animated/static `run ◐` / `run` effect-owned status should go.
- **Inferred:** Historical changelog entries can remain if they are release history; any remaining matches in `CHANGELOG.md` need explicit historical context or acceptance from issue criteria.
- **Unknown:** Exact next ADR number at implementation time; current index shows ADR-0039 as latest, so likely ADR-0040 if no newer ADR lands first.

## Implementation tasks

### Task 1 — Remove dependency

- **What:** Delete `tachyonfx` from direct dependencies and regenerate lockfile.
- **Where:** `Cargo.toml`; `Cargo.lock`.
- **Why:** Removes external dependency footprint and prevents current implementation from constraining future design.
- **Acceptance criteria:** `rg -n "tachyonfx|TachyonFX|Tachyon" Cargo.toml Cargo.lock` has no active dependency/package hits.
- **Guardrails:** Do not add replacement animation/effects dependency. Do not touch unrelated dependencies.
- **Verification:** `cargo check`; `cargo tree -i tachyonfx` should fail with “package ID specification `tachyonfx` did not match any packages” or equivalent no-package result.

### Task 2 — Remove tracked TachyonFX vendor/reference subtree

- **What:** Delete tracked `repos/tachyonfx/` if it exists only for current TachyonFX implementation/reference material.
- **Where:** `repos/tachyonfx/`.
- **Why:** Issue requests complete removal of current TachyonFX footprint; leaving a tracked TachyonFX source tree would keep hundreds of active repository hits.
- **Acceptance criteria:** `git ls-files repos/tachyonfx` returns no files, or implementation report documents an explicit archival/out-of-scope rationale approved by issue scope.
- **Guardrails:** Verify references before deletion; use non-destructive `trash` for local deletion workflow where practical, then stage deletion through git. Do not delete unrelated `repos/` content.
- **Verification:** `git ls-files repos/tachyonfx`; `rg -n "tachyonfx|TachyonFX|Tachyon" repos -g '!target'`.

### Task 3 — Delete TUI effects boundary and call sites

- **What:** Remove `src/tui/effects.rs` and all effect manager lifecycle from Mission Control.
- **Where:** `src/tui/effects.rs`; `src/tui/mod.rs`; `src/tui/controller/app.rs`; `src/tui/controller/app_support.rs`; `src/tui/controller/pacing.rs`; `src/tui/controller/drain.rs`.
- **Why:** Eliminates current TachyonFX implementation, tick/process scheduling, effect-trigger plumbing, and redraw/poll behavior caused only by effects.
- **Acceptance criteria:** `src/tui/effects.rs` deleted; no `TuiEffects`, `TuiEffectFrame`, `configured_tui_effect_mode`, `effects_active`, `running_status_animation_active`, `activity_completions`, `activity_movements`, `transcript_card_arrival`, or `assistant_reveal` effect-trigger fields remain unless used for non-effect behavior with clear evidence.
- **Guardrails:** Preserve provider worker lifecycle, TUI event draining, VisualPacer streaming, Git refresh, cancellation, prompt submission, cursor blink, toast expiry, and scroll throttling semantics. Do not serialize new TUI state.
- **Verification:** `rg -n "TuiEffects|TuiEffectFrame|configured_tui_effect_mode|effects_active|running_status_animation_active|transcript_card_arrival|assistant_reveal|activity_completions|activity_movements" src/tui src/test_support`.

### Task 4 — Simplify rendering and remove effect target helpers

- **What:** Return renderer APIs to static rendering only.
- **Where:** `src/tui/render/mod.rs`; `src/tui/render/prompt.rs`; `src/tui/render/transcript.rs`; `src/tui/transcript_cards.rs` only if card IDs become unused.
- **Why:** Removes effect-owned running status and target-rectangle helpers that exist only for animation/reveal/card effects.
- **Acceptance criteria:** `render::draw` is the normal draw entry; prompt status title no longer accepts effect running status; transcript no longer imports effects or exposes assistant/card target helpers unless independently used.
- **Guardrails:** Keep transcript cards, copy-safe text, markdown rendering, scroll math, narrow fallback, prompt metadata, cancel hint, and status text unchanged except removal of effect artifacts.
- **Verification:** Existing TUI render tests pass after deleting/replacing effect-specific tests; targeted command `cargo test tui::render` if filter matches, otherwise run named render tests affected by prompt/transcript changes.

### Task 5 — Remove effect config/settings surface

- **What:** Remove `TuiEffectMode`, `TuiSettings.effects`, `TuiSettings` if empty, and public re-exports/tests/docs/examples for `tui.effects`.
- **Where:** `src/config/settings.rs`; `src/config/mod.rs`; `tests/foundation.rs`; config tests in `src/config/mod.rs`/`src/config/settings.rs`; `config/example.settings.json`; generated schema behavior tests if impacted.
- **Why:** `tui.effects` only controls removed TachyonFX behavior; keeping inert config would advertise dead behavior.
- **Acceptance criteria:** `rg -n "tui\.effects|TuiEffectMode|TuiSettings|\"effects\": \"standard\"" src tests config docs README.md` shows no active current setting docs/tests/code. If `TuiSettings` remains for future nested settings, it has no `effects` key and no TachyonFX language. `tests/foundation.rs` no longer asserts public `TuiEffectMode`/`TuiSettings` API for removed effects config.
- **Guardrails:** Preserve unknown-field retention for settings writes and generated `$schema` behavior. Do not remove unrelated settings groups or legacy migrations.
- **Verification:** `cargo test config::`; `cargo test settings_schema_generation_writes_state_schema_with_core_properties settings_schema_setup_preserves_existing_custom_schema normalized_settings_update_preserves_nested_unknowns_and_removes_legacy_keys`.

### Task 6 — Remove effect trigger DTOs and state fields if dead

- **What:** Delete activity/reveal trigger structs, assistant reveal baseline fields, and related tests if they have no non-effect consumer.
- **Where:** `src/tui/state/mod.rs`; `src/tui/state/activity_state.rs`; `src/tui/state/prompt_state.rs`; `src/tui/controller/drain.rs`; `src/tui/state/tests/activity.rs`; `src/tui/mod.rs` tests.
- **Why:** Dead props/exports are required cleanup after deleting effects.
- **Acceptance criteria:** No unused imports/exports/fields; no reveal/completion/movement trigger state remains solely for removed animation behavior.
- **Guardrails:** Do not alter activity tree ordering/status transitions, transcript event creation, run completion state, or prompt cancellation behavior.
- **Verification:** `cargo check`; `cargo clippy -- -D warnings`.

### Task 7 — Remove profiling harness effects scenario

- **What:** Delete `tui_effects_once` and ignored `profile_cpu_tui_effects` benchmark or replace with static TUI render profiling only if still useful.
- **Where:** `src/test_support/profile_harness.rs`; `docs/features/cpu-hotspot-profiling.md`; any profiling history references.
- **Why:** Prevents test-only code from keeping deleted TUI effects API alive.
- **Acceptance criteria:** No `profile_cpu_tui_effects`, `tui_effects`, or `src/tui/effects.rs` current-code profiling references remain unless explicitly marked historical.
- **Guardrails:** Do not disturb unrelated CPU/memory profiling scenarios.
- **Verification:** `rg -n "tui_effects|profile_cpu_tui_effects|src/tui/effects\.rs" src docs`.

### Task 8 — Update user-facing docs and current visual artifacts

- **What:** Remove shipped TachyonFX/effects/current `tui.effects` claims from docs.
- **Where:** `README.md` if needed; `docs/features/configuration.md`; `docs/features/mission-control-tui.md`; `docs/features/cpu-hotspot-profiling.md`; `tui-demo.html` if treated as current visual demo.
- **Why:** Users must not see removed effects as supported behavior.
- **Acceptance criteria:** Configuration docs no longer list `tui.effects`; Mission Control docs no longer mention TachyonFX artifacts; profiling docs no longer list active TUI effects benchmark; visual demo no longer points to deleted `src/tui/effects.rs`.
- **Guardrails:** Keep historical release notes intact unless search acceptance requires archival markers. Do not remove unrelated Mission Control feature docs.
- **Verification:** `rg -n "tachyonfx|TachyonFX|Tachyon|tui\.effects|src/tui/effects\.rs" docs/features README.md tui-demo.html`.

### Task 9 — Update governance docs per lifecycle policy

- **What:** Mark TachyonFX-specific governance as non-current and update indexes.
- **Where:** New ADR file under `docs/adr/00XX-remove-current-tachyonfx-effects.md` (likely `0040`); `docs/adr/0029-use-tachyonfx-for-configurable-mission-control-effects.md`; `docs/adr/0032-display-only-derived-transcript-cards.md`; `docs/adr/README.md`; `docs/prd/0048-configurable-mission-control-tui-effects.md`; `docs/prd/0049-mission-control-advanced-tui-effects.md`; `docs/prd/0058-mission-control-transcript-card-timeline.md`; `docs/prd/README.md`.
- **Why:** Accepted/completed governance docs currently imply TachyonFX is shipped implementation guidance; issue requires deprecated/superseded/archival clarity.
- **Acceptance criteria:** New ADR records removal decision; ADR-0029 no longer appears Accepted as current guidance and is marked superseded; PRD documents or indexes clearly note removed behavior or archival status; remaining TachyonFX mentions are explicitly historical/deprecated/superseded.
- **Guardrails:** Do not rewrite unrelated product history. Keep PRD/ADR status body and README index synchronized.
- **Verification:** `rg -n "tachyonfx|TachyonFX|Tachyon|tui\.effects" docs/adr docs/prd` and inspect each remaining match for explicit historical/deprecated/superseded context.

### Task 10 — Update tests to assert no-TachyonFX baseline

- **What:** Remove legacy effect-specific tests and add/adjust tests for static Mission Control baseline where behavior would otherwise be unguarded.
- **Where:** `src/tui/effects.rs` tests removed; `src/tui/render/tests/prompt.rs`; `src/tui/controller/pacing.rs` tests; `src/config/mod.rs` tests; `src/tui/mod.rs` drain tests; `src/tui/render/transcript.rs` tests.
- **Why:** Tests should stop asserting removed behavior and should prove TUI still renders/operates without effect plumbing.
- **Acceptance criteria:** Focused tests pass; no tests reference `tachyonfx`, `TuiEffects`, or `tui.effects`; prompt cancel/status rendering still covered.
- **Guardrails:** Do not broaden tests into live provider/network/TUI real-terminal dependencies.
- **Verification:** `cargo test tui`; `cargo test config`; fallback `cargo test`.

### Task 11 — Regenerate generated agent docs after structure changes

- **What:** Regenerate generated `AGENTS.md` guidance after deleting `src/tui/effects.rs` and removing TUI effects/config symbols.
- **Where:** root `AGENTS.md` and hierarchical generated docs, especially `src/tui/AGENTS.md`.
- **Why:** Generated repo guidance currently lists `effects.rs`; stale agent docs would direct future agents to deleted code.
- **Acceptance criteria:** Generated guidance no longer references deleted `src/tui/effects.rs`, `TuiEffects`, or `TuiEffectMode` as current code.
- **Guardrails:** Do not manually edit generated files; use repo convention/tooling for generated agent docs. Preserve custom notes in `AGENTS_CUSTOM.MD`.
- **Verification:** `rg -n "effects\.rs|TuiEffectMode|TuiEffects|tachyonfx|TachyonFX" AGENTS.md src/**/AGENTS.md docs/**/AGENTS.md` and inspect any historical/current false positives.

### Task 12 — Final repository-wide cleanup and verification

- **What:** Run cleanup searches and full Rust verification.
- **Where:** Whole repository.
- **Why:** Ensures dependency, code, docs, and tests satisfy issue acceptance and no dead code remains.
- **Acceptance criteria:** Suggested verification commands pass or known harness-only failures are explicitly reported with evidence; remaining search hits are historical/deprecated/archival only.
- **Guardrails:** Do not start replacement effects work. Do not change provider/session/tool/hook/subagent semantics. Do not commit before verification evidence.
- **Verification:**
  - `rg -n "tachyonfx|TachyonFX|Tachyon|tui\.effects|TuiEffect" -g '!target'`
  - `rg -n "tachyonfx|TachyonFX|Tachyon" Cargo.toml Cargo.lock src tests docs repos CHANGELOG.md`
  - `rg -n "tui\.effects|TuiEffectMode|TuiEffects|TuiEffectFrame|src/tui/effects\.rs" src tests docs config README.md CHANGELOG.md AGENTS.md src/**/AGENTS.md`
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test`
  - `cargo clippy -- -D warnings`

## Acceptance criteria for issue handoff

- No TachyonFX dependency in `Cargo.toml` or `Cargo.lock`.
- `repos/tachyonfx/` removed or explicitly justified as archival/out-of-scope with issue-approved rationale.
- `src/tui/effects.rs` removed.
- Mission Control static rendering, prompt input, cancellation hint, activity tree, transcript cards, Git pane, model/login/session modals, and run lifecycle still compile and tests pass.
- `tui.effects` config removed or proven intentionally non-TachyonFX with docs/tests.
- User docs do not advertise TachyonFX/current effects.
- ADR-0029 marked superseded by a new ADR that records removal of current TachyonFX implementation/dependency/settings, and ADR index synchronized.
- Remaining `tachyonfx|TachyonFX|Tachyon` hits are explicitly historical/deprecated/superseded/archival.

## Risks / unknowns

- Removing `TuiSettings` may affect public config exports from `magi_code::config`; check `tests/foundation.rs` and semver expectations before deleting public exports.
- `CHANGELOG.md` historical entries may intentionally remain; issue search acceptance includes `CHANGELOG.md`, so implementation may need explicit historical markers instead of deletion.
- `tests/foundation.rs` currently imports/asserts `TuiEffectMode` and `TuiSettings`; removing public config exports requires updating this public API compatibility test instead of leaving inert dead API.
- `src/tui/AGENTS.md` currently lists `effects.rs`; generated agent docs must be regenerated after source deletion.
- `docs/prd/0058` has broader transcript-card scope with TachyonFX as polish only; mark removed polish carefully without implying transcript cards were removed.
- `repos/tachyonfx/` is tracked and contains many TachyonFX hits; implementation should delete it unless maintainer confirms it is unrelated archival material.

## Ready for implementation

YES — prerequisites passed and plan scopes exact files/symbols, guardrails, acceptance criteria, and verification commands.
