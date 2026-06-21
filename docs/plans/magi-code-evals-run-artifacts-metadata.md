# Plan: Pipe magi-code-evals Raw Artifacts, Metadata, and System Prompts into eval-core

## Objective
Populate eval-core `RunMeta` and `RunArtifacts` from the magi-code-evals harness so generated JSON/HTML reports include the actual system prompt once per run, `cases_dir`, and useful per-case OpenAI-style transcript entries instead of compact-only summaries.

## Scope
- Modify only `evals/magi-code-evals/src/**` implementation/test modules during implementation.
- Do not modify `/Users/magimetal/Dev/_third-party/eval-core`.
- Do not store system prompts in per-case transcripts; store them only through `RunMeta::new(..., system_prompt)`.
- Do not store full raw SSE bodies by default; normalize model output into compact OpenAI-style transcript messages and retain bounded summary metadata.
- No PRD/ADR/RFC needed: this is a narrow harness bugfix using existing eval-core API.

## Observed Evidence
- `evals/magi-code-evals/src/runner.rs::run_cases_with_agent()` creates `RunMeta::new(..., "system prompt omitted from magi-code-evals report")` and does not call `.cases_dir(...)`.
- `evals/magi-code-evals/src/matrix.rs::matrix_run_meta()` creates `RunMeta::new(..., "system prompt omitted from magi-code-evals matrix report")` and does not call `.cases_dir(...)`.
- `evals/magi-code-evals/src/agent.rs::MagiCodeAgent` owns `fixture: PromptFixture`, but exposes no accessor for provider-effective system prompt metadata.
- `evals/magi-code-evals/src/providers/claude_code.rs::ClaudeCodeProvider::request_body()` prepends `CLAUDE_CODE_SYSTEM_PREFIX` to the fixture prompt, so Claude Code metadata must include that prefix to match the actual request.
- Provider `run()` methods build `RunArtifacts.with_transcript(...)` with one summary object each, not role-tagged transcript messages.
- Parser tests live inside provider source files, so source-only test coverage can be added without touching `evals/magi-code-evals/tests/**`.

## Implementation Decisions
1. **System prompt source:** expose provider-effective prompt metadata from `MagiCodeAgent`, not only raw `fixture.system_prompt`. Claude Code prepends `CLAUDE_CODE_SYSTEM_PREFIX` in `ClaudeCodeProvider::request_body()`, so its reported `RunMeta.system_prompt` must include that prefix; other providers can return the fixture prompt unchanged. Use `Cow<'_, str>` or an owned `String` if simpler.
2. **Runner signature:** keep `run_cases_with_agent(config, cases, agent)` available for synthetic tests, and add a small internal helper that accepts `system_prompt: &str`; `run_eval()` passes `agent.effective_system_prompt()`.
3. **Matrix factory output:** change `run_matrix_with_agent_factory` to require factories returning `(A, String)` or a small local struct containing `agent` and `system_prompt`, so matrix can use the created agent's effective prompt without extending eval-core traits. Update tests accordingly.
4. **Transcript format:** each transcript entry must include an OpenAI-style `role`. Each case transcript should start with `{"role":"user","content": instruction}`, followed by `{"role":"assistant","content": ..., "tool_calls": [...]}` when final text or tool calls exist. Provider summary metadata should be embedded in an assistant role entry or assistant `metadata`, never emitted as a bare unknown-role object.
5. **Tool call arguments:** assistant `tool_calls[*].function.arguments` must be a compact JSON string produced from `ToolCall.args`, not a raw JSON object, so eval-core HTML renders arguments as text.
6. **Tool results:** current harness scores tool selection and does not execute tools, so do not invent `role:tool` entries. Add them only if a provider response already includes tool-result-like content later.

## Tasks

### 1. Expose the provider-effective system prompt from `MagiCodeAgent`
- **What:** Add a read-only accessor returning the exact system prompt sent to the selected provider.
- **Where:** `evals/magi-code-evals/src/agent.rs`, inside `impl MagiCodeAgent`; may also require exposing a Claude Code prompt-prefix helper from `evals/magi-code-evals/src/providers/claude_code.rs`.
- **Why:** Runner and matrix report metadata need the real run-level prompt, including Claude Code's provider-specific prefix.
- **Acceptance criteria:**
  - Add `pub fn effective_system_prompt(&self) -> Cow<'_, str>` or equivalent.
  - For `MagiCodeProvider::ClaudeCode(_)`, returned text equals `CLAUDE_CODE_SYSTEM_PREFIX + "\n\n" + fixture.system_prompt`, matching `ClaudeCodeProvider::request_body()`.
  - For Anthropic, OpenAI Codex, and OpenAI-compatible, returned text is the fixture system prompt unchanged.
  - If using `Cow`, import `std::borrow::Cow` in `agent.rs`; if using `String`, avoid unnecessary cloning outside metadata boundaries.
  - Add a source-module unit test proving the Claude Code effective prompt includes the prefix and non-Claude providers do not.
  - `Agent for MagiCodeAgent` behavior is unchanged.
