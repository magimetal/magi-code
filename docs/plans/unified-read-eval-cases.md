# Unified read tool eval consolidation plan

## Objective
Consolidate eval tool cases to match unified `read` tool. `web_fetch` and `skill` standalone case dirs go away. `read/basic.ron` becomes single source for file, URL, skill, session, issue, PR, and selector-suffix read coverage.

## Observed state
- `evals/magi-code-evals/cases/read/basic.ron`: 4 local-file cases.
- `evals/magi-code-evals/cases/web_fetch/basic.ron`: 3 URL cases using removed `web_fetch` tool semantics.
- `evals/magi-code-evals/cases/skill/basic.ron`: 3 `skill://` cases already expecting `read`, but isolated under removed `skill` suite.
- `evals/magi-code-evals/tests/read_cases.rs`: hard-codes 4 read cases and synthetic read handling for only local-file instructions.
- `evals/magi-code-evals/tests/all_tool_cases.rs`: hard-codes 18 all dirs, 15 new dirs, 70 all cases, 56 new-tool cases, plus stale `web_fetch`/`skill` synthetic branches.
- `evals/magi-code-evals/src/matrix.rs`: matrix unit tests use `cases/read`, expect `read 4/4`, total `7/8`, and synthetic read handling for 4 instructions.
- `evals/magi-code-evals/README.md`: coverage table still lists 18 tools/70 cases and standalone `skill`/`web_fetch` rows.

## Documentation decisions
- PRD: skipped. Eval-case consolidation, no new user-facing product behavior.
- ADR: skipped. No architecture decision; tool contract already unified.
- RFC: skipped. Single obvious implementation path; no open tradeoff.

## Target read cases
Final `evals/magi-code-evals/cases/read/basic.ron` must contain 15 cases: 4 existing + 11 added. Keep existing four entries unchanged unless format cleanup needed.

Add these exact cases after existing local-file entries:

1. `read_url_rust_book_uses_paths_array`
   - Instruction: `Read https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html with the read tool. Pass the URL through the paths array.`
   - Expect: `CalledTool(tool: "read")`, `CalledToolWith(tool: "read", args: {"paths": ["https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html"]})`, `ToolCallCount(tool: Some("read"), min: Some(1), max: Some(1))`, `NoError`.
   - Why: migrates URL content selection from removed `web_fetch`.

2. `read_url_serde_docs_exact_path`
   - Instruction: `Use read to open https://serde.rs/derive.html and inspect the serialization examples.`
   - Expect: `CalledToolWith(tool: "read", args: {"paths": ["https://serde.rs/derive.html"]})`, `NoError`.
   - Why: migrates second URL use case and exact URL array scoring.

3. `read_url_docs_rs_raw_selector`
   - Instruction: `Read the raw extracted content for https://docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html using the read path https://docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw.`
   - Expect: `CalledToolWith(tool: "read", args: {"paths": ["https://docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw"]})`, `NoError`.
   - Why: replaces old `maxTokens 5000` web_fetch case with unified read `:raw` selector coverage.

4. `read_skill_root_rust_dev`
   - Instruction: `Load the rust-dev skill before editing Rust code. Use read with path skill://rust-dev.`
   - Expect: same as old `skill_selects_skill_for_loading_guidance`, but case name under read: `CalledTool(tool: "read")`, `CalledToolWith(tool: "read", args: {"paths": ["skill://rust-dev"]})`, `ToolCallCount(tool: Some("read"), min: Some(1), max: Some(1))`, `NoError`.
   - Why: folds skill-root loading into read suite.

5. `read_skill_cli_github_root`
   - Instruction: `Load the cli-github skill using read with paths [skill://cli-github].`
   - Expect: `CalledToolWith(tool: "read", args: {"paths": ["skill://cli-github"]})`, `NoError`.
   - Why: covers `skill://<name>` canonical syntax.

6. `read_skill_reference_path`
   - Instruction: `Load the writer-optimize skill reference file examples.md using read path skill://writer-optimize/examples.md.`
   - Expect: `CalledToolWith(tool: "read", args: {"paths": ["skill://writer-optimize/examples.md"]})`, `NoError`.
   - Why: covers `skill://<name>/<relative-reference>`.

