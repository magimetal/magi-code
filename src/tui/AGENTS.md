<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/tui KNOWLEDGE BASE

## OVERVIEW
Opt-in Mission Control ratatui layer. It displays transcript, activity tree, detail, prompt editor, autocomplete, status, Matrix theme, and Markdown/code rendering without owning provider/session semantics.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| App lifecycle | `mod.rs`, `terminal.rs` | `run_tui`, worker thread, terminal guard cleanup. |
| Display state | `state.rs` | Reducer for transcript/activity/prompt/autocomplete; display-only. |
| Input/keymap | `input.rs`, `keybindings.rs`, `prompt.rs` | Prompt editing, navigation, autocomplete, tree/detail controls. |
| Rendering | `render.rs`, `render_*`, `layout.rs`, `theme.rs` | Pane geometry, status/help text, Matrix style. |
| Events/backpressure | `events.rs`, `mod.rs` | Critical events use timeout; high-volume deltas may drop. |
| Markdown/code | `rendering/` via `render_activity.rs`, `render_transcript.rs` | Reusable terminal markdown/syntax highlighting. |

## CONVENTIONS
- `MissionControlState` fields are display-only; never serialize into JSONL or provider messages.
- Critical events: user prompt, assistant final, tool lifecycle/result, errors, `Done`, and run-finished status must not be lossy.
- Preview deltas may drop; final events must reconstruct readable state.
- Keep provider work on existing blocking worker/thread/channel path.
- Status text is operational UI contract: terse and truthful.
- Shell/tool previews expose sanitized final output only; no raw control sequences or secret-bearing payloads.
- Unit-test reducers/rendering where possible; manual real-TTY visual smoke remains separate evidence.

## ANTI-PATTERNS
- Do not make TUI required for print mode, shell mode, sessions, tools, providers, or slash commands.
- Do not persist focus, expansion, scroll offsets, cursor blink, layout boxes, help visibility, or elapsed labels.
- Do not let preview floods block provider/tool progress or starve final reconciliation.
- Do not leak hidden reasoning, raw SSE, auth headers, API keys, OAuth tokens, account ids, or unsanitized controls.
- Do not increase channel capacity, subagent limits, nesting, or event-drain loops just to make the tree prettier.
- Do not treat autocomplete as execution authority; execution still belongs to `mod.rs`/shell command contracts.
