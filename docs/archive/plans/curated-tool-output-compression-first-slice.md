# Curated Tool Output Compression First Slice Plan

> **Historical plan — feature removed.** Production curated compression and its setting have been removed. The plan below is preserved as history, not current guidance. The separate [offline tool-output measurement prototype](../features/tool-output-measurement.md) still ships.

## Objective

Add deterministic, opt-in, magi-code-native curated compression at provider-visible tool-result boundary for first high-value `bash` commands: `git status`, `git diff`, `cargo check`, and `cargo test`. Keep raw tool output local/session-visible where current storage already does so. No RTK dependency. No shell proxy.

## Evidence Snapshot

- **Observed:** `src/agent/tool_lifecycle.rs::execute_tool_call` records raw `ToolResult` to session before creating `ProviderToolResult { output: result.content.clone() }`.
- **Observed:** `src/agent/tool_lifecycle.rs::run_tool_lifecycle` appends `ProviderToolResult` to `AgentTurnState`; this is provider-visible continuation boundary.
- **Observed:** `src/tools/bash.rs::ToolRuntime::bash` stores raw `stdout`, `stderr`, truncation flags, timeout, exit code, and byte limits in metadata while `content` is `stdout:\n...\nstderr:\n...`.
- **Observed:** `src/tools/mod.rs::ToolSettings` already deserializes from `settings.json` under `Settings.tools` and feeds `ToolRuntime::new_with_settings` from `src/agent/runner.rs`.
- **Observed:** `ToolRuntime` is cloned into subagents, so compression settings must clone through `clone_for_cwd_with_subagent_depth`.
- **Inferred:** Smallest safe insertion point is after raw tool execution/session recording and before `ProviderToolResult` creation.

## Scope

In:
- `bash` tool results only.
- Exact/normalized command recognition for `git status`, `git diff`, `cargo check`, `cargo test`.
- Provider-visible metadata header when compression applies.
- Raw local `ToolResult.content` unchanged for session persistence and local display.
- Settings opt-in, default disabled.

Out:
- RTK dependency.
- Shell proxy or command re-execution.
- Slash commands unless implementation finds an existing low-risk settings path; do not block first slice on UX.
- Compression for read/ffgrep/subagents/web tools.
- LLM summarization, token counting, semantic diff parsing, or broad architecture.

## Rule Behavior Target

### Shared provider-visible envelope

When compression applies, provider output must be deterministic text:

```text
[tool_output_compression]
tool: bash
rule: <rule_id>
command: <original command>
success: <true|false>
exit_code: <code|null>
raw_stdout_bytes: <n>
raw_stderr_bytes: <n>
stdout_truncated: <true|false>
stderr_truncated: <true|false>
compression: curated

<rule-specific summary>
```

Rules:
- Compress only when `tools.output_compression.enabled == true` and `ToolCapability::Bash` command matches curated command.
- Use `ToolResult.metadata` stdout/stderr fields; fall back to `result.content` only if metadata strings missing.
- Preserve raw output for session/local display by not mutating `ToolResult`.
- If compressor returns `None`, provider output remains `result.content`.
- Keep failed `cargo` output useful: include first diagnostic/test failure blocks, not only counts.

### Command recognition

Add a small command classifier using whitespace tokenization, no shell expansion evaluation:
- `git status`, `git status --short`, `git status --porcelain`, `git status --porcelain=v1`, optional `-sb`/`--branch`.
- `git diff` plus common flags/paths; reject commands containing shell operators (`|`, `&&`, `;`, redirects, `$()`, backticks) to avoid misclassifying compound shell commands.
- `cargo check` and `cargo test` with flags allowed; same shell-operator rejection.

### Curated summaries

- `bash.git_status`: include branch/ahead-behind line when present, changed file count, untracked count, first capped status/file lines.
- `bash.git_diff`: include files touched from `diff --git` lines, hunk count from `@@`, insert/delete line counts from leading `+`/`-` excluding diff headers, first capped file list. If command already produced `--stat`, preserve capped stat lines.
- `bash.cargo_check`: include exit code, final cargo status line, warning/error counts, compiler error codes, first capped diagnostic blocks from stderr/stdout.
- `bash.cargo_test`: include exit code, `test result:` lines, failing test names/sections when present, warning/error counts, first capped panic/failure blocks.

Use constants in compressor module for caps; do not expose every cap in settings in first slice.

## Implementation Tasks

### 1. Add opt-in settings model

- **What:** Extend `src/tools/mod.rs::ToolSettings` with `output_compression: ToolOutputCompressionSettings`.
- **Where:** `src/tools/mod.rs`.
- **Why:** Gives deterministic opt-in via existing `settings.json` path without new CLI surface.
- **Acceptance criteria:**
  - Defaults serialize as omitted and preserve current behavior.
  - Deserializes `{ "tools": { "output_compression": { "enabled": true } } }`.
  - `ToolRuntime::new_with_settings` stores setting and clone path preserves it.
- **Guardrails:**
  - Default must be disabled.
  - Do not add dependency.
  - Do not add broad rule lists or per-rule knobs now.
- **Verification:**
  - Extend existing `tool_settings_absolute_paths_default_omitted_and_false_values` or add focused unit test in `src/tools/mod.rs`.

Recommended shape:

```rust
#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolOutputCompressionSettings {
    #[serde(default)]
    pub enabled: bool,
}
```

### 2. Expose compression setting from `ToolRuntime`

