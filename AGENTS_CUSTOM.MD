# Agent Memory Project — Learnings

## Prompt Dump Harness
- `magi-code --dump-prompt` must use `src/agent/runner::new_parent_agent_with_subagent_profiles` so dumped system prompts include runtime prompt dir overrides, discovered AGENTS instructions, skills, and subagent profiles without creating sessions or providers.
- Dump prompt mode must load settings with `read_settings(&paths)` only. Do not call `load_config_with_settings`/`EffectiveConfig::load` here because those read and validate `auth.json`; dump mode does not authenticate and must succeed even when `auth.json` permissions/content are invalid.
- Provider-ready tool schema shapes are centralized in provider request body builders: Anthropic/Claude Code Messages use `{name, description, input_schema}`, OpenAI chat completions use `{type:"function", function:{...}}`, and Codex/Responses use direct tool definitions.
- `openai-codex` auth in `auth.json` is provider-keyed under `"openai-codex"` as `{type:"oauth", access, refresh?, expires?, accountId}`; eval adapter can also accept `OPENAI_CODEX_ACCESS_TOKEN`/`MC_OPENAI_CODEX_ACCESS_TOKEN` plus `OPENAI_CODEX_ACCOUNT_ID`/`MC_OPENAI_CODEX_ACCOUNT_ID`.

## Prompt-Guidance Eval Harness
- `eval-core` 0.2 `RunArtifacts.transcript` is `Vec<serde_json::Value>`, not `Option<Value>`; use `.with_transcript(vec![...])` for eval harness provider summaries.
- Phase 3 Anthropic eval adapter stays network-free in default tests by using a local `TcpListener` mock server and `MagiCodeAgent::anthropic_with_provider(...)` instead of mutating `ANTHROPIC_API_KEY` in tests.
- `eval-core` 0.2 RON expectations use struct-style variant names: `CalledTool(tool: "read")`, `CalledToolWith(tool: "read", args: {...})`, `ToolCallCount(tool: Some("read"), min: Some(1), max: Some(1))`, `CalledToolsInOrder(tools: [...])`, and `NoToolCalls`.
- Claude Code eval adapter should read OAuth from `CLAUDE_CODE_ACCESS_TOKEN`/`MC_CLAUDE_CODE_ACCESS_TOKEN`, then `MC_CLAUDE_CODE_CREDENTIALS_PATH` or `~/.claude/.credentials.json`; runtime Claude Code credentials use `claudeAiOauth.accessToken` and Claude Code OAuth headers, not ambient Anthropic/OpenAI API keys.

## magi-code Eval Harness
- `run_cases_with_agent` emits shared progress output; integration tests that invoke it in multiple test functions should guard those calls with a process-local `Mutex` or run serially to avoid interleaved eval reporter state under Rust's default parallel test execution.
- Matrix evals live in `evals/magi-code-evals/src/matrix.rs`; default matrix config is `evals/magi-code-evals/matrix.toml`, CLI entry is `magi-code-evals --matrix`, matrix flags are `--matrix-config`, `--matrix-cases`, `--matrix-report`, and `--matrix-results`, and openai-compatible entries with `base_url` display as `foundry/<last-model-segment>` in comparison reports.
- `eval-core` 0.2 `RunMeta::persist_to(results_dir, model)` auto-writes one JSON run record plus regenerates `report.html`; matrix persistence must call `run_suite_with_meta` once per non-skipped model with all tool cases combined, not once per tool, or HTML/JSON output fragments by tool.

## Dependency Migration Notes
- reqwest 0.13 uses `rustls` feature name instead of `rustls-tls`; blocking form posts need explicit `form` feature while JSON request/response paths need `json`.
- sha2 0.11 digest output no longer implements `LowerHex`; use crate-local byte-to-hex helper before formatting SHA-256 digests.

## magi-code Harness Command Execution
- In this worktree, run verification commands from the repository cwd directly. Avoid shelling through `cd /Users/.../worktree-* && ...`; cwd-scope preflight rejects those absolute `cd` targets as unsafe.
- `cargo test` output can exceed harness capture and trigger a BrokenPipe during test listing. If direct run fails with `io error when listing tests: Broken pipe`, rerun exact `cargo test` with stdout/stderr redirected to `/tmp/...log` and report exit status plus tail.
- If raw `cargo test` emits enough test-list output to hit a harness broken pipe, rerun same command with output redirected to `/tmp/...log` and inspect tail/summary; `cargo test --quiet` also avoids provider-side output pipe failures.

## Git / Release Workflow
- Git operations for commits, changelog, push, and PR creation should follow the `git-commit` skill contract with `--changelog`, `--push`, and `--create-pr` arguments. Do not force push.

## Novelty Verification (2026-06)
- Spreading activation for LLM agent memory: NOT novel. Synapse (arXiv:2601.02744) proved it beats RAG on LoCoMo benchmark. Multiple working implementations exist (CMM, m1nd, SCE).
- HDC/VSA for agent memory: partially explored. HDM (Kelly et al. 2020) proved holographic vectors replace ACT-R declarative memory. HoloMemory, kohaku, Minuet/amari exist but are prototypes without coding-agent integration.
- Hook-based agent memory: exists (10+ systems found), ALL use embeddings/BM25/Neo4j, NONE use HDC.
- Novel wedge verified: NO reviewed system combines hook-level coding-agent action interception + spreading activation + HDC/VSA representation.

