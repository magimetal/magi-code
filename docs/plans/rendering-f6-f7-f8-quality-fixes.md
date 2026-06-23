# Rendering Quality Findings F6-F8 Implementation Plan

## Objective

Fix three verified low-risk `src/rendering/` findings without public API, dependency, or behavior regressions:

- F6: prewarm syntect assets before TUI render loop to remove first highlighted-code cold-start hitch.
- F7: refactor oversized `render_with_pulldown()` into private renderer state struct, pure behavior-preserving change.
- F8: pin syntax-role heuristic behavior with theme-dependent stability tests and source comment.

## Evidence Snapshot

- **Observed:** `src/rendering/highlight.rs` owns `static ASSETS: OnceLock<HighlightAssets>` and currently initializes through `ASSETS.get_or_init(load_assets)` inside `highlight_code()`.
- **Observed:** `load_assets()` calls `SyntaxSet::load_defaults_newlines()` and `ThemeSet::load_defaults()`, so first highlighted code block pays load cost.
- **Observed:** `src/cli/mod.rs` routes both `crate::tui::run_tui(tui_config)` and `crate::tui2::run_tui(tui_config)` from one branch after `TuiSessionConfig` creation.
- **Observed:** `src/rendering/markup.rs::render_with_pulldown()` contains parser setup, all mutable render state, and one large `match` over pulldown events.
- **Observed:** `src/rendering/highlight.rs::role_for_style()` maps InspiredGitHub RGB colors to `DisplayRole` values through thresholds.
- **Inferred:** F6 is an internal startup-latency placement issue; CLI TUI branch is smallest common call site.
- **Inferred:** F7 should be pure structural refactor; existing rendering tests are primary safety net.
- **Inferred:** F8 should not replace syntect pipeline; stability tests catch future theme/threshold drift with less risk.

## Documentation Decisions

- PRD: skipped. Internal performance/refactor/test hardening only; no new product behavior.
- RFC: skipped. Single known implementation path; no unsettled public/API/runtime contract proposal.
- ADR: skipped. No new subsystem, dependency, persistence/config model, or architectural boundary change.

## Global Constraints

- Source edits limited to:
  - `src/rendering/highlight.rs`
  - `src/rendering/markup.rs`
  - `src/cli/mod.rs` for prewarm call only
- All new items stay `pub(crate)` or private. No public API change.
- No dependency changes.
- No generated `AGENTS.md` edits.
- Rust 2024 / MSRV 1.88 compatible.
- Existing rendering output behavior must remain unchanged except earlier internal syntect asset initialization.

## Ordered Implementation Tasks

### Task 1 — Preflight rendering and CLI surface

- **What:** Re-read exact current code before editing and identify test module placement.
- **Where:**
  - `src/rendering/highlight.rs`
  - `src/rendering/markup.rs`
  - `src/rendering/mod.rs`
  - `src/cli/mod.rs` TUI launch branch
- **Why:** Confirm visibility, module access, existing tests, and pulldown helper boundaries before changing source.
- **Acceptance criteria:**
  - Implementer confirms `highlight` module is reachable from `crate::rendering::highlight`.
  - Implementer confirms `PULLDOWN_RENDER_COUNT` remains in `render_with_pulldown()`.
  - Implementer identifies existing `highlight.rs` tests and rendering/markup tests to run unchanged.
- **Guardrails:**
  - Do not edit production code before reading all target files.
  - Do not widen module visibility beyond required `pub(crate) fn prewarm()`.
- **Verification:**
  - Search/read evidence for `pub(crate) mod highlight`, `render_with_pulldown`, `PULLDOWN_RENDER_COUNT`, and TUI branch in `src/cli/mod.rs`.

### Task 2 — Implement F6 syntect prewarm API and test

- **What:** Add `pub(crate) fn prewarm()` in `src/rendering/highlight.rs` that calls `ASSETS.get_or_init(load_assets)`. Add unit test proving `ASSETS` becomes initialized after `prewarm()`.
- **Where:**
  - `src/rendering/highlight.rs`
- **Why:** Allows TUI startup path to pay syntect setup before first highlighted code-block render.
- **Acceptance criteria:**
  - `prewarm()` exists and is `pub(crate)`.
  - Function has no new allocation logic beyond existing `load_assets()` path.
  - Test checks `ASSETS` initialization after calling `prewarm()`; use `ASSETS.get().is_some()` for stable MSRV compatibility.
  - Existing `highlight_code()` still uses `ASSETS.get_or_init(load_assets)`.
- **Guardrails:**
  - Do not expose `HighlightAssets`.
  - Do not change theme selection in this task.
  - Do not add lazy background thread; prewarm remains synchronous.
