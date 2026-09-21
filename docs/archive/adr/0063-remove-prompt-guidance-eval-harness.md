# ADR-0063: Remove Prompt-Guidance Eval Harness

- **Status:** Accepted
- **Date:** 2026-08-30
- **Decision Maker:** Magi Metal
- **Related:** [ADR-0043](0043-prompt-guidance-eval-harness-architecture.md); [PRD-0065](../prd/0065-prompt-guidance-eval-harness.md); [CHANGELOG](../../CHANGELOG.md)
- **Supersedes:** ADR-0043

## Context

The prompt-guidance eval harness shipped as a separate `magi-code-evals` crate. It included provider adapters, tool-eval cases, skill benches, model-matrix execution, upload and reporting paths, and the dedicated root `magi-code --dump-prompt` inspection mode. The harness was intentionally outside the production runtime, but its desired value was low relative to the ongoing maintenance and verification burden.

The user approved full removal on 2026-08-30. The removal must be recorded as a product and architecture decision rather than leaving ADR-0043 and the shipped PRD to describe an active maintainer subsystem. The production prompt assembly, provider transports, built-in tools, normal CLI modes, and root dependency graph remain the shipped runtime contract.

## Decision Drivers

- The prompt-guidance harness has low desired value compared with its maintenance and provider-matrix upkeep.
- The user approved deleting the complete evaluation surface instead of preserving a partial version.
- Remove duplicate maintainer infrastructure without changing production prompt, provider, tool, session, or CLI behavior.
- Keep the repository's governance and active documentation aligned with the shipped runtime.
- Avoid retaining a second dependency graph, credential-bound provider harness, or reporting/upload pipeline for a capability that is no longer wanted.

## Options Considered

### Option A: Keep the prompt-guidance eval harness

- Pros: Preserves model-based prompt/tool guidance regression coverage and existing maintainer workflows.
- Cons: Retains a low-value maintenance surface, a separate lockfile and CI path, provider harness upkeep, and credential-dependent reporting infrastructure.

### Option B: Internalize `eval-core` into the production crate

- Pros: Keeps evaluation code close to prompt assembly and could avoid a subprocess boundary.
- Cons: Pulls eval-only code and dependencies into the shipped runtime, couples evaluation churn to production internals, and does not address the low desired value.

### Option C: Retain a reduced skill bench

- Pros: Preserves a smaller signal for skill and prompt changes with less code than the full harness.
- Cons: Still leaves an evaluation-specific maintenance and reporting surface while providing only partial coverage; it is not the user-approved product direction.

### Option D: Remove the complete evaluation surface

- Pros: Removes the unwanted maintenance, dependency, CI, provider, fixture, upload, and reporting burden while leaving production behavior unchanged.
- Cons: Maintainers lose the dedicated model-based prompt-guidance eval workflow and must use production tests or other future, separately approved methods.

## Decision

Chosen: **Remove the prompt-guidance eval harness completely.**

The user-approved product decision is to delete the separate `magi-code-evals` crate, its skill benches and tool-eval cases, provider harness and adapters, upload and reporting paths, and the dedicated root `--dump-prompt` CLI mode. The associated active CI, ignore rules, and feature documentation are removed as part of that cleanup. The production runtime is preserved: normal root CLI modes, prompt assembly, provider transports, built-in tools, sessions, and the shipped root Cargo dependency graph are unchanged.

No smaller replacement is planned. In particular, this decision does not internalize `eval-core` and does not retain a reduced skill bench.

## Consequences

- **Positive:** The repository has no separate prompt-guidance eval subsystem to maintain, configure, authenticate, upload, or report.
- **Positive:** Production prompt, provider, tool, session, and CLI behavior stays independent of evaluation infrastructure.
- **Operational:** The separate 191-record eval lockfile and its eval CI path are removed, while the shipped root `magi-code` binary and root Cargo graph remain unchanged.
- **Negative:** The dedicated model-based prompt-guidance and skill-bench regression workflow is no longer available.
- **Historical:** ADR-0043, both shipped prompt-guidance PRD records, and historical changelog/release references remain as records of the completed work and its retirement.
- **Follow-on constraints:** Do not reintroduce a smaller replacement, an internal `eval-core` integration, or a dedicated prompt-dump CLI without a new product and architecture decision.

## Implementation Impact

- **Evaluation artifacts:** Remove `evals/magi-code-evals/`, including its separate lockfile, RON tool cases, skill benches, provider harness, upload code, reports, and tests.
- **CLI and providers:** Remove the dedicated root `--dump-prompt` path and prompt-dump provider support; preserve normal CLI parsing, prompt construction, provider transports, and built-in tool behavior.
- **CI and documentation:** Remove the eval-only CI job, local-output ignore rules, and active eval feature documentation. Keep historical ADR, PRD, changelog, release, and plan records clearly labeled as historical where they mention the retired surface.
- **Migration/ops:** No runtime, settings, session, credential, or Cargo dependency migration is required. Evaluation artifacts were maintainer-only and were not part of production state.

## Verification

- **Automated:** CLI smoke coverage proves help omits `--dump-prompt` and invoking the removed flag exits with usage status `2`, empty stdout, an unexpected-argument diagnostic, and no `MC_HOME` creation.
- **Automated:** Locked formatting, compilation, full tests, and all-target/all-feature clippy checks pass for the unchanged production runtime.
- **Repository:** Active references and links are checked for removed eval paths and the new ADR/PRD/changelog links; historical references are retained only where explicitly labeled.

## Notes

This ADR records removal, not cancellation of the shipped product scope. The prompt-guidance eval harness and dedicated prompt-dump mode existed and were removed after the user approved full retirement. Historical records remain useful for explaining the former architecture and its maintenance tradeoff.

## Status History

- 2026-08-30: Accepted; supersedes ADR-0043 and records the user-approved removal of the shipped prompt-guidance eval harness and dedicated root `--dump-prompt` CLI, with no smaller replacement.
