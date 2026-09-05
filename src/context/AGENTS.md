<!--THIS IS A GENERATED FILE - DO NOT MODIFY DIRECTLY, FOR MANUAL ADJUSTMENTS UPDATE `../../AGENTS_CUSTOM.MD`-->
# src/context KNOWLEDGE BASE

## OVERVIEW
Context assembly and accounting: replay selection, token budgets, in-memory reuse, and provider-visible context limits. Derived context never becomes durable session truth.

## STRUCTURE
```text
src/context/
├── mod.rs       # context types and assembly facade
├── replay.rs    # replay/context item selection and filtering
├── tokens.rs    # token estimates and budget accounting
├── replay_cache.rs # bounded in-memory replay reuse
├── cache.rs     # test-only conversation material for replay checks
└── tests/       # context coverage; no child guide
```

## WHERE TO LOOK
| Need | File | Notes |
|------|------|-------|
| Context boundary | `mod.rs` | Typed context input/output and limits. |
| Replay | `replay.rs` | Session events → valid provider context. |
| Budgets | `tokens.rs` | Token estimates, truncation, and usage accounting. |
| Cache | `replay_cache.rs` | In-memory reuse; source remains session/prompt data. |

## CONVENTIONS
- Filter malformed, local-only, display-only, and disallowed events before provider context; preserve replay ordering and bounded diagnostics.
- Use original durable session data as the replay source. In-memory reuse must invalidate when source or settings change. Normal runs do not read or write disk conversation snapshots; existing snapshots stay untouched.
- Keep token/context budgets explicit, deterministic, and bounded; truncation must not turn partial diagnostics into provider messages.
- Separate provider-visible conversation items from TUI state, hook records, raw tool output, and renderer metadata.
- Add focused tests for ordering, byte/token caps, cache invalidation, and cancellation/failure replay behavior.

## ANTI-PATTERNS
- Do not treat cache metadata as session truth or reserialize malformed events into provider context.
- Do not leak hidden reasoning, credentials, UI state, or unbounded tool output through context assembly.
- Do not change replay ordering or budget rules without agent/provider request tests.
