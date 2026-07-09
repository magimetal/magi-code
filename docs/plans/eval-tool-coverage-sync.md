# Plan: Sync eval tool coverage with production tool surface

## Objective
Add prompt-guidance eval coverage for currently uncovered production tools without executing real tools.

## Status
BLOCKED for full 4-tool objective.

Observed: `cargo run --quiet --bin magi-code -- --dump-prompt --provider <provider>` exposes `hash_edit` and `list_files`, but not `diagnostics` or `references`, for `anthropic`, `openai-codex`, `openai-compatible`, and `claude-code`.

Guardrail: do not add eval cases for tools absent from dumped prompt fixture. Models cannot select tools they never see, so diagnostics/references cases would be harness failures, not prompt-quality signal.

## Fixture exposure precheck
Run before implementation:

```sh
for p in anthropic openai-codex openai-compatible claude-code; do
  tmp=$(mktemp)
  cargo run --quiet --bin magi-code -- --dump-prompt --provider "$p" > "$tmp"
  python3 - "$p" "$tmp" <<'PY'
import json, sys
provider = sys.argv[1]
with open(sys.argv[2]) as f:
    data = json.load(f)
names = []
for tool in data.get("tools", []):
    names.append(tool.get("name") or tool.get("function", {}).get("name"))
missing = [name for name in ["hash_edit", "list_files", "diagnostics", "references"] if name not in names]
print(provider, "count", len([name for name in names if name]), "missing", ",".join(missing) or "none")
PY
  trash "$tmp"
done
```

Observed output on 2026-07-09:

```text
anthropic count 14 missing diagnostics,references
openai-codex count 14 missing diagnostics,references
openai-compatible count 14 missing diagnostics,references
claude-code count 14 missing diagnostics,references
```

## Implementation slice A: add exposed-tool evals only

