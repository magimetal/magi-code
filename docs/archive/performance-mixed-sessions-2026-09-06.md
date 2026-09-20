# Mixed-card and massive-session measurements — 6 September 2026

Follow-up to the [application baseline](performance-baseline-2026-09-06.md). Same Apple M5 Pro, 64 GiB RAM, Darwin 27.0.0 arm64, Rust 1.98.0, release application, and 120×36 terminal area. Production commit: `24bb42229a796284ba94b256d2b5b8022231defc`. Added ignored render profiles and a test-only hydration wrapper; production behavior was not changed.

## Main outcomes

- The supplied month-long session is a large **stored graph**, not a single equally large restored UI. Its current parent history restores **432 activity nodes**, including **122 subagent summaries**.
- A synthetic mixed session with **8,000 tool calls** restores **11,200 nodes**, including **2,400 subagent summaries**. Loading is expensive: direct hydration averaged **11.67 seconds** across three state builds. Once loaded, idle memory was approximately **120–122 MiB**.
- A single history containing **30,000 tool calls** did **not** load through the session picker. Current session-switch limits are **20,000 JSONL lines / 16 MiB**.
- A separate in-memory stress test constructed exactly **30,000 nodes**, including **1,200 subagent tasks**. Prepared views rendered quickly, but state construction averaged **61.52 seconds** across six builds. Selected-detail changes reached **7.03 ms** in process-side draw measurements.
- The real-session keyboard results varied: **0.611 ms median**, **7.545 ms p95**, **18.581 ms maximum**. Do not publish only its median as a responsiveness guarantee.

## What the supplied session contains

Read-only inventory of the selected parent, its archived generations, and recursively referenced child histories:

| Stored-data measurement | Count |
| --- | ---: |
| Files found, current and archived | 1,942 |
| Stored bytes | 1,382,677,840 (~1.38 GB / 1.29 GiB) |
| Physical JSONL lines | 535,396 |
| Referenced session IDs, including parent | 1,851 |
| Referenced current files not found | 322 |
| Archived generation files | 413 |
| Parent archived generation files | 110 |
| Distinct tool-call IDs, scoped by session | 86,698 |
| Distinct parent tool-call IDs across generations | 12,838 |
| Current parent file bytes | 1,772,859 |
| Current parent tool calls | 156 |

Observed timestamps span 3 August–3 September 2026. The inventory follows both completed subagent-result links and `subagent_session` links. No malformed JSON or files changing during their individual reads were observed. This is not an atomic snapshot of the entire graph. Missing child files mean the inventory cannot prove completeness. Tool-call IDs were deduplicated by session; other stored event totals must not be interpreted as unique visible cards.

The current parent contains 40 bash, 28 read, 19 grep, and 69 subagents calls. Direct hydration of the unmodified parent content produces:

| Hydrated state | Count |
| --- | ---: |
| Tool nodes | 156 |
| Assistant/reasoning nodes | 154 |
| Subagent task summaries | 122 |
| Total nodes | 432 |
| Retained transcript entries | 381 |

Session switching reads only the current selected JSONL. It does not load child activity trees or archived generations. The private-data popup profile was skipped because these restored subagents have no `SubagentBatch` nodes accepted by that profile. This is a coverage limitation, not evidence that the historical child work was rendered.

## Actual application: loaded history, CPU, memory, keyboard

Three independent launches per row; approximately 30 seconds of idle observation and 30 single-key trials per launch. CPU is a window average where 100% equals one occupied core. RSS is sampled application resident memory, not allocation totals, physical footprint, or process-tree memory.

| Loaded fixture | End-of-window RSS range | CPU range, one core | Key-to-output median | p95 | Maximum |
| --- | ---: | ---: | ---: | ---: | ---: |
| Real current parent | 31.03–31.52 MiB | 0.232–0.295% | 0.611 ms | 7.545 ms | 18.581 ms |
| Synthetic 3,000 tool calls | 62.00–67.58 MiB | 0.231–0.264% | 0.496 ms | 0.956 ms | 1.082 ms |
| Synthetic 8,000 tool calls | 120.44–122.11 MiB | 0.199–0.264% | 0.503 ms | 0.761 ms | 0.976 ms |

