# PRD-0063: Prompt-Guidance Eval Harness

- **Status:** Completed
- **Date:** 2026-06-20
- **Author:** Magi Metal
- **Related:** [ADR-0043](../adr/0043-prompt-guidance-eval-harness-architecture.md); [ADR-0063](../adr/0063-remove-prompt-guidance-eval-harness.md); [Implementation Plan](../plans/prompt-guidance-eval-harness.md)
- **Supersedes:** N/A
> **Retirement note (2026-08-30):** This duplicate PRD record mirrors canonical [PRD-0065](0065-prompt-guidance-eval-harness.md). The shipped prompt-guidance eval harness and dedicated root `--dump-prompt` CLI were removed under [ADR-0063](../adr/0063-remove-prompt-guidance-eval-harness.md). This completed record is historical; no replacement was added.

## Problem Statement

magi-code prompt and tool-schema changes can silently regress provider guidance. Today, maintainers rely on existing runtime tests and manual inspection to catch whether a model receives the intended system prompt, sees the expected tool schemas, and emits the correct tool call for a single-turn scenario.

The project needs a credential-controlled eval harness that exercises the actual assembled magi-code prompt plus provider-specific tool schemas and scores whether supported models call the expected tool. This adds one narrow CLI inspection surface, `--dump-prompt`, and one separate eval subsystem so prompt-guidance quality can be measured without widening production tool safety.

## User Stories

- As a maintainer changing prompt guidance, I want to run RON eval cases against model/provider combinations so that I can catch regressions in expected tool-call behavior.
- As a maintainer changing tool schemas, I want evals to use the same runtime prompt and provider schema transforms as magi-code so that harness results reflect real provider input.
- As a provider integrator, I want a model matrix runner so that OpenAI Codex, Anthropic, Claude Code, and OpenAI-compatible behavior can be compared with one harness.
- As a maintainer testing search guidance, I want mock EXA-backed search cases so that evals do not require real EXA credentials or network behavior beyond the selected provider call.

## Scope

### In Scope

- Add `magi-code --dump-prompt --provider X` that prints JSON shaped as `{ "system_prompt": ..., "tools": ... }`.
- Assemble dump output from the runtime prompt path and provider-specific tool schema transforms, not duplicated fixture text.
- Add a separate `magi-code-evals` crate for prompt-guidance evals.
- Depend on `eval-core` from `/Users/magimetal/Dev/_third-party/eval-core` by path or vendored source.
- Implement a subprocess `PromptFixtureLoader` that invokes `magi-code --dump-prompt --provider X` and caches prompt/tool fixtures for eval runs.
- Implement `MagiCodeAgent` that makes one provider HTTP call using cached prompt, tools, and eval instruction.
- Support provider adapters for Anthropic, Claude Code, OpenAI Codex, and OpenAI-compatible transports.
- Add a model matrix runner for provider/model combinations.
- Store eval cases as RON.
- Score expected tool calls with `BuiltinScorer` using `CalledToolWith` subset-argument matching.
- Add a mock EXA server for search-tool guidance cases.
- Build proof-of-concept cases for `read`, `bash`, and `web_search`, then add remaining built-in tool coverage after the POC passes.
- Use environment variables for credentials only; do not store secrets in fixtures, docs, or source.

### Out of Scope

- Changing provider behavior outside eval invocation.
- Running local magi-code tools during evals; the harness checks model tool-call intent, not tool execution.
- Widening tool cwd/root safety, shell execution safety, subagent limits, EXA production behavior, or provider auth semantics.
- Adding secrets, tokens, account IDs, auth codes, bearer headers, or credential bodies to cases, docs, fixtures, or snapshots.
- Replacing existing runtime tests with evals.
- Adding a general interactive eval UI in v1.
- Requiring live EXA calls for search-tool cases.

## Acceptance Criteria

