# Local-agent tool-card handoff

## Delivery boundary

Explicit `tool.cards` negotiation enables both schema-1 live snapshots and immutable saved cards. Non-rich clients retain the ordered sixteen capabilities, base events and history fields; rich clients gain only the seventeenth capability, fixed descriptor, `tool.card` events and activity part-0 `tool_card` field. [Normative contract](local-agent-tool-cards.md).

Backend retains execution/authentication/tool ownership, approvals, cancellation, scopes and no-replay recovery. No alternate runner, raw-detail endpoint or frontend tool execution. Native Ma-gi migration to supported GPUI Kit remains separate; preserve that repository's existing session-concurrency work before editing it.

## Implementation

| Owner | Responsibility |
| --- | --- |
| `src/local_agent.rs` | Effect-free capability preflight and explicit rich advertisement. |
| `src/output/tool_card.rs` | Shared safe tool meaning; private terminal types and raw maps stay internal. |
| `src/local_agent/tool_cards.rs` | Allowlisted schema-1 objects, sanitized strings, escaped card/core bounds and fixed descriptor. |
| `src/local_agent/turns/cards.rs` | Run-scoped UUIDs, hierarchy, revisions, retained final facts, reserved terminal budgets and critical delivery. |
| `src/local_agent/tool_cards/history.rs` | Exact saved call/result attachments, Code Mode parents, delegated summaries and incremental bounded selection. |
| `src/local_agent/sessions.rs` | Immutable IDs/pages and whole-entry byte accounting, including cards and JSON escaping. |
| `src/sessions/tool_display.rs` | Versioned sanitized applied previews joined by unique result display ID, never adjacency. |
| `src/agent/{tool_lifecycle,session_persistence}.rs` | Required execution result first, then bounded display append through existing owned persistence. |
| `src/tui/sessions/history.rs` | Display-only preview hydration before shared tool normalization. |

### Live ordering and budgets

- One mapped UUID enhances each existing base activity. Explicit parent IDs resolve children arriving first; no slash parsing or guessed task attachment. Cycles/excess depth are omitted. Task IDs identify nearest observed delegated task.
- Repeated starts/finishes do not duplicate lifecycle frames. Unknown pre-start detail is ignored. Pending detail cannot replace terminal detail. Failed finish without result detail waits for detail/drain before its first rich final, preserving observed cancellation without reversing an emitted outcome.
- Input persistence and preceding assistant reconciliation precede activity/card delivery. Drain closes intake, reconciles assistant content, finalizes admitted cards from observed results or unknown outcome, then emits service-owned `run.finished`. No fabricated base finish or rollback.
- Reserve 4096 initial and 4096 terminal cores: 8192 slots/16 MiB. Optional replacements use another 8192 slots/16 MiB. Retained selected cards total at most 8 MiB; unused identity cores remain reserved. One hash/card suppresses duplicates; no revision log or raw-detail retention.
- At most 4096 projected identities and 4096 excluded source identities, each bounded in length. Select 32 child references and eight parent edges. Detail updates refresh only changed card and its parent; new identities also resolve earlier ancestry.
- Subagent progress uses observed finished tasks and validated source totals. Code Mode uses host-owned execution counts/mutation evidence; unavailable telemetry stays absent. Unclassified previews/reasoning do not cross the boundary.
- Every enqueued card uses existing critical delivery. Optional detail may reduce to explicit omissions; changed safety/effect facts must deliver or fail visibly. Existing 32-event/32-frame queues and 2000 ms absolute output/critical-delivery deadlines remain unchanged. Disconnect can prevent final delivery; unfinished client cards stay uncertain, never replayed.

### Saved projection and persistence

Saved card IDs equal activity message IDs within immutable history revision. Pair by exact chronological call/result indices; ambiguous outstanding duplicate call IDs receive a null attachment. Code Mode ancestry uses turn-scoped source IDs; delegated task summaries use validated calls and unique result task IDs. Missing child-session detail is `not_recorded`, not a filesystem lookup or invented activity history.

Sanitized summary parts and nullable card fields are measured with the same chunk iterator used for delivery. Bound selected cards incrementally against remaining whole-projection budget, reduce optional detail before freezing, and fail if required facts cannot fit. Existing 8 MiB/10,000-part snapshot and 32,768-byte/100-entry page limits include rich data. Mutation invalidates revision stickily.

`tool_applied_preview` follows its required tool result and stores schema version, sanitized diff and truncation flag: at most 8192 serialized bytes, 128 lines and 1024 UTF-8 bytes/line. It consumes existing owned append/storage budgets: ordinary display appends have an 8 MiB/run allowance under the replay ceiling; Code Mode uses its existing nested-history allowance. Duplicate, malformed, missing or mismatched previews remain unavailable. `ToolResult.display` remains excluded from serialization; display events remain excluded from provider replay. Preview append failure preserves required execution evidence, emits existing persistence degradation and never triggers replay. Partial operations without actual applied-preview source remain explicitly `not_recorded`.

## Acceptance evidence and limits

[Recorded #864 process observations](../archive/local-agent-tool-cards-864-observations.md) pin executable hashes, source state, identities, ordering, counts, deadline failure and cleanup. They cover all shared adapter families, nested Code Mode/delegation, base-only compatibility, real partial edit, timeout, cancellation, stopped output, disconnect and active shutdown. Saved observations include applied diff, mapped parents/tasks, unavailable partial detail and bounded pages. No live provider credentials or native frontend were used.

These bounded observations do not establish exhaustive races/maximum-capacity behavior, native rendering/input/accessibility, Linux execution or cross-repository parity. Broader #865 storage acceptance, including injected display-append failures and all historical corruption combinations, remains separately reviewable; this delivery does not claim that issue closed.

Required checks: `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `git diff --check`. Regenerate site docs with `python3 scripts/build_site_docs.py`. Compilation is not runtime evidence; no correctness tests, test CI or retained replacement scripts.
