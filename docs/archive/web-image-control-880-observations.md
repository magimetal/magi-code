# Issue 880: native public-card observations

## Executable and isolation

Observed the `issue-880` working tree based on `c5294c44a8cecc157ada87c0aa673096bf4ac378`, using `cargo build --locked --bin magi-code`:

- Binary: `target/debug/magi-code`, version `0.96.6`.
- SHA-256: `f9b0f46e49dde8c794783c365f0e2bc854d0509739d46bfb8d2996727a8bbb0a`.
- Rust: `1.98.1 (48a229cea 2026-09-01)`.
- Host: macOS `27.0.1`, build `26A434`.

A disposable `MC_HOME` and cwd under `/tmp/magi-880.Do98Xu` held synthetic settings and histories. The selected custom provider and vision provider were `offline` / `offline-model`, served by a bounded fixture transport at `127.0.0.1:18880`. Jev, automatic session titles and summarizer were disabled. No live provider, external page, credential store or real compaction context was used. Temporary transport/input files are not committed as tests or verification programs.

The native `serve --stdio` process negotiated `tool.cards`. Observations used ordinary session creation, admitted turns, exact `session.open`, `history.page` and shutdown. Successful image dispatch read only the repository's public `site/assets/mission-control-mocha.png`; the loopback response was a fixed synthetic report, not a visual assessment.

## Live dispatch and exact reopen

Final observed session: `ded7c091-8d65-4a85-9787-01d8a35cc37d`.

| Native operation | Observed public facts |
| --- | --- |
| Web open of missing cached reference | Failure; `Web operation=open`, reference preserved; result count and output truncation null; preview truncation false. No network fetch. |
| View Image with nonexistent path | Failure; source path preserved; provider/model/byte/prompt counts and source truncation null; bounded `No such file or directory (os error 2)` text. |
| View Image of public repository image | Success; provider `offline`, model `offline-model`, `Image bytes=491203`, `Image prompt characters=32`, both truncation flags false. Text: `Synthetic recorded report, not a new visual observation.` |
| Control context usage | Success; recorded `7044` used / `128000` maximum tokens, `5` percent. Pending snapshot had null usage, not zero. |
| Control compact with synthetic private sentinel | Successful request; `Compaction status=requested`. Subsequent loopback HTTP 400 made the run fail with `execution_failed`; the card still described request acceptance, never completed compaction. |

The first turn ended `completed` / `durable`. The second ended `failed` / `degraded`, preserving its accepted compaction-request result. Both exact reopens succeeded. All five cards retained equal titles, outcomes, change states, blocks and public protection across live terminal snapshots and saved projection. IDs, revisions and origin remained scope-specific. Missing-source omissions live became not-recorded omissions saved as documented.

The session used five loopback agent/compaction requests and one loopback vision request. A scan of every received protocol frame, including base activities, titles, blocks, public protection, diagnostics and reopened history, found **zero occurrences** of the synthetic private sentinel. Shutdown completed normally.

An earlier loopback run also completed compaction with a fixed synthetic summary. Exact reopen respected normal history rotation rather than fabricating removed tool activities.

## Synthetic saved source matrix

Exact native reopen of two separate, owner-private synthetic JSONL histories covered 18 completed activities without replaying tools:

| Source case | Observation |
| --- | --- |
| Web search success | Recorded result count `2`; output/preview truncation false; query and bounded response retained. |
| Web search zero / null | `"0"` remained distinct from null. Missing output truncation remained null, not false. |
| Web open success | URL and returned reference remained separate labeled facts; absent result count null. |
| Web five-line response | Output and preview truncation true; first four lines plus limit marker retained; `text/size_limit` omission. |
| Web two-line failure | Failure retained; one error line; preview truncation true and size omission. |
| Web 300-character line | Source truncation false, preview truncation true; 240-character response cap and size omission. |
| Image success / missing provenance | Source/provider/model/bytes/prompt counts retained when recorded; absent facts null on error. |
| Image limited response with zero counts | Byte/prompt counts remained `"0"`; both truncation flags true; size omission. |
| Control zero usage | `"0"` used tokens and percent preserved, maximum `"200000"`. Raw output ignored. |
| Control compact with concatenated private output | Only operation and `requested` status reached display; private input/output absent. |
| Control unknown operation / missing metadata | Unknown operation null with fixed unavailable text; missing compact evidence produced null status, not requested. |
| Control failed request | `request failed`, with no raw failure output. |
| Control private assessment / public denial | Public denial and allowlisted quarantine summary survived. Private assessment fields and sentinel did not. |
| Control unrecognized protection action | Public protection stayed `not_reported` / null; unrecognized source text absent. |
| Generic/MCP result containing sentinel | Existing `Detail unavailable for this tool` and `unsupported_source` omission; no arguments, metadata or raw result. |

Scanning both complete history responses found **zero sentinel occurrences**. All fact-row outcomes remained `unknown`, independent of observed tool outcome.

## Checks and limits

Passed source review, `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, native executable build and `git diff --check`. Site documentation was regenerated.

These observations establish bounded native projection behavior for the listed cases. They do not establish remote search/provider correctness, exhaustive timing/cancellation behavior or frontend visual layout. Mission Control uses the same selected Results blocks and normalized Control detail; no new screenshot or interactive layout assessment was performed. No correctness tests or test CI were added.

Consumer contract: [fixed labels, units, nulls and privacy policy](../features/web-image-control-card-facts.md).
