# Plan: Rename Built-In Tools ffgrep/fffind to grep/find With Compatibility Aliases

> **Historical compression references:** Production curated compression and its setting have been removed. Compression tasks, paths, and checks below are preserved as history, not current implementation guidance.

## Objective
Rename provider-visible built-in tools from `ffgrep` to `grep` and `fffind` to `find`, while preserving old JSONL session replay dispatch and old `settings.json` keys.

## Documentation Decision
- PRD: skipped. Rename of existing tool surface; no new product capability.
- RFC: skipped. Technical approach already selected: canonical names change, dispatch aliases retain old names, serde aliases retain old settings keys.
- ADR: skipped. No new subsystem, persistence model, or external dependency.

## Global Acceptance Criteria
- Provider tool schemas expose canonical names `grep` and `find`, not `ffgrep` / `fffind`.
- Dispatch accepts `grep`, `find`, `ffgrep`, and `fffind`.
- Old JSONL `tool_call.name = "ffgrep"` / `"fffind"` still dispatches to renamed implementations.
- `settings.json` accepts both new keys (`grep`, `find`) and old keys (`ffgrep`, `fffind`).
- Generated settings schema exposes new keys.
- User-facing docs/prompts reference `grep` / `find` except explicit compatibility tests/aliases.
- Historical docs under `docs/prd`, `docs/plans` existing files, `docs/rfc`, and `docs/release.md` remain unchanged.
- Rust 2024 blocking runtime remains unchanged; no async/runtime architecture changes.
- Root/hierarchical generated `AGENTS.md` files regenerated after code changes.

## Task 1: Rename canonical contract constants and add aliases

### What
Change canonical tool constants from old names to new names and add dispatch alias constants for legacy names.

### Where
- `src/tools/contract.rs`
  - `tool_name::FFGREP`
  - `tool_name::FFFIND`
  - `BASH_DISPATCH_ALIASES`
  - nearby alias constants
- `src/tools/capability.rs`
  - `ToolCapability` enum variants
  - `canonical_name()`
  - `aliases()`
  - `from_dispatch_name()` tests or nearby capability tests

### Changes
- Replace `tool_name::FFGREP = "ffgrep"` with canonical `tool_name::GREP = "grep"`.
- Replace `tool_name::FFFIND = "fffind"` with canonical `tool_name::FIND = "find"`.
- Add legacy aliases:
  - `GREP_DISPATCH_ALIASES: &[&str] = &["ffgrep"]`
  - `FIND_DISPATCH_ALIASES: &[&str] = &["fffind"]`
- Rename enum variants:
  - `ToolCapability::Ffgrep` → `ToolCapability::Grep`
  - `ToolCapability::Fffind` → `ToolCapability::Find`
- Update `canonical_name()` to return `grep` / `find`.
- Update `aliases()` to return legacy aliases for `Grep` / `Find`, preserving Bash `shell` alias.
- Add/adjust tests proving:
  - `ToolCapability::from_dispatch_name("grep") == Some(Grep)`
  - `ToolCapability::from_dispatch_name("ffgrep") == Some(Grep)`
  - `ToolCapability::from_dispatch_name("find") == Some(Find)`
  - `ToolCapability::from_dispatch_name("fffind") == Some(Find)`
  - provider definition names use canonical `grep` / `find` only.

### Why
This is compatibility hinge. Provider-visible names change, but replayed legacy dispatch names still resolve through existing alias pattern.

### Acceptance Criteria
- No public provider schema emits `ffgrep` / `fffind` as canonical tool names.
- Legacy dispatch names resolve through aliases, not duplicate match arms.
- `MVP_TOOL_CAPABILITIES` still contains same number of capabilities.

### Guardrails
- Do not add separate legacy capabilities.
- Do not accept unbounded arbitrary aliases.
- Do not change MCP qualified-name routing.

### Verification
- `cargo test tools::capability -- --nocapture`
- If exact module filter differs: `cargo test capability -- --nocapture`

### Risks
- Missed provider schema path could continue exposing old names even while dispatch accepts new names.
- Alias check must remain in `from_dispatch_name`; adding aliases only to descriptions or display is insufficient for JSONL replay.

## Task 2: Rename dispatch, runtime, filesystem-policy, and hook-policy fields

### What
Thread renamed capability variants and setting field names through execution runtime and path policies.

### Where
- `src/tools/dispatch.rs`
  - match arms for grep/find dispatch
  - imports for args
