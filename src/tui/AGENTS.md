<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/tui KNOWLEDGE BASE

## OVERVIEW
Opt-in Mission Control ratatui layer: display transcript, activity tree, detail, prompt, autocomplete, and status without owning provider/session semantics.

## STRUCTURE
```
src/tui/
├── mod.rs       # terminal app loop, run worker, /new handling, channel drain, mouse routing
├── events.rs    # OutputSink/ActivitySender bridge and event criticality
├── state.rs     # display-only reducer, transcript/activity/prompt/autocomplete state
├── input.rs     # keymap, prompt editing, autocomplete, tree/detail navigation
├── render.rs    # pane layout, widgets, popup/help/status text
└── terminal.rs  # raw mode + alternate-screen guard
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| Start/exit lifecycle | `mod.rs` | `run_tui`, `MissionControlApp::run`, terminal guard ownership. |
| Prompt submission | `mod.rs`, `input.rs` | Reject empty/active-run prompts; worker owns provider call. |
| `/new` execution | `mod.rs`, `state.rs` | Creates a fresh session and clears display state without provider submission. |
| Slash autocomplete | `input.rs`, `render.rs`, `state.rs` | Popup candidates come from `CommandRegistry::list()`. |
| Event backpressure | `mod.rs`, `events.rs` | Critical events use `send_timeout`; preview deltas are best-effort. |
| Final reconciliation | `state.rs` | `AssistantComplete` and `ToolResult` repair dropped streaming deltas. |
| Shell/tool preview | `state.rs`, `render.rs` | Bash/shell detail is final-output preview only. |
| Tree/detail behavior | `state.rs`, `input.rs` | Expansion, selection, failed/running jumps, scroll state. |
| Geometry/render text | `render.rs` | Header/status/help strings and pane proportions. |
| Cleanup failures | `terminal.rs` | Raw mode / alternate screen restoration. |

## CONVENTIONS
- Treat every field in `MissionControlState` as display-only; never serialize it into JSONL or provider messages.
- Preserve critical classifications: user prompt, assistant final, tool lifecycle/result, errors, `Done`, and run-finished status must not be lossy.
- High-volume assistant/tool deltas may drop under pressure; keep final events sufficient to reconstruct readable state.
- Keep provider work on the existing blocking worker/thread/channel path. No Tokio migration for this layer.
- Status text is user-facing operational state; keep it terse and truthful (`running prompt…`, `new session created`, errors).
- Shell previews expose sanitized final output only; avoid live shell streaming as a correctness dependency.
- Reducer/render/input behavior should stay unit-testable without claiming full terminal validation.

## ANTI-PATTERNS
- Do not make TUI required for print mode, shell mode, sessions, tools, providers, or slash commands.
- Do not persist focus, expansion, scroll offsets, cursor blink, layout boxes, help visibility, or elapsed labels.
- Do not let preview floods block provider/tool progress or starve final reconciliation events.
- Do not leak hidden reasoning, raw SSE, auth headers, API keys, OAuth tokens, account ids, or unsanitized control sequences.
- Do not increase channel capacity, subagent limits, nesting, or event-drain loops just to make the tree prettier.
- Do not treat autocomplete as execution authority; command execution still lives in `mod.rs`/shell command contracts.
- Do not duplicate README-level CLI guidance here; this file is only for `src/tui/` work.
