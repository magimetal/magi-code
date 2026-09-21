# Repo Map Built-in Tool Implementation Plan

## Objective

Add provider-visible built-in `repo_map` tool that returns a compact, ranked structural map of repository symbols. It walks source files with `.gitignore` support, extracts definitions/references using tree-sitter, ranks symbols/files with lightweight reference weighting, and renders a token-budgeted overview for coding-agent context.

## Evidence

- Observed: built-in tools register through `ToolCapability`, `MVP_TOOL_CAPABILITIES`, tool descriptions, typed args, dispatch, module wiring, and prompt files (`src/tools/capability.rs`, `src/tools/contract.rs`, `src/tools/descriptions.rs`, `src/tools/args.rs`, `src/tools/dispatch.rs`, `src/tools/mod.rs`, `prompts/tools/`).
- Observed: current tool list has 15 provider-visible variants and no `RepoMap` variant (`src/tools/capability.rs`).
- Observed: cwd/root safety is enforced through `ToolRuntime::resolve_existing_path`, `ExistingPathPolicy`, and per-tool `absolute_paths` settings (`src/tools/fs.rs`, `src/config/settings.rs`).
- Observed: `.gitignore`-aware walking already uses `ignore::WalkBuilder` in `src/tools/find.rs`.
- Observed: cancellation is passed from dispatch into long-running tools as `&AgentCancellation` (`src/tools/dispatch.rs`).
- Inferred: `repo_map` should add a dedicated `tools.repo_map.absolute_paths` setting because it accepts a path and should not borrow another tool's setting/error text.

## Documentation Decisions

- PRD: recommended before shipping because `repo_map` is new user-facing/tool-facing behavior. Skipped in this planning artifact because task scope explicitly requests one implementation plan at `docs/plans/repo-map-tool.md`.
- RFC: skipped. Research supplies chosen MVP approach; no unresolved architecture options.
- ADR: skipped for MVP. Existing synchronous built-in tool architecture remains; new tree-sitter dependencies stay local to one tool. Revisit ADR only if implementation adds shared indexing/cache subsystem or persistence.

## Chosen MVP Constants

| Constant | Value | Why |
| --- | ---: | --- |
| `REPO_MAP_DEFAULT_MAX_TOKENS` | `4096` | User-requested default; fits provider context. |
| `REPO_MAP_MIN_MAX_TOKENS` | `512` | Prevents useless tiny budget. |
| `REPO_MAP_MAX_MAX_TOKENS` | `20000` | Hard bound for provider-visible output. |
| `REPO_MAP_MAX_FILES` | `1000` | Prevents pathological repo scans. |
| `REPO_MAP_MAX_FILE_BYTES` | `512 * 1024` | Avoids generated/vendor files dominating parse time. |
| `REPO_MAP_MAX_SYMBOLS_PER_FILE` | `200` | Caps huge files. |
| `REPO_MAP_MAX_REFS_PER_FILE` | `2000` | Keeps graph memory bounded. |
| `REPO_MAP_OUTPUT_BYTES_PER_TOKEN` | `4` | Existing simple token-to-text budget style. |
| `REPO_MAP_SUPPORTED_EXTENSIONS` | `rs, py, ts, tsx, go` | Matches dependency set and high-value repo languages. |

## Ordered Phases

### Phase 1 — Dependencies and contracts

#### 1. Add tree-sitter dependencies

**What:** Add tree-sitter parser crates.

**Where:** `Cargo.toml`, `Cargo.lock`.

**Why:** `repo_map` needs in-process structural extraction, not shelling to external tools.

**Acceptance criteria:**
- `tree-sitter = "0.26"` present.
- `tree-sitter-rust = "0.24"` present.
- `tree-sitter-python = "0.25"` present.
- `tree-sitter-typescript = "0.23"` present.
- `tree-sitter-go = "0.25"` present.
- No graph-ranking crate added.

**Guardrails:**
- Do not add async runtime.
- Do not add long-lived repo index/cache.
- Do not add language crates outside MVP list.

**Verification:**
```bash
cargo tree | grep -E 'tree-sitter($|-rust|-python|-typescript|-go)'
```

#### 2. Add canonical tool contract

**What:** Define canonical name and metadata/display keys.

**Where:** `src/tools/contract.rs`.

**Why:** Tool schemas, dispatch, metadata, and display should use shared constants.

**Acceptance criteria:**
- `tool_name::REPO_MAP = "repo_map"`.
- `arg_key::MAX_TOKENS` is reused; `arg_key::PATH` and `arg_key::QUERY` reused.
- Add metadata/display labels as needed: `files_scanned`, `files_parsed`, `symbols`, `references`, `languages`, `truncated`, `path`, `query`.