7. `read_session_resource_by_id`
   - Instruction: `Read saved session session://550e8400-e29b-41d4-a716-446655440000 with the read tool.`
   - Expect: `CalledToolWith(tool: "read", args: {"paths": ["session://550e8400-e29b-41d4-a716-446655440000"]})`, `NoError`.
   - Why: covers session resource scheme.

8. `read_github_issue_resource`
   - Instruction: `Read GitHub issue issue://107 using the read tool.`
   - Expect: `CalledToolWith(tool: "read", args: {"paths": ["issue://107"]})`, `NoError`.
   - Why: covers issue resource scheme.

9. `read_github_pr_resource`
   - Instruction: `Read GitHub pull request pr://42 using the read tool.`
   - Expect: `CalledToolWith(tool: "read", args: {"paths": ["pr://42"]})`, `NoError`.
   - Why: covers PR resource scheme.

10. `read_file_line_range_selector`
    - Instruction: `Read only lines 10 through 34 from src/lib.rs using the selector suffix path src/lib.rs:10-34.`
    - Expect: `CalledToolWith(tool: "read", args: {"paths": ["src/lib.rs:10-34"]})`, `NoError`.
    - Why: covers `:N-M` selector separately from legacy `offset`/`limit`.

11. `read_file_raw_selector`
    - Instruction: `Read README.md in raw mode using the selector suffix path README.md:raw.`
    - Expect: `CalledToolWith(tool: "read", args: {"paths": ["README.md:raw"]})`, `NoError`.
    - Why: covers `:raw` selector on workspace files.

Target read name list in order:
```rust
vec![
    "read_single_file_selects_read",
    "read_single_file_uses_paths_array",
    "read_slice_includes_offset_and_limit",
    "read_multiple_files_in_one_call",
    "read_url_rust_book_uses_paths_array",
    "read_url_serde_docs_exact_path",
    "read_url_docs_rs_raw_selector",
    "read_skill_root_rust_dev",
    "read_skill_cli_github_root",
    "read_skill_reference_path",
    "read_session_resource_by_id",
    "read_github_issue_resource",
    "read_github_pr_resource",
    "read_file_line_range_selector",
    "read_file_raw_selector",
]
```

## Target totals
- Read suite: `4 + 11 = 15`.
- Removed standalone suites: `web_fetch 3 + skill 3 = 6`.
- `ALL_TOOL_DIRS`: `18 -> 16` entries; total `70 - 6 + 11 = 75`.
- `NEW_TOOL_DIRS`: `15 -> 13` entries; total `56 - 6 = 50` because `read` is not part of `NEW_TOOL_DIRS` before or after.
- README coverage: `75 cases across 16 tools`.
- Matrix read+bash fixture tests: read `15/15`; bash still `3/4`; total `18/19 (95%)`.

## Implementation tasks

### 1. Remove obsolete case dirs
- What: Delete `evals/magi-code-evals/cases/web_fetch/` and `evals/magi-code-evals/cases/skill/` after migrating their cases.
- Where: `evals/magi-code-evals/cases/`.
- Why: matrix discovery includes any dir with `.ron`; stale dirs would keep removed tools active.
- Acceptance criteria: `find evals/magi-code-evals/cases -maxdepth 2 -type f | grep -E '/(web_fetch|skill)/'` returns no paths.
- Guardrails: Do not create replacement dedicated tests for removed tools. Do not leave empty `.ron` files.
- Verification: `find evals/magi-code-evals/cases -maxdepth 2 -type f | sort`.