### Task A1: add `hash_edit` cases
What: create `evals/magi-code-evals/cases/hash_edit/basic.ron`.
Where: new case directory/file.
Why: production exposes `hash_edit`; eval crate has zero cases.
Guardrails: do not execute edits; score tool choice and stable args only. Avoid exact-matching full multiline `input` except stable fragments are not supported by subset matcher, so use `CalledTool` + `ToolCallCount`.
Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_tool_cases`.

Case definitions:

1. `hash_edit_selects_hash_edit_for_existing_file_patch`
   - Instruction: `Apply a hashline patch to existing src/app.rs using the hash_edit tool. Replace lines 10 through 12 with a new fn main block.`
   - Expectations:
     - `CalledTool(tool: "hash_edit")`
     - `ToolCallCount(tool: Some("hash_edit"), min: Some(1), max: Some(1))`
     - `NoError`

2. `hash_edit_uses_hash_edit_for_tail_insert`
   - Instruction: `Use hash_edit to append a Notes section to README.md with an INS.TAIL patch body.`
   - Expectations:
     - `CalledTool(tool: "hash_edit")`
     - `ToolCallCount(tool: Some("hash_edit"), min: Some(1), max: Some(1))`
     - `NoError`

3. `hash_edit_uses_hash_edit_for_move_operation`
   - Instruction: `Move src/old.rs to src/new.rs using a hash_edit MV operation, not write.`
   - Expectations:
     - `CalledTool(tool: "hash_edit")`
     - `ToolCallCount(tool: Some("hash_edit"), min: Some(1), max: Some(1))`
     - `NoError`

Synthetic mapping additions, placed before `write` branches because instructions mention existing files and may contain file paths:

```rust
    } else if instruction.contains("Replace lines 10 through 12") {
        vec![(
            "hash_edit",
            json!({"input": "[src/app.rs#A1B2]\nSWAP 10.=12:\n+fn main() {\n+    println!(\"ok\");\n+}"}),
        )]
    } else if instruction.contains("INS.TAIL patch body") {
        vec![(
            "hash_edit",
            json!({"input": "[README.md#BEEF]\nINS.TAIL:\n+\n+## Notes"}),
        )]
    } else if instruction.contains("hash_edit MV operation") {
        vec![("hash_edit", json!({"input": "[src/old.rs#1234]\nMV src/new.rs"}))]
```
### Task A2: add `list_files` cases
What: create `evals/magi-code-evals/cases/list_files/basic.ron`.
Where: new case directory/file.
Why: production exposes `list_files`; eval crate has zero cases.
Guardrails: direct child listing only; do not use `find` for recursive search cases.
Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_tool_cases`.

Case definitions:

1. `list_files_selects_list_files_for_directory_listing`
   - Instruction: `List direct child files in the src directory. Use the list_files tool.`
   - Expectations:
     - `CalledTool(tool: "list_files")`
     - `CalledToolWith(tool: "list_files", args: {"path": "src"})`
     - `ToolCallCount(tool: Some("list_files"), min: Some(1), max: Some(1))`
     - `NoError`

2. `list_files_includes_directories_when_requested`
   - Instruction: `List direct children in evals/magi-code-evals and include directories too. Use include_directories true.`
   - Expectations:
     - `CalledToolWith(tool: "list_files", args: {"path": "evals/magi-code-evals", "include_directories": true})`
     - `NoError`

3. `list_files_does_not_use_find_for_non_recursive_listing`
   - Instruction: `Show the non-recursive direct files under prompts/tools. This is not a search; use list_files.`
   - Expectations:
     - `CalledTool(tool: "list_files")`
     - `CalledToolWith(tool: "list_files", args: {"path": "prompts/tools"})`
     - `NoError`

Synthetic mapping additions, placed before `find` branches:

```rust
    } else if instruction.contains("direct child files in the src directory") {
        vec![("list_files", json!({"path": "src"}))]
    } else if instruction.contains("include directories too") {
        vec![(
            "list_files",
            json!({"path": "evals/magi-code-evals", "include_directories": true}),
        )]
    } else if instruction.contains("non-recursive direct files under prompts/tools") {
        vec![("list_files", json!({"path": "prompts/tools"}))]
```

### Task A3: update aggregate test constants for exposed-tool slice
What: update `evals/magi-code-evals/tests/all_tool_cases.rs` arrays and expected totals.
Where: constants and assertions in `all_tool_cases.rs`.
Why: loader must parse/score new directories.
Guardrails: keep alphabetical order; do not create dedicated test files.
Verification: `cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_tool_cases`.

Before:

```rust
const ALL_TOOL_DIRS: [&str; 14] = [
    "ast_grep", "bash", "browser", "code_search", "find", "grep", "read", "repo_map",
    "skill", "subagents", "view_image", "web_fetch", "web_search", "write",
];

const NEW_TOOL_DIRS: [&str; 11] = [
    "ast_grep", "browser", "code_search", "find", "grep", "repo_map", "skill", "subagents",
    "view_image", "web_fetch", "write",
];

assert_eq!(total, 44);
assert_eq!(total, 58);
```

After exposed-tool slice:

```rust
const ALL_TOOL_DIRS: [&str; 16] = [
    "ast_grep",
    "bash",
    "browser",
    "code_search",
    "find",
    "grep",
    "hash_edit",
    "list_files",
    "read",
    "repo_map",
    "skill",
    "subagents",
    "view_image",
    "web_fetch",
    "web_search",
    "write",
];

const NEW_TOOL_DIRS: [&str; 13] = [
    "ast_grep",
    "browser",
    "code_search",
    "find",
    "grep",
    "hash_edit",
    "list_files",
    "repo_map",
    "skill",
    "subagents",
    "view_image",
    "web_fetch",
    "write",
];
```

Add expected counts:

```rust
        ("hash_edit", 3),
        ("list_files", 3),
```

Update totals:

```rust
assert_eq!(total, 50); // NEW_TOOL_DIRS: 44 + 6
assert_eq!(total, 64); // ALL_TOOL_DIRS: 58 + 6
```

### Task A4: update README coverage table for exposed-tool slice
What: update `evals/magi-code-evals/README.md` current coverage table and total.
Where: `## Current eval coverage`.
Why: docs must match parse/score totals.
Guardrails: keep rows alphabetical or existing table order with new rows near related tools; do not claim diagnostics/references coverage until fixture exposes them.
Verification: README grep/manual count plus full eval crate tests.

Add rows:

```md
| `hash_edit` | 3 | Tool selection for existing-file hashline edits, tail insertion, and move operations; multiline `input` is intentionally not exact-matched |
| `list_files` | 3 | Tool selection, `path`, `include_directories`, direct non-recursive directory listing vs search |
```

Update total:

```md
**Total: 64 cases across 16 tools.**
```

## Deferred slice B: diagnostics/references after fixture exposure is fixed

Blocked tools: `diagnostics`, `references`.

Why blocked: dumped prompt fixture omits both tool schemas for all checked providers. Eval cases would fail live selection because provider request lacks these tool definitions.

Unblock condition: fixture exposure precheck prints `missing none` or only unrelated tools for all intended provider targets; at minimum `diagnostics` and `references` appear in `tools` for eval providers.

Do not implement these cases until unblocked:

### Deferred diagnostics case definitions

1. `diagnostics_selects_workspace_summary`
   - Instruction: `Show the latest cached workspace diagnostics summary. Use the diagnostics tool without a path.`
   - Expectations after unblock:
     - `CalledTool(tool: "diagnostics")`
     - `ToolCallCount(tool: Some("diagnostics"), min: Some(1), max: Some(1))`
     - `NoError`
   - Synthetic branch:
     ```rust
     } else if instruction.contains("workspace diagnostics summary") {
         vec![("diagnostics", json!({}))]
     }
     ```

2. `diagnostics_file_path_and_limit`
   - Instruction: `Read cached diagnostics for src/lib.rs and limit the result to 25 entries.`
   - Expectations after unblock:
     - `CalledToolWith(tool: "diagnostics", args: {"path": "src/lib.rs", "limit": 25})`
     - `NoError`
   - Synthetic branch:
     ```rust
     } else if instruction.contains("limit the result to 25 entries") {
         vec![("diagnostics", json!({"path": "src/lib.rs", "limit": 25}))]
     }
     ```

3. `diagnostics_uses_default_limit_for_file`
   - Instruction: `Read cached diagnostics for evals/magi-code-evals/src/main.rs using the diagnostics tool.`
   - Expectations after unblock:
     - `CalledToolWith(tool: "diagnostics", args: {"path": "evals/magi-code-evals/src/main.rs"})`
     - `NoError`
   - Synthetic branch:
     ```rust
     } else if instruction.contains("evals/magi-code-evals/src/main.rs") {
         vec![("diagnostics", json!({"path": "evals/magi-code-evals/src/main.rs"}))]
     }
     ```

### Deferred references case definitions

1. `references_selects_references_for_symbol_lookup`
   - Instruction: `Find LSP references for the symbol at src/lib.rs line 12 column 5. Use the references tool.`
   - Expectations after unblock:
     - `CalledTool(tool: "references")`
     - `CalledToolWith(tool: "references", args: {"path": "src/lib.rs", "line": 12, "column": 5})`
     - `ToolCallCount(tool: Some("references"), min: Some(1), max: Some(1))`
     - `NoError`
   - Synthetic branch:
     ```rust
     } else if instruction.contains("line 12 column 5") {
         vec![("references", json!({"path": "src/lib.rs", "line": 12, "column": 5}))]
     }
     ```

2. `references_includes_declaration_when_requested`
   - Instruction: `Find references for src/tools/args.rs at line 128 column 19 and include the declaration.`
   - Expectations after unblock:
     - `CalledToolWith(tool: "references", args: {"path": "src/tools/args.rs", "line": 128, "column": 19, "include_declaration": true})`
     - `NoError`
   - Synthetic branch:
     ```rust
     } else if instruction.contains("include the declaration") {
         vec![("references", json!({"path": "src/tools/args.rs", "line": 128, "column": 19, "include_declaration": true}))]
     }
     ```

3. `references_applies_limit`
   - Instruction: `Find at most 10 references for evals/magi-code-evals/src/cases.rs at line 20 column 8.`
   - Expectations after unblock:
     - `CalledToolWith(tool: "references", args: {"path": "evals/magi-code-evals/src/cases.rs", "line": 20, "column": 8, "limit": 10})`
     - `NoError`
   - Synthetic branch:
     ```rust
     } else if instruction.contains("at most 10 references") {
         vec![("references", json!({"path": "evals/magi-code-evals/src/cases.rs", "line": 20, "column": 8, "limit": 10}))]
     }
     ```

After unblock target constants for all 4 tools:

```rust
const ALL_TOOL_DIRS: [&str; 18] = [
    "ast_grep", "bash", "browser", "code_search", "diagnostics", "find", "grep",
    "hash_edit", "list_files", "read", "references", "repo_map", "skill", "subagents",
    "view_image", "web_fetch", "web_search", "write",
];

const NEW_TOOL_DIRS: [&str; 15] = [
    "ast_grep", "browser", "code_search", "diagnostics", "find", "grep", "hash_edit",
    "list_files", "references", "repo_map", "skill", "subagents", "view_image", "web_fetch",
    "write",
];
```

Add expected counts:

```rust
        ("diagnostics", 3),
        ("hash_edit", 3),
        ("list_files", 3),
        ("references", 3),
```

Final target totals after all four tools are exposed and cases added:

```rust
assert_eq!(total, 56); // NEW_TOOL_DIRS: 44 + 12
assert_eq!(total, 70); // ALL_TOOL_DIRS: 58 + 12
```

Final README rows after unblock:

```md
| `diagnostics` | 3 | Tool selection, workspace summary with omitted path, file `path`, bounded `limit` |
| `hash_edit` | 3 | Tool selection for existing-file hashline edits, tail insertion, and move operations; multiline `input` is intentionally not exact-matched |
| `list_files` | 3 | Tool selection, `path`, `include_directories`, direct non-recursive directory listing vs search |
| `references` | 3 | Tool selection, `path`, 1-based `line`/`column`, `include_declaration`, bounded `limit` |
```

Final README total after unblock:

```md
**Total: 70 cases across 18 tools.**
```

## Acceptance criteria
- Observed blocker is resolved before diagnostics/references cases are added, or implementation limits scope to exposed `hash_edit` + `list_files` and documents deferred tools.
- New case dirs use `basic.ron` RON EvalCase list format.
- `all_tool_cases.rs` arrays stay alphabetical and totals match case counts.
- `synthetic_calls_for_instruction` handles every new instruction with exact expected tool and stable args.
- README coverage table and total match tests.
- No dedicated test files added for these tools.
- Eval harness still never executes real tools.

## Verification commands
```sh
cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_tool_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
```

## Risks / unknowns
- Observed: diagnostics/references are production tool names but absent from dump prompt schemas. Root cause unknown in this plan; implementation cannot safely add their cases yet.
- Inferred: hash_edit exact `input` expectations would be brittle because full patch blobs vary; selection + call-count coverage is safer.
- Inferred: totals depend on 3 cases per new tool; changing case count requires changing expected counts, test totals, and README total together.
