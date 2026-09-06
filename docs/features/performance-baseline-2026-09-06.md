# Application performance baseline — 6 September 2026

These are local measurements of magi-code 0.77.1, not performance guarantees or comparisons with other products.

For mixed tools and larger activity trees, see the [mixed-card follow-up](performance-mixed-sessions-2026-09-06.md), including loading costs and observed latency outliers.

## Website-ready summary

> In local macOS tests on an Apple M5 Pro, Mission Control used approximately **19 MiB of resident memory at the empty welcome screen** and **34 MiB with 1,000 synthetic question/answer pairs loaded**. Idle CPU averaged approximately **0.5% of one core at the welcome screen**. Median single-key input-to-terminal-output time was **0.31 ms empty** and **0.36 ms with the synthetic history loaded**.
>
> Release build, 120×36 pseudo-terminal, network disabled. Terminal-output timing excludes Ghostty painting, physical keyboard latency, and model responses. Results vary with hardware, configuration, and workload.

Keep the qualification beside the numbers, not behind a tooltip. Do not shorten the latency label to “response time” or “screen latency.” A small benchmark table with a methodology link is more defensible than an unqualified speed claim.

Machine-readable results: [performance-baseline-2026-09-06.json](performance-baseline-2026-09-06.json).

## Results

| Measurement | Empty welcome screen | 1,000 synthetic question/answer pairs |
| --- | ---: | ---: |
| Independent launches | 3 | 3 |
| Idle observation per launch | ~30 seconds | ~121 seconds |
| Average CPU per launch, % of one core | 0.464–0.497% | 0.182–0.190% |
| Resident memory at end of observation | 18.406–18.500 MiB | 33.875–34.484 MiB |
| Single-key trials, total | 90 | 90 |
| Input-to-terminal-output median | 0.313 ms | 0.364 ms |
| Input-to-terminal-output p95 | 0.391 ms | 0.460 ms |
| Largest recorded input-to-output time | 0.536 ms | 0.577 ms |
| Missing prompt updates | 0 | 0 |

The empty welcome screen is animated. These are different UI states and observation lengths; the CPU difference does not show that loading history reduces CPU use.

### Four-minute scrolling check

A separate launch loaded the same synthetic history and sent 960 mouse-wheel events over 241.6 seconds, alternating direction every 30 seconds. The capture confirms movement through questions 988–999, near the end of the history; this was not a traversal of all 1,000 pairs.

- Resident memory: **34.344 MiB initially; 34.594 MiB at the end and at the highest one-second sample**.
- Increase: **0.250 MiB**. Median sampled memory was 34.594 MiB in each of the four one-minute groups.
- Average application CPU: **0.211% of one core**.
- Each observed second produced terminal output; the process exited normally.

Memory settled within this short, repeated-scroll workload. This does **not** establish leak freedom, memory behavior over hours, or behavior during a growing conversation. No live provider turns, tools, or subagents ran.

## Method

### Environment

- Commit: `24bb42229a796284ba94b256d2b5b8022231defc`; working tree clean during measurement.
- Version: 0.77.1, built with `cargo build --release --locked --quiet --bin magi-code`.
- Rust: `1.98.0 (88d9e12ae 2026-08-18)`.
- Apple M5 Pro, 64 GiB RAM, Darwin 27.0.0 arm64.
- Binary SHA-256: `57432c33d758279d62d58ce71575e56fa6d11d82b95baf995cddce59db52747f`.
- PTY: 120 columns × 36 rows, `TERM=xterm-256color`, true color.
- Fresh temporary HOME, MC_HOME, and empty working directory per launch; empty settings, no credentials or configured MCP servers.
- macOS `sandbox-exec` profile: `(version 1) (allow default) (deny network*)`. This also denies the application's automatic update request.
- Benchmark launches ran sequentially. Other applications were not stopped; power, thermal state, and system load were not controlled.

### Workload

