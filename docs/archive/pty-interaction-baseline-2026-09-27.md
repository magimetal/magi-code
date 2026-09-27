# PTY interaction baseline: 2026-09-27

## Findings

The real application handled synthetic typing, tool continuation, cancellation, recovery, and shutdown across six fresh 60-turn sessions. Typical feedback was fast, but one run contained several large delays. Those observations remain in the results; this is not a latency guarantee.

Two follow-up leads emerged:

- Ordinary Chat Completions content stayed buffered until completion. The fixture's 500 ms completion delay produced 503-508 ms from its first content write to observed output. This follows the existing reasoning parser policy, not a new regression demonstrated here.
- Before any prompt, the application emitted about 100 kB/s while using less than 1% of one CPU core. After the scripted conversation, idle output fell to about 174 B/s. The screens differ; do not treat this as a controlled comparison or assume the output is wasteful without profiling it.

No production behavior changed. This extends the [component baseline](interaction-baseline-2026-09-27.md) with actual application input, transport, execution, and terminal-output boundaries.

Follow-up: [paired profiles and 200-turn measurements](pty-profiling-followup-2026-09-27.md) attribute initial-screen output to welcome animation. The response outlier did not recur; its cause remains unresolved. Historical observations below are unchanged.

## Environment and evidence

- Base revision `c046bf18`, package `0.91.0`, release binary built with Rust/Cargo `1.98.1`.
- Apple M5 Pro, 64 GiB RAM, macOS 27.0 arm64; Python `3.9.6`.
- Fixed 160 × 48 PTY, `TERM=xterm-256color`. No physical terminal renderer was involved.
- Disposable working directory, `HOME`, and `MC_HOME`; no private sessions or provider credentials. Jev and Code Mode disabled for this fixture.
- Local scripted Chat Completions endpoint. Proxy settings pointed to the same nonforwarding loopback server; each run recorded one rejected external CONNECT attempt. This is not an OS network sandbox.
- Six sequential sessions, with no concurrent benchmark jobs launched by this workflow. Other machine activity was not controlled. Each session lasted roughly 36-42 seconds, including two ten-second idle windows.
- Each session included 48 immediate text turns, 12 quick shell-tool turns, one delayed-completion response, cancellation during streaming and during a two-process tool, and a recovery prompt after each cancellation. Thus, 60 scheduled turns plus five additional submitted workflows per session.
- Five draft injections before the conversation and five during streaming per session. Every draft was a unique ASCII string sent in one write, not a single-key test.

Raw local artifacts: `target/profiling/pty-interaction/run-{1..6}/results.json`, plus `comparison-summary.json`. These ignored files are not committed. Reports retain individual observations, monotonic fixture events, Python/platform metadata, and binary/script hashes.

All six used binary SHA-256:

```text
4e350ceaf42890dfd54f20bf51bea9b82d4162b5d56af86f45ea279174a95b7f
```

Runs 1-3 checked exit status, alternate-screen exit, and fixture-process disappearance. Review then added exact terminal-mode restoration checks and stopped treating socket timeouts as proof of peer disconnect. Runs 4-6 used those stronger checks and passed. These are measurement-validation changes, not an application before/after experiment; timing differences between the groups have no established cause.

## Input and response timing

Ranges below are the smallest and largest **per-session medians**, not confidence intervals. Maxima retain all observations, including the slow run.

| Workflow | Observations | Per-session median range | Largest observation |
| --- | ---: | ---: | ---: |
| Idle draft write to reconstructed output | 30 | 3.49-4.78 ms | 5.25 ms |
| Draft write while streaming to reconstructed output | 30 | 6.99-13.02 ms | 59.80 ms |
| Text submission to response marker | 288 | 36.34-52.72 ms | 1,861.92 ms |
| Quick-tool submission through continuation to response marker | 72 | 114.08-176.74 ms | 555.32 ms |
| Tool finishing callback to continuation request | 72 | 17.41-34.38 ms | 80.83 ms |

Startup to observing the model label with raw mode active took 20.84-26.88 ms, one observation per session. This is an initial-screen milestone, not proof that every background service was ready. The subsequent draft check establishes that input worked.

Run 3 contained consecutive text submissions of 799, 1,862, and 1,013 ms at zero-based cycles 46-48. The middle observation included 523 ms before the fixture received the request and 1,339 ms from its first content write to reconstructed output. No simultaneous stack sample or observer-scheduling trace was collected. Application work, scheduling, and measurement-process delay remain unresolved explanations; the outlier is neither discarded nor assigned to a product fault.

The quick helper prints output, sends its finishing callback, then exits. Its timing therefore includes callback response, process exit, tool-result handling, and preparation of the next provider request. It is **not** a direct tool-exit timestamp or pure orchestration cost.

## Plain content versus streaming

An initial fixture streamed plain text indefinitely and waited for a visible marker. That wait failed. Source inspection found the explicit buffering policy in [`process_chat_content_delta`](../../src/providers/stream/reasoning.rs): content remains pending until `</think>` or terminal flush.

The final fixture separates two cases:

- `plain`: writes ordinary content, delays completion by 500 ms, then finishes. First-write-to-output observations were 503.37-508.28 ms across six sessions.
- `stream`: prefixes content with `</think>`, then emits a short text delta every 20 ms until cancellation. This exercises continuing visible output for typing and cancellation measurements.

