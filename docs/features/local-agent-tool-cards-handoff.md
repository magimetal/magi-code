# Local-agent tool-card handoff

## Delivery boundary

[Tool-card contract](local-agent-tool-cards.md) defines schema 1 and the required version-1 opt-in policy for [#862](https://github.com/magimetal/magi-code/issues/862). It does not implement or advertise `tool.cards`/`tool.card`. Current source continues to reject that capability before startup. This handoff separates contract agreement from runtime and native acceptance.

Full Ma-gi migration to GPUI Kit's supported Zed-derived GPUI is approved; a pilot-only frontend is not the delivery target. Backend retains execution/authentication/tool ownership and existing cancellation, scopes, approvals and no-replay recovery. This backend contract does not change or validate the native migration.

## Source evidence

Backend baseline: [`cb3b212ea69b059b9a7fd6fb298e5dcba9d1eb85`](https://github.com/magimetal/magi-code/commit/cb3b212ea69b059b9a7fd6fb298e5dcba9d1eb85).

| Owner at baseline | Reviewed fact |
| --- | --- |
| [`src/local_agent.rs`](https://github.com/magimetal/magi-code/blob/cb3b212ea69b059b9a7fd6fb298e5dcba9d1eb85/src/local_agent.rs) | Sixteen unconditional advertised capabilities; required names limited to sixteen; unsupported-name preflight precedes startup. Rich extension is absent. |
| [`src/local_agent/turns/sink.rs`](https://github.com/magimetal/magi-code/blob/cb3b212ea69b059b9a7fd6fb298e5dcba9d1eb85/src/local_agent/turns/sink.rs) | Mapped run-scoped activity IDs; coarse completed/failed projection discards hierarchy and raw previews. Finish closes activity intake; critical events use bounded delivery. |
| [Base contract](local-agent-protocol.md) | Fixed frame/page/snapshot/channel/deadline limits and fail-closed event/enum semantics. Rich projection must remain opt-in. |

Published frontend baseline: [`26a36b29c711f5fdb367e0cebff878d11f32ef4c`](https://github.com/magimetal/ma-gi/commit/26a36b29c711f5fdb367e0cebff878d11f32ef4c).

| Owner at published baseline | Reviewed fact |
| --- | --- |
| [`crates/desktop/src/backend.rs`](https://github.com/magimetal/ma-gi/blob/26a36b29c711f5fdb367e0cebff878d11f32ef4c/crates/desktop/src/backend.rs) | Initialization rejects `capabilities.len() > 16`; first unsupported-extension response triggers a fresh base-only initialization request. Merely appending a seventeenth name breaks this client before rich-event use. |
| [`backend/protocol.rs`](https://github.com/magimetal/ma-gi/blob/26a36b29c711f5fdb367e0cebff878d11f32ef4c/crates/desktop/src/backend/protocol.rs) | Nine required base names and independent bounded version-1 decoder. |
| [`backend/extensions.rs`](https://github.com/magimetal/ma-gi/blob/26a36b29c711f5fdb367e0cebff878d11f32ef4c/crates/desktop/src/backend/extensions.rs) | Four optional extension requests: published total thirteen, leaving room for `tool.cards` without increasing the request-name limit. |

These are bounded source observations retrieved with GitHub CLI, not an executed native-client initialization trace. Published commit links do not establish that Ma-gi's additional uncommitted session-concurrency changes are preserved, committed or remotely reviewable. Reconcile those changes in that repository before implementation; do not overwrite them from the published baseline.

## Implementation ownership

| Issue | Required handoff |
| --- | --- |
| [#863](https://github.com/magimetal/magi-code/issues/863) | Shared `output::tool_card` projection and Mission Control adaptation: [inputs, allowlists and bounds](tool-card-projection.md). Internal types are not wire DTOs. |
| [#864](https://github.com/magimetal/magi-code/issues/864) | Implement explicitly requested advertisement, descriptor validation and bounded live snapshots on the existing runner/worker path. Preserve base IDs, ordering, authoritative finals and terminal budget reservation. Do not advertise partial contract support. |
| [#865](https://github.com/magimetal/magi-code/issues/865) | Implement negotiated immutable history field and bounded display-only applied-diff persistence. Exclude display records from provider replay; preserve append boundaries and truthful missing-data/persistence states. |

`tool.cards` admits the entire live/saved contract. Work can land incrementally while unadvertised; advertisement waits for both projections. No private live-only implementation may claim schema-1 support. A different staged capability requires explicit contract revision, not silent partial behavior.

## Bounded acceptance observations for implementing revisions

Use controlled, disposable process/native sessions with isolated `MC_HOME` and cwd, synthetic/sanitized history and outputs. Record exact source revision and executable SHA-256 with every observation; record client revision and native build identity separately. Capture bounded correlated frames, never credentials/raw personal records. No tests, test CI or retained scripts replacing tests. No live provider workflow without separately authorized bounds.

| Scenario | Required observation, not yet executed |
| --- | --- |
| Unmodified published client, rich-capable backend, thirteen published requests without rich opt-in | Initialization accepted with original sixteen names; no rich descriptor/event/history field. Independently verify actual published decoder, not only backend output. |
| Rich client, unsupported backend | Correlated effect-free refusal; no configuration/auth/filesystem/MCP startup; fresh-ID base fallback exactly once. No prompt/tool replay. |
| Admitted startup failure, timeout/disconnect or duplicate initialization ID | No fallback after admission/uncertainty; duplicate ID never reexecutes startup/work. |
| Interleaved assistant segments and nested tools | Existing activity placement enhanced once; preserved mapped parent/task identity; parent missing/omitted explicit; immutable replacements and no cards after terminal. |
| Successful, failed, cancelled, interrupted and unknown tools; partial applied edits | Precise typed outcomes and change states, no rollback inference or outcome derived from summary strings. Every unfinished card finalized before run terminal when transport permits. |
| Escaping-heavy preview, oversize string/diff/children, maximum bounded run | Serialized-byte accounting includes escaping/envelopes; optional detail explicitly unavailable/truncated; reserved terminal safety/outcome facts deliver or fail visibly. |
| Slow/closed output, cancellation during projection/persistence | Existing queue/deadline bounds; no silent authoritative drops, unbounded side queue, UI-thread work or tool replay. |
| Saved legacy/missing/redacted preview, interrupted turn, multi-page summary | One atomic card on activity part 0; typed unknown/unavailable facts; immutable pages; no duplicate live/saved cards. |
| Applied-diff append failure, history mutation/compaction or snapshot overflow | No fabricated saved preview; truthful persistence degradation, sticky stale revision or explicit history/content limit. Display records never enter provider replay. |
| Native frontend on target platforms | Actual layout/input/accessibility, bounded card rendering, missing-data display and preservation of session-concurrency changes. Static checks cannot establish these. |

## Verification scope

The shared backend projection and Mission Control adapter now use plain tool meaning, selected semantic blocks and public decisions. `tool.cards` remains unadvertised; no new event, saved-history field, display persistence or raw-detail endpoint exists. [Projection evidence and remaining observations](tool-card-projection.md#verification-scope) distinguish source review from executed process/native acceptance.

Recorded baseline/after Mission Control adapter observations and executable hashes: [#863 observation record](../archive/tool-card-projection-863-observations.md). These establish bounded terminal presentation evidence, not negotiated transport, live tool execution or native frontend acceptance.

Required repository checks: `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `git diff --check`. Regenerate site docs with `python3 scripts/build_site_docs.py`, then review all changed source documents and generated differences. Check results belong in the linked PR, not invented runtime evidence here. New rich runtime delivery, unmodified-client/new-backend compatibility execution, provider behavior, Linux/macOS native rendering/input/accessibility and cross-repository parity remain unverified until their implementing revisions undergo the observations above.
