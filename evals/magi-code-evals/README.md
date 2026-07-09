# magi-code eval harness

Prompt-guidance evals for `magi-code` built-in tools. Tests whether models emit the correct tool call when given magi-code's eval prompt fixture and provider-specific tool schemas.

## What this harness does

Sends magi-code's **eval prompt fixture + provider-specific tool schemas + an instruction** to a model in a single-turn call. Checks: did the model emit the expected tool call with expected arguments?

The fixture comes from `magi-code --dump-prompt --provider <target>`. Dump mode intentionally strips eval-irrelevant runtime context before the fixture is sent to providers:

- `<Subagent-Identities>`
- `<Available-Skills>`
- `<Additional-Context-Files>` (`AGENTS.md` / configured instruction files)

This keeps evals focused on built-in tool guidance and avoids machine-local prompt noise.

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

To also submit report to EvalForge, export the upload key in environment and pass project id:

```sh
EVALFORGE_API_KEY=sk-eval-... cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --provider openai-codex \
  --model gpt-5.5 \
  --cases evals/magi-code-evals/cases/read \
  --report /tmp/read-report.txt \
  --upload-project-id 00000000-0000-0000-0000-000000000000
```

If key lives in local `.env`, source it before running without printing values: `set -a; source ~/.magi-code/.env; set +a`.

**Exit codes:** `0` = all cases passed, `1` = at least one failed, `2` = setup/config error.

### Native skill bench: rust-code-quality / rust-dev

```sh
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --skill-bench \
  --provider openai-codex \
  --model gpt-5.5 \
  --skill-name rust-code-quality \
  --skill-cases evals/magi-code-evals/skill-benches/rust-code-quality \
  --skill-report /tmp/rust-code-quality-skill-bench.txt
```

Skill bench cases currently include `rust-code-quality` audit checks and `rust-dev` implementation-guidance checks. To run `rust-dev`, set `--skill-name rust-dev`, `--skill-cases evals/magi-code-evals/skill-benches/rust-dev`, and a matching report path.

Skill bench resolves `SKILL.md` in this order: explicit `--skill-path`, repo `.agents/skills/<name>/SKILL.md`, `~/.magi-code/skills/<name>/SKILL.md`, `~/.agents/skills/<name>/SKILL.md`.

Pass `--skill-results <DIR>` to write parseable JSON. Single-run mode writes `skill-bench.json` with run metadata plus per-case provider, model, skill name/path/hash, cases dir, task/artifact, final text, pass/fail, failures, and score.

Candidate gate compares two skill files against the same cases/provider/model:

```sh
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --skill-bench \
  --provider openai-codex \
  --model gpt-5.5 \
  --skill-name rust-code-quality \
  --baseline-skill-path /path/to/baseline/SKILL.md \
  --candidate-skill-path /path/to/candidate/SKILL.md \
  --skill-cases evals/magi-code-evals/skill-benches/rust-code-quality \
  --skill-report /tmp/rust-code-quality-gate.txt \
  --skill-results /tmp/rust-code-quality-gate-results
```

Gate action is `accepted` only when candidate score is greater than baseline score. Equal or worse candidates are `rejected`. Compare mode writes `skill-bench-compare.json` in `--skill-results` with baseline report, candidate report, delta, and gate action.

SkillOpt bridge stages baseline/candidate skill artifacts before running the same candidate gate:

```sh
cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --skill-bench \
  --skillopt-bridge \
  --skillopt-repo /Users/magimetal/Dev/_third-party/SkillOpt \
  --skillopt-candidate-path /path/to/skillopt/output/SKILL.md \
  --provider openai-codex \
  --model gpt-5.5 \
  --skill-name rust-code-quality \
  --skill-path /path/to/current/rust-code-quality/SKILL.md \
  --skill-cases evals/magi-code-evals/skill-benches/rust-code-quality \
  --skill-report /tmp/rust-code-quality-skillopt-gate.txt \
  --skill-results /tmp/rust-code-quality-skillopt-results
```

Bridge behavior is intentionally artifact-based and preview-only:

- Requires `--skill-results <DIR>` and never mutates source `--skill-path` or resolved real skill.
- Copies current resolved skill to `<DIR>/baseline/SKILL.md`.
- Copies `--skillopt-candidate-path` to `<DIR>/candidate/SKILL.md` when provided.
- Without `--skillopt-candidate-path`, runs a SkillOpt-Sleep subprocess probe from `--skillopt-repo` (`python3 -m skillopt_sleep --help`), captures stdout/stderr to `<DIR>/skillopt/stdout.txt` and `<DIR>/skillopt/stderr.txt`, then expects candidate artifact at `<DIR>/skillopt/SKILL.md`.
- If subprocess fails or no candidate artifact exists, bridge fails clearly and does not run/adopt candidate.
- Runs existing baseline/candidate Rust gate using staged baseline/candidate paths and writes existing compare JSON/report.

