<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# ALWAYS READ THESE FILE(S)
- @../../../../AGENTS_CUSTOM.MD

# src/workspace KNOWLEDGE BASE

## OVERVIEW
Workspace submodules for aggregate Git/worktree status and tab/pane tree operations; the public `Workspace` façade remains in `src/workspace.rs`.

## STRUCTURE
- `aggregate.rs`: groups workspaces by checkout/worktree identity and shared status.
- `tab.rs`: tab state, pane tree ownership, focus, split, close, and runtime handoff helpers.
- `src/workspace.rs`: public workspace lifecycle, IDs, Git status, and façade methods.
- `src/layout.rs`: BSP geometry and pane navigation used by tabs.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change tab/pane operations | `tab.rs`, `src/layout.rs` | Preserve focus, split ratios, and runtime ownership. |
| Change workspace identity | `src/workspace.rs`, `aggregate.rs` | Root CWD and Git/worktree grouping define display identity. |
| Change Git refresh | `src/workspace.rs`, `aggregate.rs` | Keep cached ahead/behind results bounded and keyed to refs. |
| Change persistence | `src/persist/`, `src/workspace.rs` | Saved structure and compact live IDs are different contracts. |

## CONVENTIONS
- Keep pane trees and workspace membership deterministic; renumber only where the live-ID contract requires it.
- Close, move, split, and handoff paths must preserve the active tab and focused pane invariants.
- Reuse layout geometry for navigation and UI hit testing rather than duplicating rectangle math.
- Keep Git/worktree probing outside pure tab/tree mutation where an existing cache or worker path applies.

## ANTI-PATTERNS (THIS PROJECT)
- Do not treat compact workspace, tab, or pane IDs as durable identifiers.
- Do not mutate a pane tree without updating focus, runtime registry, and persistence consequences.
- Do not start ad hoc Git processes from render or input code.
- Do not close or release a runtime before the ownership/handoff path has committed.
