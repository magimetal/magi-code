# Performance investigation: 2026-09-27

## Findings

1. **Confirmed UI cost:** first display and new-width layout of a 430 kB multiline Unicode reply repeatedly take tens of milliseconds. Measured run medians reach 39.18 ms; largest observation 57.19 ms. Existing-width reuse is inexpensive. This work runs synchronously in production drawing.
2. **Reply stalls remain unresolved:** a 19.5-minute lifecycle run reproduced clustered delays, including a 644 ms tool turn. Four additional 200-turn sessions did not reproduce that cluster or the original 1.86-second delay. New observer timelines narrow normal-run costs, not the cause of an unobserved stall.
3. **Memory concern reduced, not closed:** 12 compactions and 12 switches completed over 19.5 minutes. RSS ended at 40.56 MiB; transient extra threads and descriptors returned to baseline. This is not multi-hour stability or allocation-ownership evidence.

No production behavior changed during the original investigation (sections 1-3). Its evidence and measurement changes were committed as `861a1906`, after baseline delivery `7a62c8c7`. Section 4 records the subsequent approved runtime optimization and lifecycle capture follow-up.

## Scope and identity

- Apple M5 Pro, 64 GiB, macOS 27.0 arm64; Rust/Cargo 1.98.1, Python 3.9.6; package 0.91.0.
- All five new application runs executed private snapshots matching baseline SHA-256 `4e350ceaf42890dfd54f20bf51bea9b82d4162b5d56af86f45ea279174a95b7f`. No CLI rebuild occurred between these runs.
- Resource run used the committed harness before timing-trace additions. Four subsequent 200-turn runs used the updated harness in control/traced/traced/control order. No native sampler or cProfile attached to these five application runs.
- Projection tests were built afterward, from `7a62c8c7` plus the new test-only diagnostic. Private measured test executable SHA-256 `c1554fda7c44c2178766b5f2f6471a2ceeea77e46091ac2198ad7b32efe01ee8`. Final review strengthened the untimed body-visibility assertion; that revision was rebuilt and passed separately, without replacing the recorded measurements.
- Synthetic local provider; disposable homes/workspaces; no paid calls or private sessions. PTY measures reconstructed output, not physical pixels.
- Benchmarks and the build ran sequentially. Source inspection and brief validation ran during the resource workload; the host was not an isolated performance runner.
- Ignored local evidence: `target/profiling/deep-investigation/`. Reports, driver scripts, summaries, logs and native sample remain local.

## 1. Blocking: first layout and resize

### Reproduction

Repeated the original `streaming_viewport_large_response_workload` in five fresh processes. Each emits one cold observation and a median over 30 appends:

| Fixture | Cold observations, range | Range of append medians |
| --- | ---: | ---: |
| Multiline ASCII, 390 kB | 5.487–5.725 ms | 0.605–0.633 ms |
| Multiline Unicode, 430 kB | **29.842–30.729 ms** | **0.897–0.944 ms** |
| Unbroken Unicode, 276 kB | 6.733–7.042 ms | 6.626–6.792 ms |

The original 31.207 ms Unicode observation was not an isolated one-off. Completed-prefix reuse helps appends but not first layout.

The new `profile_large_response_first_display_and_resize` diagnostic rotates those three fixtures across ten fresh display states each. Width sequence: `80, 80, 120, 120, 40, 80`; height 24. Three independent process runs produce 30 observations per fixture/phase. Input ingestion, assertions and result destruction stay outside timing. These boundaries differ slightly from the original diagnostic, which includes result destruction.

Multiline Unicode results:

| Phase | Range of three run medians | Largest of 30 observations |
| --- | ---: | ---: |
| First display, width 80 | **30.44–32.87 ms** | 53.17 ms |
| Cached width 80 | 0.132–0.136 ms | 0.247 ms |
| First layout, width 120 | **35.90–39.18 ms** | **57.19 ms** |
| Cached width 120 | 0.158–0.166 ms | 0.276 ms |
| First layout, width 40 | **21.27–23.81 ms** | 37.75 ms |
| Return to retained width 80 | 0.133–0.138 ms | 0.197 ms |

