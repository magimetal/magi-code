<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/tui KNOWLEDGE BASE

## OVERVIEW
Opt-in ratatui Mission Control UI. It renders transcript/activity/prompt state while provider, tool, session, and classic shell semantics remain outside the UI layer.

## STRUCTURE
```
src/tui/
├── mod.rs       # app loop, worker thread, channel policy
├── state.rs     # display-only reducer/state
├── render.rs    # layout/widgets/panes
├── input.rs     # key handling and command submission
├── events.rs    # TUI event helpers/tests
└── terminal.rs  # alternate-screen/raw-mode guard
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Run lifecycle | `mod.rs` | `run_tui`, `MissionControlApp`, worker spawn, event drain. |
| Backpressure | `mod.rs` | Critical events use bounded wait; high-volume deltas are best effort. |
| Display reducer | `state.rs` | Transcript/activity/detail scroll and selected activity text. |
| Layout/rendering | `render.rs` | Pane geometry, visible nodes, detail/help rendering. |
| Keyboard/mouse | `input.rs`, `mod.rs` | Prompt focus, activity focus, help, scrolling. |
| Terminal cleanup | `terminal.rs` | Raw mode / alternate screen guard. |

## CONVENTIONS
- TUI is opt-in only: `--tui`; classic print/shell output must not route through ratatui.
- TUI lifecycle/render state is display-only and must not enter JSONL sessions or provider payloads.
- Critical final events reconcile dropped best-effort streaming deltas.
- Use synchronous threads/channels already present; no Tokio.
- Keep render state serially testable; reducer tests belong near `state.rs`/`events.rs`.

## ANTI-PATTERNS
- Do not persist box drawing, focus markers, expansion state, elapsed labels, or TUI-only transcript boundaries.
- Do not block provider/tool execution on high-volume preview deltas.
- Do not stream hidden reasoning, raw SSE payloads, auth headers, tokens, API keys, or account ids.
- Do not increase subagent task/concurrency/nesting limits for prettier activity trees.
- Do not claim real terminal validation from unit tests alone.