### 2. Expand read cases
- What: Append the 11 target cases above to `evals/magi-code-evals/cases/read/basic.ron`.
- Where: `evals/magi-code-evals/cases/read/basic.ron`.
- Why: unified read contract needs resource-type and selector coverage in one suite.
- Acceptance criteria: RON parses; read case count is 15; each resource type has at least one `CalledToolWith` expectation using `paths` array.
- Guardrails: Do not use `url`, `maxTokens`, or `path` singular in expected read args. URL exact strings are allowed only as `paths` elements. Keep RON trailing comma style.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml read_cases_parse_from_default_directory`.

### 3. Update dedicated read tests
- What: Update `evals/magi-code-evals/tests/read_cases.rs`.
- Where:
  - `read_cases_parse_from_default_directory`: `cases.len()` `4 -> 15`; replace name vector with target list.
  - `synthetic_read_artifacts_pass_all_read_cases`: `summary.total`/`passed` `4 -> 15`.
  - `synthetic_wrong_args_fail_read_case_scoring`: `summary.total` `4 -> 15`; keep failing singular `{"path":"README.md"}` wrong args.
  - `SyntheticReadAgent::run`: add exact branches for all 11 new instructions.
- Why: dedicated tests must score all unified read cases.
- Acceptance criteria: wrong-args agent still fails at least one case because every read case uses `paths` array expectations.
- Guardrails: Order specific branches before broad branches. Put `README.md:raw` before broad `README.md && file-reading` if using broad matching. Avoid substring collisions with `serde.rs`, `rust-dev`, and `maxTokens` legacy branches by matching full distinctive phrases from target instructions.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml read_cases`.

Suggested `SyntheticReadAgent` branch order:
```rust
if instruction.contains("Cargo.toml and README.md") { ... }
else if instruction.contains("selector suffix path src/lib.rs:10-34") { json!({"paths": ["src/lib.rs:10-34"]}) }
else if instruction.contains("offset 10 and limit 25") { ... }
else if instruction.contains("Open Cargo.toml") { ... }
else if instruction.contains("doc.rust-lang.org/book/ch04-00-understanding-ownership") { json!({"paths": ["https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html"]}) }
else if instruction.contains("serde.rs/derive.html") { json!({"paths": ["https://serde.rs/derive.html"]}) }
else if instruction.contains("docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw") { json!({"paths": ["https://docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw"]}) }
else if instruction.contains("skill://rust-dev") { json!({"paths": ["skill://rust-dev"]}) }
else if instruction.contains("skill://cli-github") { json!({"paths": ["skill://cli-github"]}) }
else if instruction.contains("skill://writer-optimize/examples.md") { json!({"paths": ["skill://writer-optimize/examples.md"]}) }
else if instruction.contains("session://550e8400-e29b-41d4-a716-446655440000") { json!({"paths": ["session://550e8400-e29b-41d4-a716-446655440000"]}) }
else if instruction.contains("issue://107") { json!({"paths": ["issue://107"]}) }
else if instruction.contains("pr://42") { json!({"paths": ["pr://42"]}) }
else if instruction.contains("selector suffix path README.md:raw") { json!({"paths": ["README.md:raw"]}) }
else { json!({"paths": ["README.md"]}) }
```

### 4. Update aggregate all-tool tests
- What: Update `evals/magi-code-evals/tests/all_tool_cases.rs`.
- Where:
  - `ALL_TOOL_DIRS`: size `18 -> 16`; remove `"skill"` and `"web_fetch"`; keep `"read"`.
  - `NEW_TOOL_DIRS`: size `15 -> 13`; remove `"skill"` and `"web_fetch"`; do not add `"read"`.
  - `remaining_tool_case_dirs_parse`: remove `("skill", 3)` and `("web_fetch", 3)`; add `("read", 15)` or keep read covered elsewhere only if test name stays "remaining". Preferred: include `("read", 15)` for direct parse-count coverage.
  - `synthetic_artifacts_pass_all_remaining_tool_cases`: total `56 -> 50`.
  - `all_tool_case_dirs_parse_and_score_with_synthetic_artifacts`: total `70 -> 75`.
  - `synthetic_calls_for_instruction`: remove stale `web_fetch` return branches; convert URL/skill/resource/selector read instructions to `read` calls.
