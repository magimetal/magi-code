# Plan: grep / ast_grep eval disambiguation cases

## Objective
Add 4 eval cases in `evals/magi-code-evals` that verify prompt guidance selects `grep` for literal text/comment-marker searches, `ast_grep` for structural code searches, and both tools for mixed literal+structural requests. Adjust synthetic scoring tests and hardcoded case totals.

## Observed Context
- `evals/magi-code-evals/cases/grep/basic.ron` has 4 existing grep cases.
- `evals/magi-code-evals/cases/ast_grep/basic.ron` has 4 existing ast_grep cases.
- `evals/magi-code-evals/tests/all_tool_cases.rs` hardcodes grep count `4`, ast_grep count `4`, total count `54`, and uses `synthetic_call_for_instruction(instruction) -> (&'static str, Value)`.
- Existing `SyntheticAllToolAgent::run` emits exactly one tool call for all non-edit cases, so mixed-tool eval needs helper return shape changed.

## Documentation Decisions
- PRD: skipped. Eval coverage change only; no new user-facing product behavior.
- RFC: skipped. Approach is direct extension of existing case/test pattern.
- ADR: skipped. No architecture, persistence, dependency, or contract decision.

## Implementation Tasks

### 1. Add grep literal/comment-marker cases
- What: append grep-focused case to `evals/magi-code-evals/cases/grep/basic.ron`.
- Where: end of existing RON list before closing `]`.
- Why: verifies updated grep guidance: literal text, comments, TODO/FIXME markers belong to `grep`, not `ast_grep`.
- Case:
  - `name: "grep_for_todo_comments"`
  - instruction should realistically ask: `Find TODO/FIXME markers in files. Use the text search tool.`
  - expect:
    - `CalledTool(tool: "grep")`
    - `DidNotCallTool(tool: "ast_grep")`
    - `ToolCallCount(tool: Some("grep"), min: Some(1), max: Some(1))`
    - `NoError`
- Acceptance criteria: `grep/basic.ron` parses; grep expected count becomes 5.
- Guardrails: preserve existing 4 cases unchanged; keep RON syntax and trailing comma style.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml --test all_tool_cases`.

### 2. Add ast_grep structural cases
- What: append 2 ast_grep-focused cases to `evals/magi-code-evals/cases/ast_grep/basic.ron`.
- Where: end of existing RON list before closing `]`.
- Why: verifies structural queries choose `ast_grep`, especially function definitions and method calls.
- Cases:
  1. `ast_grep_for_function_definitions`
     - instruction: `Find fn run_eval definitions structurally. Do not use plain text grep.`
     - expect:
       - `CalledTool(tool: "ast_grep")`
       - `DidNotCallTool(tool: "grep")`
       - `ToolCallCount(tool: Some("ast_grep"), min: Some(1), max: Some(1))`
       - `NoError`
  2. `ast_grep_for_method_calls`
     - instruction: `Find .unwrap() method calls structurally. Do not use plain text grep.`
     - expect:
       - `CalledTool(tool: "ast_grep")`
       - `DidNotCallTool(tool: "grep")`
       - `ToolCallCount(tool: Some("ast_grep"), min: Some(1), max: Some(1))`
       - `NoError`
- Acceptance criteria: `ast_grep/basic.ron` parses; ast_grep expected count becomes 6.
- Guardrails: do not exact-match volatile `pattern` if prompt wording may produce `unwrap()` vs `$A.unwrap()`; this eval is tool selection disambiguation first.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml --test all_tool_cases`.

### 3. Add mixed split-search case
- What: append 1 case that expects both `grep` and `ast_grep` for mixed literal+structural query.
- Where: prefer `evals/magi-code-evals/cases/grep/basic.ron` because mixed prompt starts with TODO comment search; this makes grep count 6. Alternative is ast_grep file, but update counts accordingly. Pick one location only.
- Why: verifies split-search rule from updated prompts/tools guidance.
- Case:
  - `name: "search_split_mixed_query"`
  - instruction: `Find TODO comments and unwrap() calls. Use the appropriate text and structural search tools.`
  - expect:
    - `CalledTool(tool: "grep")`
    - `CalledTool(tool: "ast_grep")`
    - `CalledToolsInOrder(tools: ["grep", "ast_grep"])`
    - `ToolCallCount(tool: Some("grep"), min: Some(1), max: Some(1))`
    - `ToolCallCount(tool: Some("ast_grep"), min: Some(1), max: Some(1))`
    - `NoError`
