# Issue #157 TUI File Split Extraction Plan

## Objective

Refactor oversized Rust source files by extracting tests first, then splitting remaining production code into focused modules. Pure structural refactor only: no behavior changes, no public API changes, no feature work.

## Scope

### In Scope

- Extract inline `#[cfg(test)] mod tests` blocks from oversized files into adjacent test files.
- Split remaining production files above ~1,500 lines into focused module files.
- Preserve crate/module visibility with `pub(crate)`, `pub(in crate::tui)`, and `pub(super)` as needed.
- Keep root aggregator modules as wiring/re-export only.
- Remove dead imports/exports after each step.
- Verify after each extraction step.

### Out of Scope

- Behavior changes.
- Public API changes.
- Test rewrites beyond file relocation/import repair.
- New abstractions unrelated to extraction.
- Broad module redesign beyond reducing target files.

## Constraints

- Pure structural refactor, no behavioral changes.
- Preserve module-private visibility.
- No public API surface changes.
- Each extraction step independently verifiable:
  - `cargo fmt --check`
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`
- Remove dead imports/exports after each step.
- Keep root aggregator modules as wiring/re-export only.

## Acceptance Criteria

- Targeted files reduced to ~1,500 lines or explicitly deferred with rationale.
- Root aggregator modules contain wiring/re-exports only.
- `cargo fmt --check` passes.
- `cargo test --quiet` passes.
- `cargo clippy -- -D warnings` clean.
- No public API surface changes.

## Verification Commands

Run after every step:

```bash
cargo fmt --check
cargo test --quiet
cargo clippy -- -D warnings
```

Run after final step:

```bash
{ find src/tui src/hooks -name '*.rs' ! -path '*/tests/*' ! -name 'tests.rs'; printf '%s\n' src/model_catalog.rs; } | xargs wc -l | sort -rn | head -20
```

## Strategy

Two-tier extraction.

1. Tier 1 low risk: extract inline `#[cfg(test)] mod tests` blocks into separate files with `#[path]` module wiring. Mechanical movement; no production code changes. This immediately resolves 5 of 8 oversized production files. Extracted test files may exceed 1,500 lines because issue acceptance targets production files only.
2. Tier 2 higher risk: split production code still above ~1,500 lines by moving impl blocks/function groups into focused sibling modules. Rust allows impl blocks to be split across files in same module tree.

## Estimated Line Counts

| File | Current Lines | Inline Test Lines | Production Lines | After Tier 1 | Final Target | Status |
|---|---:|---:|---:|---:|---:|---|
| `src/tui/input/mod.rs` | 4,094 | 3,280 | ~814 | ~814 | ~814 | resolved by test extraction |
| `src/tui/mod.rs` | 3,679 | 3,479 | ~200 | ~200 | ~200 | resolved by test extraction |
| `src/tui/transcript_cards.rs` | 2,951 | 1,162 | ~1,789 | ~1,789 | <1,500 per file | needs production split |
| `src/model_catalog.rs` | 2,897 | 1,784 | ~1,113 | ~1,113 | ~1,113 | resolved by test extraction |
| `src/tui/state/mod.rs` | 2,133 | 112 + primary-agent state tests | ~1,912 | after test extraction ~1,912 | <1,500 per file | needs test extraction + production split |
| `src/hooks/runtime.rs` | 2,053 | already external | ~2,050 | ~2,050 | <1,500 per file | needs production split |
| `src/tui/controller/app.rs` | 1,759 | 0 | ~1,759 | ~1,759 | <1,500 per file | needs production split |
| `src/tui/input/mouse.rs` | 1,645 | 1,061 | ~584 | ~584 | ~584 | resolved by test extraction |

No planned deferrals. If a production split reveals cyclic dependencies that make a file remain above ~1,500 lines, defer only with explicit rationale in implementation notes and keep behavior unchanged.

## Phase 1: Tier 1 Test Extractions

Execute sequentially, despite conceptual parallel safety. Verify after each step to isolate breakage.