- `src/tools/runtime.rs`
  - `ffgrep_absolute_paths`
  - `fffind_absolute_paths`
  - `path_search: Arc<fff::FffSearchService>`
- `src/tools/fs.rs`
  - `ExistingPathPolicy::ffgrep()`
  - `ExistingPathPolicy::fffind()`
  - setting-name strings
- `src/hooks/runtime.rs`
  - `HookPathPolicies`
  - initialization/defaults
- `src/hooks/payload.rs`
  - `affected_path_source` raw tool-name matches

### Changes
- Update dispatch match arms to `ToolCapability::Grep` and `ToolCapability::Find`.
- Rename runtime fields:
  - `ffgrep_absolute_paths` → `grep_absolute_paths`
  - `fffind_absolute_paths` → `find_absolute_paths`
- Rename path-policy helpers:
  - `ExistingPathPolicy::ffgrep()` → `ExistingPathPolicy::grep()`
  - `ExistingPathPolicy::fffind()` → `ExistingPathPolicy::find()`
- Update setting-name strings to `tools.grep.absolute_paths` / `tools.find.absolute_paths` for new errors and hook policies.
- In hook payload path source logic, accept both canonical and legacy names:
  - `"grep" | "ffgrep"`
  - `"find" | "fffind"`

### Why
Execution must use new names internally while preserving legacy hook/session behavior for replayed calls.

### Acceptance Criteria
- Runtime dispatch works for canonical and legacy names.
- Hook affected-path extraction works for canonical and legacy names.
- Error/policy messages reference new setting names.

### Guardrails
- Do not widen absolute path permissions.
- Do not remove legacy raw-string handling in hook payloads until old JSONL replay no longer matters.
- Do not alter cwd/root validation semantics.

### Verification
- `cargo test tools::tests::settings -- --nocapture`
- `cargo test hooks::payload -- --nocapture`
- `cargo test hooks::runtime -- --nocapture`

### Risks
- Hook payload receives raw provider/session tool call names, not necessarily canonical names; canonical-only matching breaks old sessions.
- Policy string changes can require updating exact-output tests.

## Task 3: Rename settings fields/types with serde aliases and schema output

### What
Rename config fields/types to new tool names while deserializing old keys.

### Where
- `src/config/settings.rs`
  - `pub ffgrep: FfgrepToolSettings`
  - `pub fffind: FffindToolSettings`
  - `absolute_path_tool_settings!` macro invocations
  - default construction / tests
- `state/settings.schema.json`
  - generated schema output
- settings tests under `src/tools/tests/settings.rs` and config tests if present

### Changes
- Rename fields:
  - `ffgrep` → `grep`
  - `fffind` → `find`
- Add aliases:
  - `#[serde(alias = "ffgrep")] pub grep: GrepToolSettings`
  - `#[serde(alias = "fffind")] pub find: FindToolSettings`
- Rename types:
  - `FfgrepToolSettings` → `GrepToolSettings`
  - `FffindToolSettings` → `FindToolSettings`
- Regenerate `state/settings.schema.json` by existing project schema-generation command or test workflow. If command is not obvious, locate current schema-generation test/helper before editing schema manually.
- Add/adjust tests proving:
  - `{ "grep": { ... } }` deserializes.
  - `{ "ffgrep": { ... } }` deserializes into `settings.tools.grep`.
  - `{ "find": { ... } }` deserializes.
  - `{ "fffind": { ... } }` deserializes into `settings.tools.find`.
  - if both old and new keys are present, serde behavior is documented by test (prefer rejecting duplicate-equivalent config if serde does; do not hand-roll merge logic unless existing pattern requires it).

### Why
Old config files must keep working. New config/schema should teach new names.

### Acceptance Criteria
- New settings field names compile through all call sites.
- Old settings JSON keys still parse.
- Generated schema lists `grep` and `find` keys, not old canonical keys.
- Type names in schema are `GrepToolSettings` and `FindToolSettings` or schema-generator equivalent.

### Guardrails
- Do not preserve old keys in generated schema unless required by serde-schema limitations; compatibility is deserialize-only.
- Do not manually implement custom deserialization unless `serde(alias)` fails tests.
- Do not change unrelated settings defaults.

### Verification
- `cargo test settings -- --nocapture`
- `cargo test config -- --nocapture`
- `cargo check`

### Risks
- Schema generator may not represent serde aliases. That is acceptable if runtime tests prove deserialization compatibility; document in test names/comments only if needed.
- Field rename can break default initialization and runtime builder code.