- **Guardrails:**
  - Do not expose `PromptFixture` wholesale.
  - Do not print or log the prompt.
  - Keep `ClaudeCodeProvider::request_body()` and `effective_system_prompt()` sourced from one shared prefix constant/helper so they cannot drift.
- **Verification:**
  - `cargo test --manifest-path evals/magi-code-evals/Cargo.toml` after all tasks.

### 2. Populate runner `RunMeta` with system prompt and `cases_dir`
- **What:** Replace placeholder metadata with actual prompt and set cases directory.
- **Where:** `evals/magi-code-evals/src/runner.rs`:
  - `run_eval()` after `let agent = agent_for(config)?;`
  - `run_cases_with_agent()` / new helper near current `RunMeta::new(...)` block.
- **Why:** Single-provider reports currently lose run-level prompt and case source path.
- **Acceptance criteria:**
  - `run_eval()` passes `agent.effective_system_prompt().as_ref()` into metadata construction.
  - `RunMeta::new(config.temperature, label.clone(), system_prompt)` is used for both persisted and non-persisted runs.
  - In the persisted branch only, call `.persist_to(results_dir, label).cases_dir(config.cases_dir.to_string_lossy().into_owned())`; call order matters because eval-core attaches `cases_dir` to persistence metadata.
  - Synthetic tests keep using a deterministic synthetic prompt, e.g. `"synthetic system prompt"`.
  - Add/update a unit test in `runner.rs` that reads the persisted JSON report and asserts:
    - no placeholder prompt text appears;
    - top-level/nested eval-core `system_prompt` fields available in the JSON equal `"synthetic system prompt"` or equivalent;
    - `cases_dir` is non-empty and equals `config.cases_dir.to_string_lossy()` in eval-core's serialized output.
- **Guardrails:**
  - Do not change eval-core APIs.
  - Do not put the system prompt into `RunArtifacts.transcript`.
- **Verification:**
  - `cargo test --manifest-path evals/magi-code-evals/Cargo.toml runner_persists_results_when_configured`
  - Full crate test command in Task 7.

### 3. Populate matrix `RunMeta` with each model's system prompt and `cases_root`
- **What:** Carry prompt metadata through the matrix agent factory and set matrix cases directory.
- **Where:** `evals/magi-code-evals/src/matrix.rs`:
  - factory closure in `run_matrix()`;
  - `run_matrix_with_agent_factory` generic bounds and call sites;
  - `matrix_run_meta(...)` signature/body.
- **Why:** Matrix reports create one persisted eval-core report per successful model, each needing the matching provider prompt and cases root.
- **Acceptance criteria:**
  - Real factory path constructs `MagiCodeAgent`, clones `agent.effective_system_prompt().into_owned()`, and returns agent plus prompt metadata.
  - Synthetic matrix tests return a synthetic prompt with their `SyntheticMatrixAgent`.
  - `matrix_run_meta(config, &label, &system_prompt)` calls `RunMeta::new(config.temperature, label.to_owned(), system_prompt)`.
  - In the persisted branch only, it calls `.persist_to(results_dir, label.to_owned()).cases_dir(config.cases_root.to_string_lossy().into_owned())`; call order matters because eval-core attaches `cases_dir` to persistence metadata.
  - Existing skipped-model behavior still works without requiring a prompt.
  - Add/update matrix persisted-results test to inspect at least one JSON file for non-placeholder `system_prompt` and non-empty `cases_dir`.
- **Guardrails:**
  - Do not require loading an agent/prompt for skipped models after factory error.
  - Do not collapse per-provider prompts into one matrix-wide prompt; provider fixtures can differ.
- **Verification:**
  - `cargo test --manifest-path evals/magi-code-evals/Cargo.toml combined_matrix_results_dir_writes_one_json_per_successful_model`

### 4. Add shared transcript construction helpers
- **What:** Add small helpers to build role-tagged transcript entries from instruction, final text, tool calls, provider summary, and optional token breakdown.
- **Where:** Prefer `evals/magi-code-evals/src/providers/mod.rs` or new `evals/magi-code-evals/src/providers/transcript.rs` plus `pub(crate) mod transcript;`.
- **Why:** Four providers need consistent eval-core HTML-friendly transcript shape without duplicating JSON construction rules.
- **Acceptance criteria:**
  - Helper returns `Vec<serde_json::Value>` with only role-tagged entries:
    1. `{"role":"user","content": instruction}`.
    2. assistant entry when final text or tool calls exist.
    3. optional assistant summary entry such as `{"role":"assistant","content":"magi-code-evals summary","metadata":{...}}`, or summary metadata embedded in the main assistant entry.
  - Assistant `tool_calls` are OpenAI-style enough for eval-core HTML: include stable id if known or deterministic synthetic id (`call_0`), `type: "function"`, `function: {"name": ..., "arguments": "<compact JSON string>"}`.
  - No `role:"system"` entry is emitted.
  - No bare object lacking `role` is emitted.
  - Token split fields may be included only in assistant `metadata` if parser exposes them later; keep split optional.
- **Guardrails:**
  - Do not store full SSE `response_text` in transcripts.
  - Do not include auth headers, API keys, account ids, bearer tokens, request bodies with system prompt, or credential files.
