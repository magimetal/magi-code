# src/tui agent guide

## Overview

Mission Control is the Ratatui display shell: a worker bridge, bounded event delivery, semantic input, display-only state, transcript projections, and pure rendering.

## Structure

```text
src/tui/
├── mod.rs, terminal.rs       # entrypoints, channels, terminal guard, panic restore
├── worker.rs                 # blocking worker outcomes and final-event reconciliation
├── autocomplete.rs           # shared completion candidates and state
├── selection.rs              # shared prompt/transcript selection positions
├── transcript.rs             # text sanitizing, wrapping, and cell mapping helpers
├── transcript_projection.rs  # selection-aware visible transcript window
├── controller/               # action dispatch, event drain, pacing, worker lifecycle
├── events/                   # bounded delivery and backpressure policy
├── input/                    # terminal events and completion sources → actions
├── state/                    # display reducers and modal state
├── render/                   # Ratatui projection and modals
├── sessions/                 # picker/history display projection
└── transcript_cards/         # card model, projection, visual lines, and copy mapping
```

## Where to look

| Need | Path | Signal |
| --- | --- | --- |
| Runtime/display boundary | `mod.rs`, `terminal.rs`, `worker.rs` | Session setup, event types, terminal cleanup, and worker reconciliation. |
| Main loop | `controller/` | Drain budget, action dispatch, redraw pacing, and worker ownership. |
| Input and selection | `input/`, `autocomplete.rs`, `selection.rs` | Keys/mouse/paste become actions; shared completion and selection models. |
| State and rendering | `state/`, `render/` | Reducers consume normalized events; render is a pure projection. |
| Transcript display | `transcript_projection.rs`, `transcript_cards/`, `transcript.rs` | Windowed cards, selection overlay, wrapping, sanitization, and copy mapping. |

## Local conventions

- TUI owns focus, scroll, modal, cursor, selection, toast, cache, and layout state only. Runtime owns execution, auth, replay, and tool truth.
- Workers remain blocking threads. The event channel is bounded at 1024; critical/final events report saturation and preview traffic may drop. Drain at most 128 events or 2ms per pass.
- Input/controller use action and reducer boundaries. `transcript_projection.rs` coordinates selection-aware display; card modules provide card/line primitives, while projection helpers stay private to card projection.
- Render functions consume state without mutation or side effects. Sanitize and redact before display, copy, snapshots, or modal details.

## Boundaries

- Do not put provider shaping, auth, session replay, tool dispatch, or worker execution in TUI projection modules.
- Do not persist focus, layout, selection, scroll, modal, cursor, or render-cache state.
- TestBackend proves projection/layout behavior only; do not use it as physical-terminal evidence.