### Step 1.1: Extract `src/tui/mod.rs` tests

- What: Move inline `#[cfg(test)] mod tests` block from `src/tui/mod.rs` into `src/tui/tests.rs`.
- Where:
  - Source block: `src/tui/mod.rs`, lines 201-3679.
  - Target file: `src/tui/tests.rs`.
  - Replacement wiring in `src/tui/mod.rs`:
    ```rust
    #[cfg(test)]
    #[path = "tests.rs"]
    mod tests;
    ```
- Why: Reduces root TUI module from 3,679 lines to ~200 lines and makes it wiring/runtime entrypoint only.
- Moves:
  - Entire inline `mod tests` content.
  - Test helpers inside block: `test_paths`, `test_app`, `start_sse_server`, and related fixtures.
- Visibility/import adjustments:
  - Keep tests as child module of `tui`; private parent items remain accessible through `super::*` if existing tests used it.
  - Add local imports inside `src/tui/tests.rs` only if extraction exposes missing imports.
  - Do not make production items public to satisfy tests unless unavoidable; prefer `super::` access.
- Guardrails:
  - Do not change production code behavior.
  - Do not move root runtime functions or re-exports.
  - Remove imports from `src/tui/mod.rs` only if they were test-only and become unused.
- Acceptance criteria:
  - `src/tui/mod.rs` ~200 lines.
  - Tests compile from `src/tui/tests.rs`.
  - No new public exports.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 1.2: Extract `src/tui/input/mod.rs` tests

- What: Move both inline test modules from `src/tui/input/mod.rs` into explicit adjacent test files.
- Where:
  - Source blocks:
    - `mod tests`: lines 814-4008 (~3,195 lines).
    - `mod primary_agent_input_tests`: lines 4010-4094 (~85 lines).
  - Target files:
    - `mod tests` -> `src/tui/input/tests.rs`.
    - `mod primary_agent_input_tests` -> `src/tui/input/primary_agent_input_tests.rs`.
  - Replacement wiring in `src/tui/input/mod.rs`:
    ```rust
    #[cfg(test)]
    #[path = "tests.rs"]
    mod tests;

    #[cfg(test)]
    #[path = "primary_agent_input_tests.rs"]
    mod primary_agent_input_tests;
    ```
- Why: Reduces input module from 4,094 lines to ~814 lines.
- Moves:
  - Move `mod tests` body into `src/tui/input/tests.rs`.
  - Move `mod primary_agent_input_tests` body into `src/tui/input/primary_agent_input_tests.rs`.
  - Test helpers inside `mod tests`: `key`, `modified_key`, `state_with_activity`, and related helpers.
- Visibility/import adjustments:
  - Keep existing `#[cfg(test)]` functions outside test modules in `mod.rs`, including `handle_key` and `handle_key_with_viewport` at lines 192-265. They are pub(crate) test entrypoints used by external tests.
  - Preserve original module names through explicit `#[path]` wiring; do not nest `primary_agent_input_tests` inside `tests.rs`.
  - Prefer `super::*` from each test file; add explicit imports only for names no longer in lexical scope.
- Guardrails:
  - Do not move production input dispatch code.
  - Do not widen `handle_key`/`handle_key_with_viewport` visibility.
  - Remove dead test-only imports left in `src/tui/input/mod.rs`.
- Acceptance criteria:
  - `src/tui/input/mod.rs` ~814 lines.
  - External tests using test-only wrappers still compile.
  - No public API changes.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 1.3: Extract `src/model_catalog.rs` tests

- What: Move inline `#[cfg(test)] mod tests` block from `src/model_catalog.rs` into separate test file.
- Where:
  - Source block: `src/model_catalog.rs`, lines 1114-2897.
  - Preferred target: `src/model_catalog/tests.rs` if converting `model_catalog` into directory module is acceptable.
  - Lower-risk target if keeping file module: `src/model_catalog_tests.rs` wired with:
    ```rust
    #[cfg(test)]
    #[path = "model_catalog_tests.rs"]
    mod tests;
    ```
