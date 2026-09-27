# Interaction baseline: 2026-09-27

## What we learned

Typing, warm scrolling, and warm history rendering were inexpensive in these local synthetic workloads. The stronger lead is **cold layout of large Unicode responses**, not ordinary warm drawing.

These are initial measurements, not performance promises or evidence that real-terminal latency is solved. No runtime optimization was made.

Follow-up: [real application PTY measurements](pty-interaction-baseline-2026-09-27.md) cover input/output, tool continuation, cancellation, idle CPU and bounded session growth. Results below remain the separate component baseline.

## Environment and scope

- Base revision: `c046bf18`; Rust/Cargo `1.98.1`, optimized release test binaries.
- Host: Apple M5 Pro, 64 GiB RAM, macOS 27.0, arm64.
- Measurement-time uncommitted changes: typing diagnostic and cancellation-test repair; no production-code changes. First CPU-wrapper run preceded the diagnostic addition.
- Synthetic fixtures, no live model calls or private session input. CPU wrapper used temporary `MC_HOME` and stripped credential-looking environment variables.
- Drawing used Ratatui `TestBackend`, usually 120 × 36 cells. No terminal output, input capture, network transport, or physical display measurements.
- Builds excluded from workload timing. CPU-wrapper and typing workloads repeated three times, sequentially; scroll, replay, large-response, and stack-sampling workloads ran once each.
- Raw local evidence: `target/profiling/interaction-baseline/`. These ignored artifacts are not shipped or committed.

## Typing while output stays queued

Added `profile_typing_under_streaming_load` in [controller tests](../../src/tui/controller/app/tests.rs). It uses existing event-drain, input-classification, input-reduction, and drawing code. It scripts those components rather than running the complete event loop.

Each scenario warms up for 10 samples, then records 100 samples. Before each sample, the draft resets outside timing; one ASCII character alternates between `x` and `y`. Streaming scenarios refill a 1,024-event queue, apply one normal budgeted drain, edit the draft, and draw. The response grows throughout the run. The history variant starts with 120 completed synthetic turns; fixture creation and initial warmup are excluded.

Every sample verifies that the expected draft appears in the rendered prompt. Streaming samples also verify that output advanced while unread events remained queued. No hard timing threshold was added.

| Scenario | Median edit-to-draw across three runs | Median drain + edit-to-draw across three runs | Largest observed total |
| --- | ---: | ---: | ---: |
| Idle typing | 0.077-0.077 ms | 0.077-0.078 ms | 0.095 ms |
| Streaming queue full before drain | 0.400-0.405 ms | 0.503-0.510 ms | 0.678 ms |
| Same queue + 120 prior turns | 0.400-0.413 ms | 0.504-0.523 ms | 0.678 ms |

Ranges describe the three per-run medians, not confidence intervals. Each streaming sample drained 128 events and drew with 896 still queued. No evidence here of warm typing cost scaling with those 120 prior turns; this does not establish arbitrary-history performance.

`edit_to_draw_ms` starts after the bounded drain, before applying its scheduling state and classifying input. `drain_then_edit_to_draw_ms` starts before that drain. Neither includes actual input-queue waiting, event-loop timer decisions, producer contention, OS input delivery, or pixels appearing on screen. Samples share growing state and are not independent user sessions.

Raw rows identify `drain_ms`, `edit_to_draw_ms`, `drain_then_edit_to_draw_ms`, `events_drained`, and `backlog_after_draw`. Failed visibility checks fail the test rather than producing a successful timing result.

## Existing render and scroll workloads

Three CPU-wrapper runs repeated idle, streaming, heavy-history, scrolling, resize, and modal scenarios. Across runs, the median of reported per-repeat draw medians was:

| Scenario | Draw time |
| --- | ---: |
| Idle | 0.075-0.076 ms |
| Streaming | 0.116-0.117 ms |
| Heavy transcript | 0.151-0.152 ms |
| Scroll | 0.157-0.158 ms |
| Modal | 0.177 ms |

The wrapper suppresses early repetitions; calculations use emitted records only. These summaries are not pooled p95/p99 estimates. `TestBackend` performs a controlled render before the separately timed `Terminal::draw`, so the latter benefits from warmed render caches.

Separate scroll diagnostics passed all six scenarios, 18 measured frames each:

- Deep-history draw median: **0.162 ms**.
- Selection draw median: **0.243 ms**.
- Selected subagent streaming: **0.403 ms** median update/scroll application, plus **0.207 ms** median draw. These separate medians are not an end-to-end latency percentile.
- Unrelated subagent streaming: **0.002 ms** median application, **0.205 ms** median draw.

Next scope: actual input capture, event-loop scheduling, and terminal output. These low warm numbers do not rule out freezes elsewhere.

## Large responses: cold versus repeated work

Existing `streaming_viewport_large_response_workload` compares equivalent synthetic states at 80 × 24 cells. One cold observation and medians over 30 appends:

| Fixture | Initial viewport projection | Repeated viewport projection median | Full-reference median |
| --- | ---: | ---: | ---: |
| Multiline ASCII, 390,000 bytes | 5.390 ms | 0.621 ms | 24.625 ms |
| Multiline Unicode, 430,000 bytes | **31.207 ms** | **0.908 ms** | 25.834 ms |
| Unbroken Unicode, 276,000 bytes | 6.971 ms | 6.662 ms | 6.745 ms |