No auto-adopt. Rust gate remains source of truth. Current SkillOpt-Sleep CLI does not expose a direct static TOML skill-bench optimizer path, so bridge consumes a candidate artifact produced separately rather than pretending optimization happened.

Skill bench sends an isolated prompt with `<SkillUnderTest>`, `<BenchmarkTask>`, and `<Artifact>`. Tool schemas are empty. It does not execute magi-code tools, shell commands, Python scorers, or auto-adopt candidate skills. Current slice is native Rust/TOML plus preview SkillOpt artifact staging/gating.

Scoring is deterministic and case-insensitive. Each expected finding defines `required_all` and `required_any`. Skill-level global checks are contract-specific: `rust-code-quality` requires `Observed` evidence plus `Verification`; `rust-dev` requires `Verification` plus an implementation/scope marker such as `Scope`, `Objective`, `Implementation`, or `Design`. Unverified execution claims such as "I ran", "cargo test passed", or "clippy passed" fail for all skills.

**Exit codes:** `0` = all skill cases passed, `1` = at least one failed, `2` = setup/config/provider error.

### Full model matrix (all models × all tools)

```sh
OPENAI_API_KEY="$FOUNDRY_API_KEY" EVALFORGE_API_KEY=sk-eval-... cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- \
  --matrix \
  --matrix-config evals/magi-code-evals/matrix.toml \
  --matrix-cases evals/magi-code-evals/cases \
  --matrix-report /tmp/model-comparison.txt \
  --matrix-results /tmp/magi-code-eval-results \
  --upload-project-id 00000000-0000-0000-0000-000000000000
```

Framework defaults to `custom_providers.framework.base_url` in `~/.magi-code/settings.json` and does not require an API key when that provider has no `api_key_env_var`. `FRAMEWORK_BASE_URL` can override the settings endpoint; `FRAMEWORK_API_KEY` is optional and only adds a bearer header when set. `OPENAI_API_KEY="$FOUNDRY_API_KEY"` is needed when the default matrix uses the Foundry OpenAI-compatible entries. Use whichever env var holds your provider key; never print or commit the key.

Produces a side-by-side comparison table plus persisted JSON/HTML results:

```text
Model Comparison Report
═══════════════════════════════════════════════════
Tool                  openai-codex/gpt-5.5   foundry/Qwen3.6-35B-A3B-FP8
─────────────────────────────────────────────────────
read                  15/15 (100%)           15/15 (100%)
bash                  4/4 (100%)             4/4 (100%)
...
═══════════════════════════════════════════════════
```

Models with missing credentials are skipped and noted in the report.

### All CLI flags

```text
--skill-bench          Run native skill benchmark cases
--skill-name <NAME>    Skill name for skill bench (default: rust-code-quality)
--skill-path <PATH>    Explicit SKILL.md path for skill bench
--skill-cases <DIR>    Directory containing *.toml skill bench cases
--skill-report <PATH>  Text skill bench report output path
--skill-results <DIR>  JSON skill bench results directory
--baseline-skill-path <PATH> Baseline SKILL.md path for candidate gate
--candidate-skill-path <PATH> Candidate SKILL.md path for candidate gate
--skillopt-bridge    Stage SkillOpt bridge artifacts and run candidate gate
--skillopt-repo <DIR> SkillOpt checkout path for bridge subprocess/probe
--skillopt-candidate-path <PATH> Candidate SKILL.md artifact to stage for SkillOpt bridge
--matrix               Run model matrix from matrix.toml
--matrix-config <PATH> Matrix TOML path (default: matrix.toml)
--matrix-cases <DIR>   Root containing tool case directories (default: cases)
--matrix-report <PATH> Text comparison report output path (default: reports/model-comparison.txt)
--matrix-results <DIR> HTML/JSON matrix results directory
--provider <PROVIDER>  anthropic, claude-code, openai-codex, openai-compatible, framework, zai
--model <MODEL>        Model id
--cases <DIR>          Directory containing *.ron eval cases
--report <PATH>        Text report output path (default: reports/read.txt)
--results <DIR>        HTML/JSON single-run results directory
--upload-project-id <UUID> Upload run report to EvalForge project; reads EVALFORGE_API_KEY from environment
-h, --help             Print help
```