Ranges are process-median ranges, not confidence intervals. Phases share state; returning to width 80 tests reuse of one of three retained widths, not invalidation after eviction. All visibility and restored-width content checks passed.

ASCII first-layout medians stayed around 5–6 ms; one width-40 observation reached 20.77 ms. Unbroken Unicode first-layout medians were 6.08–7.77 ms across widths. With **no new content**, its cached-width medians were 0.003–0.009 ms; this must not be confused with its roughly 6.7 ms **append** cost above.

### Production path and sampled work

The work is on the UI drawing path, not a background renderer:

- `src/tui/controller/app/run_loop.rs:453-465`: synchronized drawing calls `draw_frame` on the event loop.
- `src/tui/render/transcript.rs:34`: drawing requests visible transcript projection.
- `src/tui/transcript_projection.rs:75-79`: visible projection enters anchored scrollback.
- `src/tui/transcript_cards/visual_lines.rs:678-735`: retained-width cache lookup; a miss constructs `StreamingBody` synchronously.
- `src/tui/transcript_cards/visual_lines/streaming.rs:195-215`: index construction scans generated rows across the body, including offscreen rows.
- `streaming.rs:224-234`: non-ASCII rows construct exact styled lines and measure their terminal height. `visual_lines.rs:890-893` invokes Ratatui wrapping through `visual_line_rows`.

A separate native-sampled resize run completed successfully. `sample` requested three seconds at 1 ms intervals; the test process finished after 1.45 seconds. The test thread had 817 recorded samples. One nested branch included 289 in `StreamingBody::measured_line`, 278 beneath it in `visual_line_rows`, and 269 beneath that in `Paragraph::line_count`, with Unicode segmentation and temporary allocation/reflow work. These are overlapping inclusive counts, not additive percentages. The sample mixes fixture types and includes setup; it does not assign each phase an exact CPU share. Profiled timings are excluded from the tables.

**Consequence:** a single cold/new-width projection can exceed a 16 ms frame interval before the remaining frame or terminal write occurs. This establishes an application-side blocking cost for this large synthetic reply, not a measured physical-terminal freeze or a regression against an older release.

**Recommended fix boundary:** reduce repeated styled-line construction/reflow while preserving Ratatui-equivalent row counts. If bounded foreground work remains unattainable, build the immutable body index in a bounded worker and return it through `TuiEvent`, accepting results only for the matching content revision, width and theme. Keep existing cache reuse and correctness checks. Do not replace exact Unicode measurement with guessed grapheme widths, weaken sanitization/copy mapping, or remove the drain budget. No fix implemented here.

## 2. Latency: waiting boundary still unknown

### Original outlier, re-examined

In `target/profiling/pty-interaction/run-3/results.json`, resource snapshots after turns 45 and 50 span **5.208 seconds** but add only **0.16 application CPU seconds**. Neighboring five-turn intervals add about 0.15–0.17 CPU seconds while taking roughly 1.06–1.24 seconds.

For the slowest text turn, 522.74 ms elapsed before the fixture received the request and 1,339.12 ms between the fixture's first-delta timestamp and reconstructed output. Delay appeared on both sides of the provider boundary. Sustained application computation alone is not supported. OS scheduling, waits, delivery/backpressure and delayed observation remain candidates, not established causes. CPU snapshots cannot locate a particular blocked thread.

### New paired observer traces

| Run, in execution order | Text median / max | Quick-tool median / max |
| --- | ---: | ---: |
| Control 1 | 38.35 / 49.47 ms | 115.53 / 235.89 ms |
| Traced 1 | 39.52 / 76.38 ms | 116.57 / 207.45 ms |
| Traced 2 | 40.87 / 52.08 ms | 118.35 / 207.09 ms |
| Control 2 | 39.69 / 53.03 ms | 116.67 / 208.70 ms |