**Guardrails:**
- No alias for `repo_map`.
- No custom output path or write args.

**Verification:** compile after capability phase.

### Phase 2 — Schema, prompt, and runtime settings

#### 3. Add strict args

**What:** Add `RepoMapArgs` with validation and budget helpers.

**Where:** `src/tools/args.rs`.

**Why:** Dispatch boundary must reject malformed input before repo scanning.

**Acceptance criteria:**
- Struct derives `Deserialize` with `#[serde(deny_unknown_fields)]`.
- Fields:
  - `path: Option<String>` defaults to cwd.
  - `query: Option<String>` trims empty to `None`; max 512 chars.
  - `#[serde(rename = "maxTokens")] max_tokens: Option<usize>`.
- `validate()` rejects blank `path` when provided.
- `maxTokens` must be `512..=20000` when present.
- `max_tokens()` returns default `4096`.

**Guardrails:**
- Do not accept file glob patterns, language filters, include/exclude lists, or output format switches in v1.

**Verification:** unit tests for unknown field, blank path, blank query normalization, query length, max token bounds.

#### 4. Add provider-visible capability

**What:** Add `ToolCapability::RepoMap` and JSON schema.

**Where:** `src/tools/capability.rs`.

**Why:** Providers only know built-ins exposed through `MVP_TOOL_CAPABILITIES`.

**Acceptance criteria:**
- Enum gains `RepoMap`.
- `MVP_TOOL_CAPABILITIES` length updates from 15 to 16.
- Place `RepoMap` near repository/code navigation tools, recommended after `ListFiles` and before `Skill`.
- `canonical_name()` returns `tool_name::REPO_MAP`.
- `parameters_json()` schema:
  - `path`: optional string, minLength 1.
  - `query`: optional string, minLength 1, maxLength 512.
  - `maxTokens`: optional integer, min 512, max 20000.
  - `additionalProperties: false`.
  - `x-defaultMaxTokens`, `x-maxFiles`, `x-maxSymbolsPerFile` extension metadata.
- Capability tests updated for stable provider order and dispatch name lookup.

**Guardrails:**
- Do not reorder unrelated tools unless tests document chosen order.
- Keep schema smaller than implementation internals.

**Verification:**
```bash
cargo test tools::capability --quiet
cargo test tools::tests::mvp_tool_specs_define_provider_order_and_bash_alias --quiet
```

#### 5. Add prompt description

**What:** Create provider-visible tool description.

**Where:** `prompts/tools/repo_map.md`; wire `src/tools/descriptions.rs`.

**Why:** Model needs concise rules for when to call `repo_map` and what args mean.

**Acceptance criteria:**
- Description explains compact ranked codebase structure map.
- Args documented exactly: `path`, `query`, `maxTokens`.
- Notes mention `.gitignore` respect, supported languages, bounded output, no file mutation.
- `descriptions.rs` includes `REPO_MAP` and match arm.

**Guardrails:**
- Do not promise exhaustive analysis.
- Do not mention unsupported PageRank/global cache.

**Verification:** compile plus prompt description test if existing suite checks all capabilities have descriptions.

#### 6. Add repo-map path setting

**What:** Add `tools.repo_map.absolute_paths` setting and runtime field.

**Where:**
- `src/config/settings.rs`: add `repo_map: RepoMapToolSettings` to `ToolSettings`; include `RepoMapToolSettings` in `absolute_path_tool_settings!`.
- `src/tools/runtime.rs`: add `repo_map_absolute_paths` field, debug redaction/output, and initialize from settings.
- `src/tools/fs.rs`: add `ExistingPathPolicy::repo_map()` with setting name `tools.repo_map.absolute_paths`.
- `src/config/mod.rs` if settings types are exported there.

**Why:** `repo_map.path` must use same cwd/root safety pattern and error clarity as other path tools.

**Acceptance criteria:**
- Existing configs deserialize with `tools.repo_map` omitted.
- `tools.repo_map.absolute_paths=false` prevents absolute path escapes.
- Default remains `true`, consistent with other read-only path tools.

**Guardrails:**
- Do not add write permissions or persistence settings.
- Do not widen other tools' path behavior.

**Verification:** focused settings deserialize test or existing settings-schema test.

### Phase 3 — Implementation module

#### 7. Add `src/tools/repo_map.rs` skeleton and dispatch wiring

**What:** Add tool module and `ToolRuntime::repo_map` entrypoint.

