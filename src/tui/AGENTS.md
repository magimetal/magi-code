<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `AGENTS_CUSTOM.MD`-->
# src/tui KNOWLEDGE BASE

## OVERVIEW
Opt-in Mission Control ratatui layer. Displays transcript, activity tree/detail, prompt editor, slash/file/skill autocomplete, model/login/logout/skills/sessions/system-prompt UI, primary-agent selection, thinking level, status, Matrix theme, and rendered Markdown/code without owning provider/session semantics.

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| App lifecycle | `mod.rs`, `worker.rs`, `terminal.rs` | `run_tui`, worker thread, terminal guard cleanup. |
| Display state | `state.rs`, `state/`, `activity.rs`, `transcript.rs` | Reducer state is display-only. |
| Input/keymap | `input.rs`, `keybindings.rs`, `prompt.rs`, `selection.rs`, `clipboard.rs`, `mouse.rs` | Prompt editing, selection/copy, navigation, cancellation. |
| Rendering | `render.rs`, `render_*`, `layout.rs`, `theme.rs`, `toast.rs` | Pane geometry, status/help text, Matrix style. |
| Events/backpressure | `events.rs`, `event_delivery.rs`, `mod.rs` | Critical events use timeout; high-volume deltas may drop. |
| Autocomplete/modals | `autocomplete*.rs`, `session_commands.rs`, `session_history.rs`, `primary_agent_startup.rs` | Slash, model, auth, skills, sessions, file tags, skill tags, primary agents. |
| Markdown/code | `../rendering/`, `render_activity.rs`, `render_transcript.rs` | Shared renderer; no TUI-only semantics. |

## CONVENTIONS
- `MissionControlState` fields are display-only; never serialize into JSONL or provider messages.
- Critical events: user prompt, assistant final, tool lifecycle/result, errors, `Done`, model/login/logout/skills/session/system-prompt results, and run-finished status must not be lossy.
- Preview deltas may drop; final events must reconstruct readable state.
- Keep provider work on existing blocking worker/thread/channel path.
- Status text is operational UI contract: terse and truthful.
- Shell/tool previews expose sanitized final output only; no raw control sequences or secret-bearing payloads.
- Unit-test reducers/rendering where possible; manual real-TTY visual smoke remains separate evidence.

## ANTI-PATTERNS
- Do not make TUI required for print mode, shell mode, sessions, tools, providers, skills, or slash commands.
- Do not persist focus, expansion, scroll offsets, cursor blink, layout boxes, help visibility, toast state, elapsed labels, or modal selection state.
- Do not let preview floods block provider/tool progress or starve final reconciliation.
- Do not leak hidden reasoning, raw SSE, auth headers, API keys, OAuth tokens, auth codes, account ids, or unsanitized controls.
- Do not increase channel capacity, subagent limits, nesting, or event-drain loops just to make the tree prettier.
- Do not treat autocomplete/modals as execution authority; execution still belongs to `mod.rs`/shell command contracts.
