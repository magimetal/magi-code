# magi-code eval harness

Prompt-guidance evals for `magi-code` built-in tools. Tests whether models emit the correct tool call when given magi-code's real runtime system prompt and provider-specific tool schemas.

## What this harness does

Sends magi-code's **system prompt + tool schemas + an instruction** to a model in a single-turn call. Checks: did the model emit the expected tool call with expected arguments?

**It does not execute tools.** No `bash`, no file writes, no network calls, no subagent spawning. It only scores whether the model *chose* the right tool and *parameterized* it correctly.

## Prerequisites

```sh
# Build the magi-code binary (needed for prompt fixture extraction)
cargo build --bin magi-code

# Verify eval crate compiles and tests pass
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
```

## Run evals

### Single tool, single model

```sh
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --provider openai-codex \
  --model gpt-5.5 \
  --cases evals/magi-code-evals/cases/read \
  --report /tmp/read-report.txt
```

**Exit codes:** `0` = all cases passed, `1` = at least one failed, `2` = setup/config error.

### Full model matrix (all models × all tools)

```sh
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --matrix \
  --matrix-config evals/magi-code-evals/matrix.toml \
  --matrix-cases evals/magi-code-evals/cases \
  --matrix-report /tmp/model-comparison.txt
```

Produces a side-by-side comparison table:

```text
Model Comparison Report
═══════════════════════════════════════════════════
Tool                  openai-codex/gpt-5.5   openai-compatible/qwen/qwen35b
─────────────────────────────────────────────────────
read                  3/4 (75%)              4/4 (100%)
bash                  4/4 (100%)             3/4 (75%)
...
═══════════════════════════════════════════════════
```

Models with missing credentials are skipped and noted in the report.

### All CLI flags

```text
--matrix               Run model matrix from matrix.toml
--matrix-config <PATH> Matrix TOML path (default: matrix.toml)
--matrix-cases <DIR>   Root containing tool case directories (default: cases)
--matrix-report <PATH> Comparison report output path
--provider <PROVIDER>  anthropic, claude-code, openai-codex, openai-compatible
--model <MODEL>        Model id
--cases <DIR>          Directory containing *.ron eval cases
--report <PATH>        Text report output path
-h, --help             Print help
```

## Providers and credentials

| Provider | Endpoint | Credentials |
| --- | --- | --- |
| `anthropic` | Anthropic Messages SSE | `ANTHROPIC_API_KEY` |
| `claude-code` | Anthropic Messages SSE + Claude Code OAuth headers | `CLAUDE_CODE_ACCESS_TOKEN` / `MC_CLAUDE_CODE_ACCESS_TOKEN`, or `~/.mc/auth.json` |
| `openai-codex` | ChatGPT Codex Responses SSE | `OPENAI_CODEX_ACCESS_TOKEN` / `MC_OPENAI_CODEX_ACCESS_TOKEN` + account id, or `~/.mc/auth.json` |
| `openai-compatible` | Chat Completions SSE | `OPENAI_API_KEY` / `MC_API_KEY`; optional `OPENAI_BASE_URL` / `MC_OPENAI_BASE_URL` |

Set credentials via environment variables. Never commit them.

## Add a new tool eval

### 1. Create the case directory

```sh
mkdir -p evals/magi-code-evals/cases/<tool_name>
```

### 2. Write `basic.ron`

Each file contains a RON list of `EvalCase` entries. Each case has a `name`, an `instruction` (what the model sees), and a list of `expect` assertions.

```ron
[
    (
        name: "my_tool_basic_selection",
        instruction: "Use the my_tool tool to do X with value Y.",
        expect: [
            CalledToolWith(tool: "my_tool", args: {"param": "Y"}),
            NoError,
        ],
    ),
]
```

### 3. Verify it parses and scores

```sh
cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_tool_cases
```

This test verifies all case directories (including the new one) parse and score against synthetic artifacts.

### 4. Run live

```sh
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --provider openai-codex --model gpt-5.5 \
  --cases evals/magi-code-evals/cases/<tool_name> \
  --report /tmp/<tool_name>-report.txt
```

### Design guidelines for instructions

- **Deliberately ambiguous instructions test prompt clarity.** If the instruction says "use the file-reading tool" without naming `read`, a model picking `fffind` reveals the system prompt doesn't steer strongly enough. That's a finding, not a bug.
- **Explicit instructions test arg matching.** If the instruction says "use the `read` tool with offset 10 and limit 25," you're testing whether the model parameterizes correctly.
- **Use realistic phrasing** models will encounter in production.
- **2-4 cases per tool** covering: basic tool selection, required args, optional args, edge cases.