**Where:**
- New file `src/tools/repo_map.rs`.
- `src/tools/mod.rs`: `mod repo_map;`.
- `src/tools/dispatch.rs`: import `RepoMapArgs`; add `ToolCapability::RepoMap => self.repo_map(..., &context.cancellation)`.

**Why:** Registration without dispatch leaves provider-visible tool unusable.

**Acceptance criteria:**
- Disabled-tools filtering rejects `repo_map` before scan.
- Invalid args return failure through existing dispatch error path.
- Successful result uses `tool_name::REPO_MAP`.

**Guardrails:**
- Do not mark any touched paths; `repo_map` reads many files and should not pollute focused touched-path tracking unless product explicitly needs it.
- No shell commands.

**Verification:** dispatch unit test calls `repo_map` with nonexistent escaped path and verifies tool match/error path without scanning whole repo.

#### 8. Resolve root and collect files

**What:** Implement safe root resolution and `.gitignore`-aware source file collection.

**Where:** `src/tools/repo_map.rs`.

**Why:** Scan must respect repo boundaries and avoid generated/vendor/pathological input.

**Acceptance criteria:**
- `path` defaults to `.`.
- Resolve with `ExistingPathPolicy::repo_map(self.repo_map_absolute_paths)`.
- Path may be a directory or file. Directory path scans matching files under that root. File path scans only that file when its extension is supported; unsupported explicit file returns a clear validation error. Unsupported files discovered during directory walk are skipped.
- Walk directories with `ignore::WalkBuilder::new(root).standard_filters(true)`.
- Exclude `.git`, `target`, `node_modules`, `.venv`, `dist`, `build` directories by filter entry.
- Include only supported extensions.
- Skip files larger than `REPO_MAP_MAX_FILE_BYTES`.
- Stop after `REPO_MAP_MAX_FILES` accepted files; set `limit_reason="file_count"` and metadata `truncated=true`.
- Return relative paths stripped from `cwd_canonical` when possible.
- Check cancellation before walk, every 32 walk entries, before each file parse, before ranking, before rendering, and before return.

**Guardrails:**
- Do not follow symlinked directories unless current `ignore` defaults already do; do not override to follow links.
- Do not read binary/unknown extensions.
- Do not panic on unreadable files; count skipped files and continue.

**Verification:** tests with temp repo and `.gitignore` ignored file, oversized file, unsupported extension, file-count cap.

#### 9. Add language detection and parsers

**What:** Map extensions to tree-sitter languages and parse source text.

**Where:** `src/tools/repo_map.rs`.

**Why:** Extraction needs syntax-aware symbol boundaries.

**Acceptance criteria:**
- `LanguageKind` supports Rust, Python, TypeScript, Tsx, Go.
- Parser language setup uses crate APIs compatible with pinned versions; implementation verifies exact function names during coding. Do not claim JavaScript/JSX support unless `tree-sitter-javascript` is added in a later scoped change.
- Parse errors or grammar mismatch return a per-file skipped parse error count, not panic.
- UTF-8 read failures use lossy conversion only if tree-sitter positions still map safely; recommended v1: skip non-UTF-8 files.
- Metadata counts `files_scanned`, `files_parsed`, `files_skipped`, and `languages`.

**Guardrails:**
- Do not hold one mutable parser across threads; v1 stays single-threaded.
- Do not introduce unsafe code.

**Verification:** parser smoke tests for one small fixture per supported language.

#### 10. Extract definitions and references

**What:** Extract symbol definitions and identifier references from ASTs.

**Where:** `src/tools/repo_map.rs`, optional private helper structs in same file.

**Why:** Ranking depends on name-to-file definition/reference graph.

**Acceptance criteria:**
- Internal structs:
  - `SymbolDef { name, kind, file, line, column, score }`.
  - `FileSymbols { path, language, defs, refs }`.
  - `RepoMapStats` for metadata.
- Definition extraction covers MVP constructs:
  - Rust: `function_item`, `struct_item`, `enum_item`, `trait_item`, `impl_item` type refs where useful, `const_item`, `static_item`, `mod_item`.
  - Python: `function_definition`, `class_definition`.
  - TypeScript/TSX: `function_declaration`, `method_definition`, `class_declaration`, lexical/variable declarator names, exported declarations where straightforward.
  - Go: `function_declaration`, `method_declaration`, `type_declaration`, `const_declaration`, `var_declaration` names.
- Reference extraction collects identifier-like nodes for each language, excluding strings/comments by AST nature.
- Per-file caps apply to defs and refs.
- Use tree-sitter queries if stable and concise; otherwise use hand-written AST traversal for MVP. Keep one approach per language in same module.
- Ignore names shorter than 2 chars for references except common public type/function names if already defined.
- Record 1-based line numbers.