- **What:** Store `output_compression` in `ToolRuntime`, include it in `Debug`, `new_with_settings`, and `clone_for_cwd_with_subagent_depth`; add crate-private getter.
- **Where:** `src/tools/mod.rs::ToolRuntime`.
- **Why:** Agent lifecycle can decide provider-visible output without mutating tool execution result.
- **Acceptance criteria:**
  - Main agent and subagent runtimes see same compression setting.
  - Getter returns disabled default for tests/runtime using `ToolRuntime::new`.
- **Guardrails:**
  - Do not make public crate API wider.
  - Do not couple tool dispatch itself to provider payload formatting.
- **Verification:**
  - Unit test asserting clone preserves enabled setting.

### 3. Add provider-boundary compressor module

- **What:** Add `src/agent/tool_output_compression.rs` with pure functions:
  - `provider_visible_tool_output(call: &ToolCall, result: &ToolResult, settings: &ToolOutputCompressionSettings) -> String`
  - internal `classify_bash_command`, `compress_git_status`, `compress_git_diff`, `compress_cargo_check`, `compress_cargo_test`.
- **Where:** `src/agent/mod.rs` module list plus new file.
- **Why:** Keeps behavior exactly at provider-visible boundary, with raw output retained locally.
- **Acceptance criteria:**
  - Disabled setting returns exact `result.content`.
  - Non-bash or unrecognized bash commands return exact `result.content`.
  - Recognized commands return envelope plus curated summary.
  - Output is stable across runs for same input.
- **Guardrails:**
  - No command execution.
  - No shell parsing beyond conservative token/operator rejection.
  - No external crates.
  - No secrets in tests.
- **Verification:**
  - Inline unit tests for disabled passthrough, unrecognized passthrough, each curated rule, shell-operator rejection.

### 4. Apply compressor before `ProviderToolResult` creation

- **What:** In `src/agent/tool_lifecycle.rs::execute_tool_call`, replace direct `output: result.content.clone()` with compressed provider output when `tools` runtime exists and setting enabled.
- **Where:** Two `ProviderToolResult` creation points in `execute_tool_call`: normal dispatch and before-hook block dispatch if needed.
- **Why:** Only provider continuation changes; session persistence and local display stay raw.
- **Acceptance criteria:**
  - Raw `session_persistence.try_record(SessionEventKind::ToolResult, ...)` still records original `ToolResult`.
  - `run.output.tool_results` and `OutputEvent::ToolResult` still receive raw `ToolResult`.
  - Provider request contains compressed output only for enabled curated matches.
- **Guardrails:**
  - Do not compress before/after hook payloads or diagnostics.
  - Do not alter hook policy behavior.
  - Do not alter `ToolResult.success`.
- **Verification:**
  - Add/adjust `src/agent/tool_lifecycle.rs` tests with fake `bash` result if easiest, or test compressor module plus provider request construction.

### 5. Prove provider request shape

- **What:** Add focused tests proving compressed output reaches OpenAI responses/chat body through existing `ProviderToolResult.output` path.
- **Where:** `src/providers/openai.rs` tests or `src/providers/request.rs` tests.
- **Why:** Confirms provider-visible boundary change, not just formatter logic.
- **Acceptance criteria:**
  - `function_call_output.output` contains `[tool_output_compression]` for compressed result.
  - Chat tool message content contains same compressed output.
  - Raw output fixture string absent from provider body when compression applied.
- **Guardrails:**
  - Do not change provider serialization functions except tests unless needed.
  - Keep duplicate tool-call/output suppression behavior unchanged.
- **Verification:**
  - Targeted provider unit tests.

### 6. Update docs/example settings minimally

- **What:** Document opt-in setting and first curated commands.
- **Where:** `README.md`, `config/example.settings.json` if existing tools settings examples are present.
- **Why:** User-visible settings behavior must be discoverable.
- **Acceptance criteria:**
  - README states default disabled and raw local output remains available where magi-code stores/displays tool results.
  - README names supported first-slice commands.
  - Example JSON remains valid and secret-free.
- **Guardrails:**
  - Do not document slash commands unless implemented.
  - Do not promise token ratios or compression for arbitrary shell commands.
- **Verification:**
  - `python3 -m json.tool config/example.settings.json >/dev/null` if edited.

## Test Targets

- `src/tools/mod.rs`:
  - settings deserialize/default omitted.
  - runtime clone preserves output compression enabled.
- `src/agent/tool_output_compression.rs`:
  - disabled passthrough.
  - non-bash passthrough.
  - `git status --short` summary counts.
  - `git diff` file/hunk/insert/delete summary.
  - `cargo check` diagnostic summary.
  - `cargo test` failure/test-result summary.
  - compound shell command rejected/passthrough.
- `src/agent/tool_lifecycle.rs` or provider tests:
  - raw session/local `ToolResult` unchanged while `ProviderToolResult.output` compressed.
- `src/providers/openai.rs`:
  - responses/chat bodies use `ProviderToolResult.output` unchanged from compressor.

## Final Verification Commands

Run after implementation:

```sh
cargo fmt --check
cargo check
cargo test tool_output_compression
cargo test tool_settings
cargo test openai
cargo test
```

## Risks / Unknowns

- **Risk:** Conservative command classifier may skip valid commands with paths/flags. Acceptable first slice; passthrough preserves correctness.
- **Risk:** Cargo diagnostic parsing can hide needed context if caps too small. Mitigate by including first diagnostic/failure blocks and raw byte metadata in provider-visible output.
- **Risk:** Shell command strings can contain aliases/functions. Do not infer execution semantics; only classify simple command text.
- **Unknown:** Exact README section for tools settings may require local doc placement during implementation.

## Ready For Implementation

YES
