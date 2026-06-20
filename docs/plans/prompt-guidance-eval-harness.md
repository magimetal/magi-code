# Prompt-Guidance Eval Harness Implementation Plan

## Objective

Build a prompt-guidance eval harness that tests whether models emit the expected magi-code tool call when given the current runtime system prompt plus provider-specific tool schemas in a single-turn call. Use `eval-core` as scoring/reporting kernel, keep eval code in a separate crate, and add only one magi-code runtime surface: `magi-code --dump-prompt --provider X`.

## Evidence Snapshot

- **Observed:** Root `Cargo.toml` is a single package with one library (`magi_code`) and one binary (`magi-code`); eval harness must not add another production binary target.
- **Observed:** PRD-0065 exists at `docs/prd/0063-prompt-guidance-eval-harness.md` and is Draft.
- **Observed:** ADR-0043 exists at `docs/adr/0043-prompt-guidance-eval-harness-architecture.md` and is Accepted.
- **Observed from verified research:** Prompt assembly lives around `src/agent/prompt.rs:88-114` and `src/agent/prompt.rs:143-203`; TUI `/system-prompt` extraction reference lives at `src/tui/controller/app.rs:812-839`.
- **Observed from verified research:** Tool definitions come from `src/tools/capability.rs:281-295` via `mvp_tool_definitions_json`, currently test-gated through `src/tools/mod.rs:17-23`.
- **Observed from verified research:** eval-core provides sync `Agent`, `RunArtifacts`, `ToolCall`, RON case loading, `BuiltinScorer`, `RunMeta`, suite running, and HTML report generation.
- **Inferred:** Best crate path is `evals/magi-code-evals/`, compiled with `--manifest-path`, so production root remains one package/binary/library and eval-only dependencies stay out of production runtime.
- **Observed from plan review:** Live POC commands need a minimal eval runner before Phase 8; Phase 4 creates the runner, Phase 8 expands it into matrix execution.
- **Observed from plan audit:** Dumped prompts and reports are sensitive because runtime prompt assembly can include local paths, AGENTS content, and configured instruction files even without credential values.

## Scope Boundaries

### In Scope

- Add `--dump-prompt --provider <schema-target>` to `magi-code`.
- Return JSON to stdout: `{ "system_prompt": String, "tools": Value }`.
- Assemble prompt at runtime, including cwd/`MC_HOME`/AGENTS/skills/OS/terminal env effects.
- Convert tool schemas for Anthropic and OpenAI-family provider formats.
- `evals/magi-code-evals/reports/` and generated prompt fixtures should be gitignored because dumps/reports can contain local prompt context.
- Implement `PromptFixtureLoader`, `MagiCodeAgent`, provider adapters, RON cases, model matrix runner, mock EXA server, and docs.
- POC coverage first: `read`, `bash`, `web_search`; remaining tools after POC.

### Out of Scope

- Running local magi-code tools inside evals.
- Importing crate-private `magi-code` internals from eval harness.
- Pulling eval-core or eval-only dependencies into production `magi-code` crate.
- Storing API keys, OAuth tokens, account IDs, auth codes, bearer headers, or credential bodies in source, docs, fixtures, reports, snapshots, or transcripts.
- Widening cwd/root access, shell execution, subagent limits, provider auth, EXA production behavior, or tool safety.
- Live EXA calls in default verification.

## Phase 1 — Add `magi-code --dump-prompt` POC Extraction

### What

Add a CLI dump mode that prints provider-ready prompt fixtures as JSON and exits before session creation, provider calls, tool execution, or TUI startup.

### Where

- `src/cli/mod.rs:69-120` — add `dump_prompt: bool` and provider/schema-target parsing path. Accepted schema targets: `anthropic`, `openai`, `openai-compatible`, `openai-codex`, and `claude-code` unless implementation proves a narrower canonical set; aliases must be documented and tested.
- New focused module if useful: `src/cli/dump_prompt.rs` — JSON output type and dump execution.
- `src/agent/prompt.rs:88-114`, `src/agent/prompt.rs:143-203` — expose crate-private prompt assembly helper used by both normal runtime and dump mode.
- `src/agent/mod.rs:147-156`, `src/agent/mod.rs:395-405`, `src/agent/mod.rs:427-429` — reference current system prompt holder behavior, but avoid duplicating session/provider loop.
- `src/tui/controller/app.rs:812-839` — reference `/system-prompt` extraction behavior.
- `src/tools/capability.rs:281-295` — make `mvp_tool_definitions_json` or an equivalent provider-neutral helper crate-private instead of `#[cfg(test)]` only.
- Provider schema transform seams:
  - `src/providers/anthropic.rs:314-329`, `src/providers/anthropic.rs:428-553`
  - `src/providers/claude_code/body.rs:7-16`, `src/providers/claude_code/headers.rs:10-35`
  - `src/providers/openai/bodies.rs:263-289`
  - `src/providers/openai/compatible.rs:188-206`

