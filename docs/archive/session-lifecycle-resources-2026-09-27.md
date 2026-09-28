# Session lifecycle resource measurements: 2026-09-27

## Results

Two fresh application runs completed six compactions and six session switches each, lasting about eight minutes per run. Settled resource counts returned to eight threads and nine numeric file descriptors. RSS ended at 40.3-40.5 MiB after modest initial growth.

This is stronger evidence than the preceding one-minute growing-history runs, but not proof of leak freedom. The workload used two small synthetic sessions, scripted summaries and deliberate pauses. It did not test hours of use, realistic compaction quality, crashes, or physical-terminal behavior.

No production behavior changed. The new workflow extends [`profile_interaction.py`](../../scripts/profile_interaction.py) through [`interaction_lifecycle.py`](../../scripts/fixtures/interaction_lifecycle.py). Earlier evidence remains in the [PTY baseline](pty-interaction-baseline-2026-09-27.md) and [profiling follow-up](pty-profiling-followup-2026-09-27.md).

## Workload and correctness checks

Each run began with the existing 20-turn text/tool workload, typing checks, two cancellation/recovery paths and two ten-second idle windows. The lifecycle phase then:

1. Opened a new session through `/new` and submitted its first prompt.
2. Ran 20 turns, including four quick shell-tool turns.
3. Executed `/compact` with a unique synthetic identifier.
4. Verified the checkpoint in persisted JSONL, then submitted another prompt. Its provider request had to contain the new summary and exclude the most recent pre-compaction user-turn identifier.
5. Waited 20 seconds, sampling resources approximately every five seconds.
6. Opened `/sessions`, selected the other session through the actual picker, and submitted a prompt. The prompt and completed reply had to appear in that session's JSONL. Previously compacted sessions also had to supply their own summary in the next provider request.
7. Waited another 20 seconds, then repeated steps 2-6 until six rounds completed.

Both runs passed all checks: 12 durable checkpoints, 12 successful switches, recovery after every operation, and clean shutdown. The provider returned a fixed, nonempty synthetic summary with a unique marker. These checks establish persistence and subsequent request use, not summary accuracy or preservation of meaningful task knowledge. Archive recovery and complete old-history integrity were not tested.

Each lifecycle phase included 120 scheduled turns, 12 post-operation prompts, one initial new-session prompt and six compaction calls. A one-second pause preceded provider submissions in lifecycle mode; slash commands also waited one second before entry. These pauses sit outside reported operation latency. This is paced resource testing, not rapid resubmission or saturation testing.

## Resource observations

| Observation | Run 1 | Run 2 |
| --- | ---: | ---: |
| Application elapsed time at last sample | 490.65 s | 493.36 s |
| Lifecycle phase duration | 437.70 s | 439.82 s |
| Resource snapshots | 68 | 68 |
| RSS at lifecycle entry, after initial workload | 39.33 MiB | 39.06 MiB |
| Maximum lifecycle RSS | 40.38 MiB | 40.55 MiB |
| Final RSS | 40.33 MiB | 40.55 MiB |
| Observed thread range | 8-9 | 8 |
| Observed numeric file-descriptor range | 9-11 | 9 |
| Final threads / descriptors | 8 / 9 | 8 / 9 |

In run 1, one compacted-idle snapshot included two extra pipe descriptors. Another snapshot immediately after a switch included one extra thread. Both returned to baseline on later samples; their owners were not identified. No persistent increase appeared in the settled counts. Run 2 held eight threads and nine descriptors at every snapshot.

Baseline descriptor types were three character devices, four kernel event queues and two Unix sockets. Counts cover only numeric process file descriptors. `lsof` entries for the working directory and mapped executable/library files are deliberately excluded; “nine descriptors” does not mean only nine files were mapped or referenced.

Application RSS came from `ps`; thread counts came from macOS `ps -M`; descriptor counts and types came from `lsof -nP -a -p <pid> -Fft`. Each counter command had a five-second timeout. Thread/descriptor collection took roughly 9-19 ms per snapshot and ran outside operation timing. Counters are sequential observations, not an atomic process snapshot. They exclude helper children and the Python observer and can miss short-lived resources between samples.

RSS grew by 1.00 MiB in run 1 and 1.48 MiB in run 2 from lifecycle entry to final idle. It did not return to startup RSS. Compaction keeps a bounded summary in future provider input; it does not promise allocator memory is immediately returned to the OS. The measured active JSONL files also shrank, but archived files were not included in those byte counters: this is not a total-disk-usage result.

These runs differed from the earlier 200-turn workload in pacing, compaction, history size and switching. Their lower final RSS is not an isolated measurement of memory saved by compaction.

## Timing observations

