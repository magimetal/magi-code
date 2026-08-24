<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../../AGENTS_CUSTOM.MD`-->
# src/app/api

## OVERVIEW
Implements the socket API's workspace, tab, pane, agent, integration, and worktree operations against `App`.

## STRUCTURE
- `agents.rs`: agent listing, focus, rename, start, and reported state operations.
- `panes.rs`: split, swap, zoom, focus, resize, read, input, metadata, and lifecycle operations.
- `tabs.rs`, `workspaces.rs`, `worktrees.rs`: container and Git worktree operations.
- `integrations.rs`: integration commands exposed through the API.
- `responses.rs`: success/error JSON encoding shared by handlers.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Add a pane method | `panes.rs` | Resolve public IDs, apply CWD/size rules, and return schema responses. |
| Add a workspace/tab method | `workspaces.rs`, `tabs.rs` | Keep focus and compact public IDs consistent. |
| Change worktree API behavior | `worktrees.rs` | Validate absolute paths and preserve managed-worktree safety. |
| Change response shape | `responses.rs`, `src/api/schema.rs` | Update both encoding and API tests. |

## CONVENTIONS
- Handlers translate typed schema params into app/state operations; they do not own the wire server.
- Return stable machine-readable error codes rather than leaking internal errors as ad hoc strings.
- Resolve current workspace/tab/pane IDs through the app helpers; IDs can compact after closes.
- Emit API events only after the state/runtime operation has reached the correct point.
- Keep operations testable through the local socket integration tests.

## ANTI-PATTERNS (THIS PROJECT)
- Do not guess that an old public pane ID still identifies the same pane.
- Do not bypass path validation, workspace focus rules, or terminal runtime lifecycle.
- Do not duplicate schema definitions in handlers.
- Do not perform long blocking work on the app event loop when an existing worker/event path exists.