- [ ] `magi-code --dump-prompt --provider X` emits valid JSON with `system_prompt` and `tools` assembled from runtime code.
- [ ] Dumped prompt content comes from `src/agent/prompt.rs` runtime assembly and provider-specific tool schemas from `mvp_tool_definitions_json` transforms.
- [ ] `magi-code-evals` builds as a separate crate and depends on `eval-core` without pulling eval-only dependencies into the production magi-code crate.
- [ ] `PromptFixtureLoader` runs the magi-code binary subprocess and caches prompt/tool output per provider.
- [ ] `MagiCodeAgent` performs exactly one provider call per case using cached prompt/tools plus the case instruction.
- [ ] Eval cases are authored in RON and can express expected tool name plus subset arguments.
- [ ] `BuiltinScorer` can pass/fail cases using `CalledToolWith` against `RunArtifacts.tool_calls`.
- [ ] Provider adapters exist for Anthropic, Claude Code, OpenAI Codex, and OpenAI-compatible transports.
- [ ] Model matrix runner reports results by provider, model, and case.
- [ ] Mock EXA server supports `web_search` guidance evals without real EXA credentials.
- [ ] POC coverage includes `read`, `bash`, and `web_search`; follow-up coverage includes the remaining built-in tools.
- [ ] Evals require provider credentials only through environment variables and keep repository artifacts secret-free.
- [ ] Existing magi-code tests continue to pass after adding the dump surface and eval crate.

## Technical Surface

- **CLI dump surface (`src/cli/*`, `src/agent/prompt.rs`, provider schema modules):** Add `--dump-prompt --provider X` JSON output using existing runtime prompt assembly and provider-specific schema transforms.
- **Prompt assembly:** Reuse the runtime system prompt composition around `src/agent/prompt.rs:88-114`.
- **Tool schemas:** Reuse `mvp_tool_definitions_json` provider transforms so eval fixtures match real provider payloads.
- **Eval crate (`magi-code-evals`):** Separate crate for eval cases, fixture loading, provider adapters, model matrix runner, mock EXA server, and reporting.
- **eval-core integration:** Use the sync `Agent` trait: `run(&self, instruction: &str) -> Result<RunArtifacts, EvalError>`.
- **Artifacts:** Score `RunArtifacts.tool_calls`, `final_text`, `tokens`, `transcript`, and `error`; compare `ToolCall` `name` and `args`.
- **Cases:** RON case files define instruction, provider/model matrix inputs, and expected `CalledToolWith` subset args.
- **Related ADRs:** [ADR-0043](../adr/0043-prompt-guidance-eval-harness-architecture.md).

## UX Notes

- `--dump-prompt` is a maintainer/debug CLI surface, not an end-user chat mode.
- Output must be machine-readable JSON only so the fixture loader can parse it without brittle text scraping.
- Invalid provider selection should fail with an actionable diagnostic and no partial JSON.
- Eval result output should make provider/model/case failures easy to compare without exposing credentials.

## Open Questions

- Exact Cargo workspace layout and crate path naming will be finalized in the implementation plan.
- Exact provider/model matrix defaults will be finalized during implementation based on available credential environment variables.
- Exact list/order of remaining built-in tool cases after `read`, `bash`, and `web_search` POC will be finalized in the implementation plan.

## Revision History

- 2026-06-20: Marked Active after accepted implementation plan.
- 2026-06-20: Draft created before implementation planning.
- 2026-08-23: [ADR-0058](../adr/0058-remove-claude-code-subscription-provider.md) supersedes only the Claude Code portions of the original provider-matrix/user-story, adapter, and acceptance requirements above. The original Claude Code-inclusive wording is retained as historical; the current provider matrix is Anthropic API-key, OpenAI Codex, and OpenAI-compatible, and the non-Claude-Code portions remain active.
- 2026-08-30: The completed prompt-guidance eval scope was retired after shipping; the eval harness and dedicated root `--dump-prompt` CLI were removed under [ADR-0063](../adr/0063-remove-prompt-guidance-eval-harness.md). This duplicate record remains historical and has no replacement.