| Operation | Run 1 median / maximum | Run 2 median / maximum |
| --- | ---: | ---: |
| `/compact` submission to completion status | 49.59 / 56.50 ms | 49.31 / 52.33 ms |
| Picker Enter to switched-session status | 5.54 / 8.51 ms | 6.64 / 36.97 ms |
| Scheduled lifecycle turn to response marker, text and tools mixed | 41.80 / 146.35 ms | 41.37 / 574.76 ms |

Six observations per compaction/switch metric per run, 120 for scheduled turns. Switch timing excludes opening and navigating the picker; both workflows separately verify a subsequent prompt and durable reply. Timings end at reconstructed terminal output, not physical pixels.

Run 2 retained three slower turns in its last round: one text turn at 317.86 ms and two quick-tool turns at 574.76 and 458.32 ms. No simultaneous stack or time-resolved trace was collected. Their cause remains unresolved; neither they nor the earlier 1.86-second outlier were discarded.

## Environment, artifacts and probe failures

Same Apple M5 Pro / 64 GiB host, macOS 27.0 arm64, Python 3.9.6 and source revision `c046bf18`, package 0.91.0. Both successful long runs recorded binary SHA-256:

```text
4e350ceaf42890dfd54f20bf51bea9b82d4162b5d56af86f45ea279174a95b7f
```

Local ignored artifacts: `target/profiling/pty-lifecycle/run-1/results.json`, `run-2/results.json`, and `comparison-summary.json`. Reports retain individual timings, resource samples, summary identifiers, fixture requests, validation status and script hashes. Temporary homes, session histories and executable copies are deleted after each run. No credentials, private sessions, paid providers or persistent user settings were used.

Exploratory `probe*` directories are excluded from the results. Their failures exposed measurement assumptions:

- A rapid-submission probe received `previous prompt worker still shutting down`. Lifecycle mode now uses explicit pacing; it does not retry that submission or claim a readiness fix. That probe used a different executable hash, `4664ed28d3e0d71211ce0c91bee98ae18530d7c007ad517a8a02851f3e4d0798`, so it cannot establish behavior of the baseline executable.
- macOS omits the username on additional thread-list rows; the first resource parser rejected that valid output. Corrected parsing was checked with a live thread and pipe lifetime test.
- Enter initially accepted slash autocomplete instead of executing `/new`. Commands now dismiss autocomplete before submission.
- A new session file appears after its first persisted prompt, not immediately after `/new`. The harness now verifies that workflow boundary.
- The picker appeared inside an existing bordered transcript; the first selector inspected the wrong border segment. It now checks the actual selected list cell. That failed probe needed forced shutdown because the picker intercepted exit; cleanup now closes the picker before requesting exit. Successful long runs needed no forced termination.

The executable changed between probes even though source revision and working-tree scope were unchanged. A rebuild completed before the long runs. To prevent later build activity from changing the measured executable, run 2 and the current harness execute a private copied snapshot and hash that copy. Run 1 predates this safeguard and hashes the build output before launch; this distinction remains in its evidence. Both long-run hashes matched the earlier baseline. No claim is made about what produced the differing probe binary.

## Reproduce and validation

```sh
cargo build --release --locked --bin magi-code
python3 -m unittest discover -s scripts -p 'test_profile_interaction.py'
python3 scripts/profile_interaction.py --cycles 20 --idle-seconds 10 \
  --lifecycle-rounds 6 --lifecycle-pause 20 \
  --out-dir target/profiling/pty-lifecycle/new-run
```

Repeat sequentially into a different, nonexistent directory. Lifecycle mode requires macOS `ps` and `lsof`. `--lifecycle-rounds` accepts 0-12, default 0; each enabled round adds 20 turns, compaction and switching. `--lifecycle-pause` accepts 1-60 seconds, default 30, applied after each operation. Runtime depends on round count and waits. No profiler was attached in these long runs.

Five Python checks, the existing CPU-wrapper self-test, `cargo fmt --check`, and `git diff --check` passed at measurement time. A final code review covered counter scope, workflow assertions, timing boundaries, bounded waits, failure artifacts and executable identity. Earlier Rust edits remain unchanged; their release-suite and Clippy validation is recorded in the prior baseline. Changes were uncommitted at this measurement stage.

Precommit review moved incomplete-lifecycle detection into report validation; it previously ran after validation errors were collected. A sixth Python check covers absent, incomplete and completed lifecycle evidence. All six checks, the CPU-wrapper self-test, formatting and diff checks passed. The two recorded long runs completed their lifecycle workflows and remain valid.

Remaining gaps: multi-hour or overnight workloads, more than two sessions, realistic compaction quality, allocation ownership, crash/restart recovery and physical-terminal measurements. Current evidence does not justify a speculative leak fix or performance gate.
