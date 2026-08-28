# src/subagents agent guide

## Overview

This subsystem runs bounded child agents with task dispatch, identity profiles, isolated cwd/session/activity state, worker scheduling, cancellation, and truncated results.

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Dispatch and limits | `mod.rs`, `dto.rs` | Task/result DTOs, depth checks, and task/concurrency caps. |
| Inherited runtime | `config.rs`, `cwd.rs` | Parent settings, canonical child paths, and safety inheritance. |
| Profiles | `profiles.rs` | `$MC_HOME/subagents/*.md`, id validation, filtering, and prompt metadata. |
| Scheduling | `scheduler.rs` | Stable `gN` ids, bounded workers, waiting, and cancellation. |
| Child execution | `worker.rs` | Runner/provider/session setup and bounded result assembly. |
| Activity and output | `activity.rs`, `output_schema.rs` | Parent batch/task trees, structured output, and truncation. |
| Regression coverage | `tests/` | Split tests for activity, cwd, hooks, identity, nesting, scheduling, serialization, and workers. |

## Local conventions

- Hard bounds are at most 10 tasks, 4 concurrent workers, and default depth 2. Check depth before scheduling and inherit parent safety, cwd, hooks, cancellation, tools, and subagent limits.
- Resolve child cwd with `resolve_child_cwd`: canonicalize first, then apply parent/root policy. Do not use path strings as a safety check.
- Identity is opt-in through `SubagentTask.identity`; `agent` is only a label/persona. Profile files must be regular markdown files under `$MC_HOME/subagents` and must not be symlinks.
- Keep result ids stable (`g1`, `g2`, ...), preserve the activity tree, and keep output/session paths bounded and safe. Parent cancellation must reach provider, tool, and worker loops.

## Boundaries

- Do not widen task, concurrency, depth, time, output, cwd, or tool limits to make a child succeed.
- Do not auto-select identities, expose raw child output, persist display state, or bypass inherited hooks/tools/cancellation.
- Keep result truncation markers stable for rendering and follow-up decisions.
