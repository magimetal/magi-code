# Local-agent session discovery handoff

Protocol `magi-code.local-agent`, version **1**, package **0.96.3**. Require `session.list`, not package version alone. Exact schemas, limits, advisory eligibility and errors: [protocol](local-agent-protocol.md#read-only-session-discovery).

## Pinned process observations

Implementation source: [`06995429b5685bba739562f3bbef1ace741b3128`](https://github.com/magimetal/magi-code/commit/06995429b5685bba739562f3bbef1ace741b3128). Observed debug executable SHA-256: `1fc0bd6b9eecfe2c0b33d579cba9532d76432c5b422437c5cd678465ee6af70a`. macOS; independent disposable Node consumer bridged through shell `cat` pipelines to provide real Unix pipes (Node's native socketpairs are unsupported).

All conversations/configuration synthetic, under isolated temporary `MC_HOME` and canonical cwd. No normal settings/credentials/history read or modified. Custom provider pointed to closed loopback port 9; no remote catalog/provider requests or tool execution. No automated tests added/run; consumers recorded observations without assertions and are not retained as a correctness suite.

Captures are actual child output with synthetic history, not invented response examples. Wrappers contain provenance and ordered `frames`; send only each client `frame` plus LF. `child` labels distinguish independent connections; correlation/sequence scoped to each child.

| Capture | Observation |
| --- | --- |
| [Discovery](https://github.com/magimetal/magi-code/blob/main/docs/features/local-agent-traces/session-discovery.json) | Two older same-workspace IDs paged; exact older open/history without `turn.start`; known title versus null title; empty title/timestamp; explicit legacy notice; wrong workspace excluded; malformed history omitted with notice; real second-child ownership reports busy and exact open fails; missing/invalid/wrong-workspace opens preserve attached ID; lease/attachment mutation invalidates old cursor; fresh listing recovers; invalid page limit rejected. |
| [Oversized inventory](https://github.com/magimetal/magi-code/blob/main/docs/features/local-agent-traces/session-discovery-limit.json) | Synthetic primary with 10,001 valid records exceeds per-session scan limit → `discovery_limit`, no partial result; concurrently requested status precedes error; shutdown succeeds. |
| [Admission guard](https://github.com/magimetal/magi-code/blob/main/docs/features/local-agent-traces/session-discovery-guard.json) | Separate explicit harmless turn admission against closed loopback provider, immediately followed by exact open → `busy`; status retains prior session/run, no implicit cancellation; deliberate shutdown ends run. This is not a live provider-success observation. |

Source review additionally verified nonblocking regular-file rejection, all-recorded-cwd reuse, bounded metadata/result/scan work, no discovery writer acquisition or settings/history rewrite, sticky cursor invalidation, existing cancellation/cleanup ownership, and exact-open failure atomicity. Formatting, locked check/build, strict all-target/all-feature Clippy and diff checks passed. Compilation is not runtime correctness evidence.

## Client flow

Initialize requiring `session.list`, `session.open`, `history.page`, `status`, `shutdown`. Send fresh `session.list` with null/omitted revision/cursor; retain returned revision and opaque cursor. Continue until `next_cursor=null`; do not infer completion from page length. Safe errors remain usable: stale pages → new listing, limit error → no complete inventory available. Do not scan JSONL or invent frontend-known indexes. Display backend title when nonnull, otherwise exact session ID. Treat busy/legacy eligibility as advisory, never as permission to bypass exact open.

Select exact ID through idle `session.open`, then read `history.page` using attachment revision (not discovery revision). Failed open must leave frontend current attachment and draft unchanged. Backend never reads drafts. Do not execute/replay a prompt to browse history. UI draft preservation and native controls remain Ma-gi-owned.

## Coverage limits

No claim of OS-atomic directory transactions, Linux/Windows/native-frontend validation, exhaustive permission/fault injection or every shutdown timing. Missing session response captured; deletion races handled by inventory/open revalidation and remain explicit errors. Cooperative filesystem deadlines cannot interrupt a kernel-stalled filesystem call; protocol/shutdown handling remains on separate thread with bounded cleanup wait. Conservative busy hints may include stale lease files; only exact open revalidates actual ownership.