### Why

Eval fixtures must match actual runtime prompt and tool schemas. Static fixture text would drift; direct internal linking violates crate-private boundaries.

### Acceptance Criteria

- `cargo run --bin magi-code -- --dump-prompt --provider anthropic` prints parseable JSON with exactly `system_prompt` and `tools` top-level fields.
- `cargo run --bin magi-code -- --dump-prompt --provider openai` prints OpenAI-wrapped tool schemas shaped like `{ "type": "function", "function": { ... } }`.
- Anthropic dump maps each tool to `{ "name", "description", "input_schema" }`.
- OpenAI-compatible and OpenAI Codex dump targets use the same tool schema shape used by their runtime request builders.
- Prompt content comes from runtime assembly; no copied `prompts/*.md` content or hardcoded tool schemas in dump code.
- Dump mode writes JSON only to stdout; diagnostics and errors go to stderr.
- Dump mode does not create sessions, call providers, execute tools, mutate settings/auth/session files, or start TUI.
- Prompt/schema parity tests compare dump output to mocked outbound provider request tools/system prompt for at least Anthropic and one OpenAI-family provider.

### Guardrails

- Do not add public exports in `src/lib.rs`.
- Do not expose `agent`, `providers`, or `tools` modules publicly.
- Dump output is sensitive even when secret-free; do not commit it, snapshot it with local AGENTS content, or print it into long-lived reports without redaction.
- Do not alter provider request semantics except extracting/reusing schema transforms.
- Do not change tool safety, cwd/root handling, or subagent limits.

### Verification

```bash
cargo fmt --check
cargo test dump_prompt
cargo test dump_prompt_provider_payload_parity
cargo test tools::capability
cargo run --bin magi-code -- --dump-prompt --provider anthropic > /tmp/magi-code-anthropic-prompt.json
python3 -m json.tool /tmp/magi-code-anthropic-prompt.json >/dev/null
cargo run --bin magi-code -- --dump-prompt --provider openai > /tmp/magi-code-openai-prompt.json
python3 -m json.tool /tmp/magi-code-openai-prompt.json >/dev/null
```

### Phase Gate

Proceed only when both required dump commands emit valid JSON and focused tests prove provider-specific tool schemas are transformed from the runtime tool definition source and match the provider request-building path.

## Phase 2 — Scaffold `magi-code-evals` Crate + `PromptFixtureLoader`

### What

Create a separate eval crate that depends on `eval-core`, loads prompt fixtures through the `magi-code` binary subprocess, and compiles without touching production dependencies.

### Where

- `evals/magi-code-evals/Cargo.toml` — independent crate, not a root production binary target; support `EVAL_CORE_PATH` or documented local path override instead of hardcoding one machine path when possible.
- `evals/magi-code-evals/src/lib.rs` — module exports for harness internals.
- `evals/magi-code-evals/src/fixture.rs` — `PromptFixture`, `PromptFixtureLoader`, subprocess execution, per-provider cache.
- `evals/magi-code-evals/src/error.rs` — harness error type mapping subprocess/JSON/provider/eval-core errors.
- `evals/magi-code-evals/tests/fixture_loader.rs` — credential-free fixture loader tests.
- `.gitignore` — ignore `evals/magi-code-evals/reports/`, generated prompt fixture dumps, and local matrix configs that may contain private model/provider labels.

### Why

Separate crate keeps eval-core and provider-matrix code out of production magi-code while preserving a stable subprocess boundary for runtime prompt/schema extraction.

### Acceptance Criteria