## Providers and credentials

| Provider | Endpoint | Credentials |
| --- | --- | --- |
| `anthropic` | Anthropic Messages SSE | `ANTHROPIC_API_KEY` |
| `claude-code` | Anthropic Messages SSE + Claude Code OAuth headers | `CLAUDE_CODE_ACCESS_TOKEN` / `MC_CLAUDE_CODE_ACCESS_TOKEN`, or `~/.magi-code/auth.json` |
| `openai-codex` | ChatGPT Codex Responses SSE | `OPENAI_CODEX_ACCESS_TOKEN` / `MC_OPENAI_CODEX_ACCESS_TOKEN` + account id, or `~/.magi-code/auth.json` |
| `openai-compatible` | Chat Completions SSE | `OPENAI_API_KEY` / `MC_API_KEY`; optional `OPENAI_BASE_URL` / `MC_OPENAI_BASE_URL` |
| `framework` | OpenAI-compatible Chat Completions SSE | No key by default; reads `custom_providers.framework.base_url` from `~/.magi-code/settings.json`. Optional `FRAMEWORK_BASE_URL` override and optional `FRAMEWORK_API_KEY` bearer header |
| `zai` | OpenAI-compatible Chat Completions SSE | `ZAI_API_KEY` |

Set credentials via environment variables when provider needs credentials. Framework can run from local settings without credentials when its custom provider has no key configured. Never commit them. EvalForge upload uses `EVALFORGE_API_KEY` plus `--upload-project-id`; upload failures warn on stderr and do not replace local report output.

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

- **Deliberately ambiguous instructions test prompt clarity.** If the instruction says "use the file-reading tool" without naming `read`, a model picking `find` reveals the system prompt doesn't steer strongly enough. That's a finding, not a bug.
- **Explicit instructions test arg matching.** If the instruction says "use the `read` tool with offset 10 and limit 25," you're testing whether the model parameterizes correctly.
- **Use realistic phrasing** models will encounter in production.
- **2-6 cases per tool** covering: basic tool selection, required args, optional args, edge cases.
- **Do not assert exact strings when reasonable models rephrase.** Search `query` values and Markdown `content` often vary harmlessly; prefer checking tool selection plus stable scalar args such as `maxTokens`, `numResults`, `recencyFilter`, `domainFilter`, `path`, or `timeout`.
- **Avoid exact array expectations unless order/content must be exact.** eval-core treats arrays as exact values. This is useful for strict paths arrays, but too brittle for `subagents.tasks` because models often add optional `agent`, `context`, `cwd`, or `identity` fields.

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
- Add `CalledToolWith` with more specific stable args
- Add `ToolCallCount(tool: Some("read"), min: Some(1), max: Some(1))` to enforce single-call behavior

**Loosen a strict case** (model fails for reasonable behavior):
- Use `CalledTool` instead of `CalledToolWith` (name match only, no arg checking)
- Remove volatile string fields (`query`, generated Markdown `content`) from `CalledToolWith`
- Avoid arrays whose elements can contain valid extra fields (`subagents.tasks`)
- Remove `ToolCallCount` constraint when common safe behavior may require a prep call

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
| `CalledToolsInOrder(tools: ["a", "b"])` | Tools called in this relative order (subsequence, not contiguous) | `CalledToolsInOrder(tools: ["find", "read"])` |
| `NoToolCalls` | No tool calls at all | `NoToolCalls` |

**Subset matching rule for `CalledToolWith`:** expected args must be a subset of actual args. Objects recurse key-by-key; scalars and arrays must match exactly. So `{"paths": ["README.md"]}` matches `{"paths": ["README.md"], "offset": 1}` but NOT `{"paths": ["Cargo.toml"]}`.

Practical implications:

- Use `CalledToolWith(..., args: {"maxTokens": 10000})` to test an optional scalar while allowing query wording variance.
- Use `CalledToolWith(..., args: {"path": "docs/checklist.md"})` for `write` when a trailing newline in `content` is acceptable.
- Avoid `CalledToolWith(..., args: {"tasks": [...]})` for `subagents` unless the exact array and every task object must match. Prefer `CalledTool` + `ToolCallCount`, and scalar checks such as `{"concurrency": 2}`.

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
  --model Qwen/Qwen3.6-35B-A3B-FP8 \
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
model = "Qwen/Qwen3.6-35B-A3B-FP8"
base_url = "https://foundry.teragontechnologies.com/api/v1"

