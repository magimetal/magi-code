<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/tui KNOWLEDGE BASE

## OVERVIEW
Opt-in Mission Control ratatui layer. Displays transcript, activity tree/detail, prompt editor, autocomplete, modals, status, theming, and rendered Markdown/code without owning provider/session semantics.

## STRUCTURE
```text
src/tui/
├── mod.rs terminal.rs worker.rs      # lifecycle, terminal guard, blocking worker
├── state/                            # display-only reducer state
├── input/                            # keybindings, prompt editor, autocomplete, mouse/clipboard
├── render/                           # pane rendering and transcript/activity projection
├── events/                           # delivery/backpressure contracts
├── sessions/ screens/                # session switcher and startup screens
└── effects.rs theme.rs toast.rs      # visual-only behavior
```

## WHERE TO LOOK
| Task | Location | Notes |
|------|----------|-------|
| App lifecycle | `mod.rs`, `terminal.rs`, `worker.rs` | `run_tui`, terminal cleanup, runtime bridge. |
| Display state | `state/`, `activity.rs`, `transcript.rs` | Reducers and local UI state only. |
| Input/keymap | `input/`, `prompt.rs` | Prompt editing, slash/file/skill autocomplete, cancel, selection/copy. |
| Rendering | `render/`, `layout.rs`, `theme.rs`, `toast.rs` | Pane geometry, cards, status/help text, Matrix styling. |
| Events | `events/` | Critical delivery vs droppable preview deltas. |
| Shared markdown | `../rendering/`, `render/transcript.rs`, `render/activity.rs` | Presentation projection only. |

## CONVENTIONS
- `MissionControlState` fields are display-only; never serialize into JSONL or provider messages.
- Critical events: user prompt, assistant final, tool lifecycle/result, errors, `Done`, model/login/logout/skills/session/system-prompt results, run-finished status.
- Preview deltas may drop; final events must reconstruct readable state.
- Keep provider work on existing blocking worker/thread/channel path.
- Status text is operational UI contract: terse and truthful.
- Shell/tool previews expose sanitized final output only; no raw control sequences or secret-bearing payloads.

## ANTI-PATTERNS
- Do not make TUI required for print mode, shell mode, sessions, tools, providers, skills, or slash commands.
- Do not persist focus, expansion, scroll offsets, cursor blink, layout boxes, help visibility, toast state, elapsed labels, or modal selection state.
- Do not let preview floods block provider/tool progress or starve final reconciliation.
- Do not leak hidden reasoning, raw SSE, auth headers, API keys, OAuth tokens, auth codes, account ids, or unsanitized controls.
