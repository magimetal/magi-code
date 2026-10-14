# Local-agent tool-card handoff

Historical handoff record. Use the [current protocol](../features/local-agent-protocol.md) for implementation.

## Delivery boundary

Explicit `tool.cards` negotiation enables both schema-1 live snapshots and immutable saved cards. Non-rich clients retain the ordered sixteen capabilities, base events and history fields; rich clients gain only the seventeenth capability, fixed descriptor, `tool.card` events and activity part-0 `tool_card` field. [Normative contract](../features/local-agent-tool-cards.md).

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

### Bash notice selection

`src/output/tool_card/bash_notices.rs` selects four fixed public notices for both Mission Control metadata and schema-1 wire `results` rows. Exact labels, status mapping, null semantics and first-32-entry inference bounds: [public Bash notices](../features/local-agent-tool-cards.md#public-bash-notices). Consumers use row labels, without parsing terminal prose or inspecting raw metadata. No paths, private assessments or verified-effect claims enter notice values.

Live metadata updates merge notices without replacing output blocks or terminal facts. Bounded per-entry state retains two allowlisted protection labels across core reduction and aggregate omission counts across partial updates, separate from ordinary output-row omissions. Saved projection uses recorded result metadata, not ephemeral-only facts or current files. No new persistence record or provider-facing output is added.

Execution notices use shared typed `Results` rows separately from protection/tracking metadata. [Bash execution contract](../features/local-agent-tool-cards.md#bash-execution-notices) defines timeout/truncation/cleanup independence, bounded failure selection, retained sanitized count scope and preserved safety/exit facts during core reduction. Live and exact saved projection normalize same result metadata; no display persistence or provider replay changes.

### Resource-operation facts

[Exact resource labels/count semantics](../features/resource-operation-card-facts.md) reuse schema-1 Results/Resources for Read, Grep, AST Grep, Find and List Files. Shared selection preserves null versus zero and separates returned/seen/exact totals, scan completeness and retained display completeness. Selected display-only reports persist alongside required results; both history consumers restore them without replay or current-file lookup.

### Live ordering and budgets

- One mapped UUID enhances each existing base activity. Explicit parent IDs resolve children arriving first; no slash parsing or guessed task attachment. Cycles/excess depth are omitted. Task IDs identify nearest observed delegated task.
- Repeated starts/finishes do not duplicate lifecycle frames. Unknown pre-start detail is ignored. Pending detail cannot replace terminal detail. Failed finish without result detail waits for detail/drain before its first rich final, preserving observed cancellation without reversing an emitted outcome.
- Input persistence and preceding assistant reconciliation precede activity/card delivery. Drain closes intake, reconciles assistant content, finalizes admitted cards from observed results or unknown outcome, then emits service-owned `run.finished`. No fabricated base finish or rollback.
- Reserve 4096 initial and 4096 terminal delivery cores: 8192 slots/16 MiB. Optional replacements use another 8192 slots/16 MiB. Actual retained cards total at most 8 MiB; future identities reserve delivery, not nonexistent retained cards. Admission can release older optional detail before final replacement. One hash/card suppresses duplicates; no revision log or raw-detail retention.
- At most 4096 projected identities and 4096 excluded source identities, each bounded in length. Select 32 child references and eight parent edges. Detail updates refresh only changed card and its parent; new identities also resolve earlier ancestry.
- Subagent progress uses observed finished tasks and validated source totals. Code Mode uses host-owned execution counts/mutation evidence; unavailable telemetry stays absent. Unclassified previews/reasoning do not cross the boundary.
- Every enqueued card uses existing critical delivery. Optional detail may reduce to explicit omissions; changed safety/effect facts must deliver or fail visibly. Existing 32-event/32-frame queues and 2000 ms absolute output/critical-delivery deadlines remain unchanged. Disconnect can prevent final delivery; unfinished client cards stay uncertain, never replayed.

### Saved projection and persistence

Saved card IDs equal activity message IDs within immutable history revision. Pair by exact chronological call/result indices in turn and top-level/Code Mode parent scope. Duplicate identities, even after completed results, receive null rich attachments; mismatched required tool names reject exact open atomically. Code Mode ancestry requires an earlier unambiguous Code Mode call; delegated task summaries use validated calls and unique result task IDs. Missing child-session detail is `not_recorded`, without filesystem lookup or invented activity history.

Sanitized summary parts and nullable card fields are measured with the same chunk iterator used for delivery. Bound selected cards incrementally against remaining whole-projection budget, reduce optional detail before freezing, and fail if required facts cannot fit. Existing 8 MiB/10,000-part snapshot and 32,768-byte/100-entry page limits include rich data. Mutation invalidates revision stickily.

`tool_applied_preview` follows its required execution result and stores schema version, sanitized diff and truncation flag: at most 8192 serialized bytes, 128 lines and 1024 UTF-8 bytes/line. Redact multiline secrets before selection; feed identical selected source to live and reopened adapters. Unique result display ID, session, parent and sequence join records. Ordinary display appends have an 8 MiB/run allowance under the replay ceiling; Code Mode uses its existing nested-history allowance. Duplicate, malformed, missing or mismatched previews remain unavailable. Raw `ToolResult.display` stays excluded from serialization/deserialization, and preview events stay excluded from provider replay. Append failure clears unpersisted live preview, preserves execution evidence, emits persistence degradation and never triggers replay. Partial Hash Edit retains only observed committed previews; incomplete move effects cannot promote attempted patches. Both Mission Control and local-agent hydration consume the same display records. [Storage contract](../features/local-agent-tool-cards.md#display-only-session-records).

## Acceptance evidence and limits

[Recorded #864 process observations](./local-agent-tool-cards-864-observations.md) pin executable hashes, source state, identities, ordering, counts, deadline failure and cleanup. They cover all shared adapter families, nested Code Mode/delegation, base-only compatibility, real partial edit, timeout, cancellation, stopped output, disconnect and active shutdown. Saved observations include applied diff, mapped parents/tasks, unavailable partial detail and bounded pages. No live provider credentials or native frontend were used.

[Recorded #865 history observations](./local-agent-tool-card-history-865-observations.md) pin final Rust patch and executable hashes, actual successful/partial/bounded/redacted edit parity, a display-append failure after effects, independent exact reopen, legacy/corrupt/scoped source records, paged UTF-8 escaping, stale/duplicate refusals and unchanged attachment. [Selected real edit-card data](../features/local-agent-traces/tool-card-history.json) accompanies the process report. No correctness scripts or tests are retained.

[Recorded #870 saved/native observations](./bash-notices-870-observations.md) publish actual `history.page` cards and corresponding Mission Control replay rows for nine sanitized sources, including limited/unsupported inference and legacy absence. [#870 live acceptance observations](./bash-notices-870-live-observations.md) add normal-runner `tool.card` frames, independent exact reopen, actual completed/skipped/timed-out tracking, owning approvals/denial, cancellation, base-only compatibility, and live/replayed Mission Control. Source revision, executable hashes, limits and incidents are pinned; installed package version alone does not identify notice support.

[#871 execution-notice observations](./bash-execution-871-observations.md) publish pinned backend-produced final frames and independently reopened pages for concurrent timeout/truncation/cleanup/failure, non-timeout limits, failed exit 0, empty success and exit 7. Exact Mission Control replay shows corresponding notices and outcome marks. Portable sanitized artifacts and supported no-generation history observation path accompany source/executable provenance. Ma-gi 320/default/larger rendering remains consumer acceptance, not a backend build claim.

[#875 resource-fact observations](./resource-facts-875-observations.md) include stage-pinned original live/saved envelopes and Mission Control excerpts for Read, Grep, AST Grep, Find and List Files. Counts, nulls, timeout intervention, synthetic legacy sources and tool/run outcome differences are recorded separately. Ma-gi resource-card acceptance remains separate.

These bounded observations do not establish exhaustive races/corruption combinations, maximum-capacity exhaustion, uncertain filesystem append outcomes, Linux execution, live remote-provider assessment quality or Ma-gi frontend acceptance. Native #870 rendering and denial were observed only within recorded isolated scope. Ma-gi migration and existing session-concurrency work remain separate and untouched.

Required checks: `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `git diff --check`. Regenerate site docs with `python3 scripts/build_site_docs.py`. Compilation is not runtime evidence; no correctness tests, test CI or retained replacement scripts.