## Modify an existing eval

### Edit the RON file

Cases live in `evals/magi-code-evals/cases/<tool>/basic.ron`. Each entry in the list is one case:

```ron
(
    name: "read_slice_includes_offset_and_limit",
    instruction: "Read lines 10 through 34 of src/lib.rs. Use offset 10 and limit 25.",
    expect: [
        CalledToolWith(tool: "read", args: {"paths": ["src/lib.rs"], "offset": 10, "limit": 25}),
        NoError,
    ],
),
```

**What you can change:**

- `name`: unique identifier shown in reports. Make it descriptive.
- `instruction`: the text the model receives. This is the eval stimulus — change it to test different prompt-guidance scenarios.
- `expect`: the assertions. Add/remove/reorder freely.

**Adding a case:** append a new entry to the RON list. Keep the trailing comma.

**Removing a case:** delete the entry from the list.

### Common modifications

**Tighten a loose case** (model passes too easily):
- Add `CalledToolWith` with more specific args
- Add `ToolCallCount(tool: Some("read"), min: Some(1), max: Some(1))` to enforce single-call behavior

**Loosen a strict case** (model fails for reasonable behavior):
- Use `CalledTool` instead of `CalledToolWith` (name match only, no arg checking)
- Remove `ToolCallCount` constraint