- Why: Reduces model catalog file from 2,897 lines to ~1,113 lines while preserving public model catalog API.
- Moves:
  - Entire inline `mod tests` block and helpers.
- Visibility/import adjustments:
  - Preserve public items exactly:
    - `ModelId`
    - `ModelIdError`
    - `ModelCatalogEntry`
    - `CatalogForUi`
    - `CatalogSource`
    - `CatalogLoadResult`
    - `CachePreference`
    - `AggregatedCatalogForUi`
    - `load_aggregated_catalog`
    - `load_openai_codex_catalog`
    - `load_anthropic_catalog`
    - `validate_openai_codex_active`
    - `persist_selected_model`
    - `cached_model_context_window`
    - `switch_model`
    - `model_usage`
    - `catalog_cache_path`
    - `write_catalog_cache`
  - Preserve pub(crate) items and test-only access:
    - `resolve_claude_code_model_alias`
    - `claude_code_static_catalog`
    - `cached_model_thinking_levels`
    - `write_catalog_cache_for_configured_provider`
  - Do not change visibility on public or pub(crate) items.
- Guardrails:
  - Do not convert API shape unless required by Rust module path rules.
  - Do not rename exported types/functions.
  - Remove only imports that become unused after moving tests.
- Acceptance criteria:
  - `src/model_catalog.rs` ~1,113 lines.
  - Existing tests pass.
  - Public API unchanged.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 1.4: Extract `src/tui/input/mouse.rs` tests

- What: Move inline `#[cfg(test)] mod tests` block from `src/tui/input/mouse.rs` into separate file.
- Where:
  - Source block: `src/tui/input/mouse.rs`, lines 585-1645.
  - Target file options:
    - Preferred if `mouse` becomes directory module: `src/tui/input/mouse/tests.rs`.
    - Lower-risk if preserving file module: `src/tui/input/mouse_tests.rs` wired with:
      ```rust
      #[cfg(test)]
      #[path = "mouse_tests.rs"]
      mod tests;
      ```
- Why: Reduces mouse input file from 1,645 lines to ~584 lines.
- Moves:
  - Entire inline test module and helpers.
- Visibility/import adjustments:
  - Keep tests as child module so private mouse helpers remain accessible via `super::*`.
  - Add explicit imports in test file for crate-level types only when extraction requires it.
- Guardrails:
  - Do not alter mouse event behavior.
  - Do not widen production visibility unless compiler requires cross-module access; prefer child test module access.
- Acceptance criteria:
  - `src/tui/input/mouse.rs` ~584 lines.
  - Mouse tests pass from external test file.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 1.5: Extract `src/tui/transcript_cards.rs` tests

- What: Move inline `#[cfg(test)] mod tests` block from `src/tui/transcript_cards.rs` into separate test file.
- Where:
  - Source block: `src/tui/transcript_cards.rs`, lines 1790-2951.
  - Target file options:
    - Preferred if converting to directory module during Step 2.1: `src/tui/transcript_cards/tests.rs`.
    - Lower-risk before production split: `src/tui/transcript_cards_tests.rs` wired with:
      ```rust
      #[cfg(test)]
      #[path = "transcript_cards_tests.rs"]
      mod tests;
      ```
- Why: Reduces transcript card file from 2,951 lines to ~1,789 lines before production split.
- Moves:
  - Entire inline test module and helpers.
- Visibility/import adjustments:
  - Preserve access to private rendering/projection helpers through child module relationship where possible.
  - If later converting `transcript_cards.rs` to `transcript_cards/mod.rs`, move test wiring with module root.
- Guardrails:
  - Do not change card projection or visual line output.
  - Do not widen public API.
- Acceptance criteria:
  - Tests externalized.
  - File still above target but ready for Step 2.1.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 1.6: Classify remaining `src/tui/mod.rs` root items