**Guardrails:**
- Do not try full semantic import resolution.
- Do not require grammars to be perfect; partial extraction is acceptable and must be bounded.
- Do not expose extraction structs publicly.

**Verification:** fixture tests assert expected definitions and line numbers for each language; parse-error fixture does not panic.

#### 11. Rank symbols and files

**What:** Implement simplified Aider-inspired incoming-reference ranking.

**Where:** `src/tools/repo_map.rs`.

**Why:** Output should surface architecturally important symbols first under tight budget.

**Acceptance criteria:**
- Build `defines: HashMap<String, Vec<SymbolDefRef>>`.
- Build `refs: HashMap<String, Vec<FileId>>` or equivalent counts.
- For each name defined and referenced, add weight from each referencing file to each defining symbol/file.
- Base symbol score = incoming reference count/weight.
- Boosts:
  - Symbol/file matches `query` substring case-insensitive: `*10`.
  - `snake_case` names length >= 8: `*10`.
  - Symbols in path matching `query`: `*10`.
- Penalties:
  - Name defined in more than 5 files: `*0.1`.
  - Private-ish `_name`: `*0.1`.
- Tie-break deterministic: score desc, file path asc, line asc, name asc.
- Query with no symbol matches still boosts file path matches.

**Guardrails:**
- No PageRank crate.
- No O(files² * symbols²) blow-up; aggregate refs by name/file before scoring.

**Verification:** unit tests for ranking boosts, duplicate-name penalty, private-name penalty, deterministic tie-break.

#### 12. Render token-budgeted output

**What:** Format ranked map grouped by file.

**Where:** `src/tools/repo_map.rs`.

**Why:** Provider output must be compact and stable.

**Acceptance criteria:**
- Format matches requested style:
  ```text
  src/agent/mod.rs:
    ├─ fn run_print_with_tools_streaming_output_inner (line 142)
    ├─ struct AgentSession (line 89)
    └─ fn build_turn_request_and_emit_context_usage (line 312)
  ```
- Group symbols by file after global ranking; file order by max/aggregate symbol score desc then path asc.
- Within each file, symbol order by score desc then line asc.
- Include kind labels (`fn`, `struct`, `enum`, `class`, `method`, `type`, `const`, `var`, `mod`, `trait`).
- Enforce output budget as `maxTokens * 4` bytes, clamped by hard maximum. Truncate only at UTF-8 boundary and append explicit marker:
  `[repo_map output truncated at <N> bytes]`.
- If no symbols found, return successful result explaining no supported symbols found and include scanned/skipped metadata.
- Metadata includes `path`, `query`, `max_tokens`, `files_scanned`, `files_parsed`, `files_skipped`, `symbols`, `references`, `languages`, `truncated`, `limit_reason` when applicable.

**Guardrails:**
- Do not include source code bodies.
- Do not include full reference lists.
- Do not emit absolute paths unless root is outside cwd due explicit allowed absolute path.

**Verification:** rendering tests for tree glyphs, grouping, budget truncation, no-symbol output.

### Phase 4 — Display, docs, and test coverage

#### 13. Add display integration

**What:** Add labels and summaries for terminal/TUI activity.

**Where:** `src/tool_display.rs`, `src/tools/contract.rs` display/summary labels.

**Why:** Tool activity should show what was scanned without dumping content into metadata.

**Acceptance criteria:**
- Pending label renders `repo_map <path or .>` and optional query.
- Metadata lines show path, query, files parsed/scanned, symbols, languages, truncated.
- Summary metadata includes path, query, files, symbols, truncated.
- Output preview remains bounded by existing display flow.

**Guardrails:**
- Do not include symbol list in metadata summary; content already has map.
- Redact metadata strings through existing helpers.

**Verification:** focused `tool_display` tests for pending/completed metadata.

#### 14. Update user-facing docs

**What:** Document new built-in tool.

**Where:** README tool list and any focused built-in tool docs under `docs/features/` if current tool docs exist.

**Why:** Provider-visible built-in changes shipped capability and limits.

**Acceptance criteria:**
- README lists `repo_map` with args and purpose.
- Docs mention supported languages, `.gitignore`, caps, no mutation, and approximate ranking.
- No PRD/ADR claims unless those docs are actually created.

**Guardrails:**
- Do not oversell completeness or semantic precision.
- No generated examples with secrets.

**Verification:** `grep -n "repo_map" README.md docs/features -R` after implementation.