- **Verification:**
  - Targeted test filter for new prewarm test, e.g. `cargo test prewarm --quiet`.

### Task 3 — Call F6 prewarm before both TUI entrypoints

- **What:** Insert `crate::rendering::highlight::prewarm();` immediately before the `return if args.tui_experimental { ... } else { ... };` block.
- **Where:**
  - `src/cli/mod.rs` inside `if args.tui || args.tui_experimental` after `tui_config` construction and before TUI run call.
- **Why:** One call site covers stable TUI and experimental TUI without changing print/headless behavior.
- **Acceptance criteria:**
  - Prewarm runs only for TUI launch path.
  - Call happens before `crate::tui2::run_tui(tui_config)` and `crate::tui::run_tui(tui_config)`.
  - No CLI argument, session, config, or provider behavior changes.
- **Guardrails:**
  - Do not prewarm in print mode.
  - Do not move or duplicate TUI config construction.
  - Do not change return structure beyond needed insertion.
- **Verification:**
  - `cargo check` after source edits.

### Task 4 — Probe current F8 token-role mappings before pinning tests

- **What:** Temporarily inspect current `highlight_code()` output for Rust tokens `fn`, `"hello"`, and `// comment` before adding stability assertions.
- **Where:**
  - `src/rendering/highlight.rs` tests or a temporary local debug assertion/probe removed before final code.
- **Why:** Tests must pin actual current InspiredGitHub mapping, not desired mapping.
- **Acceptance criteria:**
  - Implementer records actual roles produced for keyword, string literal, and comment token.
  - If provided expected role differs from actual role, final test expectation matches current behavior and plan deviation is noted in implementation summary.
  - No temporary debug code remains.
- **Guardrails:**
  - Do not change `role_for_style()` thresholds to make proposed tests pass.
  - Do not commit print/debug output.
- **Verification:**
  - Run focused temporary test/probe locally, then remove it or convert into final assertions.

### Task 5 — Add F8 role heuristic documentation and stability tests

- **What:** Add concise comment above `role_for_style()` documenting InspiredGitHub color dependency, then add three stability tests for Rust keyword/string/comment role mapping.
- **Where:**
  - `src/rendering/highlight.rs::role_for_style`
  - `src/rendering/highlight.rs` test module
- **Why:** RGB thresholds are theme-derived; tests catch silent drift if theme selection or thresholds change.
- **Acceptance criteria:**
  - Comment states role mapping depends on InspiredGitHub foreground colors selected in `load_assets()`.
  - Tests cover:
    - Rust `fn` maps to expected keyword-like `DisplayRole` observed in Task 4, preferably `Keyword` if current output matches.
    - Rust `"hello"` maps to expected string-like `DisplayRole`, preferably `String` if current output matches.
    - Rust `// comment` maps to expected comment-like `DisplayRole`, preferably `Comment` if current output matches.
  - Assertion messages mention InspiredGitHub/theme dependency.
- **Guardrails:**
  - Keep tests deterministic and credential/network-free.
  - Do not rewrite syntect integration to expose raw scopes.
  - Do not loosen tests to only “non-fallback”; existing test already covers that.
- **Verification:**
  - `cargo test rendering::highlight --quiet` or exact highlight test filter supported by current module path.

### Task 6 — Refactor F7 render state into private `MarkdownRenderer`

- **What:** Move mutable locals from `render_with_pulldown()` into a private struct, add `new()`, `handle_event(&mut self, event: Event<'_>)`, and `finish(self) -> Vec<DisplayLine>`.
- **Where:**
  - `src/rendering/markup.rs`
- **Why:** Reduces oversized function and local-state sprawl while keeping parser behavior unchanged.
- **Acceptance criteria:**
  - Private struct contains render state equivalent to current locals:
    - `lines`
    - `current`
    - `list_stack`
    - `blockquote_depth`
    - `heading_depth`
    - `in_code_block`
    - `code`
    - `table_alignments`
    - `table_row`
    - `link_url_stack`
  - `render_with_pulldown()` keeps parser setup and `#[cfg(test)] PULLDOWN_RENDER_COUNT` increment.
  - `render_with_pulldown()` loops over parser events and delegates to `renderer.handle_event(event)`, then returns `renderer.finish()`.
  - Event handling order and branch logic match previous `match` semantics.
- **Guardrails:**
  - Pure refactor: no output changes, no new tests required for behavior.
  - Keep helper visibility private.
  - Do not change `input_has_unclosed_fence` fallback path.
  - Do not alter table, list, blockquote, link URL, code fence, or diff-fence semantics.