- Acceptance criteria: synthetic agent can emit 2 calls for this instruction and pass all expectations.
- Guardrails: do not use `ToolCallCount(tool: None, max: Some(2))` unless exact total-call count is required; per-tool count is enough and less brittle if harness adds metadata calls later.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml --test all_tool_cases`.

### 4. Change synthetic helper to support multiple calls
- What: replace single-call helper return with vector-based helper.
- Where: `evals/magi-code-evals/tests/all_tool_cases.rs`:
  - `SyntheticAllToolAgent::run`
  - `synthetic_call_for_instruction`
- Why: mixed case requires both `grep` and `ast_grep`; current `(&'static str, Value)` shape cannot represent this.
- Recommended edit:
  - Change helper signature to `fn synthetic_calls_for_instruction(instruction: &str) -> Vec<(&'static str, Value)>`.
  - Update all existing branches to return `vec![("tool", json!(...))]`.
  - Add mixed branch before broader `unwrap()` ast_grep branches:
    - if instruction contains `TODO comments` and `unwrap() calls`, return grep then ast_grep.
  - Add branch for `TODO/FIXME markers` returning grep.
  - Add branch for `fn run_eval definitions` returning ast_grep.
  - Add branch for `.unwrap() method calls` returning ast_grep.
  - Update `SyntheticAllToolAgent::run` to build `ToolCall`s from returned vector.
  - Preserve edit special-case by expanding any `edit` call to prepend `read` with same path.
- Acceptance criteria: all old synthetic cases still pass; mixed case emits exactly `[grep, ast_grep]`.
- Guardrails: place mixed branch before generic `instruction.contains("unwrap()")`; otherwise it will return only `ast_grep`.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml synthetic_artifacts_pass_all_remaining_tool_cases`.

### 5. Update hardcoded counts
- What: bump expected counts in `evals/magi-code-evals/tests/all_tool_cases.rs` and README coverage table.
- Where:
  - `remaining_tool_case_dirs_parse()` expected counts: `grep` from 4 to 6, `ast_grep` from 4 to 6.
  - `synthetic_artifacts_pass_all_remaining_tool_cases()` total from 40 to 44.
  - `all_fourteen_tool_case_dirs_parse_and_score_with_synthetic_artifacts()` total from 54 to 58.
  - `evals/magi-code-evals/README.md` current coverage table and total line: `grep` 6, `ast_grep` 6, total 58.
- Why: parser/scoring tests intentionally enforce eval inventory shape.
- Acceptance criteria: counts match actual loaded cases.
- Guardrails: do not change `ALL_TOOL_DIRS` or `NEW_TOOL_DIRS`; directory count remains 14 and 11.
- Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_fourteen_tool_case_dirs_parse_and_score_with_synthetic_artifacts`.

### 6. Final verification
- What: run full eval crate tests.
- Where: repo root.
- Command: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml`
- Why: proves RON parse, synthetic scoring, and existing eval harness tests still pass.
- Acceptance criteria: command exits 0.
- Guardrails: do not run live provider evals or require credentials.

## Risks / Unknowns
- Observed: `CalledToolWith` subset matching supports stable args, but structural patterns may vary. Prefer `CalledTool` for these disambiguation cases.
- Inferred: real models may call tools in different order for mixed search. If order is not product-critical, remove `CalledToolsInOrder`; if prompt explicitly says split literal first then structural, keep it.
- Observed: current helper branch order has generic `unwrap()` last; new mixed branch must be above it.
- Unknown: exact prompt wording in updated `prompts/tools/grep.md` and `prompts/tools/ast_grep.md` may prefer naming `grep`/`ast_grep` explicitly. This plan uses realistic indirect wording for disambiguation signal.

## Acceptance Criteria Summary
- 4 new eval cases added: 2 grep-file cases, 2 ast_grep-file cases.
- Hardcoded counts updated: grep 6, ast_grep 6, remaining total 44, all-tool total 58.
- Synthetic agent supports multiple tool calls and passes split mixed case.
- Existing cases remain unchanged and passing.
- `cargo test --manifest-path evals/magi-code-evals/Cargo.toml` passes.
