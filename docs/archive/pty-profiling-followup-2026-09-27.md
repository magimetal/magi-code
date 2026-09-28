# PTY profiling follow-up: 2026-09-27

## Findings

The initial-screen output rate comes from the welcome-logo animation. In two paired comparisons, disabling motion in disposable fixture settings reduced output from about 99 kB/s to 156 B/s. Color/style commands accounted for roughly 82% of the animated output. No redraw or animation policy changed.

The earlier 1.86-second response delay did not recur across 640 additional scheduled turns, including two 200-turn sessions. Its cause remains unknown. Application memory continued growing with conversation history; a roughly one-minute run cannot establish leak freedom.

This follows the [first PTY baseline](pty-interaction-baseline-2026-09-27.md). That report's outlier and failed exploratory probes remain part of the evidence.

## Experiment and artifacts

Same macOS 27.0 / Apple M5 Pro host, Python 3.9.6, 160 × 48 PTY, release binary and synthetic provider as the first PTY baseline. No paid calls, private sessions, dependencies, persistent user-setting edits, or production-code changes. Binary SHA-256 remained:

```text
4e350ceaf42890dfd54f20bf51bea9b82d4162b5d56af86f45ea279174a95b7f
```

Added optional diagnostics to [`profile_interaction.py`](../../scripts/profile_interaction.py):

- macOS `sample` attaches to the owned application process after startup, with a 10 ms interval and 120-second maximum. `-mayDie` permits application exit before that limit.
- Python `cProfile` records the observer's main thread. Fixture HTTP threads, the application and tool children are outside that profile.
- Each ten-second idle window saves a reconstructed screen and up to 2 MiB of raw output, with truncation recorded.
- Turn records include monotonic submission/output timestamps and observer-thread CPU time. Idle records also include observer-thread CPU time. CPU time is not a separate wall-time stage and must not be subtracted from latency to invent application-only timing.
- `--reduced-motion` changes only the disposable fixture's `interface.appearance.reduced_motion` setting.

Six sequential runs, all valid:

| Run order | Local artifact folder | Scheduled turns | Diagnostics | Reduced motion |
| --- | --- | ---: | --- | --- |
| 1 | `animated-1` | 60 | yes | no |
| 2 | `reduced-1` | 60 | yes | yes |
| 3 | `reduced-2` | 60 | yes | yes |
| 4 | `animated-2` | 60 | yes | no |
| 5 | `repeat-200-control` | 200 | no | no |
| 6 | `repeat-200-profiled` | 200 | yes | no |

This A-B-B-A order reduces a simple order bias but does not control other host activity. Four short runs lasted about 36 seconds each; extended runs lasted about 66 seconds each. Every run also exercised delayed plain-text completion, two cancellation paths and two recovery prompts, beyond its scheduled turns.

Artifacts live under ignored `target/profiling/pty-followup/`: per-run `results.json`, diagnostic `application.sample.txt`, `sample.log`, `observer.prof`, and idle captures. `comparison-summary.json`, `profile-summary.json`, and `repeat-summary.json` retain aggregates; `analyze.py` records the local capture analysis. A short `probe-diagnostics` run verified artifact production before the six runs and is excluded from these comparisons. Raw artifacts are local, not committed.

Measured harness SHA-256: `66cd321ada938ff51a3b131cf773a8de8250b68165eff1c976f03231f81930ea`. Individual reports also record hashes for both fixture helpers. Native samples can contain local executable paths; they are not private-session captures, but review paths before sharing.

## Why the welcome screen emits about 100 kB/s

| Initial ten-second idle window | Animated 1 | Reduced 1 | Reduced 2 | Animated 2 |
| --- | ---: | ---: | ---: | ---: |
| Output bytes | 993,357 | 1,561 | 1,561 | 993,159 |
| Application CPU, percentage of one core | 0.80% | 0.30% | 0.30% | 0.70% |
| Observer-thread CPU seconds, with cProfile | 0.491 | 0.014 | 0.014 | 0.476 |
| Completed synchronized output groups | 144 | 35 | 35 | 139 |

All captures were complete. The animated captures contained 816,304 and 816,209 bytes of ANSI style commands, about 82% of their output. Cursor-addressing commands repeatedly targeted rows 9-14, the six welcome-logo rows. After the first captured group, 142/143 and 137/138 groups left reconstructed characters unchanged. The observer does not retain colors, so identical characters do not mean identical appearance or useless updates. Synchronized output groups are not measurements of physical frames.

Source supports the attribution:

- [`MissionControlState::welcome_animation_active`](../../src/tui/state.rs) requires an empty transcript, enabled color, and reduced motion disabled.
- [`pacing.rs`](../../src/tui/controller/pacing.rs) shares an 83 ms animation interval with the fast-mode rainbow.
- [`welcome.rs::logo_line`](../../src/tui/render/transcript/welcome.rs) colors the logo through `fast_mode_rainbow_spans` using the animation phase.

The reduced-motion captures contained only control sequences, mainly cursor/status maintenance. After the conversation, all four runs emitted roughly 159-168 B/s. That agrees with the welcome animation stopping once the transcript is nonempty.