The application was launched with `--no-session`. Empty-screen runs settled for 20 seconds before a prompt probe and measurement. History runs then opened `/sessions`, selected the fixture, and waited for loading before measuring. The final answer, “Synthetic answer 999”, was observed in their startup output.

The fixture contains 1,000 completed question/answer pairs: 2,000 JSONL events and 1,678,780 bytes in the accepted runs. Each answer has repeated explanatory prose and a short Rust code block. Events include the canonical working-directory session scope. This is a preloaded, deliberately simple history—not 1,000 executed agent turns or representative production session data.

### CPU and memory

`ps -p PID -o time= -o rss=` sampled the application PID approximately once per second. CPU percentage is the change in cumulative process CPU time divided by elapsed monotonic time, multiplied by 100. Here, 100% means one fully occupied core, not the entire machine.

The cumulative CPU counter has 0.01-second resolution, so use rounded CPU figures. RSS is resident memory in KiB divided by 1,024 to obtain MiB. It is not macOS “Memory”/physical footprint, total allocated bytes, or process-tree memory. Startup/loading peaks and brief between-sample spikes are not captured. Terminal and observer memory are excluded.

### Input-to-terminal-output timing

Thirty trials per accepted launch sent a single `~` key and waited for its corresponding terminal output, deleting the key between trials. No provider prompt was submitted. The driver verified:

1. PTY echo and canonical input processing were disabled.
2. Output positioned the cursor on the prompt row, row 35, before emitting `~`.
3. Every accepted trial observed that update within its two-second timeout.

The interval uses a monotonic clock, from immediately before writing the input byte until the observer reads and validates the matching output. Observer scheduling and validation are included. Raw output for accepted trials is retained as hexadecimal in local JSON evidence.

Medians and p95 values pool 90 trials per state across three launches; p95 uses the nearest-rank definition. This small synthetic sample is not a production tail-latency guarantee. It measures neither completed-frame flush nor terminal-emulator painting, sustained typing, paste, physical keyboard input, network latency, or model response time.

## Evidence and exclusions

Local evidence directory: `target/profiling/20260906T182337Z/` (ignored build artifacts, not committed).

Accepted runs:

- Empty: `0-turns-run-6.json`, `0-turns-run-7.json`, `0-turns-run-8.json`.
- History: `1000-turns-run-4.json`, `1000-turns-run-5.json`, `1000-turns-run-7.json`.
- Scrolling: `1000-turns-run-1-scroll.json`.

The directory contains the measurement driver, per-second observations, terminal captures, and exploratory attempts. The published JSON contains only selected results and no temporary-home paths or terminal captures.

Excluded attempts included unreliable multi-character matching, earlier runs without explicit raw-mode/prompt-row checks, an initial fixture without canonical session scope, and an interrupted two-run shell command. The interrupted app was terminated before further measurement. Initial `--resume` output showed the welcome screen rather than the history; those numbers are not presented as loaded-history results. Accepted loaded-history runs used `/sessions` and verified visible fixture content. No application bug was fixed or conclusively diagnosed in this measurement task.

To repeat with the local driver:

```sh
python3 target/profiling/20260906T182337Z/measure_application.py --run 101 --seconds 30
python3 target/profiling/20260906T182337Z/measure_application.py --run 101 --turns 1000 --seconds 120
python3 target/profiling/20260906T182337Z/measure_application.py --run 101 --turns 1000 --seconds 240 --scroll
```

Use unique run numbers and run commands separately. This exploratory driver is local evidence, not a shipped cross-platform benchmark suite.

## Claims not supported

Do not publish “zero idle CPU,” “uses only 19 MB,” “sub-millisecond screen response,” “no memory leaks,” “faster than competing agents,” or “handles 1,000 live turns with 34 MiB.” The measurements do not establish those claims.

Physical Ghostty input-to-paint timing, multi-hour growing sessions, active provider/tool workloads, additional hardware/operating systems, and third-party comparisons remain unmeasured. These would be needed before making broader website claims.
