# ADR-0043: Prompt-Guidance Eval Harness Architecture

- **Status:** Superseded by ADR-0063
- **Date:** 2026-06-20
- **Decision Maker:** Magi Metal
- **Related:** [PRD-0065](../prd/0065-prompt-guidance-eval-harness.md); [Implementation Plan](../plans/prompt-guidance-eval-harness.md); [ADR-0058](0058-remove-claude-code-subscription-provider.md); [ADR-0063](0063-remove-prompt-guidance-eval-harness.md); [`src/agent/prompt.rs`](../../src/agent/prompt.rs)
- **Supersedes:** None
> **Retirement note (2026-08-30):** The prompt-guidance eval harness and dedicated root `--dump-prompt` CLI were removed under [ADR-0063](0063-remove-prompt-guidance-eval-harness.md). This ADR is retained as historical rationale; its implementation details are no longer current.

## Context

magi-code needs a prompt-guidance eval harness that tests whether models emit the expected tool call when given the magi-code system prompt and tool schemas in a single-turn provider call.

The eval input must match real runtime prompt/tool payloads. Verified design uses `magi-code --dump-prompt --provider X` to return JSON shaped as `{ "system_prompt": ..., "tools": ... }`, assembled from the runtime prompt path in `src/agent/prompt.rs:88-114` and provider-specific schema transforms from `mvp_tool_definitions_json`.

The eval implementation is intentionally separate from production runtime. A separate `magi-code-evals` crate depends on `eval-core` by path or vendored source from `/Users/magimetal/Dev/_third-party/eval-core`. The harness uses a subprocess prompt fixture boundary, provider adapters, RON cases, a model matrix runner, and a mock EXA server for search-tool cases.

RFC is skipped because the approach is settled by verified research: actual runtime prompt dump, separate eval crate, sync eval-core agent contract, single provider call per case, provider adapter/matrix architecture, and no tool-safety widening.

## Decision Drivers

- Eval fixtures must reflect actual magi-code runtime prompt assembly and provider-specific tool schemas.
- Eval dependencies must not pollute production magi-code runtime dependencies.
- Harness must score model tool-call intent without executing magi-code tools.
- Provider/model comparison must be first-class because guidance quality differs by provider and model.
- Search-tool cases must be testable without real EXA credentials.
- Credential handling must remain environment-only and secret-free in repo artifacts.
- Existing provider auth, tool safety, cwd/root boundaries, and subagent safety must remain unchanged.

## Options Considered

### Option A: Separate `magi-code-evals` crate with subprocess prompt fixtures

- Pros: Keeps eval-only dependencies out of production runtime; tests real prompt/schema output through a stable CLI boundary; lets eval-core own harness contracts; isolates provider adapter/matrix code from user-facing agent runtime.
- Cons: Requires binary orchestration and fixture caching; `--dump-prompt` becomes a new maintainer CLI surface that must stay valid JSON.

### Option B: In-process eval module inside main magi-code crate

- Pros: Direct access to prompt assembly and provider internals; fewer subprocess calls.
- Cons: Pulls eval-core and eval-only dependencies into production crate; couples harness churn to runtime internals; increases risk of tool-safety and provider-runtime boundary drift.

### Option C: Static prompt/schema fixtures checked into eval cases

- Pros: Simple fixture loading; no subprocess dependency.
- Cons: Fixtures drift from runtime prompt assembly and provider schema transforms; eval results stop proving current magi-code behavior.

### Option D: Execute real magi-code tool loop during evals

- Pros: Closer to full agent behavior.
- Cons: Widens safety surface, requires cwd/tool/network management, and tests more than prompt-guidance intent. The current objective is tool-call selection, not tool execution.

## Decision

Chosen: **Separate `magi-code-evals` crate with subprocess prompt fixtures**.

Add a maintainer/debug CLI surface: `magi-code --dump-prompt --provider X`. It emits only machine-readable JSON with these fields:

```json
{
  "system_prompt": "...",
  "tools": []
}
```

The dump path must reuse magi-code runtime prompt assembly and provider-specific schema transforms. It must not duplicate prompt text or hand-written tool schemas inside the eval crate.

Create a separate `magi-code-evals` crate for eval execution. It depends on `eval-core` from `/Users/magimetal/Dev/_third-party/eval-core` by path or vendored source. The harness implements the sync eval-core `Agent` trait:

