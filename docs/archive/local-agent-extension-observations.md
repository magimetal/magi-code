# Local-agent extension observations

Historical evidence for the [extension contract](../features/local-agent-extensions.md).


macOS, locally built debug executable SHA-256 `842364518b3a9dcb6e506b3124bb4b70f803bdd6d84b1c6a99f34716d2878793`, package 0.96.4, implementation prepared for #859. Disposable shell consumers exchanged correlated frames over real Unix pipes; observations recorded without assertions or retained correctness scripts. All backend state and conversation records synthetic, under isolated `MC_HOME` and cwd. No personal history/config/auth accessed or mutated; no turn/tool execution or live authenticated provider requests. Refresh used a controlled loopback HTTP server; successful custom-provider refresh also fetched normal public models.dev enrichment.

| Observation | Actual outcome |
| --- | --- |
| Small workspace with 300 unrelated primary files and another foreign history containing 10,001 parser-valid `SessionEvent` records, each with explicit cwd | Workspace chat and empty legacy row returned; empty validation pages ended with `complete=true`; mixed-cwd history excluded, no invalid-omission notice. |
| 304 eligible histories, using canonical cwd aliases | Pages of 100, 100, 100, 4, then empty validated completion; no global candidate failure. |
| Mutation of already emitted primary's mode | Final inventory validation returned `stale_revision`; same continuation remained stale. No completed partial inventory. |
| Lazy create, exact open, mixed-cwd failure | Lazy handle absent from discovery; exact saved chat opened; mixed-cwd exact open returned `cwd_mismatch`, status retained saved attachment. |
| Unused provider caches missing, empty, invalid JSON, invalid schema or mismatched fingerprint | Scoped reasons distinguished; unused authentication `not_checked`; valid enabled custom choice available and no global unavailable notice. Missing case additionally observed before final executable build. |
| Loopback HTTP 429 / 401 / delayed response | `rate_limited` / `authentication_rejected`; delayed refresh kept status responsive, explicit cancellation acknowledged and original request returned `operation_cancelled`. |
| Loopback success with enabled `demo` and disabled new model | `refreshed`, fresh catalog revision; next cached list offered only enabled `demo`. Normal subsequent catalog observation updated effort metadata/selection revision without selecting another model or changing requested effort. |
| Client negotiating only `session.list` and `model.catalog` | No initialization extensions, `discovery_sessions=256`, unchanged cached result fields; unnegotiated refresh returned `unsupported_capability`. |

Closed-loopback offline refresh and unchanged last-known enabled choice/selection were observed with the earlier implementation build. Source review and formatting, locked check/build, strict all-target/all-feature Clippy and diff checks supplement these observations; compilation does not establish runtime correctness. Whole histories above 8 MiB, more than 4096 directory names, oversized single records, authentication renewal, cache-write faults, every cancellation timing, Linux and native Ma-gi decoding remain unexecuted. Incremental streaming and safe error paths cover those bounds in source; this is not a claim of exhaustive runtime verification.
