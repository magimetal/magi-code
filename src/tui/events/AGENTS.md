<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../../AGENTS_CUSTOM.MD`-->
# src/tui/events KNOWLEDGE BASE

## OVERVIEW
TUI event delivery helpers. They define bounded channel behavior for runtime output, activity, control, worker completion, and best-effort preview traffic.

## STRUCTURE
```text
src/tui/events/
├── mod.rs       # event types/facade and channel-facing helpers
└── delivery.rs  # critical/best-effort send and saturation behavior
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Delivery policy | `delivery.rs` | Bounded send, cancellation/disconnect, saturation reporting. |
| Event boundary | `mod.rs` | Runtime-to-display event variants and helper API. |
| Callers | `../worker.rs`, `../controller/drain.rs` | Worker emission and UI application. |

## CONVENTIONS
- Keep the channel bounded at 1024. Critical/final/control events use the reporting send path; preview deltas and transient activity may use best effort/drop behavior.
- Preserve disconnect/cancellation outcomes and never turn preview saturation into provider/tool blocking.
- Event payloads are normalized, bounded, and redacted at their owning boundary. Display state reconstructs from final/critical events.
- Keep delivery synchronous with the blocking worker architecture; no async event side-channel.
- Add focused tests for full queues, receiver disconnect, cancellation, critical ordering, and preview drops.

## ANTI-PATTERNS
- Do not use unbounded queues, busy-wait on a full channel, or drop final worker reconciliation silently.
- Do not place provider request shaping, session persistence, tool dispatch, or render logic in delivery helpers.
- Do not send secrets, raw control sequences, or unbounded tool/provider content as TUI events.
