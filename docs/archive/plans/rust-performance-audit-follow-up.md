# Unknowns Map — Rust performance repair handoff

- Mode: map update after approved implementation; standard depth.
- Context: September 2026, work based on `63370ef1`; Rust 1.98.1 on macOS, Ratatui 0.30 / Crossterm 0.29.
- Scope: the approved `src` performance audit. Changes are uncommitted; dependencies, MSRV, CLI flags, and durable session formats are unchanged.
- Coverage: search traversal, LSP lock waits, MCP concurrency/lifecycle, request ownership, preflight projection, Chat Completions delimiter parsing, streaming transcript and text-modal rendering.
- Exclusions: general security audit, process-signaling optimization, autocomplete optimization, live-provider performance, physical-terminal latency, other operating systems, and MSRV execution.
- Statuses: CONFIRMED = user approval; EVIDENCE-BACKED = inspected/tested; OPEN-NONBLOCKING = unresolved outside the implemented guarantees.

## 1. Known knowns

**CONFIRMED:** User approved execution of the audit repair plan with “Proceed.”

**EVIDENCE-BACKED:**

| Audit item | Implemented scope |
| --- | --- |
| 1. `find` traversal | Cooperative cancellation, 100,000-entry and 10-second limits, independent stop diagnostics and truthful partial-count metadata. Partial paging does not resume traversal. |
| 2. Streaming rendering | Multiline bodies use bounded sparse checkpoints and viewport row materialization. A single prior-block handoff permits reuse only after exact sanitized completed-prefix and layout checks. Non-ASCII heights use Ratatui measurement. |
| 3. LSP deadlines | Registry/server lock acquisition observes caller deadline and cancellation; idle maintenance does not wait on busy servers. |
| 4. MCP concurrency | Shared request access without request-wide client locking; exclusive teardown, sibling failure propagation, and serialized shared OAuth refresh. |
| 5. Text modals | System prompt/session preview render into the viewport using Ratatui's existing word wrapper, without document-sized cell buffers. |
| 6. Token projection | Single-use non-compacted preflight → first execution reuse; fresh replay validation, exact request comparison, and fresh diagnostics remain mandatory. |
| 7–8. Ownership | Move initial conversation into shared ownership once; share immutable HTTP JSON bodies across attempts. |
| Parser follow-up | Chat Completions searches only new delimiter candidates with UTF-8-safe overlap. Classification and terminal flushing are unchanged. |

## 2. Known unknowns

**OPEN-NONBLOCKING:** Real workload distributions and physical-terminal latency. Synthetic measurements do not establish a universal speedup.

**EVIDENCE-BACKED residual work:** Whole-source sanitation, cold Unicode indexing, final Markdown and explicit copying still scan content. Unbroken responses retain full formatting because sparse rebuilding measured slower. Modal height and wrapped-prefix scans remain. Post-compaction/continuation token reuse was not expanded. Blocking HTTP POSTs remain timeout-bound; cooperative filesystem deadlines cannot interrupt a blocked syscall.

## 3. Unknown knowns

**EVIDENCE-BACKED:** Whole-input redaction may change earlier lines. Incremental reuse compares sanitized text, never raw append identity. Ratatui's corrected Unicode widths can differ from per-grapheme widths, so generated rows must retain actual terminal heights. Concurrent MCP calls must not concurrently reuse rotating OAuth refresh tokens.

See [profiling results and commands](../features/cpu-hotspot-profiling.md#large-response-and-text-modal-comparisons). The repeated release comparison measured large multiline Unicode appends at about 1.30 ms versus 45.57 ms with sparse rebuilding and 38.33 ms with local full formatting. Text modals measured 5.66 ms versus 16.29 ms. These are local algorithm comparisons, not historical binaries; cold multiline Unicode indexing was slower than full formatting.

## 4. Unknown unknowns and deviations

- **EVIDENCE-BACKED, corrected:** First drafts exposed OAuth refresh races and incorrect Unicode row heights. Workflow tests now cover both.
- **EVIDENCE-BACKED, corrected:** The initial sparse implementation did not improve append CPU time. Validated completed-prefix reuse addressed multiline responses; unbroken text retains the existing full-format path.
- **EVIDENCE-BACKED, corrected:** A new HTTP fixture panicked on an idle/abandoned socket before observing DELETE. It now skips sockets with no request bytes, still rejects malformed/partial requests, and waits for actual cleanup receipt.
- **OPEN-NONBLOCKING for this performance patch; security follow-up required:** Very long JSON-shaped credential values can escape the pre-existing streaming redactor. A synthetic reproduction feeds an assistant delta consisting of `{"password":"pending` followed by `"unfinished synthetic secret text".repeat(10000)`, then a closing quote/brace and public suffix. Both the old full-format oracle and the new viewport agreed on output containing synthetic secret text. `src/output/redaction.rs::forced_secret_introducer` does not recognize the leading object brace. That parser was not changed here. The performance regression fixture uses the already-supported quoted `password=` form instead; this does not resolve the JSON-shaped case. Do not treat streaming display redaction as a guarantee for arbitrary large JSON credentials.

## Verification and acceptance

Final commands passed:

```sh
cargo fmt --check
cargo check --locked --offline --quiet
cargo clippy --locked --offline --all-targets --all-features --quiet -- -D warnings
cargo test --locked --offline --quiet -- --test-threads=4
git diff --check
```

Final suite: 4,207 library tests and 10 integration tests passed; 37 ignored. Explicit release streaming, text-modal, and SSE-parser workloads also passed. MCP process fixtures emit expected `kill: No such process` cleanup diagnostics.

An earlier default-parallel library run failed the unchanged `diff_gutters_keep_old_and_new_identities_when_scrolled` test; its isolated rerun and bounded-parallel full reruns passed. The earlier HTTP fixture failure was corrected before the final full-suite pass. Windows/Linux, MSRV 1.88, allocation counts and real terminal paint remain unverified.

Owner/next action: user reviews the uncommitted repair and prioritizes the separate JSON-shaped streaming-redaction follow-up. No additional implementation or release action is implied by this handoff.

**READY TO BUILD**