## Task 4: Rename args, grep implementation symbols, and tests

### What
Rename content-search argument and implementation symbols from `ffgrep` to `grep`.

### Where
- `src/tools/args.rs`
  - `FfgrepArgs`
  - `DEFAULT_FFGREP_FALLBACK_LIMITS`
  - `FfgrepFallbackLimits`
- `src/tools/grep.rs`
  - `ffgrep`
  - `ffgrep_rg`
  - `ffgrep_rg_with_bin`
  - `ffgrep_rg_success`
  - `ffgrep_fallback`
  - `ffgrep_fallback_with_limits`
  - `process_ffgrep_fallback_file`
  - `read_ffgrep_fallback_line`
  - `push_ffgrep_match`
  - `FfgrepFallbackScan`
  - `FfgrepFallbackFileRequest`
  - `FfgrepFallbackLine`
- `src/tools/tests/grep_search.rs`
- other tests importing these names

### Changes
- Rename args/types/functions mechanically:
  - `FfgrepArgs` → `GrepArgs`
  - `DEFAULT_FFGREP_FALLBACK_LIMITS` → `DEFAULT_GREP_FALLBACK_LIMITS`
  - `FfgrepFallbackLimits` → `GrepFallbackLimits`
  - `ffgrep_*` → `grep_*`
  - `Ffgrep*` → `Grep*`
- Keep behavioral output unchanged except user-visible tool name text where appropriate.
- Update test names and helper names to `grep` unless specifically testing legacy alias dispatch.

### Why
Internal names should match canonical tool to avoid permanent split-brain naming.

### Acceptance Criteria
- `src/tools/grep.rs` has no `ffgrep` identifiers except intentional compatibility test strings if any.
- Existing grep behavior tests pass with renamed symbols.
- No behavior change in ripgrep wrapper, fallback scan, limits, or output formatting except tool naming.

### Guardrails
- Do not rewrite search logic.
- Do not change fallback limits.
- Do not change `rg` invocation semantics.
- Keep one focused compatibility test using `ffgrep` dispatch elsewhere; do not scatter old name through implementation.

### Verification
- `cargo test grep_search -- --nocapture`
- `cargo test tools::tests::grep_search -- --nocapture`

### Risks
- Mechanical rename can accidentally rename benchmark/diagnostic labels. Keep or intentionally update labels in Task 9.
- `push_ffgrep_match` appears in both grep and fff/find context per investigation; verify actual ownership before renaming.

## Task 5: Rename find implementation module and symbols

### What
Rename fuzzy path-search module and symbols from `fff`/`fffind`/`Fff*` to `find`/`Find*`.

### Where
- `src/tools/fff.rs` → `src/tools/find.rs`
- `src/tools/mod.rs`
  - `mod fff;` → `mod find;`
- `src/tools/runtime.rs`
  - `Arc<fff::FffSearchService>`
- `src/tools/args.rs`
  - `FffindArgs`
  - `FffindKindArg`
  - `FFFIND_DEFAULT_LIMIT`
  - `FFFIND_MAX_LIMIT`
- tests importing path-search symbols

### Changes
- Rename module file `fff.rs` to `find.rs`.
- Rename types:
  - `FffSearchService` → `FindSearchService`
  - `FffPathSearchRequest` → `FindPathSearchRequest`
  - `FffPathSearchResult` → `FindPathSearchResult`
  - `FffPathMatch` → `FindPathMatch`
  - `FffPathKind` → `FindPathKind`
  - `FffFindKind` → `FindKind`
  - `ScoredPathMatch` unchanged unless it includes old prefix in actual code.
  - `FffindArgs` → `FindArgs`
  - `FffindKindArg` → `FindKindArg`
  - `FFFIND_DEFAULT_LIMIT` → `FIND_DEFAULT_LIMIT`
  - `FFFIND_MAX_LIMIT` → `FIND_MAX_LIMIT`
- Rename path-search methods only where they include old prefix; leave generic helpers like `fuzzy_score`, `normalize_relative_path`, and `kind_includes` unchanged.

### Why
Canonical `find` name should map to module and type names, reducing future mistakes in provider schema/settings/runtime seams.

### Acceptance Criteria
- No `mod fff` remains.
- No `Fff` / `fffind` implementation identifiers remain except explicit legacy alias tests/strings.
- Fuzzy path search behavior remains unchanged.