Latency percentiles pool all 90 trials per row, using nearest-rank p95. No accepted trial missed its prompt update. The real-session run medians were 0.602, 0.484, and 1.871 ms; the third run contributed the larger tail. System load and scheduling were not controlled. The cause of that variation was not isolated; the run is retained rather than discarded.

The synthetic fixtures distribute tool calls evenly across read, bash, grep, hash_edit, subagents, find, write, ast_grep, web, and list_files. Each subagents result contains three task summaries; results include success and failure states, prose, code, and tool output. These are manufactured histories, not executed tool/provider operations.

The 8,000-call fixture has 18,402 events and approximately 14.29 MB of JSONL. Its loaded state has 8,000 Tool nodes, 800 Assistant nodes, 2,400 SubagentTask nodes, and 500 retained transcript entries. Node counts are from the direct hydration profile, not guesses from JSONL line counts.

### Loading cost

The direct hydration profile excludes disk reading and JSON parsing and times the current history-to-display-state transformation:

- Real parent: 580 ms total across nine builds, **64.44 ms arithmetic mean/build**.
- Synthetic 8,000 calls: 35,000 ms total across three builds, **11.67 s arithmetic mean/build**.

The PTY driver also observed approximately 11.75–13.30 seconds between its final picker Enter and detection of the loaded sentinel for the 8,000-call fixture. This is diagnostic evidence, not a precise launch-to-first-frame benchmark: autocomplete can consume an Enter, earlier driver waits can overlap loading, and detection polls at ~100 ms. Use direct hydration numbers when discussing this measured cost.

### Repeated scrolling

One additional ~121-second run per fixture sent 480 mouse-wheel events, alternating direction and rotating between transcript, activity tree, and selected-detail pane coordinates. Terminal output was produced in every one-second observation interval. No claim is made that every event changed the viewport or that all cards were visited.

| Fixture | Initial RSS | Final RSS | Highest observed RSS | Average CPU |
| --- | ---: | ---: | ---: | ---: |
| Real current parent | 30.98 MiB | 31.14 MiB | 31.14 MiB | 0.272% |
| Synthetic 8,000 calls | 122.42 MiB | 109.03 MiB | 122.59 MiB | 0.280% |

All measured launches exited normally. Falling RSS is not proof that allocations fell; short, sampled RSS windows do not establish leak freedom or long-session memory behavior.

## Process-side mixed-card rendering

These are TestBackend measurements: no terminal writes, Ghostty painting, or provider work. Each scenario runs 30 measured frames after one warmup. The scroll/detail scenario cycles representative **activity kinds**, not every individual tool renderer. Synthetic node previews include prose, code, diff-like text, and command output; that does not establish exhaustive hash-edit preview or tool-specific rendering coverage.

The table uses `controlled_draw_ms`: the first, phase-measured draw after each mutation. The existing harness subsequently calls `Terminal::draw` on the same state; that second draw benefits from caches warmed by the first. Using only the second draw would hide some selection-change costs.

| State / scenario | Run-level p50 range | Run-level p95 range | Largest draw |
| --- | ---: | ---: | ---: |
| Real parent: steady | 0.267–0.271 ms | 0.276–0.281 ms | 0.286 ms |
| Real parent: scroll + selected detail | 0.380–0.401 ms | 0.735–0.804 ms | 0.845 ms |
| 8,000 calls: steady (one run) | 0.251 ms | 0.270 ms | 0.327 ms |
| 8,000 calls: scroll + selected detail (one run) | 0.313 ms | 2.050 ms | 2.652 ms |
| 30,000 in-memory nodes: steady | 0.243–0.244 ms | 0.279–0.282 ms | 0.298 ms |
| 30,000 nodes: scroll + selected detail | 0.279–0.281 ms | 5.653–6.277 ms | 7.030 ms |
| 30,000 nodes: subagent popup | 0.358–0.360 ms | 0.372–0.421 ms | 0.442 ms |

Real-parent results use three profile invocations; massive-state results use two. Ranges are across run-level percentiles, not pooled frame percentiles.

### Exact massive-state shape