## Synapse Key Findings
- Uses conventional 384-dim embeddings (all-MiniLM-L6-v2), NOT HDC. Conflating with glyph's HDC machinery was wrong.
- ACT-R activation math: decay δ=0.5, spread S=0.8, fan effect = out-degree division, lateral inhibition M=7 β=0.15, sigmoid γ=5.0 θ=0.5.
- Ablation proves each component load-bearing: remove decay → temporal F1 50.1→14.2, remove dynamics → avg 40.5→30.5.
- Still query-driven, not passive. Conversation-text-only signal. LLM-dependent graph construction (every 5 turns).

## PR Validation Records
- For PR-specific "VR" requests, this repo may have no local validation-review/verification-record artifact; use `gh pr view <number> --json body,comments,reviews,files` to confirm convention. If no clear local VR file exists, update the PR body `## Verification` section only and avoid creating new docs.

## magi-code Hook System
- Current hooks: read-only observe + block-only. CANNOT inject context, rewrite args, or modify results.
- Hook stdout intentionally suppressed by design — not sent to providers.
- Block mechanism proves provider-visible injection path exists (returns message to assistant).
- Best injection point: `src/agent/tool_lifecycle.rs` after `turn_state.append_tool_result(provider_result)`, before next provider request in `src/agent/mod.rs` loop.
- We control this codebase — extending hooks for context injection is a codebase change, not a fundamental redesign.
- Issue #141 governance: provider-visible hook context injection is tracked by PRD-0061 and ADR-0041. Only opt-in successful `after_tool` hooks may inject parsed stdout JSON `context_items`; prior local-only hook stdout rule remains default.

## glyph HDC Machinery (reusable)
- Dimension: 8192 (proven practical).
- Binding: bipolar elementwise multiply + HRR circular convolution (`glyph_hrr_bind_conv` at src/hd_vec.cu:190).
- Unbinding: HRR circular correlation (`glyph_hrr_unbind_corr` at src/hd_vec.cu:202).
- Superposition: role-filler sum + sign (`glyph_context_vector` at src/hd_vec.cu:167).
- Complex phase codebooks available (`glyph_make_complex_codebook`).
- Multi-scale recurrent temporal memory in Metal (`recurrent_step_cache_multiscale_kernel`).
- Metal matvec can serve as cleanup search.
- MISSING: no store/retrieve/cleanup associative memory API. Must build this layer.
- HRR bind/unbind is O(D²) CPU primitive without FFT — needs Metal FFT or alternative binding operator.

## VSA Tradeoffs for This Use Case
- Pure VSA lacks semantic grounding (random symbols don't know auth≈authentication).
- BUT: coding agent action stream is inherently symbolic (file paths, tool names, error codes).
- Semantic gap matters less than in general NLP — most activation signals are structural.
- HDM proved holographic vectors work at k=256 with r=.91 fan effect fit. k=8192 (glyph) gives massive headroom.
- Cleanup memory is the bottleneck — nearest-neighbor over codebook.
- MAP binding (elementwise multiply) is O(D), 3-4× faster than HRR convolution.

## Mission Control Render Profiling Harness (2026-06)
- Full render baseline workflow: `python3 scripts/profile_cpu.py --repo . --scenario tui_render_pipeline --min-seconds 5`.
- Direct per-scenario tests: `cargo test --release profile_tui_render_pipeline_<scenario> -- --ignored --nocapture`; scenarios are `idle`, `streaming`, `heavy_transcript`, `scroll`, `resize`, `modal`.
- Backend modes use `PROFILE_TUI_RENDER_BACKEND`: `test` default TestBackend, `crossterm-sink` ANSI/write/flush sink, `crossterm-real` disposable-terminal real stdout path.
- Baseline docs: `docs/features/cpu-benchmark-history.md#render-pipeline-history`; workflow docs: `docs/features/cpu-hotspot-profiling.md#mission-control-render-pipeline`.
- TestBackend baseline records process-side render/diff only; stdout/write/flush are 0. Do not claim real-TTY validation unless a real stdout terminal run is explicitly captured.

## magi-code Model Thinking Levels
- Exact reasoning capability source is `src/thinking.rs::available_thinking_levels(provider, model, catalog_levels)`. Do not reintroduce bool plumbing in runner/TUI/provider bodies.
- Built-ins: `openai-codex/gpt-5.5` = `default|low|medium|high|xhigh`; `zai/glm-5.2` = `default|high|max`; older `openai-codex` `gpt-5*`/`o*` = `default|low|medium|high`; unsupported = `default` only.

## The Three Sub-Problems → Hook Mapping
- Automatic relevance → pre-hook activates HDC graph, injects above-threshold memories
- Automatic capture → post-hook observes action+result, updates graph via VSA binding
- Lifecycle → post-hook strengthens/weakens edges (Hebbian) + temporal decay via multi-scale recurrent
