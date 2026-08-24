<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/tui KNOWLEDGE BASE

## OVERVIEW
Mission Control Ratatui display shell: worker bridge, event delivery, input actions, display-only reducers, transcript cards, and pure rendering.

## STRUCTURE
```text
src/tui/
├── mod.rs, terminal.rs       # entry, channels, raw/alternate terminal guard
├── worker.rs                 # blocking worker outcome/final-event reconciliation
├── transcript.rs             # sanitizing/wrapping transcript helpers
├── controller/               # actions, event drain, pacing, worker lifecycle
├── events/                   # delivery/backpressure helpers
├── input/                    # terminal events → controller actions
├── render/                   # Ratatui projection and modals
├── sessions/                 # picker/history previews
├── state/                    # display reducers/modal state
└── transcript_cards/         # card projection, copy mapping, visual lines
```

## WHERE TO LOOK
| Need | Path | Signal |
|------|------|--------|
| Lifecycle/channel | `mod.rs`, `terminal.rs`, `worker.rs` | Worker completion, cleanup, event setup. |
| Main loop | `controller/` | Drain, action dispatch, redraw pacing, worker ownership. |
| Input | `input/` | Keys/mouse/paste/autocomplete become explicit actions. |
| State/render | `state/`, `render/` | Reducers and deterministic projection. |
| Transcript | `transcript.rs`, `transcript_cards/` | Sanitization, wrapping, activity links. |

## CONVENTIONS
- TUI owns focus, scroll, modals, panes, prompt cursor, toasts, caches, and other presentation state only. Runtime owns execution, auth, replay, and tool truth.
- Workers use blocking threads. Channel capacity is 1024; critical events use bounded sends with saturation reporting, while preview deltas are best effort and may drop.
- The UI drains at most 128 events or 2ms per pass. Final/critical events must reconstruct readable state; preview loss is not execution loss.
- Input/controller use action and reducer boundaries; render consumes state without mutation or side effects. Sanitize text before display.
- Ratatui `TestBackend` verifies state/layout projection, not terminal compatibility or write/flush behavior. TachyonFX is removed; no active effects architecture exists.

## ANTI-PATTERNS
- Do not put provider request shaping, auth, session replay, tool dispatch, or worker execution in TUI projection modules.
- Do not let preview floods block worker completion, mutate state directly from input helpers, or persist focus/layout/render state.
- Do not render unsanitized escape/control sequences, secrets, or raw provider/tool diagnostics.