These are projection timings, not complete frame or physical-display timings. The reference is a local alternate algorithm, not an older binary.

**Follow-up candidate:** repeat cold Unicode layout and long unbroken text under realistic resize/first-display workflows. The completed-prefix cache helps later multiline appends; it does not remove first-layout cost. One observation is insufficient to establish a regression.

## Session replay

Existing growing-session benchmark: one warmup and nine measured samples, each containing 40 appended turns and two replay requests per turn.

| Metric per 40-turn sample | Rebuild each replay | Reuse within unchanged generation |
| --- | ---: | ---: |
| Median cumulative replay time | 12 ms | 5 ms |
| Full scans / replay builds | 80 | 40 |
| Bytes read | 8,046,060 | 4,023,030 |
| Cache hits | 0 | 40 |

Elapsed medians are reported at integer-millisecond precision. This supports reuse of unchanged history, not disk-session resume speed or end-to-end long-task performance. The benchmark always times rebuild before reuse, so cache/order effects limit causal speed claims. Scan and byte counts are stronger evidence than the timing ratio.

## Process cleanup and cancellation

Existing timeout-cleanup workload averaged **21.45-21.60 ms per iteration** across three runs. An iteration includes shell spawn, an intentional 5 ms wait, termination and reaping. It is **not** cancel-key-to-stopped-work latency and does not independently prove every descendant exited. All 14 existing process tests passed, including canceled-error handling, timeout reporting, pipe cleanup, and descendant cleanup cases.

Full-suite validation exposed an existing timing-dependent highlighting test. Its approximately 3.1 MB fixture exceeded the 128 KiB syntax-parsing limit; a fixed 5 ms sleep did not guarantee work remained active. The test failed both in the suite and alone.

Replaced it with a deterministic workflow: complete one highlighted line of a smaller source, confirm remaining lines still have fallback rendering, cancel, then verify further processing returns the typed cancellation error and preserves the partial display. This checks cancellation between worker chunks, not arbitrary mid-parser interruption or latency. Runtime behavior unchanged.

## CPU profile

Captured a three-second macOS `sample` recording, at a requested 1 ms interval, while the synthetic heavy-transcript workload ran for eight seconds.

The test worker had 2,260 recorded samples. One main call branch contained:

- 1,503 samples under `cached_visual_lines_ref`.
- 917 nested samples under `render_markdown`.
- 887 further nested samples under `highlight_code`, including syntax parsing and regex matching.

These inclusive counts overlap; do not add them. The test runner's separate waiting thread is not UI work. This workload constructs new transcript state each iteration, so it emphasizes cold projection/highlighting rather than warm scrolling. The profile suggests where to investigate that workload; it does not explain the separate Unicode-layout result by itself.

## Reproduce

Build first, outside measured operations:

```sh
cargo test --release --locked --lib --no-run

cargo test --release --locked --lib profile_typing_under_streaming_load \
  -- --ignored --nocapture --test-threads=1

python3 scripts/profile_cpu.py --repo . \
  --scenario tui_render_pipeline --scenario tui_streaming_simulation \
  --scenario tool_timeout_cleanup --iterations 25 --min-seconds 3 \
  --out-dir target/profiling/interaction-baseline/new-run

cargo test --release --locked --lib profile_scroll_ \
  -- --ignored --nocapture --test-threads=1
cargo test --release --locked --lib replay_snapshot_benchmark_growing_sessions \
  -- --ignored --nocapture --test-threads=1
cargo test --release --locked --lib streaming_viewport_large_response_workload \
  -- --ignored --nocapture --test-threads=1
```

Repeat into distinct output directories. The Python wrapper fixes backend to `test`; for direct render runs explicitly set `PROFILE_TUI_RENDER_BACKEND=test` if the environment overrides it. It invokes Cargo without `--locked`; these runs did not change the lockfile. No Cargo parallel benchmark jobs were run during measurement.

To repeat sampling, take the library-test executable path printed by the build, launch its exact `test_support::profile_harness::profile_cpu_rendering_heavy_transcript` test with `PROFILE_CPU_MIN_SECONDS=8`, and attach `sample` to that process, not Cargo. Keep sampled timing separate from unsampled comparisons.

## Validation

- Full `cargo test --release --locked --quiet`: 4,217 library tests plus 10 integration tests passed; 42 library tests ignored by design.
- New ignored typing diagnostic: three successful runs, 900 measured samples total plus warmups. Existing scroll, replay and large-response diagnostics passed.
- `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo fmt --check`, and `git diff --check`: passed.
- Additional review: checked code changes, units, raw sample aggregation, source links and exclusions. No production paths, dependencies, credentials or settings changed.

## Deliberately not built

This component stage added no benchmark framework, CI timing gate, dashboard, live-provider suite, private-session capture, or runtime optimization. First follow-ups: repeat cold Unicode layout, measure real input-to-output boundaries, and instrument cancellation acknowledgement versus actual cleanup. Agree targets only after those observations.