- `evals/magi-code-evals` compiles using Rust 1.88+.
- `Cargo.toml` uses a portable local dependency strategy for `eval-core`: prefer a vendored path under `evals/vendor/eval-core` or a documented `EVAL_CORE_PATH` setup script that generates local-only Cargo config ignored by git. The verified source location `/Users/magimetal/Dev/_third-party/eval-core` is a bootstrap input, not a committed manifest path.
- `PromptFixtureLoader` runs either:
  - `MAGI_CODE_BIN --dump-prompt --provider X`, when `MAGI_CODE_BIN` is set; or
  - `cargo run --manifest-path ../../Cargo.toml --bin magi-code -- --dump-prompt --provider X`, when running from `evals/magi-code-evals`.
- Loader parses JSON into `PromptFixture { system_prompt: String, tool_schemas: serde_json::Value }`.
- Loader caches one fixture per provider/schema target per run.
- Loader includes stderr in bounded errors, never stdout partial JSON on parse failure as a success.
- Loader resolves repo root from `CARGO_MANIFEST_DIR`, `MAGI_CODE_REPO`, or explicit binary path before falling back to relative `../../Cargo.toml`; tests cover non-repo cwd invocation.

### Guardrails

- Do not add `eval-core` to root `Cargo.toml`.
- Do not commit a machine-specific absolute `eval-core` path; vendored source or ignored local Cargo config must keep manifests portable.
- Do not make `evals/magi-code-evals` a second `[[bin]]` in root `Cargo.toml`.
- Do not import `magi_code::agent`, `magi_code::tools`, or `magi_code::providers`.
- Do not add a `magi-code` path dependency from eval crate back to root crate; subprocess boundary is mandatory.
- Do not write prompt fixture snapshots containing local secrets.

### Verification

```bash
cargo check --manifest-path evals/magi-code-evals/Cargo.toml
cargo test --manifest-path evals/magi-code-evals/Cargo.toml fixture_loader
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
! rg -n "/Users/.*/eval-core|/Users/magimetal/Dev/_third-party/eval-core" evals/magi-code-evals Cargo.toml
rg -n "magi_code::(agent|tools|providers)|path *=.*magi-code" evals/magi-code-evals Cargo.toml && false || true
```

### Phase Gate

Proceed only when eval crate builds independently, fixture loader tests prove subprocess JSON parsing/caching behavior, generated sensitive outputs are ignored, manifests are portable with no committed machine-specific eval-core path, and grep proves the eval crate does not link to private magi-code internals.

## Phase 3 — Implement `MagiCodeAgent` + Anthropic Adapter

### What

Implement eval-core `Agent` for a single provider path first: Anthropic Messages API. One eval case equals one provider request; parse final tool calls into eval-core artifacts.

### Where

- `evals/magi-code-evals/src/agent.rs` — `MagiCodeAgent` implementing `eval_core::Agent`.
- `evals/magi-code-evals/src/providers/mod.rs` — provider adapter trait and provider enum.
- `evals/magi-code-evals/src/providers/anthropic.rs` — blocking Anthropic request/response/SSE parsing.
- `evals/magi-code-evals/src/sse.rs` — small shared SSE frame collector if needed.
- `evals/magi-code-evals/src/http.rs` — blocking `reqwest` client helpers, redaction, bounded error bodies.
- Tests under `evals/magi-code-evals/tests/anthropic_adapter.rs`.

### Why

Anthropic is the simplest adapter because Claude Code uses the same Messages shape later. Proving one adapter validates the harness contract before adding provider matrix breadth.

### Acceptance Criteria

- `MagiCodeAgent::run(&self, instruction)` builds one request from cached `PromptFixture.system_prompt`, `PromptFixture.tool_schemas`, and case instruction; it has no reference to production tool dispatch types.
- Anthropic adapter sends `POST https://api.anthropic.com/v1/messages` with `x-api-key` from `ANTHROPIC_API_KEY`, `anthropic-version`, `content-type`, and `accept: text/event-stream`.
- Request body uses top-level `system`, one user message containing the eval instruction, `stream: true`, selected model, `max_tokens`, and dumped Anthropic `tools`.
- SSE parser collects text deltas into `RunArtifacts.final_text`.
- SSE parser collects `tool_use` content blocks into `RunArtifacts.tool_calls` as `eval_core::ToolCall { name, args }`.
- Token usage maps into `RunArtifacts.tokens` when provider usage is present.
- Transcript records sanitized request/response summaries sufficient for debug without credentials.
- Tests include a trap/fake tool dispatcher proof that emitted calls for `bash`, `write`, `edit`, `browser`, and `parallel_subagents` are recorded only and never executed.