The immediate text turns finish without an intentional delay. Their response-marker times do not establish first-token latency for a long plain-content response. No parser optimization was attempted; changing reasoning disclosure policy needs separate review.

## Cancellation and recovery

Six observations per cancellation scenario:

| Scenario | Cancel key to fresh feedback | Cancel key to observed stop | Next submission to response marker |
| --- | ---: | ---: | ---: |
| Streaming request | 0.56-2.59 ms | 81.57-108.30 ms | 37.92-46.40 ms |
| Two-process shell fixture | 0.51-3.36 ms | 24.61-39.26 ms | 37.06-48.98 ms |

These are full observed ranges, not median ranges. Alt-C requests cancellation. Feedback must contain that turn's unique prompt identifier, preventing an earlier cancellation message from satisfying the check.

Streaming stop means the fixture observed a broken/reset connection while writing. It includes the fixture's 20 ms send cadence and socket buffering; it is not an exact client-worker termination timestamp. Tool stop means both reported fixture PIDs ceased to exist, observed through polling. It does not inventory every application thread, descriptor, or possible shell descendant.

Every recovery prompt produced its own response marker. All six applications exited with code 0, without forced termination or surviving reported fixture processes, and left the alternate screen. Runs 4-6 also restored the original PTY terminal attributes exactly. Harness fallback cleanup uses a private stop file, never signals callback PIDs that might have been reused, and records survivors before fallback cleanup.

## Idle CPU and memory

| Observation | Across six sessions |
| --- | ---: |
| Before-turn idle CPU, one-core percentage | 0.60-0.70% |
| After-workflow idle CPU, one-core percentage | 0.30-0.40% |
| Before-turn idle output | 99.2-100.1 kB/s |
| After-workflow idle output | 173-175 B/s |
| Application RSS before turns | 19.72-19.83 MiB |
| Application RSS after five turns | 37.41-38.28 MiB |
| Application RSS after 60 scheduled turns | 40.28-41.48 MiB |
| Application RSS after final idle window | 40.95-41.83 MiB |

CPU comes from the application's cumulative `ps` CPU time over each ten-second window. Its coarse precision limits small differences. These numbers exclude the Python observer, fixture server, terminal renderer, and tool children.

RSS rose sharply during the first five turns and continued growing as history accumulated. Cache initialization, retained conversation data, allocator behavior, and leaks are not separated by these observations. A ten-second idle pause did not return RSS to its initial level. This is a bounded growth sample, not a long-duration soak or leak diagnosis. No allocation, thread-count, or descriptor-count profile was collected.

## Measurement limits and failure history

The standard-library screen observer reconstructs differential ANSI output on a fixed grid. It handles split UTF-8 and escape sequences and waits for synchronized-update completion before accepting a marker. Unknown cursor operations fail the run. Unicode widths remain approximate; this is not a terminal-compatibility test. Timings end when Python observes the reconstructed marker, including OS scheduling, reads, and parser overhead. They never mean pixels appeared on a physical screen.

Exploratory `probe*` folders are not baseline results. Early versions failed on plain-content buffering, incomplete ANSI reconstruction, or shutdown. The shutdown error was a harness settings mistake: `welcome_release_notes_seen` requires an object mapping versions to booleans, not a list. Correcting that disposable fixture produced clean exits; it was not an application cleanup fix.

One new harness check initially failed because the error excerpt selected blank trailing screen rows and hid the startup diagnostic. Draining final output and trimming blank rows fixed that reporting problem. Four focused Python checks now cover chunked/differential output, incomplete/unsupported terminal output, helper completion/cleanup, and failed-application reporting without overwriting prior artifacts.

Earlier Rust edits remain: one ignored typing diagnostic and replacement of the sleep-dependent highlighting cancellation test, described in the component baseline.

## Reproduce

```sh
cargo build --release --locked --bin magi-code
python3 -m unittest discover -s scripts -p 'test_profile_interaction.py'

python3 scripts/profile_interaction.py --cycles 60 --idle-seconds 10 \
  --out-dir target/profiling/pty-interaction/new-run
```

Use a new directory for every invocation; existing directories are rejected. Omitting `--out-dir` generates a unique directory. Repeat sequentially. Require exit code 0 and `valid: true` in `results.json`; do not summarize a failed run as successful merely because it contains timings.

Only macOS was executed. The harness uses Unix PTYs and `ps`; Linux behavior remains unverified and Windows is unsupported. Local synthetic prompts, callbacks, and failure-output artifacts contain no supplied user conversation.

## Validation

- Four Python interaction checks and `profile_cpu.py --self-test` passed.
- Full `cargo test --release --locked --quiet`: 4,217 library tests and 10 integration tests passed; 42 library tests ignored.
- `cargo fmt --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, and `git diff --check` passed.
- Additional review covered all code changes, timing boundaries, fixture cleanup, failure reporting, retained outliers, and documentation. Changes were uncommitted at this measurement stage.

## Next measurements

Reproduce the long response outlier with simultaneous application and observer profiling. Attribute the initial-screen output rate before considering redraw changes. For retained-memory questions, extend elapsed duration and workload variety, then measure allocations, owned resources, compaction, and session switching. Physical-terminal latency and paid-provider timing remain separate, unmeasured work.