### Guardrails
- Do not change scoring, filtering, ignore-walker behavior, path normalization, or limits.
- Do not introduce conflict with `std::fs` or iterator `find`; use explicit module paths/import aliases if needed.

### Verification
- `cargo test find -- --nocapture`
- If test names still generic: `cargo test tools::tests::settings -- --nocapture`
- `cargo check`

### Risks
- `find` is common identifier; avoid ambiguous imports in files that use iterator `.find()` or local `find` functions.
- File rename can leave stale module references not caught until `cargo check`.

## Task 6: Update prompt descriptions and provider-visible tool docs

### What
Rename bundled prompt/description files and update cross-references so LLM sees `grep` and `find`.

### Where
- `prompts/tools/ffgrep.md` → `prompts/tools/grep.md`
- `prompts/tools/fffind.md` → `prompts/tools/find.md`
- `prompts/tools/bash.md`
- `prompts/tools/ast_grep.md`
- `src/tools/descriptions.rs`
- `src/tools/capability.rs`
  - `descriptions_match_bundled_markdown_sources`
- `src/agent/prompt.rs`
  - test asserting tools contain `ffgrep`

### Changes
- Rename prompt files and titles/content from `ffgrep` → `grep`, `fffind` → `find`.
- Update bash prompt cross-reference: use `grep` tool instead of shell `rg`.
- Update ast-grep prompt cross-reference: use `grep` for text/symbol search.
- Update `descriptions.rs` include paths/constants to `GREP` and `FIND`.
- Update description/source matching tests for renamed capabilities.
- Update agent prompt test to require `grep` / `find` and optionally assert old canonical names absent.

### Why
Provider uses these docs to choose tools. Leaving old names in prompt text undermines canonical rename.

### Acceptance Criteria
- Prompt assembly exposes new names.
- Description tests pass with renamed files.
- No provider-facing prompt instructs model to call `ffgrep` / `fffind` except maybe explicit compatibility documentation if added outside prompt tool docs.

### Guardrails
- Do not edit absent `prompts/AGENTS.md`; root note says it may not exist.
- Do not change tool semantics in prose beyond name rename.
- Do not modify historical docs.

### Verification
- `cargo test descriptions_match_bundled_markdown_sources -- --nocapture`
- `cargo test agent::prompt -- --nocapture`

### Risks
- Tests may compare markdown source filenames to capability names; update both together.
- Provider-facing prompt text may include examples with old names hidden in prose; search all `prompts/`.

## Task 7: Update provider stream fixtures, output compression, and display/output tests

### What
Move tests and diagnostics to canonical names while retaining focused legacy replay/alias coverage.

### Where
- `src/providers/stream.rs`
  - mock SSE fixtures using `fffind` / `ffgrep`
- `src/providers/anthropic.rs`
  - test fixtures `tool_name: "ffgrep"`
- `src/agent/tool_output_compression.rs`
  - `call.name != "ffgrep"`
  - helper `ffgrep_call`
- `src/tool_display.rs`
  - `formats_ffgrep_skill_and_parallel_subagents_metadata`
- `src/output.rs`
  - `write_and_ffgrep_summaries_use_safe_metadata`

### Changes
- Update default/current provider fixtures to call `grep` / `find`.
- Keep or add one explicit replay/legacy fixture where provider/session input uses `ffgrep` and dispatch resolves to `grep`.
- Change tool output compression hardcoded check to use `ToolCapability::from_dispatch_name(&call.name) == Some(ToolCapability::Grep)` or equivalent helper, so both `grep` and `ffgrep` receive same compression behavior.
- Rename helper/test names to `grep_*` unless testing legacy alias.
- Update display/output expected labels to canonical names.

### Why
Provider payload tests should enforce new canonical behavior, while compression/session paths must still understand old names.

### Acceptance Criteria
- Provider tests pass with canonical tool call names.
- Tool output compression applies to both `grep` and `ffgrep` calls.
- Display/output tests use canonical names.

### Guardrails
- Do not make compression string checks broader than the tool alias resolver.
- Do not alter provider streaming semantics or event ordering.
- Do not remove all old-name test coverage.

### Verification
- `cargo test providers::stream -- --nocapture`
- `cargo test providers::anthropic -- --nocapture`
- `cargo test tool_output_compression -- --nocapture`
- `cargo test tool_display -- --nocapture`
- `cargo test output -- --nocapture`

### Risks
- Compression code currently keys off raw name. Canonical-only check would miss old JSONL replay; alias-aware check is required.
- Provider fixtures may be asserting exact JSON bodies; update expected bodies carefully.