Each run: 160 text and 40 quick-tool turns; 800 total scheduled turns. All workflow, cancellation, recovery and shutdown checks passed. Traced timings are not pooled with controls; ordering and host variation prevent treating median differences as a precise instrumentation-overhead estimate.

`--trace-timing` records observer select/read/processing boundaries only for initial scheduled cycles. The two runs retained 15,492 and 16,585 pump rows, with zero rows dropped. Largest individual observations:

| Observer interval | Traced 1 | Traced 2 |
| --- | ---: | ---: |
| Select call wall time | 14.238 ms | 12.553 ms |
| Read interval wall time | 0.999 ms | 0.386 ms |
| Post-read processing wall time | 0.852 ms | 0.442 ms |
| Parsing/cursor-response thread CPU | 0.455 ms | 0.435 ms |
| Literal reply bytes read → reconstructed reply | 11.075 ms | 0.734 ms |

Literal markers were not contiguous in raw ANSI output for 17/200 and 28/200 replies; reconstructed-screen checks still passed. The last row excludes those missing literal-byte observations. Read timestamps show when Python received bytes, not when the application wrote them. Select duration includes descheduling; processing includes screen reconstruction and cursor-query replies. No traced run reproduced the large stall, so these values cannot clear the observer or blame the application for earlier delays.

### Targeted source checks

- Input bridge polling is off-thread (`src/tui/controller/input_bridge.rs:62-87,179-180`); its 100 ms poll timeout is not a mandatory per-input sleep.
- Main-loop waiting selects on both control and input channels (`run_loop.rs:493-519`); the one-second activity timer does not require an arriving event to wait one second.
- Normal worker retirement checks `is_finished()` before joining (`app/workers.rs:21-28`).
- Drain limit remains 128 events / 2 ms, checked between events (`controller/drain.rs:11-14,124-126`); it cannot preempt a slow draw or handler.

No new blocking join, one-second input gate or dropped-repaint cause was established in these inspected paths. This is a targeted review, not clearance of all UI I/O/locks or every command. Next: capture timestamped application and observer stacks during a reproduced stall. Do not infer that cold Unicode layout caused short ASCII fixture reply delays.

## 3. Resource stability: 12-round extension

One longer run, initial 20 scheduled turns followed by 12 lifecycle rounds. Each round adds 20 turns, compaction, a continuation, session switching and another prompt. Two sessions; 30-second idle pause after each operation. One-second pre-submission pacing remains outside latency timing.

| Observation | Result |
| --- | ---: |
| Elapsed at final resource sample | 1,171.04 s / 19.52 min |
| Lifecycle-only elapsed | 1,116.31 s / 18.61 min |
| Resource samples | 182 |
| Lifecycle entry RSS | 39.53 MiB |
| Lowest / highest sampled RSS | 39.52 / 40.58 MiB |
| Final RSS | **40.56 MiB** |
| Median / final threads | **8 / 8** |
| Median / final numeric descriptors | **9 / 9** |
| Compaction median / maximum | 47.18 / 250.06 ms |
| Session-switch median / maximum | 5.04 / 44.65 ms |
| Mixed scheduled-turn median / maximum | 39.52 / 644.08 ms |

All 12 compaction checkpoints and 12 switches passed durable-history and continuation checks. There were 240 scheduled lifecycle turns, plus 25 new-session/post-operation prompts and 12 compaction calls; ordinary initial workflows remain separate.

After the early rounds, checkpoint RSS stayed near 40.50 MiB, ending at 40.56 MiB: about 1.03 MiB above lifecycle entry. Three samples departed from settled counts: 9 threads once, 11 threads once, and 11 descriptors once (two extra pipes). Later observations and final state returned to 8 threads / 9 descriptors. Shutdown exited 0, restored terminal attributes and alternate screen, and left no reported helpers.