```rust
run(&self, instruction: &str) -> Result<RunArtifacts, EvalError>
```

`RunArtifacts` carries `tool_calls`, `final_text`, `tokens`, `transcript`, and `error`. Tool-call assertions inspect `ToolCall` `name` and `args`. Cases are authored in RON. `BuiltinScorer` scores `CalledToolWith` expectations using subset-argument matching.

`PromptFixtureLoader` shells out to `magi-code --dump-prompt --provider X` and caches `{ system_prompt, tools }` per provider. `MagiCodeAgent` performs one provider HTTP call per case using cached prompt/tools plus the case instruction. It does not run magi-code tools.

Provider adapters cover Anthropic, Claude Code, OpenAI Codex, and OpenAI-compatible transports. A model matrix runner executes configured provider/model combinations and reports case outcomes. Search-tool cases use a mock EXA server so `web_search` guidance can be evaluated without real EXA credentials.

Initial proof-of-concept cases cover `read`, `bash`, and `web_search`; remaining built-in tools follow after POC behavior is verified. Credentials are read only from environment variables. Repository fixtures, docs, snapshots, transcripts, and examples must remain secret-free.

## Consequences

- **Positive:** Eval results track actual magi-code prompt and tool-schema payloads instead of stale static fixtures.
- **Positive:** Eval-only dependencies and provider-matrix code stay outside the production crate.
- **Positive:** Single-turn tool-call scoring isolates prompt-guidance quality from local tool execution effects.
- **Positive:** Mock EXA support enables search guidance coverage without storing EXA credentials.
- **Negative:** `--dump-prompt` must remain stable enough for subprocess parsing and tests.
- **Negative:** Harness results require live provider credentials for non-mock provider runs.
- **Follow-on constraints:** `--dump-prompt` must not expose secrets, auth tokens, account IDs, or local-only runtime diagnostics.
- **Follow-on constraints:** Future changes that make evals execute local tools, mutate tool safety, or move eval-core into production runtime require a new ADR.

## Implementation Impact

- **CLI:** Add `--dump-prompt --provider X` mode that bypasses normal agent execution and prints valid JSON only.
- **Prompt assembly:** Reuse runtime prompt assembly around `src/agent/prompt.rs:88-114`.
- **Tool schemas:** Reuse provider-specific `mvp_tool_definitions_json` transforms for dump output.
- **Eval crate:** Add `magi-code-evals` with RON cases, prompt fixture loader, `MagiCodeAgent`, provider adapters, model matrix runner, mock EXA server, and reporting.
- **eval-core:** Integrate the sync `Agent` trait and `RunArtifacts`/`ToolCall` scoring data model.
- **Providers:** Implement one-call adapters for Anthropic, Claude Code, OpenAI Codex, and OpenAI-compatible transports using environment-sourced credentials only.
- **Safety:** Keep magi-code tool execution disabled in eval cases; do not change cwd/root, shell, subagent, auth, EXA production, or provider runtime safety.
- **Documentation:** Link PRD-0065, this ADR, and `docs/plans/prompt-guidance-eval-harness.md` once the implementation plan is created.

## Verification

- **Automated:** `--dump-prompt --provider X` JSON parse tests for supported providers.
- **Automated:** Tests proving dump output uses runtime prompt assembly and provider schema transforms rather than eval-local static fixtures.
- **Automated:** `magi-code-evals` unit tests for RON case loading, prompt fixture cache behavior, `CalledToolWith` subset matching, and matrix result aggregation.
- **Automated:** Provider adapter tests using mocked HTTP where practical.
- **Automated:** Mock EXA server tests for `web_search` guidance cases.
- **Automated:** Production magi-code test suite remains passing after adding dump mode and eval crate.
- **Manual:** Credential-backed smoke for selected provider/model matrix entries, using environment variables only.

## Notes

Practical boundary: eval harness asks, "Given current magi-code prompt plus tools, does model choose expected tool call?" It does not ask, "Does local tool execution work?" Existing runtime tests keep owning local tool safety and behavior.

## Status History

- 2026-06-20: Accepted
- 2026-08-23: Claude Code adapter scope superseded by [ADR-0058](0058-remove-claude-code-subscription-provider.md); historical adapter details retained.
- 2026-08-30: Superseded by [ADR-0063](0063-remove-prompt-guidance-eval-harness.md); the prompt-guidance eval harness and dedicated root `--dump-prompt` CLI were removed while production runtime behavior was preserved.