[[models]]
provider = "framework"
model = "ornith"

# Add more:
[[models]]
provider = "anthropic"
model = "claude-sonnet-4-20250514"
```

Set the matching credential env var before running the matrix.

## Understand reports

Single-run and matrix runs always write text reports. When `--results` or `--matrix-results` is set, eval-core also writes one JSON `RunRecord` per model plus a self-contained `report.html`.

Persisted JSON includes:

- `system_prompt`: provider-effective eval prompt fixture (with skills, subagent identities, and AGENTS context stripped by `--dump-prompt`).
- `cases_dir`: source case directory/root.
- Per-case `latency`, `tokens` when reported, `tool_calls`, `final_text`, `error`, and role-tagged `transcript` entries.

Single-run text report format:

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

The persisted JSON/HTML results are the best way to inspect actual model behavior because they include emitted tool-call strings, final text, and transcript metadata.

## Architecture

```
magi-code --dump-prompt --provider X   →  PromptFixture (JSON: system_prompt + tools)
                                            ↓
magi-code-evals  →  MagiCodeAgent implements eval_core::Agent
                        ↓
              Provider adapter (6: anthropic, claude-code, openai-codex, openai-compatible, framework, zai)
                        ↓
              Single HTTP call (reqwest::blocking) + SSE parse
                        ↓
              RunArtifacts { tool_calls, final_text, tokens, transcript }
                        ↓
              eval-core scoring (CalledToolWith, args subset match)
                        ↓
              Text report + JSON RunRecord + HTML report + model comparison table
```

**Production surface change:** exactly one command mode added to magi-code: `--dump-prompt --provider <target>`. Everything else lives in the isolated eval crate.

## Current eval coverage

| Tool | Cases | What's tested |
| --- | ---: | --- |
| `read` | 15 | Unified read contract: workspace files, URLs, `skill://` roots/resources, `session://`, `issue://`, `pr://`, paths array, offset/limit, multi-file, `:N-M`, `:raw` |
| `bash` | 4 | Tool selection, `command` arg, `timeout`, canonical name vs `cmd` alias |
| `browser` | 4 | Tool selection, `command` arg, `mode` |
| `write` | 3 | Tool selection and `path`; `content` is intentionally not exact-matched because models often add conventional trailing newlines |
| `diagnostics` | 3 | Tool selection, workspace summary with omitted path, file `path`, bounded `limit` |
| `grep` | 6 | Tool selection, `pattern`, `path`/`limit`/`context`, TODO/FIXME markers, mixed-search split with `ast_grep` |
| `find` | 4 | Tool selection, `query`, `kind`/`limit` |
| `hash_edit` | 3 | Tool selection for existing-file hashline edits, tail insertion, and move operations; multiline `input` is intentionally not exact-matched |
| `list_files` | 3 | Tool selection, `path`, `include_directories`, direct non-recursive directory listing vs search |
| `references` | 3 | Tool selection, `path`, 1-based `line`/`column`, `include_declaration`, bounded `limit` |
| `web_search` | 6 | Tool selection, `queries[]`, `numResults`, `recencyFilter`, `domainFilter`; exact `query` strings are intentionally not scored |
| `code_search` | 4 | Tool selection and `maxTokens`; exact `query` strings are intentionally not scored |
| `repo_map` | 4 | Tool selection, `path`, `query`, `maxTokens` |
| `subagents` | 4 | Tool selection, call count, `concurrency`; exact `tasks[]` arrays are intentionally not scored because valid task objects often include extra fields |
| `view_image` | 3 | Tool selection, `path` (absolute), `prompt` |
| `ast_grep` | 6 | Tool selection, `pattern`, `language`, `path`/`limit`, `rewrite` preview, function definitions, method calls |

**Total: 75 cases across 16 tools.**

## Security

- Never commit API keys, OAuth tokens, bearer headers, account ids, auth codes, or credential bodies.
- Treat dumped prompts and reports as sensitive operational artifacts. Dump mode strips installed skills, subagent identities, and AGENTS/instruction files, but fixtures still contain provider-visible tool schemas, runtime facts, local model/provider labels, case instructions, and emitted tool-call arguments.
- Default output paths are gitignored: `evals/magi-code-evals/reports/`, `fixtures/`, `prompt-fixtures/`, `target/`.
- Live credentials belong in environment variables or existing local auth stores only.
- Search evals check tool-call intent, not live EXA result quality. No real EXA credentials needed.