One zero-based round-4 cluster had text delays up to 313.18 ms and tool delays of 304.98, 489.08 and 644.08 ms. A later text turn reached 111.15 ms. The resource run predates observer tracing, and tracing currently excludes lifecycle rounds; no simultaneous native trace identifies their cause. A 250.06 ms compaction maximum is also retained.

Counter collection took **9.28–113.62 ms**, outside operation timing; this run had a larger collection outlier than earlier resource runs. Counters remain sequential, process-only samples, not an atomic inventory. No allocation profiler ran. Compaction changes live history and pacing; this cannot isolate memory saved by compaction or establish leak freedom. Multi-hour and uncompressed long-history behavior remain open.

## Validation, deviations and next decision

- Six Python checks and CPU-wrapper self-test passed. Full real-CLI traced/control workflows passed with no dropped trace rows.
- Six existing streaming-layout correctness tests passed; two manual diagnostics ignored in ordinary runs. Both diagnostics were also executed explicitly as described above.
- Release library test build, `cargo fmt --check`, all-target/all-feature Clippy with warnings denied, and `git diff --check` passed.
- Reviewed all measurement changes after execution. No runtime optimization, new dependency, private capture, persistent settings change, commit or push in this phase.
- First shell-background supervisor disappeared before writing status. Detached launch succeeded; subsequent measurements were queued after resource-run completion. Missing launch was not counted as a successful run.
- A trace-edit indentation error was caught during source reread and repaired before validation or traced execution. Resource run had already imported the prior committed harness; its evidence is unaffected.

**Next decision:** prioritize the reproducible Unicode first-layout cost for a narrowly scoped optimization, retaining exact row/copy correctness. Keep reply-stall attribution and allocation ownership open rather than applying speculative fixes. Reproduction commands and bounds live in [CPU profiling guide](../features/cpu-hotspot-profiling.md); broader open questions remain in [benchmarking map](../benchmarking-and-profiling-map.md).

## 4. Approved optimization and concurrent capture follow-up

### Exact row-fitting shortcut

`StreamingBody::measured_line` now checks Ratatui `CellWidth` for every grapheme in the exact padded spans. If every width is positive and their total fits, the line occupies one row without allocating Ratatui's word-wrapper buffers. Zero-width or overflowing lines still use the existing wrapper. This does not substitute `UnicodeWidthStr` or guessed character ranges for terminal cell widths. Styled-line construction, sanitization, copy mapping, sparse checkpoints, completed-prefix equality and retained-width identities remain unchanged. No worker or additional cache introduced.

The full-formatter workflow oracle still covers scrolling, every exceptional terminal subrow, copy hit positions, controls/redaction, streaming appends, resizing and finalization. Extended its fixtures with nonbreaking/em spaces, trailing zero-width content, combining accents, joined emoji and flags; widths now include 12 and 80 alongside narrow panes. All six correctness workflows passed.

### Matched measurements

Private release test binaries preserved before execution:

- Baseline from `861a1906`: SHA-256 `3d38285f727f0f65308257bedf37946e1d57a13eaa007b667e85653f3c31f080`.
- Candidate: SHA-256 `978030497cb3524091f56f4c14424fd1ae20937c6387923859b50fa659a25c28`.

Three process pairs per diagnostic in baseline/candidate, candidate/baseline, baseline/candidate order: six resize processes and six separate append processes. Each resize process ran the same committed diagnostic with ten samples per fixture. No simultaneous benchmark, build or profiler. Same host/toolchain as above, not an isolated machine. Local raw logs, both private binaries, driver and summary: `target/profiling/cold-layout-optimization/`.

Projection milliseconds below: median of 30 observations per fixture/phase; maxima retained, not confidence intervals. Widths share each sample's state; ingestion and assertions remain outside timing.