- What: After Step 1.1, audit the remaining ~200 production lines in `src/tui/mod.rs` and either move non-wiring code to focused modules or document why each remaining item is legitimate module-boundary wiring/API surface.
- Where:
  - Remaining items expected in `src/tui/mod.rs`:
    - `TuiSessionConfig`
    - `TuiEvent`
    - `run_tui`
    - `send_critical`
    - `send_best_effort`
    - separator helpers
    - panic hook setup
- Why: Issue acceptance requires root aggregators to contain wiring/re-exports only; the root TUI file must not silently retain production helper clusters after test extraction.
- Required classification:
  - `TuiSessionConfig`: module-boundary configuration type consumed by the public TUI entrypoint; may remain if caller imports would otherwise churn.
  - `TuiEvent`: module-boundary event enum consumed across TUI modules; may remain as public event surface.
  - `run_tui`: single TUI entrypoint; may remain as root wiring into controller/runtime.
  - `send_critical` / `send_best_effort`: event-channel boundary helpers used by controller/runtime; may remain if documented as channel wiring, otherwise move to focused event helper module.
  - Separator helpers and panic hook: move out if they are implementation helpers rather than boundary wiring.
- Guardrails:
  - Do not weaken root aggregator rule by labeling large helper clusters as wiring.
  - Do not change caller-visible paths or TUI startup behavior.
  - If an item remains in `mod.rs`, add a concise implementation note in the extraction PR explaining why it is boundary wiring/API surface.
- Acceptance criteria:
  - `src/tui/mod.rs` contains only module declarations, re-exports, and documented boundary items.
  - Any non-boundary helper moved to focused module.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 1.7: Extract `src/tui/state/mod.rs` inline tests

- What: Move inline test modules from `src/tui/state/mod.rs` into adjacent state test files before production splitting.
- Where:
  - Source blocks:
    - existing inline tests around lines 2025-2133.
    - `primary_agent_state_tests` block if present in `src/tui/state/mod.rs`.
  - Target files:
    - `src/tui/state/tests.rs` for generic state tests.
    - `src/tui/state/primary_agent_state_tests.rs` for `primary_agent_state_tests`.
  - Replacement wiring in `src/tui/state/mod.rs`:
    ```rust
    #[cfg(test)]
    #[path = "tests.rs"]
    mod tests;

    #[cfg(test)]
    #[path = "primary_agent_state_tests.rs"]
    mod primary_agent_state_tests;
    ```
- Why: Removes test-only lines before production split and covers the inline primary-agent state tests called out by review.
- Guardrails:
  - Do not move production state transition code.
  - Do not widen visibility for tests; preserve child-module access through `#[path]`.
- Acceptance criteria:
  - State inline tests externalized.
  - `src/tui/state/mod.rs` contains production state root only before Step 2.3.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

## Phase 2: Tier 2 Production Code Splits

Execute sequentially. Each Phase 2 move group is its own checkpoint: move one group, repair imports/visibility, remove dead imports/exports, then run `cargo fmt --check`, `cargo test --quiet`, and `cargo clippy -- -D warnings` before the next group.

### Step 2.1: Split `src/tui/transcript_cards.rs` production code

- What: Split ~1,789 lines of production transcript card code into focused submodules.
- Where:
  - Current file: `src/tui/transcript_cards.rs`.
  - Suggested directory structure:
    ```text
    src/tui/transcript_cards/
    ├── mod.rs
    ├── projection.rs
    ├── visual_lines.rs
    ├── copy_mapping.rs
    └── tests.rs
    ```
  - Directory conversion rule: if converting `src/tui/transcript_cards.rs` to `src/tui/transcript_cards/mod.rs`, move/replace the original file; do not keep both `transcript_cards.rs` and `transcript_cards/mod.rs` because Rust treats that as duplicate module definitions.
