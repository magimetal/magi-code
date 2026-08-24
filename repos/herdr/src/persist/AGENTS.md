<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../../AGENTS_CUSTOM.MD`-->
# src/persist

## OVERVIEW
Session JSON snapshots, optional recent ANSI history, restore, and live-handoff imports.

## STRUCTURE
- `snapshot.rs`: serializable session/workspace/tab/pane/layout types and format versioning.
- `restore.rs`: rebuilds workspaces, terminal state, fresh shells, history, and native agent resume plans.
- `io.rs`: paths, atomic temporary-file replacement, load/parse, and cleanup.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Change saved fields | `snapshot.rs` | Update serialization, defaults, parser compatibility, and restore together. |
| Change restore behavior | `restore.rs` | Preserve saved layout/CWD/labels and handle failed pane starts explicitly. |
| Change disk writes | `io.rs` | Keep temp-file replacement, symlink target handling, and cleanup behavior. |
| Change live import | `restore.rs`, `src/server/handoff.rs` | Distinguish fresh-shell restore from FD/runtime handoff. |

## CONVENTIONS
- `session.json` stores durable workspace structure; `session-history.json` is optional recent screen history.
- Snapshot version is explicit (`SNAPSHOT_VERSION`); newer unsupported files are ignored rather than guessed.
- Restored panes normally start fresh shells in saved CWDs, with native agent resume only when the saved session identity is valid and enabled.
- Do not serialize ephemeral TUI focus/layout/render state that is not part of the session contract.
- Keep tests for legacy snapshot parsing, history limits, duplicate agent sessions, and restore failures.

## ANTI-PATTERNS (THIS PROJECT)
- Do not write session JSON directly in a second format or bypass the temp-and-rename path.
- Do not silently reinterpret a newer snapshot version.
- Do not restore the same native agent session into multiple panes.
- Do not treat a handoff FD as a normal fresh PTY or release it before import ownership is committed.