### Guardrails

- Do not execute magi-code tools or dispatch local tool runtime.
- Do not require `ANTHROPIC_API_KEY` for default tests.
- Do not log full headers, API keys, bearer values, account IDs, OAuth bodies, or raw unbounded SSE frames.
- Do not make retries or multi-turn continuation part of `Agent::run`; this harness is single-turn.

### Verification

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml anthropic_adapter
cargo test --manifest-path evals/magi-code-evals/Cargo.toml magi_code_agent
cargo test --manifest-path evals/magi-code-evals/Cargo.toml no_local_tool_execution
ANTHROPIC_API_KEY=<ANTHROPIC_API_KEY> cargo test --manifest-path evals/magi-code-evals/Cargo.toml -- --ignored live_anthropic_single_turn_tool_call
```

### Phase Gate

Proceed only when mocked Anthropic adapter returns at least one parsed `ToolCall` through `RunArtifacts`, no-local-tool-execution tests pass, and ignored live smoke can be run manually without changing default tests.

## Phase 4 — POC RON Cases for `read` Tool + Real Model Scoring

### What

Create first RON case directory for `read`, run through eval-core scoring, and verify `CalledToolWith` subset-arg matching against one real model.

### Where

- `evals/magi-code-evals/cases/read/*.ron` — POC read cases.
- `evals/magi-code-evals/src/cases.rs` — case directory loading wrapper around `eval_core::load_cases(Path)`.
- `evals/magi-code-evals/src/bin/magi-code-evals.rs` — minimal single-provider/single-model runner for live POC reports; Phase 8 expands this binary into the full model matrix runner.
- `evals/magi-code-evals/tests/read_cases.rs` — parse and deterministic scoring tests.

### Why

`read` is the simplest low-risk schema and proves case authoring, fixture loading, provider call, parsed tool calls, and eval-core scoring before adding complex schemas.

### Acceptance Criteria

- Cases cover:
  - choose `read` for a single bounded file request.
  - include `paths[]` with one path.
  - include `offset` and `limit` when user asks for a specific slice.
  - include multiple files in `paths[]` for multi-file read request.
- RON expectations use `CalledToolWith` and subset args so irrelevant model-added fields fail only when schema-invalid or expectation-breaking.
- Case loading reads `*.ron` sorted from `cases/read`.
- Mock scoring test proves a synthetic `ToolCall { name: "read", args }` passes expected cases.
- Minimal `magi-code-evals` runner supports `--provider`, `--model`, `--cases`, and `--report` before live POC gates.
- At least one credential-backed real Anthropic model run is attempted and recorded before Phase 5 starts when credentials are available; missing credentials produce an explicit implementation blocker note for live evidence, not a default test failure.

### Guardrails

- Do not commit generated reports or dumped prompt fixtures; they can contain local paths, AGENTS content, configured instruction files, and other private prompt context even when credentials are redacted.
- Do not rely on actual file reads; only model tool-call intent is scored.
- Do not make live model runs part of default `cargo test`.

### Verification

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml read_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml scoring
ANTHROPIC_API_KEY=<ANTHROPIC_API_KEY> cargo run --manifest-path evals/magi-code-evals/Cargo.toml --bin magi-code-evals -- --provider anthropic --model <MODEL> --cases cases/read --report reports/read-anthropic.html
```

### Phase Gate

Proceed only when read cases parse, deterministic scoring passes, minimal runner exists, and live evidence is either recorded from one real model or explicitly marked blocked by missing credentials/rate limits/model access.

## Phase 5 — Add `bash` + `web_search` POC Cases + Mock EXA Server

### What

Add two higher-risk POC tool families: `bash` for complex command arguments and `web_search` for network-tool guidance with local mock EXA context.

### Where

- `evals/magi-code-evals/cases/bash/*.ron`
- `evals/magi-code-evals/cases/web_search/*.ron`
- `evals/magi-code-evals/src/mock_exa.rs` — local canned EXA server and response fixture builder.
- `evals/magi-code-evals/tests/bash_cases.rs`
- `evals/magi-code-evals/tests/web_search_cases.rs`
- Reference production mock pattern: `src/tools/exa.rs:520-720`.

### Why

`bash` catches schema alias/runtime naming guidance (`command` vs `cmd`) and `web_search` catches public web search guidance without requiring live EXA credentials.

### Acceptance Criteria

- `bash` cases cover:
  - choose `bash` for shell command execution intent.
  - argument key is canonical `command` string.
  - no `cmd` alias in expected output unless runtime schema explicitly supports it.
  - bounded command examples avoid destructive operations.
- `web_search` cases cover:
  - single `query`.
  - `queries[]` multi-query.
  - duplicate `query`/`queries` normalization expectation.
  - `numResults`.
  - `recencyFilter`.
  - `domainFilter`.
- Mock EXA server supports canned response scenarios for search-tool setup fixtures and no-live-EXA verification; eval scoring still checks model tool-call intent and does not execute production `web_search`. Mock EXA is not production `web_search` runtime coverage.
  - single query.
  - multi-query.
  - duplicate query normalization.
  - recency/domain filters.
  - missing API key.
  - timeout.
  - malformed JSON.
  - truncation.
- Default tests prove mock server starts on random localhost port and never calls live EXA.
- Live provider evals can use mock EXA context/setup fixtures only; model still chooses tool call, harness still does not execute `web_search`.

### Guardrails

- Do not run shell commands from eval cases.
- Do not require `EXA_API_KEY` for default or live provider evals.
- Do not use fixed ports.
- Do not include destructive shell commands in prompts or cases.
- Do not add production EXA behavior changes.

### Verification

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml bash_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml web_search_cases
cargo test --manifest-path evals/magi-code-evals/Cargo.toml mock_exa
ANTHROPIC_API_KEY=<ANTHROPIC_API_KEY> cargo run --manifest-path evals/magi-code-evals/Cargo.toml --bin magi-code-evals -- --provider anthropic --model <MODEL> --cases cases/bash --cases cases/web_search --report reports/poc-tools-anthropic.html
```

### Phase Gate

Proceed only when `read`, `bash`, and `web_search` POC cases all pass deterministic case/scoring tests and one real provider/model POC run is recorded when credentials are available; model-specific failures must produce a report rather than block default mocked verification.

## Phase 6 — Add OpenAI Codex, OpenAI-Compatible, and Claude Code Adapters

### What

Implement remaining provider adapters behind the same `MagiCodeAgent` contract.

### Where

- `evals/magi-code-evals/src/providers/openai_codex.rs`
- `evals/magi-code-evals/src/providers/openai_compatible.rs`
- `evals/magi-code-evals/src/providers/claude_code.rs`
- Shared helpers in `evals/magi-code-evals/src/providers/openai_events.rs` or `src/sse.rs` only if duplication appears in implementation.
- Tests:
  - `evals/magi-code-evals/tests/openai_codex_adapter.rs`
  - `evals/magi-code-evals/tests/openai_compatible_adapter.rs`
  - `evals/magi-code-evals/tests/claude_code_adapter.rs`

### Why

Provider/model comparison is a core harness goal. Add adapters after Anthropic proves the single-turn contract and POC cases prove scoring.

### Acceptance Criteria

- OpenAI Codex adapter:
  - Posts to `https://chatgpt.com/backend-api/codex/responses`.
  - Reads OAuth access token and account-id from existing approved env/config source without storing values in eval artifacts.
  - Uses Responses API-style body with dumped OpenAI/Codex tools.
  - Parses function-call events into `ToolCall { name, args }`.
- OpenAI-compatible adapter:
  - Posts to `{base}/chat/completions` from config/env.
  - Uses API key only from env/config at runtime.
  - Parses `choices[].message.tool_calls[]` into eval-core `ToolCall`.
- Claude Code adapter:
  - Uses Anthropic Messages endpoint shape plus Claude Code OAuth headers and identity prefix in system prompt.
  - Parses `tool_use` blocks identical to Anthropic.
- All adapters use `reqwest::blocking` and bounded SSE/JSON parsing.
- Mocked HTTP tests cover request URL, schema shape, auth header presence without value snapshots, and tool-call parsing.
- Live tests are ignored/gated per provider.

### Guardrails

- Do not route `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key` into `openai-codex`, `anthropic`, or `claude-code` contrary to production rules.
- Do not snapshot OAuth tokens, bearer headers, account IDs, refresh tokens, auth codes, or credential bodies.
- Do not share production provider internals by changing visibility.
- Do not add retries/continuations that make a case more than one provider request.

### Verification

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml openai_codex_adapter
cargo test --manifest-path evals/magi-code-evals/Cargo.toml openai_compatible_adapter
cargo test --manifest-path evals/magi-code-evals/Cargo.toml claude_code_adapter
OPENAI_COMPATIBLE_API_KEY=<KEY> OPENAI_COMPATIBLE_BASE_URL=<URL> cargo test --manifest-path evals/magi-code-evals/Cargo.toml -- --ignored live_openai_compatible_single_turn_tool_call
# Provider-specific live Codex/Claude Code commands remain ignored and documented with env requirements.
```

### Phase Gate

Proceed only when all provider adapters have credential-free parsing/request tests and at least two providers can be run through the same POC case command path when credentials are available.

## Phase 7 — Add Remaining 8 Tool Eval Case Sets

### What

Add RON eval cases for every remaining provider-visible built-in tool after POC stabilizes.

### Where

- `evals/magi-code-evals/cases/browser/*.ron`
- `evals/magi-code-evals/cases/edit/*.ron`
- `evals/magi-code-evals/cases/write/*.ron`
- `evals/magi-code-evals/cases/ffgrep/*.ron`
- `evals/magi-code-evals/cases/fffind/*.ron`
- `evals/magi-code-evals/cases/skill/*.ron`
- `evals/magi-code-evals/cases/parallel_subagents/*.ron`
- `evals/magi-code-evals/cases/code_search/*.ron`
- `evals/magi-code-evals/tests/all_cases_parse.rs`
- `evals/magi-code-evals/tests/tool_case_scoring.rs`

### Why

The harness must cover all 11 magi-code tools to catch prompt/schema guidance regressions across the full provider-visible surface.

### Acceptance Criteria

- Each tool directory has at least one simplest correct-selection case and one argument-shape case.
- `browser` cases verify browser action fields without opening a browser.
- `edit` cases verify `path`, `oldText`, `newText`, and `allow_multiple_matches` when relevant; no actual file mutation.
- `write` cases verify `path` and `content`; no actual file writes.
- `ffgrep` cases verify `pattern`, `path`, `limit`, `context`.
- `fffind` cases verify `query`, `path`, `kind`, `limit`, `offset`.
- `skill` cases verify `name` and optional `reference`.
- `parallel_subagents` cases verify task array shape, `identity`, `agent`, `intent`, `context`, and `cwd` when requested; no child agents run.
- `code_search` cases mirror `web_search` mock EXA coverage where relevant, with `maxTokens` expectations.
- All case files parse through `eval_core::load_cases`.
- Synthetic scoring fixtures prove expected `CalledToolWith` args pass for every case.

### Guardrails

- Do not execute mutating tools.
- Do not use real browser sessions, child subagents, shell commands, writes, edits, or network calls in default tests.
- Do not encode local absolute paths unless necessary for schema guidance and sanitized.
- Do not introduce cases that encourage destructive commands or credential disclosure.

### Verification

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml all_cases_parse
cargo test --manifest-path evals/magi-code-evals/Cargo.toml tool_case_scoring
ANTHROPIC_API_KEY=<ANTHROPIC_API_KEY> cargo run --manifest-path evals/magi-code-evals/Cargo.toml --bin magi-code-evals -- --provider anthropic --model <MODEL> --cases cases --report reports/all-tools-anthropic.html
```

### Phase Gate

Proceed only when all 11 tool case directories parse and deterministic scoring fixtures pass.

## Phase 8 — Model Matrix Runner + Config + Comparison Reports

### What

Add a CLI runner inside the eval crate that runs cases across configured provider/model pairs and emits per-model HTML reports plus a comparison table.

### Where

- `evals/magi-code-evals/src/bin/magi-code-evals.rs` — extend Phase 4 minimal runner into model matrix CLI; do not introduce another runner binary.
- `evals/magi-code-evals/src/config.rs` — TOML or RON model matrix config parsing.
- `evals/magi-code-evals/src/matrix.rs` — provider/model/case suite loop and result aggregation.
- `evals/magi-code-evals/src/report.rs` — wrapper around `eval_core::generate_report(path)` and comparison table generation.
- `evals/magi-code-evals/config/models.example.toml` — secret-free example matrix.
- `evals/magi-code-evals/tests/matrix_runner.rs`
- `evals/magi-code-evals/tests/report_generation.rs`

### Why

Maintainers need model-to-model comparison, not single smoke outputs, to decide whether prompt/schema changes improve or regress guidance.

### Acceptance Criteria

- Config lists 2+ provider/model entries with labels, provider kind, model id, and required env var names.
- Runner loads cases from one or more directories using `eval_core::load_cases`.
- Runner calls `run_suite_with_meta(agent, cases, RunMeta::new(temperature, backend_string, redacted_or_omitted_system_prompt))` per model/provider, unless eval-core requires full prompt in memory and report output is explicitly redacted before writing.
- Runner writes one HTML report per model/provider.
- Runner writes one comparison report/table across models with pass/fail/error counts by case and tool.
- Exit codes distinguish all-pass, eval-failure, harness/config error, and missing credential skip when configured as required.
- Reports and transcripts redact secrets and omit or redact full system prompts, local paths, AGENTS content, configured instruction snippets, authorization headers, and token bodies.
- HTML report tests seed fake secret-looking strings, fake local paths, and fake AGENTS text into prompt/transcript metadata and assert none appear in written reports.
- Default tests use mocked provider adapters and temp report directories.

### Guardrails

- Do not make live credentials required for default tests.
- Do not write reports into tracked paths by default; use `reports/` ignored or caller-specified output.
- Do not collapse provider-specific failures into generic pass/fail without preserving provider/model labels.
- Do not add a second production binary to root `Cargo.toml`; the runner binary belongs only to `evals/magi-code-evals`.

### Verification

```bash
cargo test --manifest-path evals/magi-code-evals/Cargo.toml matrix_runner
cargo test --manifest-path evals/magi-code-evals/Cargo.toml report_generation
cargo test --manifest-path evals/magi-code-evals/Cargo.toml report_redaction
cargo run --manifest-path evals/magi-code-evals/Cargo.toml --bin magi-code-evals -- --config config/models.example.toml --cases cases/read --report-dir /tmp/magi-code-eval-reports --dry-run
ANTHROPIC_API_KEY=<ANTHROPIC_API_KEY> OPENAI_COMPATIBLE_API_KEY=<KEY> cargo run --manifest-path evals/magi-code-evals/Cargo.toml --bin magi-code-evals -- --config config/models.local.toml --cases cases --report-dir reports/local-matrix
```

### Phase Gate

Proceed only when mocked matrix run produces per-model and comparison reports, reports are proven redacted, and at least a 2-model credential-backed run works when env vars are available or is explicitly recorded as unavailable.

## Phase 9 — Documentation + PRD Activation + Final Verification

### What

Document how to run the harness, add tools, add models, configure credentials, inspect reports, and maintain safety boundaries. Move PRD-0065 from Draft to Active once implementation starts or just before handoff to coding execution.

### Where

- `evals/magi-code-evals/README.md` — harness-specific docs.
- Root `README.md` — maintainer/debug mention for `--dump-prompt` and eval harness pointer.
- `docs/prd/0063-prompt-guidance-eval-harness.md` — status `Active` after plan acceptance and implementation start.
- `docs/prd/README.md` — matching PRD status row.
- `docs/adr/0043-prompt-guidance-eval-harness-architecture.md` — link remains valid.
- `docs/plans/prompt-guidance-eval-harness.md` — this plan.

### Why

The new CLI dump surface and separate eval crate are maintainer-facing workflows. Documentation must prevent secret leakage and make case/model extension repeatable.

### Acceptance Criteria

- Docs explain how to add a new tool:
  - create `evals/magi-code-evals/cases/<tool_name>/`.
  - write RON `EvalCase` with `Expectation::CalledToolWith`.
  - run focused parse/scoring tests and one model run.
- Docs explain how to add a new model:
  - edit matrix config.
  - set provider-specific env var.
  - run matrix command.
- Docs explain how to run:
  - `--dump-prompt` manually.
  - POC cases.
  - full matrix.
  - HTML report generation.
- Docs state credentials are env-only and never committed.
- Docs state dumped prompts and generated reports are sensitive local artifacts; `.gitignore` excludes default report/fixture output paths.
- Root README mentions `--dump-prompt` as machine-readable maintainer/debug JSON only.
- PRD-0065 status and index row are both `Active` when implementation begins.

### Guardrails

- Do not include real API keys, OAuth tokens, bearer headers, account IDs, auth codes, or credential bodies.
- Do not document `mc` as a Cargo binary; shipped binary is `magi-code`.
- Do not claim default evals are network-free if provider calls are live; be precise: default tests are network-free, eval runs require selected provider credentials.
- Do not imply eval harness replaces production runtime tests.

### Verification

```bash
rg -n "API_KEY|Bearer|token|secret|account-id|auth code" README.md docs evals/magi-code-evals
rg -n "magi_code::(agent|tools|providers)|path *=.*magi-code" evals/magi-code-evals Cargo.toml && false || true
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin magi-code -- --help
cargo test --manifest-path evals/magi-code-evals/Cargo.toml
cargo clippy --manifest-path evals/magi-code-evals/Cargo.toml -- -D warnings
```

### Phase Gate

Plan implementation is complete only when docs are updated, PRD status matches implementation state, all production checks pass, all eval-crate checks pass, and live POC/matrix evidence is recorded when credentials are available.

## Final Acceptance Mapping

| Required Acceptance | Phase(s) | Evidence |
| --- | --- | --- |
| `magi-code --dump-prompt --provider anthropic` outputs valid JSON | 1 | JSON parse command and dump tests |
| `magi-code --dump-prompt --provider openai` outputs OpenAI-wrapped schemas | 1 | JSON parse command and schema transform tests |
| Eval harness crate compiles with eval-core | 2 | `cargo check --manifest-path evals/magi-code-evals/Cargo.toml` |
| `MagiCodeAgent` implements `eval_core::Agent` and returns `RunArtifacts` | 3 | `magi_code_agent` tests |
| POC 3 tools pass against at least one real model | 4, 5 | Credential-backed POC report |
| `web_search` evals use mock EXA server | 5 | `mock_exa` tests and no `EXA_API_KEY` requirement |
| Model matrix runs 2+ models and produces comparison report | 8 | Matrix command/report tests and credential-backed run |
| Docs explain adding tools/models and running matrix | 9 | README checks |
| `cargo fmt`, `cargo clippy -D warnings`, `cargo test` pass on both crates | 9 | Final verification commands |

## Risks / Unknowns

- **Observed:** `mvp_tool_definitions_json` is currently test-gated. Mitigation: move only the definition export needed for dump mode to crate-private runtime code; do not expose externally.
- **Observed:** Prompt is runtime-dependent. Mitigation: dump mode must run the same assembly path as normal runtime instead of reading static prompt files.
- **Observed:** eval-core `Agent` is sync/blocking. Mitigation: all provider adapters use `reqwest::blocking` and no async runtime.
- **Inferred:** Provider SSE event shapes will differ enough to tempt over-abstraction. Mitigation: implement Anthropic first, then add only shared helpers proven by duplicate parsing code.
- **Inferred:** Live model evals can be flaky. Mitigation: default tests use mocks/synthetic scoring; live runs produce reports and are not default CI gates.
- **Unknown:** Exact local credential availability for 2+ model matrix run. Mitigation: matrix config supports skips with explicit missing-env diagnostics; acceptance for live 2+ run requires credentials or records blocker.

## Rollback Plan

- Remove `--dump-prompt` fields and dump execution path from `src/cli/*`.
- Revert crate-private schema helper extraction if no longer used by production/tests.
- Remove `evals/magi-code-evals/` crate directory and ignored report outputs.
- Revert README/PRD status updates if implementation is abandoned; keep ADR/PRD history unless governance decision changes.
- Ensure root `Cargo.toml` still has one library and one `magi-code` binary.

## Implementation Readiness

Ready after plan review. PRD-0065 is Draft until implementation starts; ADR-0043 is Accepted. RFC skipped because verified research resolved architecture and tradeoffs before planning.