- Why: Current production code remains ~1,789 lines after test extraction; split needed to meet target and isolate data projection, rendering, and copy mapping concerns.
- Moves:
  1. Data model + projection to `projection.rs` or module root:
     - `TranscriptCard`
     - `TranscriptCardRole`
     - `project_cards`
     - `project_entry`
     - `basic_card`
     - `assistant_card`
     - `tool_card`
     - projection helpers
     - Approx size: ~480 lines.
  2. Visual line generation + windowing to `visual_lines.rs`:
     - `visual_lines`
     - `cached_visual_lines_ref`
     - `visible_*_lines`
     - `card_visual_lines`
     - `append_*_card_lines`
     - wrapping helpers
     - styling helpers
     - Approx size: ~900 lines.
  3. Copy/activity-button mapping to `copy_mapping.rs`:
     - `text_position_for_visual_cell`
     - `activity_button_for_visual_cell`
     - `visual_text`
     - copy position helpers
     - Approx size: ~224 lines.
  4. Constants/imports stay in `mod.rs` if used across submodules, or move next to sole use.
- Ordered substeps:
  1. Move data model + projection group; repair imports/visibility; remove dead imports; run verification.
  2. Move visual line generation + windowing group; repair imports/visibility; remove dead imports; run verification.
  3. Move copy/activity-button mapping group; repair imports/visibility; remove dead imports; run verification.
  4. Move constants/imports to module root or sole-use module; repair imports/visibility; remove dead imports; run verification.
- Visibility/import adjustments:
  - Keep public/crate-visible API identical at `crate::tui::transcript_cards::*` by re-exporting only existing externally used items from `mod.rs`.
  - Use `pub(super)` for helpers shared between submodules.
  - Use `pub(in crate::tui)` only for items already visible to broader TUI code.
  - Avoid `pub` on new helper functions.
  - Remove imports from `mod.rs` after moving implementation.
- Guardrails:
  - Do not alter rendering output, wrapping, styling, or hit testing.
  - Do not change card data shape or caller paths.
  - Keep module root as wiring/re-export only plus minimal shared constants/types.
- Acceptance criteria:
  - No transcript card production file above ~1,500 lines.
  - Existing transcript card tests pass.
  - No public API changes.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 2.2: Split `src/hooks/runtime.rs` production code

- What: Split ~2,050 lines of hook runtime production code into records, payload, activity, and runtime coordinator modules.
- Where:
  - Current file: `src/hooks/runtime.rs`.
  - Suggested sibling-module structure declared from `src/hooks/mod.rs`:
    ```text
    src/hooks/
    ├── mod.rs        # declares runtime, records, payload, activity
    ├── runtime.rs    # imports siblings with super::{records, payload, activity}
    ├── records.rs
    ├── payload.rs
    ├── activity.rs
    └── tests.rs
    ```
  - Do not put plain `mod payload;` inside `runtime.rs`; Rust would resolve that to `src/hooks/runtime/payload.rs`, not sibling `src/hooks/payload.rs`. If implementation keeps declarations inside `runtime.rs`, use `#[path = "payload.rs"] mod payload;` (same for `records.rs` and `activity.rs`) instead.
- Why: Tests are already external, but production runtime remains above target. Splitting isolates lifecycle data, payload construction, activity emission, and phase execution.
- Moves:
  1. Phase/status enums + lifecycle records to `records.rs`:
     - `HookPhase`
     - `HookFailureCategory`
     - `HookLifecycleStatus`
     - `HookLifecycleRecord`
     - `HookContextInjection*`
     - Approx size: ~312 lines.
  2. Policy diagnostics/outcome to `records.rs` or `policy.rs` if smaller separation helps:
     - `HookDiagnostic`
     - `HookPolicyError`
     - `HookAction`
     - `HookOutcome`
     - Approx size: ~70 lines.
  3. TUI activity emission to `activity.rs`:
     - `hook_activity_*`
     - `emit_hook_activity_*`
     - Approx size: ~137 lines.
  4. Payload building to `payload.rs`:
     - `build_payload`
     - request/result/body/envelope builders
     - `write_payload_ref`
     - affected path handling
     - redaction helpers
     - Approx size: ~600 lines.
  5. Command runner may stay in `runtime.rs` or move to `command.rs` if needed:
     - `run_command`
     - `HookRun`
     - Approx size: ~240 lines.
  6. Runtime construction + phase execution remains in `runtime.rs`:
     - `HookRuntime` impl
     - `run_phase`
     - `apply_policy`
     - Approx size: ~480 lines.