## Task 8: Add explicit backward-compatibility tests for JSONL replay/session dispatch

### What
Create or adjust focused tests proving old tool names in session/tool-call data still dispatch after rename.

### Where
- Existing session/tool lifecycle tests under `src/agent/`, `src/sessions/`, or `tests/` if present
- `src/tools/tests/settings.rs` for runtime dispatch smoke if session harness is too heavy
- `src/tools/capability.rs` for pure alias mapping

### Changes
- Add minimum tests at capability/dispatch layer:
  - legacy `ffgrep` maps to `Grep` and invokes grep implementation with sample args.
  - legacy `fffind` maps to `Find` and invokes find implementation with sample args.
- If existing JSONL replay test harness exists, add sample replay entry with `name: "ffgrep"` / `"fffind"` and assert successful tool result or normalized capability.
- If no lightweight replay harness exists, document coverage boundary in test names: alias resolver is replay boundary because replay dispatch uses `ToolCapability::from_dispatch_name`.

### Why
Backward compatibility requirement is explicit. A pure rename without tests can silently break old sessions later.

### Acceptance Criteria
- At least one focused test fails if `aliases()` stops returning old names.
- At least one focused test fails if dispatch stops accepting old names.
- Tests do not require network or credentials.

### Guardrails
- Do not build broad end-to-end session fixtures if current test utilities already cover dispatch boundary.
- Do not snapshot secrets or real session files.
- Keep fixture args minimal and cwd-scoped.

### Verification
- `cargo test legacy -- --nocapture`
- `cargo test replay -- --nocapture` if replay tests exist
- `cargo test tools::capability -- --nocapture`

### Risks
- Testing only provider schemas would miss replay dispatch. Test dispatch path, not just names.
- Full JSONL replay tests may be slow/brittle; alias-boundary test is acceptable if replay code visibly uses `from_dispatch_name`.

## Task 9: Update test-support profile harness naming intentionally

### What
Decide and apply profile-harness naming for diagnostic-only grep and find benchmark helpers.

### Where
- `src/test_support/profile_harness.rs`
  - `ffgrep_by_key`
  - `run_ffgrep_content_observation`
  - `classify_ffgrep_failure`
  - `ffgrep_cleanup_warning_after_successful_rg`
  - labels `ffgrep_rg`, `ffgrep_rust_fallback`
  - `FFFIND_*` constants if present
  - `FffindBench*` types if present
  - `run_fffind_observation`
  - `runtime.dispatch("fffind", ...)`
  - find/grep speedup ratio keys

### Changes
Recommended split:
- Rename Rust helper/function/type identifiers to `grep_*` / `find_*`.
- Keep historical engine labels `ffgrep_rg`, `ffgrep_rust_fallback`, and any `fffind_*` benchmark labels only if external benchmark comparisons or ignored tests depend on stable labels.
- Update `runtime.dispatch("fffind", ...)` to canonical `runtime.dispatch("find", ...)` unless that exact call becomes the explicit legacy-alias coverage test.
- If labels are renamed, update all expected fixture strings and note in test names that labels are diagnostic-only.

### Why
Avoid unnecessary external diagnostic churn while removing old implementation identifiers from code.

### Acceptance Criteria
- Harness compiles.
- Intentional remaining `ffgrep` / `fffind` strings are confined to diagnostic labels or legacy compatibility tests.
- Search results for `ffgrep` / `fffind` in `src/test_support/profile_harness.rs` are explainable line-by-line.

### Guardrails
- Do not change benchmark logic or thresholds.
- Do not change ignored-test behavior unless required by compile errors.
- Do not use profile harness as sole JSONL replay compatibility coverage; it is diagnostic support, not session contract.

### Verification
- `cargo test profile_harness -- --nocapture`
- `cargo test test_support -- --nocapture` if module filter exists

### Risks
- Over-renaming diagnostic keys can break historical comparison files or docs outside compile coverage.
- Under-renaming helpers leaves confusing internal API after canonical rename.

## Task 10: Update user docs and README, excluding historical docs

### What
Update current user-facing docs to mention `grep` / `find` names and compatibility aliases where useful.

### Where
- `README.md`
  - line mentioning `ffgrep` fallback
- `docs/features/**` if tool names appear there
- Do not modify:
  - existing `docs/prd/**`
  - existing `docs/plans/**` except this plan file during planning phase
  - `docs/rfc/**`
  - `docs/release.md`

