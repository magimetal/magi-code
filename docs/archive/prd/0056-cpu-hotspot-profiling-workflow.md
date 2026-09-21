# PRD-0056: CPU Hotspot Profiling Workflow

- **Status:** Completed; TachyonFX effects profiling removed by ADR-0040
- **Date:** 2026-05-31
- **Author:** Magi Metal
- **Related:** [Issue #48](https://github.com/magimetal/magi-code/issues/48); [ADR-0040](../adr/0040-remove-tachyonfx-from-mission-control.md)
- **Supersedes:** N/A

## Problem Statement

`magi-code` has accumulated CPU-sensitive paths across Mission Control static rendering, provider stream parsing, tool cleanup, startup discovery, and transcript rendering. Performance work is currently hard to prioritize because there is no reproducible workflow that identifies hotspots with file/function evidence, compares scenarios across platforms, or produces baseline numbers that future optimization PRs can measure against.

Maintainers need a credential-free profiling workflow that can run on a clean checkout, exercise realistic high-cost behaviors without live provider access, and produce enough evidence to rank CPU-reduction work. This matters before optimization because blind tuning risks changing safety-critical runtime behavior, provider ordering, TUI rendering semantics, or tool cleanup guarantees without proof of measurable impact.

## User Stories

- As a maintainer, I want one documented profiling workflow for `magi-code` so that CPU hotspot analysis can be reproduced before and after optimization work.
- As a contributor, I want default profiling commands that do not require provider credentials so that I can analyze performance on a clean local checkout.
- As a Mission Control user, I want idle TUI, streaming, static rendering, and heavy transcript rendering paths profiled so that interactive CPU spikes can be traced to specific files and functions.
- As a provider/runtime maintainer, I want SSE parsing and tool-timeout cleanup profiled with local simulations so that CPU cost can be reduced without live network or credential exposure.
- As a reviewer, I want baseline numbers, artifacts, and a before/after comparison method so that performance fixes can be judged by evidence instead of intuition. Statistically, intuition is where bugs go to breed.

## Scope

### In Scope

- Define a reproducible CPU profiling workflow for `magi-code` that runs from a clean checkout on macOS and Linux.
- Keep the default workflow credential-free: no OpenAI Codex OAuth, custom-provider API keys, EXA keys, live network calls, or secret-bearing fixtures required.
- Document platform requirements and commands for macOS tools such as Instruments, `sample`, and `spindump`, plus Linux tools such as `perf`, flamegraph tooling, and `hyperfine`.
- Provide local scenarios for these profiling targets:
  - Idle Mission Control TUI.
  - Active assistant streaming simulation with no provider credentials.
  - Static Mission Control rendering under activity/assistant event load.
  - Rendering-heavy transcript and markdown/code/diff content.
  - Provider SSE parser with representative Responses and Chat Completions event streams.
  - Bash/tool timeout cleanup and process-tree termination.
  - Startup scans for settings, instructions, skills, sessions, prompts, and model cache/catalog state that can be exercised without credentials.
- Produce baseline CPU/time numbers for each scenario on the maintainer platform used for issue #48 implementation, including hardware/OS/Rust profile metadata needed to interpret the results.
- Produce hotspot evidence naming exact source files and functions, with profiler artifact references or summarized stack evidence.
- Rank CPU-reduction opportunities in priority order using measured impact, user-visible impact, risk, and implementation confidence.
- Define a before/after comparison method for future optimization PRs, including which commands to rerun and what numbers/artifacts to compare.
- Add or document targeted Rust benchmarks, local harnesses, fixtures, or scripts only where needed to make the profiling scenarios reproducible and provider-independent.
- Update user-facing or maintainer-facing documentation so future contributors can rerun the workflow without rediscovering commands.

### Out of Scope

- Implementing CPU optimizations found by the profiling workflow; those should be separate follow-up changes unless trivial instrumentation fallout is needed for the workflow itself.
- Requiring live provider traffic, OAuth login, API keys, account IDs, bearer headers, auth codes, or credential-bearing captures.
- Adding cloud telemetry, background metrics upload, or persistent runtime performance collection.
- Making benchmark results deterministic across all machines; the workflow must record environment metadata and support relative before/after comparison instead.
- Changing provider ordering, tool execution semantics, TUI session serialization, rendering output, or auth behavior for profiling convenience.
- Adding a new Cargo binary target or relying on an in-repo `mc` alias.
- Turning performance gates into mandatory CI requirements unless a later PRD/ADR explicitly scopes that policy.

## Acceptance Criteria

- [x] A documented workflow exists that names exact commands, platform requirements, expected artifacts, and how to run CPU hotspot analysis on macOS and Linux.
- [x] The default workflow runs without provider credentials, API keys, OAuth tokens, live provider calls, or credential-bearing fixture data.
- [x] The workflow includes at least one startup scan measurement covering local settings/instructions/skills/session/prompt/model-cache discovery behavior.
- [x] The workflow includes an idle Mission Control TUI profiling scenario and explains any real-terminal/manual constraints needed to collect valid CPU data.
- [x] The workflow includes an active streaming simulation that exercises assistant delta/event handling without contacting a provider.
- [x] The workflow originally included a TUI effects scenario; ADR-0040 removed TachyonFX effects, so current profiling scope covers static Mission Control rendering under synthetic activity/assistant load instead.
- [x] The workflow includes a rendering-heavy transcript scenario with representative markdown, code fence, diff, and long transcript content.
- [x] The workflow includes a provider SSE parser scenario using local fixture streams for Responses and Chat Completions shapes.
- [x] The workflow includes a bash/tool timeout cleanup scenario that exercises process cleanup without leaving child processes running.
- [x] Baseline numbers are recorded for every in-scope scenario, with date, machine/OS, Rust profile, command, sample duration or iteration count, and primary metric. Automated synthetic scenarios and non-interactive macOS PTY idle TUI baseline are recorded in the feature doc; optional physical-terminal confirmation can be collected later without blocking issue #48.
- [x] Hotspot findings cite exact files/functions, profiler evidence, and the scenario that exposed each hotspot.
- [x] A CPU-reduction priority order exists and distinguishes high-impact/low-risk work from risky architectural changes.
- [x] A before/after comparison method exists that future optimization PRs can follow with the same commands and baseline table structure.
- [x] Generated fixture data and profiling artifacts contain no secrets, bearer headers, OAuth tokens, account IDs, authorization codes, API keys, credential payloads, or real user transcripts.
- [x] Documentation states which optional live-provider or GUI profiler checks are non-default and how to skip them.
- [x] No product behavior, provider schema, session replay semantics, TUI serialized state, auth handling, or tool safety boundary changes are required to satisfy this PRD.

## Technical Surface

- **Profiling documentation (`docs/features/cpu-hotspot-profiling.md`):** Maintainer-facing workflow documentation with macOS/Linux commands, artifact expectations, baseline table, hotspot report format, and before/after comparison method.
- **Benchmarks/harnesses (`benches/`, `tests/`, or crate-private test helpers if needed):** Provide credential-free repeatable scenarios for parser/rendering/TUI/tool/startup CPU analysis without adding speculative framework layers.
- **Mission Control TUI (`src/tui/`, especially `src/tui/mod.rs`, `src/tui/render/`, `src/tui/state/`):** Profile idle redraw behavior, event draining, visual pacing, transcript/activity rendering, and state-cache behavior. Historical TachyonFX effect profiling from the original issue #48 workflow was removed by ADR-0040.
- **Rendering (`src/rendering/`, `src/tui/render/transcript.rs`):** Profile markdown/code/diff rendering, transcript cache reuse, streaming preview truncation, and heavy transcript projection.
- **Provider stream parser (`src/providers/stream.rs`, `src/providers/openai.rs`):** Profile SSE event boundary scanning, JSON parse paths, tool-call accumulation, response-item deduplication, and semantic-progress handling using local fixture chunks.
- **Tools/process cleanup (`src/tools/bash.rs`, `src/tools/process.rs`, `src/shell/runtime.rs`):** Profile timeout polling, process-group termination, pipe readers, bounded output handling, and cleanup warning paths.
- **Startup/local discovery (`src/cli/`, `src/config/`, `src/instructions/`, `src/skills/`, `src/sessions/`, `src/model_catalog.rs`):** Profile local config, instruction discovery, skill discovery/filtering, prompt loading, session listing/preview reads, and stale model-cache behavior without live fetches.
- **Related ADRs:** No ADR is required for the profiling workflow as drafted. Create an ADR only if implementation introduces persistent performance telemetry, mandatory benchmark gates, new profiling artifact retention policy, or architecture changes to runtime/TUI/provider boundaries.

## UX Notes

- This is maintainer-facing workflow UX, not end-user interactive behavior. Commands should be copy/pasteable and explicit about platform assumptions.
- Default command paths must be safe on a clean checkout and must not prompt for provider login or read credential files.
- Baseline output should be compact enough to review in a PR: scenario, command, metric, result, artifact path, and notes.
- Hotspot reports should avoid vague labels like "TUI slow." Useful form: `src/tui/render/transcript.rs::cached_transcript_lines` consumed X% samples in rendering-heavy transcript scenario.
- Manual profiler steps are acceptable for Instruments or physical-terminal TUI checks, but the workflow must clearly separate optional manual confirmation from required credential-free baseline collection.

## Rollout / Verification

- Start with Draft status while workflow details and artifact locations are finalized.
- Move to Active when implementation begins adding or documenting the profiling workflow.
- Verify by running the credential-free workflow on the issue #48 worktree and recording baseline numbers plus hotspot evidence. Current automated baseline artifacts live under ignored `target/profiling/issue-48/`; summarized results are committed in [CPU hotspot profiling](../features/cpu-hotspot-profiling.md).
- Verify macOS command paths on the maintainer machine; verify Linux commands through documented command syntax and mark any unexecuted Linux profiler steps explicitly if no Linux host is available. Issue #48 baseline includes macOS `sample` stack artifacts for synthetic harnesses plus idle TUI under `/usr/bin/script` PTY with isolated `MC_HOME`, no prompt submission, no provider request, and no `auth.json`.
- Use follow-up optimization PRs to rerun the same before/after commands and compare against the baseline table.

## Open Questions

- Where should long-lived profiling artifacts live: committed summarized docs only, ignored `target/profiling/` outputs, or both?
- Which maintainer hardware/OS should be treated as the first baseline reference for issue #48?
- Should Linux profiler commands be fully executed before this PRD can complete, or is macOS execution plus documented Linux parity acceptable for v1?
- Should the implementation add Criterion benchmarks, plain `cargo test --release` harnesses, standalone examples, or shell scripts for the synthetic scenarios?
- What threshold makes a hotspot worth follow-up optimization: sample percentage, wall-time delta, idle CPU percentage, or user-visible TUI responsiveness?

## Revision History

- 2026-06-14: Updated after ADR-0040; active TachyonFX/TUI effects profiling scope removed and replaced with static Mission Control render/event-drain profiling. Historical issue #48 baseline remains recorded in feature docs where labeled as pre-removal history.
- 2026-05-31: Status moved to Completed after implementation review PASS; delivered crate-private profiling harness, credential-free `scripts/profile_cpu.py`, local SSE/session/rendering fixtures, maintainer workflow docs, macOS `sample` artifacts for synthetic scenarios, non-interactive PTY idle TUI sample artifacts, and verification passes. Physical-terminal idle validation and Linux `perf` execution were not run; PTY/macOS evidence was accepted for issue #48 closure.
- 2026-05-31: Collected macOS `sample` stack artifacts for synthetic scenarios and a non-interactive PTY idle Mission Control TUI baseline with isolated `MC_HOME`; PRD remains Active pending final closure workflow, not evidence gaps.
- 2026-05-31: Status moved to Active for issue #48 implementation start after plan review PASS.
- 2026-05-31: Draft created for issue #48 CPU hotspot profiling workflow.