- **Verification:**
  - Existing rendering/markup tests pass unchanged after refactor.

### Task 7 — Convert helper functions deliberately

- **What:** Keep existing free helpers if that minimizes diff, or convert only state-heavy helpers into `MarkdownRenderer` methods.
- **Where:**
  - `src/rendering/markup.rs`
- **Why:** Avoid unnecessary churn while still making event state ownership explicit.
- **Acceptance criteria:**
  - Calls formerly using `&mut lines`/`&mut current` remain correct through either helper functions or methods.
  - `flush_current`, `push_blank_if_needed`, `trim_trailing_blank`, `push_table_row`, and `push_table_separator` behavior remains unchanged.
  - No duplicated render logic remains in `render_with_pulldown()`.
- **Guardrails:**
  - Do not introduce traits, generics, or new modules.
  - Do not rename public/internal rendering types.
  - Do not add broad `#[allow]` attributes.
- **Verification:**
  - `cargo test rendering:: --quiet` or narrower available rendering test filters.

### Task 8 — Re-read touched files and remove dead code

- **What:** Re-read modified files and clean up unused imports, helper functions, duplicate branches, or temporary probe code.
- **Where:**
  - `src/rendering/highlight.rs`
  - `src/rendering/markup.rs`
  - `src/cli/mod.rs`
- **Why:** Refactor and probe work can leave dead code; project requires no unused code before completion.
- **Acceptance criteria:**
  - No unused imports/functions/helpers remain.
  - No temporary debug tests or prints remain.
  - No public visibility broader than required.
  - Diff touches only allowed source files.
- **Guardrails:**
  - Do not chase unrelated cleanup outside allowed files.
  - Do not edit generated docs.
- **Verification:**
  - `cargo fmt --check`
  - `cargo clippy -- -D warnings`

### Task 9 — Full verification

- **What:** Run targeted checks first, then full required Rust verification.
- **Where:** repo root.
- **Why:** Proves F6-F8 implementation passes focused and whole-workspace quality gates.
- **Acceptance criteria:**
  - Targeted tests pass.
  - Full checks pass or exact blockers are reported.
- **Guardrails:**
  - Use `cargo test --quiet` for full suite per repo guidance.
  - Do not claim verification without command output.
- **Verification commands, in order:**

```bash
cargo fmt --check
# If formatting fails, run cargo fmt, then re-run cargo fmt --check before continuing.
cargo test rendering:: --quiet
cargo check
cargo clippy -- -D warnings
cargo test --quiet
```

If `cargo test rendering:: --quiet` does not match module filters, use exact test names from `highlight.rs` and `markup.rs` plus full `cargo test --quiet`.

## Acceptance Criteria by Finding

### F6 — Syntect prewarm

- `src/rendering/highlight.rs` has `pub(crate) fn prewarm()` calling `ASSETS.get_or_init(load_assets)`.
- `src/cli/mod.rs` calls prewarm immediately before TUI entry selection.
- Unit test verifies `ASSETS.get().is_some()` after `prewarm()`.
- No print-mode prewarm and no background thread.

### F7 — `render_with_pulldown()` refactor

- `src/rendering/markup.rs` has private `MarkdownRenderer` owning previous mutable render state.
- `render_with_pulldown()` keeps test render count increment, builds parser, delegates events, and returns `finish()`.
- Existing markdown/rendering behavior and tests remain unchanged.
- No new public API, modules, dependency, or architecture change.

### F8 — Role stability tests/documentation

- `role_for_style()` has comment documenting InspiredGitHub color dependency.
- Three deterministic Rust syntax tests pin keyword/string/comment token roles to current observed behavior.
- Tests verify specific `DisplayRole` values, not just non-fallback.
- Heuristic thresholds remain unchanged unless an existing failing current mapping exposes a separate bug and user approves broader change.

## Risks / Unknowns

- **Unknown:** Exact current roles for `fn`, `"hello"`, and `// comment` until implementer probes actual syntect output. Mitigation: Task 4 pins current behavior, not assumptions.
- **Risk:** F7 event refactor can subtly reorder blank-line/table/code-fence flushing. Mitigation: keep helpers unchanged where possible and run existing rendering suite unchanged.
- **Risk:** `prewarm()` test is order-dependent because `OnceLock` can already be initialized by earlier tests. Mitigation: assertion only requires initialized after call, not before call.
- **Risk:** Full `cargo clippy -- -D warnings` may expose unrelated workspace warnings. Mitigation: report exact unrelated blocker; do not broaden source edits beyond allowed files without approval.

## Ready For Implementation

YES