| Fixture / first width | Baseline median | Candidate median | Baseline / candidate maximum |
| --- | ---: | ---: | ---: |
| Multiline Unicode / 80 | 30.787 | 21.409 | 52.049 / 24.014 |
| Multiline Unicode / 120 | 36.293 | 24.255 | 64.483 / 27.936 |
| Multiline Unicode / 40 | 21.391 | 16.500 | 42.934 / 19.273 |
| Multiline ASCII / 80 | 5.489 | 5.416 | 9.666 / 6.243 |
| Multiline ASCII / 120 | 4.995 | 4.925 | 11.568 / 5.541 |
| Multiline ASCII / 40 | 5.348 | 5.028 | 9.386 / 6.399 |
| Unbroken Unicode / 80 | 6.719 | 6.730 | 16.993 / 7.290 |
| Unbroken Unicode / 120 | 6.121 | 6.098 | 20.851 / 6.560 |
| Unbroken Unicode / 40 | 7.230 | 7.243 | 31.364 / 8.027 |

Unicode cold medians improved 30.5%, 33.2% and 22.9% at widths 80, 120 and 40. Cached Unicode medians: 0.134 → 0.093 ms at 80, 0.160 → 0.108 ms at 120, and retained 80: 0.136 → 0.094 ms. Baseline cached-120 maximum was 0.819 ms; candidate 0.133 ms. All phases and outliers remain in the local summary. ASCII and unbroken paths were not optimized; small differences in their timings do not establish a benefit from this change.

Ranges of three append-workload medians (30 appends per process): Unicode 1.001-1.146 → 0.791-0.837 ms; ASCII 0.716-0.807 → 0.610-0.637 ms; unbroken Unicode 6.714-7.105 → 6.654-7.032 ms. These include result destruction, unlike resize timings; do not pool them. The full-reference algorithm remains a local control, not a historical executable.

Cold work still exceeds 16 ms. This reduces a demonstrated synchronous cost; it does not provide bounded-frame latency or explain the separate ASCII reply stalls. Background indexing remains deferred pending representative requirements and a separate ownership/cancellation design.

### Lifecycle capture outcome

Extended `--trace-timing` to lifecycle turns, `/new`, compaction and switching. Opt-in `--stall-threshold-ms` starts concurrent application/observer native samples, capped at four one-second pairs. Operation and launch timestamps, sampler results and failures remain in the report. Trace completeness is checked alongside the existing 20,000-row bound. Capture shares the observer process; scheduler/interpreter-lock delays and sampler attachment latency remain explicit limits.

All three new application runs used private copies of the **unchanged** baseline CLI, SHA-256 `4e350ceaf42890dfd54f20bf51bea9b82d4162b5d56af86f45ea279174a95b7f`. They do not measure the Unicode runtime candidate. Executed sequentially after projection measurements, before full Rust validation; synthetic provider and disposable sessions only.

First, a deliberately low 25 ms threshold validated capture and cleanup with five scheduled cycles and one lifecycle round. Four concurrent pairs produced eight nonempty native reports, all samplers exited 0. All 31 requested traces completed, 2,311 pump rows, none dropped; workflows and terminal restoration passed. **Not natural-stall evidence:** lifecycle tool turns reached 732.71 ms and compaction 631.16 ms in this instrumented probe. One observer sampler finished launching 4.77 ms after its triggering operation was already observed. Attachment/host variation cannot be separated from runtime latency by this probe.

Then one control and one traced/capture run, each roughly five minutes overall: 20 initial cycles, six lifecycle rounds, five-second pauses, one-second submission pacing. Each lifecycle completed 120 scheduled turns plus 13 new-session/post-operation prompts, six compactions and six switches. Lifecycle-only duration: 259.24 / 257.68 seconds. Timings below exclude initial workflows and the 25 ms validation probe.

