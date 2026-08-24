<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/subagents KNOWLEDGE BASE

## OVERVIEW
Bounded child-agent runtime: task dispatch, identity profiles, child cwd/session/activity isolation, worker scheduling, cancellation, and output truncation.

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Dispatch/limits | `mod.rs`, `dto.rs` | Depth gate, task/result DTOs, max tasks/concurrency. |
| Config/cwd | `config.rs`, `cwd.rs` | Inherited runtime and canonical child path policy. |
| Profiles | `profiles.rs` | `$MC_HOME/subagents/*.md`, validated ids, prompt metadata. |
| Scheduling | `scheduler.rs` | Stable `gN` ids, bounded workers, cancellation. |
| Child run | `worker.rs` | Runner/provider/session setup and bounded result. |
| Activity | `activity.rs` | Parent batch → task → assistant/tool tree. |

## CONVENTIONS
- Hard bounds: at most 10 tasks, 4 concurrent workers, and default depth 2. Check depth before scheduling and inherit parent safety, cwd, hooks, cancellation, tools, and subagent limits.
- Resolve child cwd through `resolve_child_cwd`: canonicalize first, then apply parent/root policy. Do not use path strings as a safety check.
- Identity is opt-in through `SubagentTask.identity`; `agent` is a label/persona only. Profile ids are validated, regular markdown files under `$MC_HOME/subagents`, and non-symlink.
- Keep scheduler result ids stable (`g1`, `g2`, ...). Child sessions live under the subagent root; parent results expose bounded output plus session id/path.
- Preserve activity tree shape and truncation markers while reporting streamed progress. Parent cancellation must reach provider, tool, and worker loops.

## ANTI-PATTERNS
- Do not widen cwd/root access, task/concurrency/depth/time/output limits, or tool exposure to make a child succeed.
- Do not auto-select identities from labels, descriptions, or filenames; do not treat identity and persona as interchangeable.
- Do not follow profile symlinks, expose raw child output, or route child hooks/tools outside inherited safety boundaries.
- Do not let a child bypass the parent's cancellation or semantic-progress timeout.
- Do not persist child display state or provider-local secrets in the parent result.
- Do not add public API from this bounded internal module without external-use evidence.
- Keep result truncation markers stable for parent rendering and follow-up decisions.