- **Verification:**
  - Add focused unit tests for helper output shape if using a new helper module.

### 5. Enrich provider transcripts without changing parsing behavior
- **What:** Replace one-entry summary-only transcripts with the shared role-tagged transcript plus summary metadata.
- **Where:**
  - `evals/magi-code-evals/src/providers/anthropic.rs::AnthropicProvider::run`
  - `evals/magi-code-evals/src/providers/claude_code.rs::ClaudeCodeProvider::run`
  - `evals/magi-code-evals/src/providers/openai_codex.rs::OpenAiCodexProvider::run`
  - `evals/magi-code-evals/src/providers/openai_compatible.rs::OpenAiCompatibleProvider::run`
- **Why:** eval-core report rendering expects OpenAI-style role-tagged transcript messages.
- **Acceptance criteria:**
  - Each provider transcript includes the user instruction and assistant final text/tool calls when present.
  - Existing summary metadata is retained as assistant-role metadata or a role-tagged assistant summary entry, never as an unknown-role bare object.
  - Existing `tool_calls`, `final_text`, and `tokens` artifact fields remain unchanged.
  - Anthropic and Claude Code use their parsed artifacts; OpenAI Codex and OpenAI-compatible use their parsed artifacts.
  - Add/update parser/provider unit tests to assert transcript shape for at least one provider path without live network. If direct `run()` network mocking is impractical, test the shared helper plus parser-produced artifacts.
  - Tests assert every transcript item has `role`, no transcript item has `role:"system"`, assistant tool-call `function.arguments` is a string, and transcript JSON does not contain the synthetic system prompt or raw SSE body.
- **Guardrails:**
  - Do not add large raw SSE bodies to JSON output.
  - Do not duplicate the 27k+ system prompt in every case transcript.
  - Do not execute tools or fabricate tool results.
- **Verification:**
  - Provider parser tests still pass.
  - Helper transcript tests pass.

### 6. Optional token breakdown metadata
- **What:** Decide during implementation whether to store input/output token split in summary metadata.
- **Where:** Parser structs in:
  - `anthropic.rs::ParsedAnthropicStream`
  - `openai_codex.rs::ParsedCodexStream`
  - `openai_compatible.rs::ParsedChatStream` if split is available from response usage.
- **Why:** eval-core has only `tokens: Option<u32>`, but transcript summary can carry extra diagnostics.
- **Acceptance criteria:**
  - If implemented, preserve current `tokens` total behavior and add optional `token_breakdown` only inside summary metadata.
  - If skipped, leave a short code comment or test expectation unnecessary; do not block the main fix.
- **Guardrails:**
  - Do not expand public API just for token split.
  - Do not parse provider-specific usage in a way that risks breaking existing total-token extraction.
- **Verification:**
  - Existing token parser assertions remain unchanged.

### 7. End-to-end verification and source-scope check
- **What:** Run focused and full verification, then inspect changed paths.
- **Where:** Repository root `/Users/magimetal/Dev/magi-code`.
- **Acceptance criteria:**
  - `cargo test --manifest-path evals/magi-code-evals/Cargo.toml` passes.
  - `git status --short` shows implementation changes only under `evals/magi-code-evals/src/**` plus this plan file if still present in the planning branch.
  - If credentials allow, run one quick live single-provider eval and inspect persisted JSON/HTML for:
    - real `system_prompt`, not placeholder;
    - non-empty `cases_dir`;
    - transcript entries with `role: user` and `role: assistant`.
- **Guardrails:**
  - Do not require live credentials for default verification.
  - Do not print secrets/API keys. If live run errors due to missing credentials, record as skipped, not failed.
- **Verification commands:**
  - `cargo test --manifest-path evals/magi-code-evals/Cargo.toml`
  - `git status --short`
  - Optional live smoke, credential-dependent: `cargo run --manifest-path evals/magi-code-evals/Cargo.toml -- --provider <provider> --model <model> --cases evals/magi-code-evals/cases/read --report /tmp/magi-code-evals-report.txt`

## Key Assumptions
- **Observed:** eval-core already provides `RunMeta::new(..., system_prompt)`, `.cases_dir(...)`, and `RunArtifacts::with_transcript(...)`.
- **Observed:** provider-effective system prompt is present in `MagiCodeAgent.fixture.system_prompt`, except Claude Code prepends `CLAUDE_CODE_SYSTEM_PREFIX` in its request body and metadata must mirror that effective prompt.
- **Inferred:** normalizing to role-tagged messages gives the desired raw-run visibility without bloating every case with full raw SSE data.
- **Inferred:** matrix reports should use `cases_root`; single-provider reports should use `cases_dir`.

## Risks / Unknowns
- **Unknown:** exact serialized shape of eval-core `cases_dir`; tests should read JSON and compare against the path string supplied through `to_string_lossy()` rather than assuming field order.
- **Unknown:** eval-core HTML handling for assistant metadata; keep all transcript entries role-tagged so the renderer never falls back to `unknown`.
- **Risk:** changing `run_matrix_with_agent_factory` generic return type touches several tests; keep the local wrapper minimal.
