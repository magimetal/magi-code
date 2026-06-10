# Tool Description Markdown Files Implementation Plan

## Objective

Extract built-in tool description text from Rust match arms into one markdown file per tool, then import those descriptions into tool capability code so provider schemas and rendered `{{TOOLS_LIST}}` keep identical behavior with easier copy editing.

## Evidence

- Observed: tool descriptions currently live in `src/tools/capability.rs::ToolCapability::description()` as hardcoded string literals.
- Observed: provider schemas use the same descriptions through `provider_definition_json()` and cached `mvp_tool_definitions_json()`.
- Observed: system prompt tool list uses `src/agent/prompt.rs::render_tools_list()`, which calls `tool.description()` for every `MVP_TOOL_CAPABILITIES` entry.
- Observed: bundled prompt fragments use `include_str!` from `src/agent/prompt.rs` for `prompts/*.md`, with optional runtime user overrides only for prompt fragments.
- Observed: current tests assert exact description text fragments in `src/tools/mod.rs` and `src/agent/prompt.rs`, and schema/description consistency in `src/tools/capability.rs`.

## Documentation Decisions

- PRD: skipped. This is internal content-source refactor preserving existing user-visible tool behavior, names, schemas, ordering, and descriptions.
- ADR: skipped. Existing runtime markdown prompt architecture remains unchanged; no new persistence/config format, external dependency, or runtime architecture boundary.
- RFC: skipped. One bounded approach fits existing prompt-file pattern: bundled markdown imported with `include_str!`, no open technical tradeoff requiring review.

## Design Choice

Use compile-time bundled markdown imports, not `$MC_HOME` runtime overrides, for tool descriptions in this first extraction.

Why: tool descriptions are part of provider-visible tool schemas cached by `OnceLock`; runtime overrides would turn tool contracts into per-session mutable config and widen safety/testing scope. Compile-time markdown files satisfy extraction and match existing bundled prompt defaults without changing runtime behavior.

## Files To Create

- `prompts/tools/read.md`
- `prompts/tools/bash.md`
- `prompts/tools/browser.md`
- `prompts/tools/edit.md`
- `prompts/tools/write.md`
- `prompts/tools/ffgrep.md`
- `prompts/tools/fffind.md`
- `prompts/tools/skill.md`
- `prompts/tools/parallel_subagents.md`
- `prompts/tools/web_search.md`
- `prompts/tools/code_search.md`

## Files To Modify

- `src/tools/capability.rs`
- optional helper module if cleaner: `src/tools/descriptions.rs` plus `mod descriptions;` in `src/tools/mod.rs`
- `src/tools/mod.rs` tests
- `src/agent/prompt.rs` tests
- `docs/features/instructions-prompts-skills-and-agents.md` or README only if implementation exposes these files as maintained bundled prompt inputs; no user override docs unless runtime override is implemented.

## Task 1 — Add One Markdown File Per Built-In Tool

### What

Move current description text verbatim into one markdown file per canonical tool under `prompts/tools/`.

### Where

- Create all files listed in **Files To Create**.
- Source text comes from `src/tools/capability.rs::ToolCapability::description()`.

### Why

Separates provider-visible copy from Rust logic while preserving current tool contract text exactly.

### Acceptance Criteria

- 11 markdown files exist, matching `MVP_TOOL_CAPABILITIES` canonical names.
- Each file contains exactly one description body for its tool.
- Existing punctuation and wording remain unchanged except final trailing newline allowed by markdown file convention.
- No frontmatter, variables, code fences, or headings are added.

### Guardrails

- Do not change tool names, aliases, provider order, parameters, safety settings, or output behavior.
- Do not add runtime `$MC_HOME/prompts/tools/*.md` override behavior in this pass.
- Do not mix schema descriptions with README examples or long tool docs.

### Verification

- Manual readback of all `prompts/tools/*.md` files.
- `rg "Read up to 8 bounded|Run a non-interactive shell command|Control a browser" src/tools/capability.rs` should no longer find copied description literals after Task 2.

## Task 2 — Import Markdown Descriptions Into Tool Capability Code

### What

Replace hardcoded match-arm string literals with `include_str!`-backed description accessors.

### Where

Preferred minimal implementation:

- Add private helper module `src/tools/descriptions.rs`:
  - `const READ: &str = include_str!("../../prompts/tools/read.md");`
  - same pattern for all 11 tool files.
  - `pub(super) fn get(tool: ToolCapability) -> &'static str` returning `RAW.trim()`.
- Update `src/tools/mod.rs` with `mod descriptions;`.
- Update `src/tools/capability.rs::ToolCapability::description()` to delegate to `descriptions::get(self)`.

### Why

Keeps `ToolCapability` ownership of canonical names/schemas while moving editable prose into markdown inputs.

### Acceptance Criteria

- `ToolCapability::description()` remains `pub(crate) fn description(self) -> &'static str` unless compiler requires narrower visibility.
- Provider `description` fields still come from `ToolCapability::description()`.
- `render_tools_list()` keeps calling `tool.description()` and needs no behavior change.
- `mvp_tool_definitions_json()` cache semantics remain unchanged.
- `cargo check` proves all `include_str!` paths resolve at compile time.

### Guardrails

