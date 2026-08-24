<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/render KNOWLEDGE BASE

## OVERVIEW
Pure Ratatui projection for Mission Control panes, modals, transcript cards, activity details, prompt input, and redacted display text.

## WHERE TO LOOK
| Need | Path | Signal |
|------|------|-------|
| Render entry | `mod.rs` | `draw`, pane dispatch, modal geometry, shared helpers. |
| Transcript | `transcript.rs` | Visible lines, scroll labels, context title, selection. |
| Activity | `activity.rs` | Tree rows, detail lines, roles, redaction. |
| Prompt | `prompt.rs` | Wrapping, cursor/selection, bash styling, autocomplete overlay. |
| Header/tests | `header.rs`, `tests/`, `primary_agent_render_tests.rs` | Status/help and TestBackend projection. |

## CONVENTIONS
- Render functions consume `&MissionControlState` and `Rect`; no mutation, event application, channel sends, or worker/provider calls.
- Keep same state + same rect deterministic. Guard zero-size panes and use saturating coordinate/wrap/scroll arithmetic.
- Use shared styles/helpers and display/rendering roles for markdown, code, diff, activity, and transcript text. Redact before spans, modals, toasts, details, and snapshots.
- Keep transcript projection windowed. Selection/cursor math respects graphemes and display columns; prompt rendering owns visual cursor only.
- TestBackend tests prove layout/labels/projection, not real TTY compatibility, throughput, or flush behavior.

## ANTI-PATTERNS
- Do not mutate state, persist layout/focus/scroll/cursor/modal/cache data, or call provider/tool/session/config/worker code.
- Do not render secrets, unredacted URLs, raw control sequences, or duplicate wrapping/card logic across panes.
- Do not reintroduce TachyonFX or an effects-driven runtime path; effects are not an active architecture.
- Do not add broad abstractions for one pane; keep widget helpers local until reused.
- Keep widget helpers local until reused; projection changes should remain easy to test with bounded state.
- Render timing or backend behavior requires evidence beyond TestBackend snapshots.
- Preserve shared display roles instead of embedding domain parsing in a pane.