30,000 total nodes: 120 subagent batches, 1,200 subagent tasks, 5,780 tools, and 4,580 each of assistant, hook, provider-context-injection, diagnostic, and compaction nodes. Every subagent task has a tool child. It retains 500 transcript entries. This broad, fixed mix is a stress fixture, not a representative month-long activity distribution. The popup selects one task, not 1,200 simultaneously visible tasks.

The fixture is populated through display events in memory, bypassing the session loader. Two invocations each rebuilt it three times: **184.411 s and 184.689 s aggregate setup**, or **61.52 s arithmetic mean per build** across six builds. This includes event application, preview updates, and retention/cache work. It is not a disk-load benchmark and not proof that 1,200 agents can execute concurrently.

The 30,000-tool-call disk fixture, by contrast, contains 69,002 events and about 53.62 MB. It failed to reach the loaded-state sentinel; the UI output included the limit and `20000` markers, with no switch success. No latency or memory performance claim is assigned to that failed load.

## Website wording

A defensible short description is:

> Benchmarked with mixed tool and subagent histories on an Apple M5 Pro. A synthetic 8,000-tool-call history restored 11,200 activity nodes and used approximately 120–122 MiB while idle. Median single-key input-to-terminal-output time was 0.50 ms after loading. Preparing the display state took 11.67 seconds on average.
>
> Release build, 120×36 pseudo-terminal, network disabled. Synthetic workload; no tools or agents were executed. Timing excludes terminal painting and model responses. Results vary by hardware and workload.

Do not advertise “instant 30,000-activity sessions,” “all 1,850 agents loaded,” or “sub-millisecond interaction in every session.” This evidence does not support those claims. For the 30,000-node stress result, publish the setup cost and selection-change tail beside any steady-state draw number.

## Privacy, reproduction, and evidence

Original session files were read only. App runs used temporary copies with synthetic session IDs, canonical isolated working-directory scope, rebased compaction aggregate scope, normalized timestamps, and two explicitly added sentinel events. Content payloads were otherwise preserved. Those copies were deleted after each run. Network access and application reads from the original session directory were denied by macOS sandbox. No raw private fixture or terminal capture is included in the report or published JSON.

Direct private-render profiles used temporary copies of the original parent content, without sentinel events or rebasing. Their output contains only counts, timings, and static scenario names. They ran against TestBackend with network denied. No provider/tool execution or child-file loading occurred.

Source anchors:

- `src/tui/sessions/commands.rs:348–349`: 20,000-line / 16 MiB switch bounds.
- `src/tui/sessions/commands.rs:465–492`: current-file loading and hydration.
- `src/tui/sessions/history.rs:887–949`: historical subagent-result reconstruction.
- `src/tui/transcript.rs:17`: 500-entry retention bound.
- `src/test_support/profile_harness.rs:2820–2857`: controlled draw followed by warmed second draw.
- `src/test_support/profile_harness/mixed.rs`: new opt-in profiles and fixed stress workload.

Commands:

```sh
cargo test --release --locked --quiet --lib \
  test_support::profile_harness::mixed::profile_mixed_massive_activity_render \
  -- --exact --ignored --nocapture --test-threads=1

# Explicitly authorized local copy only; never upload the input.
PROFILE_PRIVATE_SESSION_PATH=/path/to/private-copy.jsonl \
PROFILE_TUI_RENDER_BACKEND=test \
cargo test --release --locked --quiet --lib \
  test_support::profile_harness::mixed::profile_private_session_render \
  -- --exact --ignored --nocapture --test-threads=1
```

Local aggregate evidence and exploratory drivers: `target/profiling/mixed-session-20260906/`. Accepted PTY runs: real parent 3/4/5, mixed 3,000 calls 1/2/3, mixed 8,000 calls 1/2/3; scroll runs real 6 and mixed 8,000 calls 4. Early real-session attempts failed scope/load verification and are excluded. No secret terminal output was saved. Published data: [JSON](performance-mixed-sessions-2026-09-06.json).

Verification: ignored profiles passed; `cargo fmt --check`, `cargo check --locked --quiet`, `cargo clippy --locked --quiet --lib --tests -- -D warnings`, and `git diff --check` passed. The full correctness suite and physical-terminal painting were not tested in this task.