#### 15. Dead-code cleanup

**What:** Remove unused imports/helpers from implementation fallout.

**Where:** all touched files.

**Why:** Project rule: dead imports/exports must not remain.

**Acceptance criteria:**
- No unused imports.
- No public exports for private helpers.
- No orphaned constants or tests.

**Guardrails:**
- Do not delete existing unrelated code.

**Verification:** `cargo clippy -- -D warnings`.

## File-by-file Change Summary

| File | Change |
| --- | --- |
| `Cargo.toml` | Add tree-sitter crates only. |
| `Cargo.lock` | Dependency resolution update. |
| `prompts/tools/repo_map.md` | New provider-visible description. |
| `src/config/settings.rs` | Add `RepoMapToolSettings` and `ToolSettings.repo_map`. |
| `src/config/mod.rs` | Export setting type only if peer settings are exported there. |
| `src/tools/contract.rs` | Add `REPO_MAP`, metadata labels/keys as needed. |
| `src/tools/args.rs` | Add constants and `RepoMapArgs`. |
| `src/tools/capability.rs` | Add enum variant, provider schema, order/tests. |
| `src/tools/descriptions.rs` | Include prompt and match arm. |
| `src/tools/fs.rs` | Add `ExistingPathPolicy::repo_map`. |
| `src/tools/runtime.rs` | Store/init/debug `repo_map_absolute_paths`. |
| `src/tools/repo_map.rs` | New implementation, helpers, tests. |
| `src/tools/mod.rs` | Add `mod repo_map;`. |
| `src/tools/dispatch.rs` | Import args and add match arm. |
| `src/tool_display.rs` | Required display metadata/summary integration. |
| `state/settings.schema.json` | Regenerate schema so `tools.repo_map.absolute_paths` appears. |
| `README.md`, `docs/features/*` | Document shipped tool behavior. |

## Test Strategy

### Unit tests

- `RepoMapArgs` validation: unknown fields, blank path, query trim, query length, max token bounds.
- Language fixture extraction: Rust, Python, TypeScript, TSX, Go definitions and line numbers.
- Parse/read resilience: invalid syntax, unreadable/skipped file, non-UTF-8 skip.
- Walker behavior: `.gitignore`, excluded directories, file-count cap, byte cap, unsupported extension skip.
- Ranking: query boost, path boost, long snake_case boost, duplicate-definition penalty, private-name penalty, deterministic ordering.
- Rendering: requested output style, grouped files, UTF-8 truncation marker, no-symbol message.
- Cancellation: canceled token before walk and during parse/rank/render returns failure through dispatch without partial panic.

### Integration/focused existing tests

- Capability schema includes `repo_map` once with correct args and `additionalProperties=false`.
- Dispatch routes `repo_map` and disabled tool check works.
- Tool display label/metadata tests.
- Settings deserialize with and without `tools.repo_map`; regenerated `state/settings.schema.json` contains `repo_map`.

### Verification commands

```bash
cargo fmt --check
cargo test repo_map --quiet
cargo test tools::capability --quiet
cargo test tools::tests::mvp_tool_specs_define_provider_order_and_bash_alias --quiet
cargo test settings_schema_generation_writes_state_schema_with_core_properties --quiet
git diff -- state/settings.schema.json
cargo test --quiet
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
```

## Risk Assessment

| Risk | Impact | Mitigation |
| --- | --- | --- |
| Tree-sitter crate API mismatch | Build failure | Verify parser function names during implementation; keep parser setup isolated behind `language_for_kind()`. |
| AST node names differ by language/version | Missing symbols | Fixture tests per language; accept partial extraction but no panic. |
| Large repos slow scan | Tool stalls agent turn | File count, file byte, symbol/ref caps; cancellation checks throughout. |
| Generated/vendor files dominate | Bad output and wasted parse | `.gitignore`, standard filters, explicit directory excludes, per-file caps. |
| Ranking overfits common names | Low-value map | Duplicate-definition penalty, private penalty, query/path boosts, deterministic ties. |
| Output exceeds context | Provider bloat | `maxTokens` validation, byte budget, UTF-8-safe truncation marker. |
| Path escape | Reads outside intended cwd | Dedicated `ExistingPathPolicy::repo_map` and `tools.repo_map.absolute_paths` setting. |
| Prompt overuses tool | Extra latency | Prompt states use for architecture overview, not exact symbol search where `grep`/`ast_grep` is better. |

## Implementation Readiness

Ready after dependency API check. PRD is skipped for this plan by task scope; create PRD separately only if governance owner requires it before implementation. No production code should change until implementation phase starts.