- Ordered substeps:
  1. Move phase/status enums + lifecycle records; repair imports/visibility; remove dead imports; run verification.
  2. Move policy diagnostics/outcome; repair imports/visibility; remove dead imports; run verification.
  3. Move TUI activity emission; repair imports/visibility; remove dead imports; run verification.
  4. Move payload builders; repair imports/visibility; remove dead imports; run verification.
  5. Move command runner only if needed for line target; repair imports/visibility; remove dead imports; run verification.
  6. Trim runtime coordinator root to construction + phase execution; repair imports/visibility; remove dead imports; run verification.
- Visibility/import adjustments:
  - Preserve existing external paths from `crate::hooks::runtime::*` by re-exporting moved public/crate-visible types from `runtime.rs` if callers depend on that path.
  - Use `pub(crate)` only for items already crate-visible.
  - Use `pub(super)` for helper functions shared between `runtime.rs`, `payload.rs`, and `activity.rs`.
  - Keep tests wired through existing `#[path = "tests.rs"]` pattern.
- Guardrails:
  - Do not change hook phase semantics, policy behavior, payload shape, redaction, or activity events.
  - Do not widen hook runtime API.
  - Preserve tests path.
- Acceptance criteria:
  - `src/hooks/runtime.rs` below ~1,500 lines.
  - Moved modules focused by concern.
  - Existing hook tests pass.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 2.3: Split `src/tui/state/mod.rs` production code

- What: Split large `MissionControlState` impl blocks into focused files within existing `state` module.
- Where:
  - Current file: `src/tui/state/mod.rs`.
  - Existing submodules remain:
    - `activity_state`
    - `git_state`
    - `modal`
    - `primary_agent_state`
    - `prompt_state`
    - `transcript_state`
  - Suggested additional files:
    ```text
    src/tui/state/
    ├── mod.rs
    ├── layout.rs
    ├── output_events.rs
    ├── prompt_actions.rs
    ├── provider_context.rs
    └── tests.rs
    ```
- Why: `mod.rs` contains ~2,021 production lines, dominated by two large `MissionControlState` impl blocks (~1,210 and ~545 lines). Splitting impl blocks is mechanically safe and preserves type ownership.
- Moves:
  1. Layout/focus/scroll methods to `layout.rs`:
     - viewport calculations
     - focus transitions
     - scroll state updates
     - layout-dependent helpers
  2. Output event application to `output_events.rs`:
     - methods that apply agent/tool/provider output events to transcript/activity state.
  3. Prompt/autocomplete methods to `prompt_actions.rs`:
     - prompt editing coordination
     - autocomplete state transitions
     - submission readiness helpers
  4. Provider context injection helpers to `provider_context.rs`:
     - `provider_context_injection_transcript_row`
     - `provider_context_injection_item_count`
     - related helper functions
     - Approx size: ~28+ lines.
  5. Keep struct definition, module declarations, and re-exports in `mod.rs`.
- Ordered substeps:
  1. Move layout/focus/scroll methods; repair imports/visibility; remove dead imports; run verification.
  2. Move output event application methods; repair imports/visibility; remove dead imports; run verification.
  3. Move prompt/autocomplete methods; repair imports/visibility; remove dead imports; run verification.
  4. Move provider context injection helpers; repair imports/visibility; remove dead imports; run verification.
  5. Trim `mod.rs` to struct definition, module declarations, and re-exports; repair imports/visibility; remove dead imports; run verification.
