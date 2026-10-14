# Local-agent session discovery handoff

Historical handoff record. Use the [current protocol](../features/local-agent-protocol.md) for implementation.

Protocol `magi-code.local-agent`, version **1**, package **0.96.3**. Require `session.list`, not package version alone. Exact schemas, limits, advisory eligibility and errors: [protocol](../features/local-agent-protocol.md#read-only-session-discovery).

## Pinned process observations

Implementation source: [`06995429b5685bba739562f3bbef1ace741b3128`](https://github.com/magimetal/magi-code/commit/06995429b5685bba739562f3bbef1ace741b3128). Observed debug executable SHA-256: `1fc0bd6b9eecfe2c0b33d579cba9532d76432c5b422437c5cd678465ee6af70a`. macOS; independent disposable Node consumer bridged through shell `cat` pipelines to provide real Unix pipes (Node's native socketpairs are unsupported).

All conversations/configuration synthetic, under isolated temporary `MC_HOME` and canonical cwd. No normal settings/credentials/history read or modified. Custom provider pointed to closed loopback port 9; no remote catalog/provider requests or tool execution. No automated tests added/run; consumers recorded observations without assertions and are not retained as a correctness suite.

Captures are actual child output with synthetic history, not invented response examples. Wrappers contain provenance and ordered `frames`; send only each client `frame` plus LF. `child` labels distinguish independent connections; correlation/sequence scoped to each child.

| Capture | Observation |
| --- | --- |
| [Discovery](https://github.com/magimetal/magi-code/blob/main/docs/features/local-agent-traces/session-discovery.json) | Two older same-workspace IDs paged; exact older open/history without `turn.start`; known title versus null title; empty title/timestamp; explicit legacy notice; wrong workspace excluded; malformed history omitted with notice; real second-child ownership reports busy and exact open fails; missing/invalid/wrong-workspace opens preserve attached ID; lease/attachment mutation invalidates old cursor; fresh listing recovers; invalid page limit rejected. |
| [Oversized inventory](https://github.com/magimetal/magi-code/blob/main/docs/features/local-agent-traces/session-discovery-limit.json) | Synthetic primary with 10,001 valid records exceeds per-session scan limit → `discovery_limit`, no partial result; concurrently requested status precedes error; shutdown succeeds. |
| [Admission guard](https://github.com/magimetal/magi-code/blob/main/docs/features/local-agent-traces/session-discovery-guard.json) | Separate explicit harmless turn admission against closed loopback provider, immediately followed by exact open → `busy`; status retains prior session/run, no implicit cancellation; deliberate shutdown ends run. This is not a live provider-success observation. |
| [Supplementary safety](https://github.com/magimetal/magi-code/blob/main/docs/features/local-agent-traces/session-discovery-safety.json) | At source `4497b37329a115bb20883dc6c5c03b610138a970`, executable SHA-256 `fc88c4985520f05315004606cad04c902555d0daecb6836d5cd87cd58948ded4`: delete previously listed empty session → stale continuation and exact session_missing, prior attachment retained; symlink/FIFO omitted safely and exact FIFO open rejected; legacy exact open returns cwd_unverified; 4,097 synthetic directory names → discovery_limit with responsive status; concurrent shutdown cancels discovery without a turn. |

Source review additionally verified nonblocking regular-file rejection, all-recorded-cwd reuse, bounded metadata/result/scan work, no discovery writer acquisition or settings/history rewrite, sticky cursor invalidation, existing cancellation/cleanup ownership, and exact-open failure atomicity. Formatting, locked check/build, strict all-target/all-feature Clippy and diff checks passed. Compilation is not runtime correctness evidence.

Supplementary source review at `4497b37329a115bb20883dc6c5c03b610138a970` counts directory iterations rather than unique names and charges failed reads' admitted budgets conservatively; repeated names/I/O faults cannot bypass bounded accounting. Catalog/selection capabilities at that revision are separate, documented in [selection handoff](../features/local-agent-selection-handoff.md). Original three captures retain their own earlier source/executable provenance.

## Client flow

Initialize requiring `session.list`, `session.open`, `history.page`, `status`, `shutdown`. Send fresh `session.list` with null/omitted revision/cursor; retain returned revision and opaque cursor. Continue until `next_cursor=null`; do not infer completion from page length. Safe errors remain usable: stale pages → new listing, limit error → no complete inventory available. Do not scan JSONL or invent frontend-known indexes. Display backend title when nonnull, otherwise exact session ID. Treat busy/legacy eligibility as advisory, never as permission to bypass exact open.

Select exact ID through idle `session.open`, then read `history.page` using attachment revision (not discovery revision). Failed open must leave frontend current attachment and draft unchanged. Backend never reads drafts. Do not execute/replay a prompt to browse history. UI draft preservation and native controls remain Ma-gi-owned.

## Coverage limits

No claim of OS-atomic directory transactions, Linux/Windows/native-frontend validation, exhaustive permission/fault injection or every shutdown timing. Supplementary capture observes deletion after enumeration and explicit stale/missing recovery; races still require open-time revalidation. Cooperative filesystem deadlines cannot interrupt a kernel-stalled filesystem call; protocol/shutdown handling remains on separate thread with bounded cleanup wait. Conservative busy hints may include stale lease files; only exact open revalidates actual ownership.