- Do not introduce file I/O at runtime for provider schema generation.
- Do not change `MVP_TOOL_CAPABILITIES` order.
- Do not add dependencies or build scripts.
- Do not use broad `#[allow(dead_code)]` for new helpers.

### Verification

- `cargo check`
- `cargo test tools::capability::tests::provider_definitions_use_canonical_names_and_shared_descriptions`

## Task 3 — Tighten Tests Around Markdown-Backed Descriptions

### What

Adjust existing tests so they prove markdown files are canonical source and still feed prompt/schema rendering.

### Where

- `src/tools/capability.rs` test module.
- `src/tools/mod.rs::tests::mvp_tool_specs_define_provider_order_and_bash_alias`.
- `src/agent/prompt.rs::tests::tools_list_contains_canonical_tool_names_and_descriptions`.

### Why

Prevents drift between markdown files, tool schema descriptions, and rendered prompt tool list.

### Acceptance Criteria

- Add/adjust test that every `ToolCapability::description()` equals the trimmed content of its `prompts/tools/<name>.md` file.
- Implement the markdown equality test with an explicit per-file `include_str!` map in the test, not by calling the same `descriptions::get()` helper, so the test avoids tautology.
- Existing provider definition test continues proving `definition["description"] == tool.description()`.
- Existing prompt test continues proving `{{TOOLS_LIST}}` output includes descriptions from `ToolCapability::description()`.
- Exact long-literal assertions are reduced only where they duplicate copied prose; keep representative assertions for behavior-sensitive words like `cwd-scope preflight`, `paths`, and `identity`.

### Guardrails

- Do not make tests depend on filesystem runtime paths; use same `include_str!` compile-time files or helper API.
- Do not weaken tests that protect schema order, aliases, bounds, or required parameters.
- Do not add snapshot tests for all prose; exact markdown equality already covers source movement.

### Verification

- `cargo test tools::capability`
- `cargo test cached_provider_definitions_match_uncached_builder_and_preserve_order`
- `cargo test mvp_tool_specs_define_provider_order_and_bash_alias`
- `cargo test tools_list_contains_canonical_tool_names_and_descriptions`

## Task 4 — Update Focused Documentation If Needed

### What

Document bundled tool-description markdown location only if implementation treats `prompts/tools/*.md` as maintained provider-visible prompt inputs.

### Where

- Prefer `docs/features/instructions-prompts-skills-and-agents.md` near bundled prompt fragment explanation.
- Optionally README repository layout only if clarity needed; avoid broad README churn.

### Why

Repo maintainers need to know these markdown files are provider-visible contract copy, not general docs.

### Acceptance Criteria

- Docs mention `prompts/tools/<tool>.md` as bundled built-in tool description source.
- Docs state these files are compiled into the binary and are not `$MC_HOME` runtime overrides.
- Docs warn edits affect provider-visible tool schemas and prompt `{{TOOLS_LIST}}`.

### Guardrails

- Do not document user override behavior unless implemented.
- Do not change PRD/ADR indexes.
- Do not duplicate full tool descriptions in docs.

### Verification

- `rg "prompts/tools" README.md docs/features/instructions-prompts-skills-and-agents.md`

## Task 5 — Dead Code And Scope Cleanup

### What

Remove leftover description literals/imports and keep new helper private.

### Where

- `src/tools/capability.rs`
- `src/tools/descriptions.rs`
- `src/tools/mod.rs`

### Why

Ensures markdown files are single source for description text and avoids unused Rust code.

### Acceptance Criteria

- No old long description strings remain in `ToolCapability::description()`.
- No unused imports or unused exports are introduced.
- New helper remains crate-private or module-private.
- Public API surface in `src/lib.rs` is unchanged.

### Guardrails

- Do not remove `mvp_tool_definitions_json` exports or tool capability exports used by tests/runtime.
- Do not add compatibility wrappers for nonexistent callers.

### Verification

- `cargo fmt --check`
- `cargo clippy --all-targets --all-features -- -D warnings`
- `rg "pub use|pub fn|pub(crate) fn" src/tools/descriptions.rs src/tools/capability.rs`

## Task 6 — Full Verification

### What

Run targeted checks, then standard repo verification.

### Where

Repository root.

### Why

Descriptions feed provider schemas and system prompt construction; broad tests catch prompt/tool contract regressions.

### Acceptance Criteria

- Formatting passes.
- Type checking passes.
- Unit/integration tests pass.
- Clippy passes without new allowances.

### Guardrails

- Do not suppress failures with broad `allow` attributes.
- Do not commit, stash, push, or run destructive cleanup commands.

### Verification Commands

```sh
cargo fmt --check
cargo check
cargo test tools::capability
cargo test cached_provider_definitions_match_uncached_builder_and_preserve_order
cargo test tools_list_contains_canonical_tool_names_and_descriptions
cargo test
cargo clippy --all-targets --all-features -- -D warnings
```

## Risks / Unknowns

- Rust `include_str!` path should be `../../prompts/tools/<name>.md` from `src/tools/descriptions.rs`; confirm with `cargo check`.
- Trimming markdown file content changes behavior only if intentional leading/trailing whitespace existed. Current descriptions have none; use `.trim()` to ignore conventional final newline.
- If future requirement demands live `$MC_HOME` runtime edits, plan a separate design because provider schema caching and per-session tool definitions would need rework.

## Ready For Implementation

YES