- Visibility/import adjustments:
  - Split `impl MissionControlState` blocks across new files using `use super::*` or explicit imports.
  - Keep methods with original visibility.
  - Use `pub(super)` for helpers shared only inside `state` module.
  - Do not move existing submodule public types unless needed.
  - Remove dead imports from `mod.rs` after each move.
- Guardrails:
  - Do not change state transition semantics.
  - Do not serialize new TUI focus/layout/render state into sessions.
  - Do not alter existing submodule responsibilities.
- Acceptance criteria:
  - `src/tui/state/mod.rs` below ~1,500 lines.
  - No state module file above ~1,500 lines.
  - Tests pass.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

### Step 2.4: Split `src/tui/controller/app.rs` production code

- What: Split single large `MissionControlApp` impl into focused impl files.
- Where:
  - Current file: `src/tui/controller/app.rs`.
  - Suggested structure:
    ```text
    src/tui/controller/app.rs
    src/tui/controller/app/
    ├── auth.rs
    ├── catalog.rs
    ├── git.rs
    ├── modals.rs
    ├── submit.rs
    ├── workers.rs
    └── compaction.rs
    ```
  - Alternative if Rust module naming conflict requires it: convert `app.rs` into `app/mod.rs` and move impl files under `app/`. If converting, move/replace the original `app.rs`; do not keep both `src/tui/controller/app.rs` and `src/tui/controller/app/mod.rs`. If preserving `app.rs`, declare child files with `#[path = "app/auth.rs"] mod auth;` style wiring or declare modules from the parent controller module and import via `super`.
- Why: `app.rs` is ~1,759 lines with one large impl block. Splitting method groups keeps controller responsibilities readable while preserving `MissionControlApp` type path.
- Moves:
  1. Keep in `app.rs` or `app/mod.rs`:
     - `MissionControlApp` struct definition.
     - `new`.
     - `run`.
     - Construction/run loop group ~403 lines.
  2. Git refresh coordination to `git.rs`:
     - Approx size: ~116 lines.
  3. UI modals + persisted selections to `modals.rs`:
     - Approx size: ~123 lines.
  4. Worker lifecycle/cancellation to `workers.rs`:
     - Approx size: ~109 lines.
  5. Prompt submission to `submit.rs`:
     - Approx size: ~386 lines.
  6. Compaction worker to `compaction.rs`:
     - Approx size: ~99 lines.
  7. Auth/login/custom providers to `auth.rs`:
     - Approx size: ~396 lines.
  8. Model selection/catalog to `catalog.rs`:
     - Approx size: ~99 lines.
- Ordered substeps:
  1. Move git refresh coordination; repair imports/visibility; remove dead imports; run verification.
  2. Move UI modals + persisted selections; repair imports/visibility; remove dead imports; run verification.
  3. Move worker lifecycle/cancellation; repair imports/visibility; remove dead imports; run verification.
  4. Move prompt submission; repair imports/visibility; remove dead imports; run verification.
  5. Move compaction worker; repair imports/visibility; remove dead imports; run verification.
  6. Move auth/login/custom providers; repair imports/visibility; remove dead imports; run verification.
  7. Move model selection/catalog; repair imports/visibility; remove dead imports; run verification.
  8. Trim app root to struct/new/run and module wiring; repair imports/visibility; remove dead imports; run verification.
- Visibility/import adjustments:
  - Split `impl MissionControlApp` blocks across files.
  - Keep original method visibility.
  - Use `pub(super)` for helper functions needed across controller submodules.
  - Preserve caller path to `MissionControlApp`.
  - Avoid exporting new controller internals.
- Guardrails:
  - Do not change event loop behavior, cancellation semantics, login/auth behavior, model switching, or prompt submission behavior.
  - Do not add async or new threading model.
  - Do not alter public CLI/TUI contract.
- Acceptance criteria:
  - `src/tui/controller/app.rs` below ~1,500 lines.
  - No new app submodule file above ~1,500 lines.
  - Tests and clippy pass.