| Lifecycle operation | Control median / max | Traced median / max |
| --- | ---: | ---: |
| Text, 96 scheduled turns | 40.69 / 79.99 ms | 40.54 / 49.52 ms |
| Quick tool, 24 scheduled turns | 139.15 / 458.21 ms | 115.51 / 145.47 ms |
| Compaction, six | 49.31 / 145.68 ms | 50.90 / 52.87 ms |
| Switch, six | 4.81 / 8.60 ms | 5.74 / 6.72 ms |

The control's 458.21 ms tool turn spent 115.35 ms before the first provider request and 8.41 ms after the final first-delta event; the intervening tool/continuation interval accounts for most remaining time. It had no simultaneous native capture. Only one run per condition and one order: lower traced timings are not evidence that instrumentation improves performance or a quantified overhead estimate.

The traced run covered all **166 operations**, retaining **12,571 pump rows**, none dropped. Maximum select: 12.575 ms; read interval: 0.445 ms; post-read processing: 1.157 ms; parsing/cursor-response thread CPU: 0.555 ms. Literal markers absent for 33 traces, while reconstructed-output checks passed.

Its 250 ms threshold triggered once, during initial cycle 4, not lifecycle: a 270.53 ms quick-tool turn. Trigger arrived at 258.39 ms; application and observer samplers finished launching at 263.88 and 267.16 ms. Only **6.66 / 3.38 ms remained** before reconstructed output. Both one-second reports succeeded, but actual stack collection can start later than launch. Application main-thread aggregate included 849/853 samples under channel selection; observer main-thread aggregate included 827/830 on one `select` branch. Those mostly waiting aggregates extend beyond the slow operation and cannot locate its cause. No lifecycle operation crossed the threshold in this traced run. The requested capture mechanism works; causal capture of the larger lifecycle stall remains **open**.

Both six-round runs passed every workflow, exited 0, restored terminal modes and alternate screen, and left no reported helper survivors. Each retained 32 resource snapshots, all at 8 threads / 9 numeric descriptors. Control RSS: 39.48 → 40.63 MiB; traced: 39.67 → 40.61 MiB, both peaking at 40.63 MiB. This adds bounded stability evidence, not allocation ownership or leak freedom. Memory fixes remain deferred.

### Execution record

The first local aggregation missed one ASCII sample per process because the Rust test runner prefixed its first output line. Corrected the parser and asserted 30 observations for every phase; rebuilt the derived summary from unchanged raw logs without rerunning measurements. No runtime edits were reverted in this follow-up.

Historical host evidence records 80 mutation calls and 145 shell calls before this continuation, including edits to source, scripts, evidence and documentation. Clean status at `861a1906` describes the delivered tree, not absence of earlier edits or side effects. No independently verified full restore or additional revert incident is established by that bounded record. Earlier failed launch and repaired tracing edit remain recorded above; recovered commands were not replayed.

### Follow-up validation and delivery

- Full `cargo test --locked --quiet`: 4,217 library tests and 10 integration tests passed; 43 ignored. The two relevant ignored projection diagnostics were executed separately above.
- `cargo fmt --check`, all-target/all-feature Clippy with warnings denied, six Python interaction checks, CPU-wrapper self-test and `git diff --check` passed. Release baseline/candidate builds and targeted Unicode workflows passed before matched timing.
- Reviewed every code change after execution, including sampler cleanup, trace bounds/completeness and exact-fit fallback. No new dependency, worker-based runtime renderer, memory fix, live-provider call or push. Investigation delivered as `861a1906`; the follow-up groups optimization, capture support and measured evidence in one delivery.
- Local dashboard updated at `~/.html/magi-code-benchmarks-2026-09-27.html`, preserving earlier measurement stages separately. Managed headless browser verified 1440px desktop and 390px mobile layouts: no document overflow, duplicate IDs, remote assets or network resources. Added a mobile table-scroll hint after screenshot review. Screenshots: `~/.dev-browser/tmp/magi-code-optimization-{desktop,mobile}.png`.