This explains the earlier output difference without establishing an energy or terminal-rendering problem. Application CPU stayed below 1% of one core, and physical terminal CPU, pixels and battery usage were not measured. Keep the existing reduced-motion option; changing the default animation or its rate requires a separate UX decision.

## Response delay and observer cost

| Workload | Text observations | Median submission-to-output | Maximum | Median observer-thread CPU per text turn |
| --- | ---: | ---: | ---: | ---: |
| Four profiled 60-turn sessions | 192 | 39.95-41.34 ms, per-session medians | 51.78 ms | 9.07-9.76 ms |
| 200-turn session, profilers off | 160 | 40.70 ms | 51.84 ms | 7.49 ms |
| 200-turn session, profilers on | 160 | 42.73 ms | 52.75 ms | 10.02 ms |

The remaining 128 scheduled turns invoked quick shell tools. Their largest submission-to-output observation was 243.72 ms. None of these 640 scheduled turns approached the earlier 1.86-second delay. Its original observation is retained; a failure to reproduce it does not explain or invalidate it.

The observer consumes measurable CPU while decoding terminal output and checking markers. In the four short profiled sessions, `MarkerScreen.feed` accumulated 1.05-1.60 seconds across each entire run. Python spent 34.5-35.1 seconds in `select.select`, which includes waiting and scheduling, not CPU consumption. These nested cumulative times overlap and must not be summed. The unprofiled/profiled extended pair also shows why diagnostic runs should not be merged into an uninstrumented latency baseline; one pair cannot isolate profiler overhead from host variation.

Native application samples likewise mostly found the main thread waiting for work. For example, `animated-1` placed 2,902 of 3,162 main-thread samples under the channel-selection timed wait; `reduced-1` placed 2,966 of 3,173 there. These aggregate counts cover idle and active phases. They are neither CPU percentages nor a time-resolved trace of a slow turn. Since the large delay did not recur, these profiles cannot identify its cause.

## Memory through 200 turns

| Application RSS | Profilers off | Profilers on |
| --- | ---: | ---: |
| Before turns | 19.53 MiB | 19.70 MiB |
| After 5 turns | 37.22 MiB | 37.17 MiB |
| After 60 turns | 40.55 MiB | 40.30 MiB |
| After 100 turns | 42.58 MiB | 42.34 MiB |
| After 200 turns | 47.09 MiB | 47.22 MiB |
| After cancellation/recovery and final idle | 47.41 MiB | 47.83 MiB |

Growth after the first five turns was about 10 MiB over 195 additional turns. Conversation state remains live during these measurements. RSS alone cannot distinguish useful retained history, allocator retention, caches, or leaks. Neither session switching nor compaction was exercised. Thread counts, descriptor counts and allocation ownership remain unmeasured.

All six applications exited with code 0, restored original terminal attributes and left the alternate screen without forced termination. No reported fixture process survived. All five diagnostic samplers exited successfully and produced readable profiles.

## Reproduce

Use fresh output directories:

```sh
cargo build --release --locked --bin magi-code
python3 -m unittest discover -s scripts -p 'test_profile_interaction.py'

python3 scripts/profile_interaction.py --cycles 60 --idle-seconds 10 \
  --diagnostics --out-dir target/profiling/pty-followup/new-animated
python3 scripts/profile_interaction.py --cycles 60 --idle-seconds 10 \
  --diagnostics --reduced-motion --out-dir target/profiling/pty-followup/new-reduced

python3 scripts/profile_interaction.py --cycles 200 --idle-seconds 10 \
  --out-dir target/profiling/pty-followup/new-control
python3 scripts/profile_interaction.py --cycles 200 --idle-seconds 10 \
  --diagnostics --out-dir target/profiling/pty-followup/new-profiled
```

Repeat in reverse animation order for the second pair. Review `results.json` before comparing timings. `python3 -m pstats <run>/observer.prof` opens the standard-library profile viewer; inspect cumulative and self time separately. Native `sample` output retains mangled Rust symbols and some deduplicated frames, limiting exact attribution. Sampling stops after 120 seconds even if a longer workload continues.

## Validation and scope

Four Python checks and `profile_cpu.py --self-test` passed, including readable observer diagnostics after a deliberate application startup failure. Six real-application runs passed all workflow and shutdown checks; all five native samples and observer profiles were inspected or parsed. `cargo fmt --check` and `git diff --check` passed. An additional review covered profiling boundaries, process ownership, artifact limits and the reported comparisons.

This stage changed only the measurement harness, its failure-artifact check and documentation. Earlier Rust diagnostic/cancellation-test edits remained in the working tree; their full release-suite and Clippy validation is recorded in the preceding baseline. No commit or runtime optimization occurred during this measurement stage.

## Remaining work

Next useful measurement: retained resources across longer elapsed time, compaction and session switches. For the response outlier, capture a time-resolved application/observer trace when it recurs rather than optimize an unproven cause. Physical-terminal behavior remains outside this PTY observer.

Completed follow-up: [two eight-minute session lifecycle runs](session-lifecycle-resources-2026-09-27.md) exercised repeated compaction/switching with RSS, thread and descriptor samples. Multi-hour stability and allocation ownership remain unresolved.