- Verification:
  ```bash
  cargo fmt --check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```

## Checkpoint Protocol

For every step:

1. Move only one planned block/group.
2. Repair imports and minimal visibility.
3. Remove dead imports/exports.
4. Run:
   ```bash
   cargo fmt --check
   cargo test --quiet
   cargo clippy -- -D warnings
   ```
5. If any command fails, fix only extraction fallout before continuing.
6. Record any unavoidable deviation with file path, reason, and verification result.

## Visibility Rules

- Preserve all existing `pub` items exactly.
- Prefer private items when code remains in same module.
- Use `pub(super)` for sibling submodule sharing.
- Use `pub(in crate::tui)` only for TUI-internal sharing that already existed semantically.
- Use `pub(crate)` only when callers outside immediate parent already require it.
- Do not introduce new public API for test access.
- For extracted tests, preserve child-module access where possible with `#[path] mod tests;` from original module.

## Root Aggregator Rules

Root modules should contain only:

- `mod` declarations.
- Required `pub(crate)`/`pub(in ...)` re-exports preserving existing call paths.
- Type definitions that form module boundary, when moving them would churn caller imports.
- Small shared constants only when used by multiple child modules.

Root modules should not contain:

- Large impl blocks.
- Rendering pipelines.
- Command/payload construction internals.
- Test bodies.
- Large helper clusters.

## Risk Register

| Risk | Impact | Mitigation |
|---|---|---|
| Circular module dependencies when extracting impl blocks | Compile failures or pressure to widen visibility | Split one group at a time; use parent module shared types; prefer `pub(super)` over `pub(crate)` |
| Extracted tests lose private helper access | Test compile failures | Keep tests as child modules via `#[path]`; avoid integration-test style relocation |
| `transcript_cards.rs` rendering pipeline tightly coupled | Subtle visual/copy mapping regressions | Move projection, visual lines, and copy mapping separately; run full tests after each move |
| `hooks/runtime.rs` central coordinator depends on payload/activity internals | Visibility churn or behavior drift | Keep `run_phase` coordinator in `runtime.rs`; move pure builders/emitters first |
| `MissionControlState` methods interdependent | Import noise or accidental state behavior change | Split impl blocks by concern; avoid method body edits except paths/imports |
| `MissionControlApp` event loop changes during split | TUI behavior regressions | Keep `new` and `run` in root app file; move leaf helper groups first |
| Public API drift from re-export changes | Downstream compile breakage | Preserve existing paths; avoid renames; inspect compiler failures as API drift signals |
| Clippy warnings from moved imports | CI failure | Remove unused imports after each step before proceeding |

## Defer Policy

No deferrals planned. A file may remain above ~1,500 lines only if extraction would require behavior changes or public API changes. If deferral happens, implementation must document:

- File path.
- Remaining line count.
- Exact blocker.
- Why further split violates constraints.
- Follow-up recommendation.

## Final Completion Checklist

- [ ] Phase 1 Step 1.1 complete and verified.
- [ ] Phase 1 Step 1.2 complete and verified.
- [ ] Phase 1 Step 1.3 complete and verified.
- [ ] Phase 1 Step 1.4 complete and verified.
- [ ] Phase 1 Step 1.5 complete and verified.
- [ ] Phase 1 Step 1.6 complete and verified.
- [ ] Phase 1 Step 1.7 complete and verified.
- [ ] Phase 2 Step 2.1 complete and verified.
- [ ] Phase 2 Step 2.2 complete and verified.
- [ ] Phase 2 Step 2.3 complete and verified.
- [ ] Phase 2 Step 2.4 complete and verified.
- [ ] Final line-count command shows target files reduced to ~1,500 or documented deferred.
- [ ] Root aggregator modules are wiring/re-export only.
- [ ] No public API surface changes.
- [ ] `cargo fmt --check` passes.
- [ ] `cargo test --quiet` passes.
- [ ] `cargo clippy -- -D warnings` clean.