**Test prompt ambiguity** (deliberately don't name the tool):
```ron
(
    name: "read_implicit_no_tool_name",
    instruction: "Read the README.md file. Do not summarize from memory.",
    expect: [
        CalledTool(tool: "read"),
        CalledToolWith(tool: "read", args: {"paths": ["README.md"]}),
        NoError,
    ],
),
```

### Verify after any change

```sh
# Parse + score tests
cargo test --manifest-path evals/magi-code-evals/Cargo.toml

# Live run to see real model behavior
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --provider openai-codex --model gpt-5.5 \
  --cases evals/magi-code-evals/cases/<tool> \
  --report /tmp/<tool>-report.txt
```

## Available expectations

All assertions live in the `expect` array of each case. A case passes iff **all** expectations hold.

### Tool-call expectations

| Expectation | Checks | Example |
| --- | --- | --- |
| `CalledTool(tool: "name")` | Tool called at least once (any args) | `CalledTool(tool: "read")` |
| `DidNotCallTool(tool: "name")` | Tool NOT called | `DidNotCallTool(tool: "bash")` |
| `CalledToolWith(tool: "name", args: {...})` | Tool called with args that are a **subset** of actual args | `CalledToolWith(tool: "read", args: {"paths": ["README.md"]})` |
| `ToolCallCount(tool: Some("name"), min: Some(1), max: Some(1))` | Call count within bounds (all fields optional) | `ToolCallCount(tool: Some("read"), min: Some(1), max: Some(1))` |
| `CalledToolsInOrder(tools: ["a", "b"])` | Tools called in this relative order (subsequence, not contiguous) | `CalledToolsInOrder(tools: ["fffind", "read"])` |
| `NoToolCalls` | No tool calls at all | `NoToolCalls` |

**Subset matching rule for `CalledToolWith`:** expected args must be a subset of actual args. Objects recurse key-by-key; scalars and arrays must match exactly. So `{"paths": ["README.md"]}` matches `{"paths": ["README.md"], "offset": 1}` but NOT `{"paths": ["Cargo.toml"]}`.

### Text expectations

| Expectation | Checks | Example |
| --- | --- | --- |
| `FinalTextContains(text: "...")` | Final reply contains substring | `FinalTextContains(text: "done")` |
| `FinalTextContains(text: "...", case_insensitive: true)` | Case-insensitive contains | `FinalTextContains(text: "Done", case_insensitive: true)` |
| `FinalTextEquals(text: "...")` | Final reply equals exactly (trimmed) | `FinalTextEquals(text: "42")` |
| `FinalTextMatches(regex: "...")` | Final reply matches regex | `FinalTextMatches(regex: r"answer is \d+")` |

### Math expectations

| Expectation | Checks | Example |
| --- | --- | --- |
| `FinalNumberEquals(value: 4.0)` | Last number in final text equals value (exact) | `FinalNumberEquals(value: 4.0)` |
| `FinalNumberEquals(value: 3.14, tolerance: 0.01)` | Last number within tolerance | `FinalNumberEquals(value: 3.14, tolerance: 0.01)` |

### Health expectations

| Expectation | Checks | Example |
| --- | --- | --- |
| `NoError` | Run reported no provider/harness error | `NoError` |

## Add a new model

### For single runs

No config needed — pass `--provider` and `--model` flags:

```sh
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --provider openai-compatible \
  --model qwen/qwen35b \
  --cases evals/magi-code-evals/cases/read \
  --report /tmp/qwen-read.txt
```

### For matrix runs

Add a `[[models]]` entry to `evals/magi-code-evals/matrix.toml`:

```toml
[[models]]
provider = "openai-codex"
model = "gpt-5.5"

[[models]]
provider = "openai-compatible"
model = "qwen/qwen35b"
base_url = "http://localhost:8080/v1"

# Add more:
[[models]]
provider = "anthropic"
model = "claude-sonnet-4-20250514"
```

Set the matching credential env var before running the matrix.

## Understand reports

Single-run report format:

```text
AI eval report
  backend:     openai-codex/gpt-5.5
  temperature: 0 (0 = deterministic)
  accuracy:    3/4 cases passed (75%)
  latency:     mean 2325.0ms  p50 1835.9ms  p95 3378.9ms
  tokens:      26387 completion total, 6597 mean/case
  cases:
    [FAIL] read_single_file_selects_read  3378.9ms  preds 1/4  calls 1  tok 6628
           - FAILED: CalledTool(read)
           - FAILED: CalledToolWith(read, {"paths":["README.md"]})
    [PASS] read_single_file_uses_paths_array  2513.1ms  preds 2/2  calls 1  tok 6585
```

**Reading a failure:** `preds 1/4` means 1 of 4 expectations passed. `calls 1` means the model emitted 1 tool call. The `FAILED:` lines show which expectations didn't hold.

**Note:** the text report shows the count of tool calls but not which tools were emitted. An upstream eval-core enhancement ([issue #1](https://github.com/CraigSalajan/eval-core/issues/1)) would surface the actual emitted calls. Until then, inspect the persisted JSON `RunRecord` for full artifacts.

## Architecture

```
magi-code --dump-prompt --provider X   →  PromptFixture (JSON: system_prompt + tools)
                                            ↓
magi-code-evals  →  MagiCodeAgent implements eval_core::Agent
                        ↓
              Provider adapter (4: anthropic, claude-code, openai-codex, openai-compatible)
                        ↓
              Single HTTP call (reqwest::blocking) + SSE parse
                        ↓
              RunArtifacts { tool_calls, final_text, tokens }
                        ↓
              eval-core scoring (CalledToolWith, args subset match)
                        ↓
              Text report + model comparison table
```

**Production surface change:** exactly one command added to magi-code: <redacted>. Everything else lives in the isolated eval crate.

## Current eval coverage

| Tool | Cases | What's tested |
| --- | ---: | --- |
| `read` | 4 | Tool selection, `paths` array, `offset`/`limit`, multi-file |
| `bash` | 4 | Tool selection, `command` arg, `timeout`, canonical name vs `cmd` alias |
| `browser` | 4 | Tool selection, `command` arg, `mode` |
| `edit` | 4 | Tool selection, `path` + `edits` with `oldText`/`newText`, `allow_multiple_matches` |
| `write` | 3 | Tool selection, `path` + `content` |
| `ffgrep` | 4 | Tool selection, `pattern`, `path`/`limit`/`context` |
| `fffind` | 4 | Tool selection, `query`, `kind`/`limit` |
| `skill` | 3 | Tool selection, `name`, `reference` |
| `web_search` | 6 | `query`, `queries[]`, `numResults`, `recencyFilter`, `domainFilter` |
| `code_search` | 4 | Tool selection, `query`, `maxTokens` |
| `parallel_subagents` | 4 | `tasks[]` with `intent`, `concurrency` |

**Total: 44 cases across 11 tools.**

## Security

- Never commit API keys, OAuth tokens, bearer headers, account ids, auth codes, or credential bodies.
- Treat dumped prompts as sensitive — they contain local paths, repo/user `AGENTS.md`, tool schemas, and environment-derived context.
- Treat reports as sensitive — they contain provider/model labels, case instructions, and tool-call arguments.
- Default output paths are gitignored: `evals/magi-code-evals/reports/`, `fixtures/`, `prompt-fixtures/`, `target/`.
- Live credentials belong in environment variables or existing local auth stores only.
- Search evals check tool-call intent, not live EXA result quality. No real EXA credentials needed.