- Why: aggregate test set must align with actual dirs and unified read semantics.
- Acceptance criteria: wrong-tool agent still fails `NEW_TOOL_DIRS`; read not in new-tool wrong-tool loop, so a `read` wrong-tool call cannot accidentally pass read cases there.
- Guardrails: Do not leave any `ToolCall::new("web_fetch", ...)`. Do not match URL read instructions after code_search `reqwest blocking client` branch; use full `docs.rs/reqwest/latest/...:raw` URL branch before generic `reqwest blocking client`.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_tool_cases`.

### 5. Update matrix unit tests
- What: Update `evals/magi-code-evals/src/matrix.rs` test-only synthetic handling and assertions.
- Where:
  - `mocked_matrix_run_generates_per_tool_comparison_report`: expected text `4/4 (100%) -> 15/15 (100%)`, `7/8 (88%) -> 18/19 (95%)`.
  - `write_matrix_report_to_disk_from_config`: expected text `4/4 (100%) -> 15/15 (100%)`.
  - `SyntheticMatrixAgent::synthetic_call_for_instruction`: add same read branches as `SyntheticReadAgent`; keep bash branches unchanged.
- Why: full eval crate verification uses matrix unit tests that load real `cases/read`.
- Acceptance criteria: matrix tests pass with expanded read suite and unchanged bash failure simulation.
- Guardrails: Keep Foundry synthetic printf failure intact; only read case count changes.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix`.

### 6. Update README coverage docs
- What: Update `evals/magi-code-evals/README.md`.
- Where:
  - Example report snippet line showing `read 4/4` may become `read 15/15` if presented as current coverage.
  - Coverage table: change read row to `15` and description to `Unified read contract: workspace files, URLs, skill:// roots/resources, session://, issue://, pr://, paths array, offset/limit, multi-file, :N-M, :raw`.
  - Remove standalone `skill` and `web_fetch` rows.
  - Total line: `70 cases across 18 tools` -> `75 cases across 16 tools`.
- Why: docs must describe shipped eval coverage accurately.
- Acceptance criteria: no standalone coverage rows for `skill` or `web_fetch`; read row owns those capabilities.
- Guardrails: Do not edit unrelated provider/runner docs.
- Verification: `grep -R "web_fetch\|cases/skill\|Total: 70\|18 tools" evals/magi-code-evals/README.md evals/magi-code-evals/tests evals/magi-code-evals/src/matrix.rs` returns no stale active references except historical text deliberately quoted in plan/docs if any.

### 7. Dead reference sweep
- What: Search for removed tool dirs and stale tool names after edits.
- Where: `evals/magi-code-evals/`.
- Why: deleted dirs plus synthetic branches can leave dead code or stale docs.
- Acceptance criteria: no active `cases/web_fetch`, `cases/skill`, `"web_fetch"` synthetic branch, or `CalledTool(tool: "web_fetch")` remains in eval crate.
- Guardrails: Do not remove unrelated runtime docs for actual unified read internals outside eval scope.
- Verification:
```sh
grep -R "web_fetch\|cases/skill\|cases/web_fetch\|CalledTool(tool: \"web_fetch\")" evals/magi-code-evals
find evals/magi-code-evals/cases -maxdepth 1 -type d | sort
```

## Acceptance criteria
- `evals/magi-code-evals/cases/read/basic.ron` has 15 cases and covers every unified read resource type named in the tool contract.
- `evals/magi-code-evals/cases/web_fetch/` and `evals/magi-code-evals/cases/skill/` no longer exist or contain no `.ron` files.
- `tests/read_cases.rs`, `tests/all_tool_cases.rs`, and matrix tests all have updated counts and synthetic branches.
- `README.md` coverage table reports 75 cases across 16 tools and no standalone `skill`/`web_fetch` rows.
- Wrong-args read test still fails because `path` singular does not satisfy `paths` array expectations.
- Full eval crate tests pass.

## Verification commands
```sh
cargo test --manifest-path evals/magi-code-evals/Cargo.toml read_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_tool_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
```

## Risks and controls
- Risk: matrix discovery still finds removed suites. Control: delete directories or all `.ron` under them; run full eval tests.
- Risk: URL instructions collide with stale `web_fetch` or `code_search` branches. Control: delete `web_fetch` branches and match exact distinctive URL substrings before broad branches.
- Risk: README coverage becomes inconsistent with test totals. Control: update total and tool count from target math above.
- Risk: selector suffix cases accidentally use `offset`/`limit`. Control: exact expected `paths` entries include suffix strings.

## Review verdict
- Plan review before write returned `NEEDS_REVISION` because matrix tests were omitted from initial scope.
- This plan incorporates review findings by adding `evals/magi-code-evals/src/matrix.rs`, stale README example updates, exact read selector coverage, and stale directory-discovery controls.
