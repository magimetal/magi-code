# Performance investigation: 2026-09-27

## Findings

1. **Confirmed UI cost:** first display and new-width layout of a 430 kB multiline Unicode reply repeatedly take tens of milliseconds. Measured run medians reach 39.18 ms; largest observation 57.19 ms. Existing-width reuse is inexpensive. This work runs synchronously in production drawing.
2. **Reply stalls remain unresolved:** a 19.5-minute lifecycle run reproduced clustered delays, including a 644 ms tool turn. Four additional 200-turn sessions did not reproduce that cluster or the original 1.86-second delay. New observer timelines narrow normal-run costs, not the cause of an unobserved stall.
3. **Memory concern reduced, not closed:** 12 compactions and 12 switches completed over 19.5 minutes. RSS ended at 40.56 MiB; transient extra threads and descriptors returned to baseline. This is not multi-hour stability or allocation-ownership evidence.

No production behavior changed during this investigation. Added bounded observer tracing, one ignored first-display/resize diagnostic, and documentation. Changes were uncommitted at measurement time; prior baseline delivery is `7a62c8c7`.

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