### Changes
- README: replace `ffgrep` with `grep`; mention old `ffgrep`/`fffind` names remain accepted for old sessions/settings only if current README has a tool reference section where compatibility belongs.
- Search `docs/features` for old names and update current shipped behavior docs.

### Why
User-visible docs should teach canonical names.

### Acceptance Criteria
- Current docs do not teach old names as primary tools.
- Historical docs remain untouched.

### Guardrails
- Do not bulk-rewrite historical planning/governance docs.
- Do not document implementation details not exposed to users.

### Verification
- `grep -R "ffgrep\|fffind" README.md docs/features prompts src state tests` using project search tool or shell equivalent, then classify each remaining hit as compatibility/diagnostic/historical.

### Risks
- Repository-wide search will find historical docs; do not chase those edits.
- README compatibility note should not imply users must rename existing old sessions.

## Task 11: Regenerate generated docs after code changes

### What
Regenerate generated `AGENTS.md` files after source/prompts/docs names change.

### Where
- Root `AGENTS.md`
- Hierarchical generated `AGENTS.md` files affected by generator output
- Source of manual docs remains `AGENTS_CUSTOM.MD` if manual correction is needed; do not edit generated files by hand.

### Changes
- Run generator per repository convention/skill:
  - `$generate-agent-docs --create-new --filename=AGENTS.md --create-symlink=false`
- Review generated diffs for expected references to `grep` / `find`.

### Why
Generated agent docs are repo knowledge base and must not go stale after tool rename.

### Acceptance Criteria
- Generated files reflect new tool names where relevant.
- No manual-only edits applied to generated files.

### Guardrails
- Do not edit generated `AGENTS.md` directly.
- Do not overwrite `AGENTS_CUSTOM.MD`.

### Verification
- Run generator command.
- `git diff -- AGENTS.md '*/AGENTS.md'` and confirm generated-only changes.

### Risks
- Generator may touch many files. Review for unrelated churn before keeping output.

## Task 12: Dead-code/import cleanup and repository-wide old-name audit

### What
Remove stale imports, unused aliases, old constants, and unintentional old-name references.

### Where
- Whole repository, excluding historical docs where instructed
- Key old-name patterns:
  - `Ffgrep`
  - `Fffind`
  - `Fff`
  - `ffgrep`
  - `fffind`
  - `FFFIND`
  - `FFGREP`
  - `fff::`
  - `mod fff`

### Changes
- Remove unused imports/exports caused by renames.
- Classify each remaining old-name occurrence as one of:
  - dispatch alias constant/test
  - serde alias/test
  - legacy JSONL replay test
  - diagnostic historical benchmark label
  - historical docs intentionally unchanged
- Rename any unclassified occurrence.

### Why
Dead names are future bug seeds. Compatibility should be explicit, not accidental leftovers.

### Acceptance Criteria
- `cargo clippy -- -D warnings` has no unused/dead-code warnings.
- Old-name search results are small and intentional.
- No stale `fff.rs` file remains after module rename.

### Guardrails
- Do not delete files without reference search.
- Do not edit historical docs just to reduce search hits.

### Verification
- `grep`/search old patterns with context.
- `cargo check`
- `cargo clippy -- -D warnings`

### Risks
- Generated schema/docs may reintroduce old names if source rename incomplete.
- Compatibility strings can look like missed renames; keep them centralized and test-backed.

## Final Verification Block
Run after all tasks complete:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

Additional targeted checks:

```bash
cargo test capability -- --nocapture
cargo test settings -- --nocapture
cargo test grep_search -- --nocapture
cargo test tool_output_compression -- --nocapture
```

Manual/source checks:
- Provider tool definitions contain `grep` and `find` canonical names.
- Legacy dispatch aliases still accept `ffgrep` and `fffind`.
- Old settings JSON keys deserialize via serde aliases.
- `state/settings.schema.json` exposes new keys.
- Remaining `ffgrep` / `fffind` references are only legacy aliases/tests, serde aliases/tests, diagnostic labels, or untouched historical docs.

## Implementation Handoff Notes
- Start with contract/capability/settings seams before mechanical symbol renames. This keeps compile errors meaningful.
- Use mechanical rename for internal symbols, then reintroduce old strings only in compatibility tests/aliases.
- Prefer alias-aware helper checks over raw string checks anywhere behavior must apply to both canonical and legacy names.
- Keep behavior changes out of scope: search logic, path scoring, fallback limits, filesystem safety, provider stream semantics, and hook redaction must remain unchanged.
