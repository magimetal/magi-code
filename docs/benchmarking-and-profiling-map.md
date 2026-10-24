# Benchmarking and profiling catalog

This catalog collects measurement ideas and historical findings from the 0.91.0 investigation: initial source `c046bf18`, baseline `7a62c8c7`, and follow-up `861a1906`. These observations are not current performance guarantees. Use the [profiling guide](features/profiling-benchmarks.md) for maintained commands.

Scope: speed, reliability, resource use, cost, and user experience across the runtime, tools, storage, terminal interface, and integrations. The original source inspection was targeted, not an every-file review.

Initial discovery exclusions: no measurements or implementation during catalog creation. User subsequently approved interaction, cancellation and growing-session measurements; see [component baseline](archive/interaction-baseline-2026-09-27.md) and [real application PTY baseline](archive/pty-interaction-baseline-2026-09-27.md). No private sessions, live model calls, persistent user-settings changes, performance guarantees or approved CI thresholds. The broader catalog remains discovery material, not an approved delivery plan.

Status legend: **CONFIRMED** = user-requested or explicitly accepted; **EVIDENCE-BACKED** = supported by inspected material; **PROVISIONAL** = recommendation or inference; **OPEN-NONBLOCKING** = unresolved but does not prevent this catalog; **OPEN-BLOCKING** = must resolve before affected work; **STALE** = invalidated evidence awaiting reconciliation.

## Main recommendation

Measure complete user workflows first, then profile whatever consumes their time. Pair every speed result with correctness, completeness, and resource checks. A fast search that omits needed files, a quick cancellation that leaves children running, or a cheap answer that fails its task is not an improvement.

User-approved starting scope: everyday interaction, cancellation and growing conversations. Remaining priority recommendations are **PROVISIONAL**: submit-to-first-useful-output, tool-to-next-request overhead, durable recovery, and time/cost to verified task completion. Initial offline measurements do not rank every product bottleneck.

This catalog contains **150 measurement opportunities across 22 areas**. They are choices, not a recommendation to build 150 separate harnesses. Many belong in shared scenario suites.

Reading routes: [existing assets](#existing-measurement-assets) · [150-item catalog](#catalog-150-opportunities) · [first suites](#recommended-first-measurement-suites) · [comparison method](#how-to-obtain-trustworthy-comparisons) · [open questions](#2-known-unknowns).

## 1. Known knowns

| Item | Status | Evidence and consequence |
| --- | --- | --- |
| Broad, educational benchmark/profiling catalog requested | CONFIRMED | User request covers speed, reliability, stability, performance, and UX; include quality and failures, not CPU alone. |
| Investigate response stalls, cold Unicode layout and longer-session memory | CONFIRMED | User requested deeper investigation after the baseline review. Continue bounded offline measurements and source attribution; no speculative runtime fix, paid provider or private capture. |
| Reuse existing harnesses before introducing infrastructure | EVIDENCE-BACKED | Existing CPU/memory scripts, ignored Rust measurements, and render fixtures below. No dedicated `[[bench]]` target or Criterion dependency in inspected [Cargo.toml](../Cargo.toml). |
| UI and execution have separate owners | EVIDENCE-BACKED | [TUI guide](../src/tui/AGENTS.md), [controller guide](../src/tui/controller/AGENTS.md), [agent guide](../src/agent/AGENTS.md). Measure queue wait, worker work, application drawing, and terminal display separately. |
| Durable ordering constrains optimizations | EVIDENCE-BACKED | [Session guide](../src/sessions/AGENTS.md), [agent guide](../src/agent/AGENTS.md). Input/call/result persistence and partial outcomes are correctness requirements, not optional benchmark overhead. |
| Provider retry eligibility depends on semantic progress | EVIDENCE-BACKED | [openai_stream.rs](../src/providers/openai_stream.rs), especially retry branch around lines 199-230. Bytes received and useful progress are different measurements. |
| Three different caches must not be conflated | EVIDENCE-BACKED | [Replay reuse](features/session-replay-reuse.md), [context.rs](../src/context.rs), [provider cache diagnostics](features/sessions-context-cache.md). In-memory replay, test-only conversation-cache material, and remote provider prompt caching serve different purposes. |
| Existing measurements are partial evidence | EVIDENCE-BACKED | Harnesses cover selected paths, not every OS, physical terminal, integration, or realistic failure combination. Successful tests alone do not establish performance or model accuracy. |
| Welcome animation explains initial-screen output in the measured fixture | EVIDENCE-BACKED | [Paired profiling](archive/pty-profiling-followup-2026-09-27.md): about 99 kB/s animated versus 156 B/s with reduced motion; roughly 82% style-command bytes. Not evidence of physical-terminal energy cost. |
| Paced compaction/switching resource workflow completed | EVIDENCE-BACKED | [Two eight-minute runs](archive/session-lifecycle-resources-2026-09-27.md) passed 12 checkpoints/switches, ended at 40.3-40.5 MiB RSS, and returned to 8 threads / 9 numeric descriptors. Synthetic two-session workload, not multi-hour leak proof. |
| Cold Unicode layout is a repeatable UI-thread cost | EVIDENCE-BACKED | [Deeper investigation](archive/performance-investigation-2026-09-27.md): three process runs of first-display/resize diagnostics show 30.44-39.18 ms median ranges at widths 80/120, versus 0.132-0.166 ms cached. Source path and native samples identify exact non-ASCII row measurement during drawing. |
| Exact cell fitting reduces cold Unicode layout cost | EVIDENCE-BACKED | [Matched measurements](archive/performance-investigation-2026-09-27.md#4-approved-optimization-and-concurrent-capture-follow-up): 30 observations per phase across three process pairs. Unicode cold medians 30.787 → 21.409 ms at width 80, 36.293 → 24.255 ms at 120, 21.391 → 16.500 ms at 40. Positive exact Ratatui cell widths bypass reflow only when padded content fits; exceptional lines retain full wrapping. Still not bounded-frame work. |

### Existing measurement assets

| Asset | Already measures or supports | Important limit / extension opportunity |
| --- | --- | --- |
| [scripts/profile_cpu.py](../scripts/profile_cpu.py), [CPU guide](features/cpu-hotspot-profiling.md) | Six scenario entries: startup discovery, SSE parsing, heavy transcript, render pipeline, streaming simulation, process timeout cleanup; JSON/Markdown artifacts | Reports workload timing; does not automatically capture CPU stack samples or idle-terminal profiles. Separate profiler attachment required. |
| [scripts/profile_memory.py](../scripts/profile_memory.py), [memory guide](features/memory-usage-profiling.md) | Five shared workloads; warmed build, isolated helper, normalized `RUSAGE_CHILDREN.ru_maxrss` | Child-process high-water measurement around Cargo invocation, not allocation attribution, retained heap, leak proof, or simultaneous process-tree memory. Does not include render-pipeline entry from CPU wrapper. |
| [scripts/profile_interaction.py](../scripts/profile_interaction.py), [PTY baseline](archive/pty-interaction-baseline-2026-09-27.md), [profiling follow-up](archive/pty-profiling-followup-2026-09-27.md) | Actual CLI in a disposable PTY with local scripted provider; draft feedback, text/tool turns, cancellation/recovery, idle CPU, RSS and shutdown; optional application/observer profiles and motion comparison | Reconstructed output, not physical pixels; approximate Unicode observer; short sessions do not establish leaks or long-duration stability. macOS verified only. |
| [profile_harness.rs](../src/profiling/profile_harness.rs) | Idle, streaming, heavy transcript, scrolling, resize, modal render scenarios; TestBackend and crossterm output modes | In-memory backend, ANSI sink, real stdout, and actual visible pixels are different evidence levels. |
| [profile_harness/scroll.rs](../src/profiling/profile_harness/scroll.rs), [mixed.rs](../src/profiling/profile_harness/mixed.rs) | Deep-history/selection/long-reply scrolling; selected/unrelated streaming popups; massive activity mixtures | Synthetic massive activity path bypasses disk-session loader. Private-session mode exists but needs explicit private input; excluded here. |
| [tui/perf.rs](../src/tui/perf.rs) | Drain/draw timings, backlogs, projected cards, prompt-edit-to-draw and scroll-apply-to-draw | Compiled into tests/debug builds, not ordinary release binary. Scroll timing excludes input capture/queue delay and physical display. |
| [Repeated setup](features/repeated-setup-benchmarks.md), [repeated_setup_bench.rs](../src/profiling/repeated_setup_bench.rs) | Settings/profile setup, repeated provider overrides, tool-definition body construction | Published results are historical local comparisons, not product budgets. Verify each measured cache path remains production-relevant. |
| [replay_cache.rs profiling](../src/context/profiling/replay_cache.rs), [replay guide](features/session-replay-reuse.md) | Growing-session comparison; scans, bytes, parsed events, replay builds, hits | Small historical sample counts cannot support strong tail-latency claims. Add realistic growth, mutation, and platform cases. |
| [fs_cache.rs](../src/tools/fs_cache.rs), [profile_harness.rs](../src/profiling/profile_harness.rs) | Large directory reuse; find cold/warm/filter comparisons; content-search comparisons | Retained name bytes are not total heap. Legacy `fffind`/`ffgrep` workload names are not current public tool names. Check result parity and scan completeness. |
| [sessions/write.rs](../src/sessions/write.rs), [rendering/highlight.rs](../src/rendering/highlight.rs), [TUI workload guide](features/cpu-hotspot-profiling.md) | Session snapshot sizes, source highlighting, large streaming responses and text modals | Snapshot microbenchmarks do not establish complete session resume speed; TestBackend does not establish physical-terminal latency. |
| [Prompt-cache audit](features/prompt-cache-audit-scripts.md), [tool-output measurement](features/tool-output-measurement.md) | Stable-prefix analysis, optional live checking, offline per-result compression estimates | Static stability is not a remote cache hit. Offline savings are sampled, unweighted local token estimates, not billing savings or evidence of model comprehension. |
| [Verification](features/verification.md), [release checks](release.md#2-verify-once) | Formatting, debug/release compilation, strict Clippy, dependency and API checks (local; no CI) | No correctness-test suites, test-health artifacts or statistical performance gate. Profiling workloads run manually. |

## 2. Known unknowns

All items below are **OPEN-NONBLOCKING** for discovery. They become prerequisites only for the indicated later work. Owners are proposed roles, not assigned people.

| Question | Recommended starting option | Owner / next action | What requires resolution |
| --- | --- | --- | --- |
| Which machines and terminals represent users? | macOS/Ghostty as one initial lane, not universal baseline; add Linux and supported Windows workflows | Maintainer: nominate reference hosts and terminal versions | Cross-platform claims and hard timing gates |
| What delay is unacceptable? | Establish baseline distributions, then agree workflow-specific targets | Product owner + maintainer: choose latency and recovery budgets | Pass/fail performance thresholds |
| What workloads represent daily use? | Synthetic small/medium/near-limit fixtures plus separately consented sanitized cases | Maintainer + users: nominate repositories, histories, languages, workflows | Population-wide performance claims |
| How much live-provider spend is allowed? | Offline by default; live runs separately scheduled and capped | Owner: choose providers, models, frequency, cost ceiling | Paid accuracy, cache, and network measurements |
| What matters most: speed, cost, autonomy, safety, battery? | Report separately rather than inventing weighted overall score | Product owner: rank outcomes | Trading one outcome against another |
| Who maintains measurements? | Existing subsystem owns its scenario and correctness checks | Maintainer: assign owners and recurring review | Enforced continuous benchmark program |
| Can private sessions ever be used? | Public/synthetic fixtures first; explicit consent, redaction, retention policy before private captures | Data owner: approve scope | Private replay, profiling dumps, shared artifacts |
| Which regressions should stop a release? | Correctness/safety failures first; noisy timing changes initially advisory | Release owner: approve statistical rules | Release-blocking performance automation |
| Which waits explain the original 1.86-second reply delay? | Add bounded observer timelines and repeated controls; capture native stacks on a reproducible application-side stall | Runtime/harness owner: distinguish waiting, observer work and application work | Attributing the original stall or choosing a fix |

## 3. Unknown knowns surfaced

| Item | Status | Evidence versus inference |
| --- | --- | --- |
| “Fast” needs several definitions | PROVISIONAL | Recommend separate startup, input, first-useful-output, cancellation, and verified-completion metrics. User has not chosen their relative weights. |
| “Reliability” includes truthful failure, not just success rate | EVIDENCE-BACKED | Session outcomes, partial tool effects, withheld assessments, incomplete usage, and stale worker handling are explicit repository contracts. A visible bounded failure can be correct behavior. |
| User sees combined system, not isolated Rust code | PROVISIONAL | Include provider, child tools, terminal emulator, disk, and human approvals in workflows, but attribute their contributions separately. |
| Verification policy changed after discovery | EVIDENCE-BACKED | [Verification](features/verification.md): correctness-test suites and test CI removed; only opt-in benchmark/profiling workloads retained. Compilation and measurements do not establish runtime correctness. |
| Mac/Ghostty context is available, user-population mix is not | EVIDENCE-BACKED | Current execution environment provides one useful manual lane; it does not establish supported-platform coverage or representativeness. |
| Recommendations are not accepted defaults | OPEN-NONBLOCKING | No stakeholder responses collected on workload weights, hosts, thresholds, or spend. Catalog proceeds without silently treating silence as agreement. |
| Successful workflow checks are not an all-clear on performance | EVIDENCE-BACKED | Baseline passed cancellation and shutdown while retaining slow replies and cold layout cost; user requested further investigation rather than treating passes as proof of no red flags. |

## 4. Unknown unknowns and measurement traps

| Finding | Status | Evidence / impact / owner action |
| --- | --- | --- |
| Render speed can look excellent while terminal still feels slow | EVIDENCE-BACKED | [CPU guide](features/cpu-hotspot-profiling.md), [perf.rs](../src/tui/perf.rs): input queue, output writes, emulator paint are distinct. TUI owner: add timestamped input and separate real-terminal evidence. |
| Existing debug counters cannot diagnose ordinary release executable as-is | EVIDENCE-BACKED | `cfg(any(test, debug_assertions))` in [perf.rs](../src/tui/perf.rs) and [run_loop.rs](../src/tui/controller/app/run_loop.rs). TUI owner: specify build/instrumentation mode in every report. |
| UI drain budget is not a hard maximum handler duration | EVIDENCE-BACKED | [drain.rs](../src/tui/controller/drain.rs) defines 128 events / 2 ms. A cooperative loop budget cannot preempt one slow event. TUI owner: measure worst event-handler time and actual overruns. |
| Fast parser fixtures can hide transport, backpressure, and framing costs | PROVISIONAL | Extend local parser runs with scripted transport chunking and slow consumers; provider owner separates parser throughput from delivery latency. |
| Low CPU can mean waiting or deadlock, not efficiency | PROVISIONAL | Pair CPU samples with wall time, thread waits, queue age, and progress counters; runtime owner investigates blocked stacks. |
| Low memory after fast exit can hide growth during long sessions | EVIDENCE-BACKED | Peak-only wrapper lacks time-series allocation/retention attribution. Runtime owner adds repeated-workflow soak measurements. |
| Existing context-cache benchmark names can point to non-live paths | EVIDENCE-BACKED | [context.rs](../src/context.rs) makes `cache` test-only. Context owner checks production reachability before optimizing its numbers. |
| Physical durability and process-crash recovery are different | PROVISIONAL | Fault-injected write/sync tests and killing process do not emulate power loss or disk-controller behavior. Storage owner labels fault model and avoids stronger claims. |
| Bounded output can improve apparent speed by losing utility | EVIDENCE-BACKED | Tool contracts expose partial scans and omissions. Tool owner compares useful coverage, truncation, and follow-up work alongside latency. |
| Test builds can differ from production even in release mode | EVIDENCE-BACKED | [openai_stream.rs](../src/providers/openai_stream.rs) has test-specific semantic timeout; TUI counters also depend on `cfg(test)`. Harness owner records overrides and verifies production binary workflows separately. |
| Confidence is not task correctness | EVIDENCE-BACKED | [Jev reference](features/jev-and-internal-tooling.md), [TypeSafe confidence](https://docs.typesafe.ai/confidence.md). Evaluation owner uses independently labeled outcomes; never converts confidence directly into success rate. |
| Background work may move cost rather than remove it | PROVISIONAL | Early readiness can coexist with CPU/disk spikes, input jank, or shutdown delay later. Runtime owner measures startup plus first interaction and cleanup. |
| Response-delay cause remains unresolved after concurrent-capture work | OPEN-NONBLOCKING | [Follow-up](archive/performance-investigation-2026-09-27.md#lifecycle-capture-outcome): six-round control retained a 458 ms tool turn; traced lifecycle did not cross 250 ms. One initial 271 ms turn triggered app/observer sampling with only 3-7 ms left before output. Aggregates extend beyond the event and cannot establish cause. Runtime/harness owner: obtain earlier/time-resolved coverage on recurrence before choosing a fix; do not attribute ASCII stalls to Unicode layout. |
| Retained-memory ownership and multi-hour stability remain unresolved | OPEN-NONBLOCKING | [Deeper investigation](archive/performance-investigation-2026-09-27.md): 12-round, 19.5-minute lifecycle run ended at 40.56 MiB with 8 threads / 9 numeric descriptors after transient extra counts. Different history and pacing prevent attributing savings to compaction alone. Runtime owner: allocation ownership, longer uncompressed histories and multi-hour workloads before leak claims. |
| Instrumentation and benchmark coordination can change behavior | PROVISIONAL | Logging, locks, allocation hooks, parallel tests, and profilers perturb results. Harness owner measures overhead and runs comparison lanes in isolation. |
| Original slow interval did not consume proportionately more application CPU | EVIDENCE-BACKED | `target/profiling/pty-interaction/run-3/results.json`: turn-45 to turn-50 snapshots span 5.208 seconds and 0.16 CPU seconds, versus neighboring five-turn CPU deltas of 0.15-0.17 seconds. Sustained app computation alone is not supported; the waiting/scheduling boundary remains unknown. |

## Measurement vocabulary

- **Benchmark:** repeat fixed workflow and compare outcomes, duration, resources, or capacity. Answers “how much?”
- **Profile:** attribute cost to functions, allocations, disk/network operations, lock waits, threads, or output. Answers “where and why?”
- **Load/stress test:** increase arrival rate or workload size until limits, then observe bounded degradation and recovery.
- **Soak test:** repeat realistic workflows for hours to expose retained memory, leaked resources, accumulating latency, and stale state.
- **Fault/recovery test:** inject a named failure and verify what happened, what survived, what stopped, and what user sees.
- **Quality evaluation:** score task outcomes against independent criteria. Needed for model choices, semantic protections, summaries, and “useful” output.
- **Usability study:** observe people completing tasks; measure confusion, corrections, approvals, and perceived delay. A frame benchmark cannot replace this.

Method tags below: `B` benchmark, `P` profile, `F` fault/stress/soak, `Q` quality evaluation, `U` usability/physical-terminal check. Every catalog row has status **PROVISIONAL**: a proposed measurement, not a discovered defect or claim of missing tests. Source links establish where the workflow lives, not that the proposed harness already exists.

## Catalog: 150 opportunities

### A. Whole user workflows

Sources: [agent runtime](../src/agent/AGENTS.md), [Mission Control](features/mission-control-tui.md), [interaction profiler](../scripts/profile_interaction.py).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| A01 | B P | Launch to usable prompt | Process start → first frame → accepts input; fresh/existing configuration, cold/warm process, many sessions and skills. |
| A02 | B P | Resume to usable history | Selection → first visible history → correct input readiness; session bytes/events, stale metadata, cold display caches. |
| A03 | B P | Submit to first useful output | Submission acknowledgement, durable input, request start, first semantic event, first visible useful text; separate each delay. |
| A04 | B P Q | Complete one tool-assisted turn | Prompt → read/search → edit → validation → final answer; local overhead, provider waits, tool time, correctness. |
| A05 | B F | Interrupt active work | Cancel input → acknowledgement → worker/tool cessation → recoverable durable state → next accepted prompt; partial effects reported. |
| A06 | B F | Recover from failed turn | Disconnect/tool failure → actionable error → safe retry/resume; lost work, duplicate actions, human steps, recovery time. |
| A07 | B P Q | Finish long multi-turn task | End-to-end time, successful milestones, compactions, repeated reads, corrections, cost; same task and acceptance checks. |
| A08 | B F U | Exit and relaunch safely | Exit → terminal restored → owned children gone → successful resume; active provider, shell, MCP, LSP, and saves. |

### B. Startup, configuration, and discovery

Sources: [repeated setup](features/repeated-setup-benchmarks.md), [startup harness](../src/profiling/profile_harness.rs), [configuration](../src/config/AGENTS.md), [instruction/skill rules](../src/AGENTS.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| B01 | B P | Load effective configuration | Read/parse/merge/validate time, allocations and I/O; global/project scopes, large unknown fields, invalid settings. |
| B02 | B P F | Maintain schema and save settings | Schema generation/write avoidance; changed-fields save latency, lock contention, concurrent saves, preserved unknown fields. |
| B03 | B P | Discover and read instructions | File count/bytes, canonicalization, deduplication, configured order, touched-directory depth; discovery versus actual text load. |
| B04 | B P | Discover skills and profiles | Roots, descriptors, body sizes, collisions, disabled/malformed entries; descriptor cost versus first selected skill/reference read. |
| B05 | B P F | List startup sessions | Session count, sidecar hits/misses, metadata rebuilds, malformed files, retention overlap; readiness and background completion separately. |
| B06 | B P | Reuse run preparation | Settings/profile/provider setup per prompt and repeated override; cache hit/miss, changed account/model/configuration. |
| B07 | B F | Critical versus decorative startup | Slow catalogs, themes, quotas, titles or cleanup; first-input delay, later jank, stale completions, failure isolation. |

### C. Prompt assembly, context, and token efficiency

Sources: [prompt construction](features/prompt-construction.md), [context](../src/context/AGENTS.md), [replay_cache.rs](../src/context/replay_cache.rs), [tool-output measurement](features/tool-output-measurement.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| C01 | B P | Build actual provider request | Prompt merge, tool schemas, serialization, bytes, allocations; static/filtered/dynamic tools and provider families. |
| C02 | B P F | Replay growing history | Cold replay, unchanged reuse, append invalidation, rotation, same-size rewrites; scans, bytes, clones, normalized result parity. |
| C03 | B P Q | Estimate request token budget | Tokenization time, memory, projection reuse; estimate error against observed provider usage where comparable, by model and content type. |
| C04 | B Q | Preserve remote prompt-cache affinity | Cached-token fraction, prefix stability, observed hit/miss, first-output latency and cost; retries, tools, account/model changes. |
| C05 | B Q | Avoid duplicate instruction/skill bodies | Bytes/tokens saved, projection time, validated earlier coverage, task success; no false assumption that model saw omitted instructions. |
| C06 | B Q | Bound and compress tool output | Full-item token savings, transform cost, retained evidence, follow-up calls, answer accuracy; offline estimates versus request-weighted live results. |
| C07 | B F | Handle context limits | Near/at/over configured budgets, static prompt too large, estimate error, failed compaction; admission correctness and clear recovery. |

### D. Provider transport, streaming, and authentication

Sources: [provider guide](../src/providers/AGENTS.md), [openai_stream.rs](../src/providers/openai_stream.rs), [transport.rs](../src/providers/transport.rs), [SSE fixtures](../scripts/fixtures/cpu_profiling), [authentication](features/provider-authentication.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| D01 | B P | Establish and reuse connections | DNS/connect/TLS/request preparation where observable; first versus reused connection, endpoint/proxy conditions, local versus live server. |
| D02 | B P | Parse SSE/event streams | Bytes/events per second, allocations, peak buffers; every-byte chunking, UTF-8 splits, long arguments, mixed reasoning/tools/usage. |
| D03 | B P | Deliver streaming progress | First byte versus first semantic event versus visible text; inter-event gaps, parser/sink delay, slow consumers and bursts. |
| D04 | B F | Detect stalled or incomplete streams | Byte-idle versus semantic-idle timeout, heartbeat-only traffic, missing completion, partial tool arguments; overshoot and reported outcome. |
| D05 | B F | Retry transient failures safely | 429/408/server failures, retry headers, backoff and cancellation; attempts, elapsed deadline, no duplicated accepted output or tool effects. |
| D06 | B F | Refresh and isolate credentials | Fresh/expired credentials, concurrent refresh, 401, account change/logout; wait time, duplicate refreshes, wrong-account prevention. |
| D07 | B Q F | Compare supported provider protocols | Same scripted semantic turn across Responses, Chat Completions, Anthropic, compatible endpoints; ordering, usage, tool-call validity, errors. |
| D08 | B P F | Run Claude subscription bridge | Subprocess/relay setup, admission, native request conversion, completion/usage validation, cancellation and process/socket cleanup. |
| D09 | B Q | Compare live model/service settings | Time to useful output and verified completion, success, tokens and cost; model, reasoning effort, service tier, context size, region/time. |

### E. Agent orchestration and continuation

Sources: [agent guide](../src/agent/AGENTS.md), [provider_stream.rs](../src/agent/provider_stream.rs), [tool_lifecycle.rs](../src/agent/tool_lifecycle.rs), [steering.rs](../src/agent/steering.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| E01 | B P | Local overhead between provider requests | Last accepted event/tool result → durable records → next request; attribute serialization, token projection, hooks, protection, scheduling. |
| E02 | B F | Preserve tool-call lifecycle | Multiple calls, partial arguments, result failures, continuation; ordering, identity, executed count, durable record completeness. |
| E03 | B F | Apply user steering | Input → persisted acknowledgement → first request honoring it; busy tools, compaction, failures, retained unacknowledged input. |
| E04 | B F | Recover partial responses | Interrupted text versus incomplete tool arguments versus completed tool progress; recovery eligibility, extra requests, duplicated work, truthful partial output. |
| E05 | B F | Reconcile lost final notifications | Full/disconnected UI queue, worker completion races; final state, usage, errors, and cancellation preserved despite delivery failure. |
| E06 | B P F | Propagate cancellation across boundaries | Preparation, HTTP, retry sleep, locks, tools, verification, compaction; per-boundary acknowledgement and actual cessation latency. |

### F. Mission Control input and event delivery

Sources: [controller guide](../src/tui/controller/AGENTS.md), [drain.rs](../src/tui/controller/drain.rs), [input_bridge.rs](../src/tui/controller/input_bridge.rs), [perf.rs](../src/tui/perf.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| F01 | B P U | Type during active output | Captured key → state update → successful draw → visible change; idle, rapid streaming, tool floods, subagents. |
| F02 | B P U | Paste and edit large prompts | Paste-to-ready, insertion/deletion/undo, wrapping and allocations; multiline text, Unicode, long unbroken lines, maximum accepted input. |
| F03 | B P | Autocomplete and prompt suggestions | Key → candidates → visible/accepted suggestion; workspace size, ignore rules, skill count, history length, cancellation of stale work. |
| F04 | B P U | Scroll bursts under load | Input queue age, coalesced batches, apply-to-draw, final position, skipped/delayed feedback; mouse and keyboard. |
| F05 | B P F | Drain saturated event queues | Arrival/service rates, depth, oldest age, producer waits, preview drops, critical delivery failures, input fairness. |
| F06 | B P | Find long UI-thread operations | Longest handler, wall/CPU stacks, lock waits, filesystem/formatting work, budget overruns; do not infer from average FPS. |
| F07 | B F U | Focus, modal, selection and resize races | Action latency, wrong-target input, selection preservation, stale geometry, request-generation checks during session/side/child switches. |
| F08 | B P | Idle UI energy and wakeups | CPU, wakeups, redraw count, bytes, timer activity; unfocused/focused, cursor blink, overlays, background refresh, battery state. |

### G. Rendering and physical terminals

Sources: [render harness](../src/profiling/profile_harness.rs), [rendering](../src/rendering), [transcript cards](../src/tui/transcript_cards), [terminal images](features/terminal-images.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| G01 | B P | Draw representative frames | Layout/projection/Markdown/highlighting/buffer diff/backend/write/flush time; idle, streaming, large histories, many activities. |
| G02 | B P | Render appended streaming text | Work per appended byte, allocations, completed-prefix reuse, final Markdown transition; ASCII, Unicode, code, unbroken text. |
| G03 | B P F | Invalidate render caches correctly | Warm versus width/theme/focus/content changes; hit rate, rebuild work, memory, stale or missing content. |
| G04 | B P | View deep history and huge modals | Initial indexing versus repeated viewport draw, rows projected, history length and scroll depth; output/detail/summary/system-prompt views. |
| G05 | B P | Highlight code and render diffs | Cold/warm syntax setup, lines/bytes per second, long lines, mixed languages, large diffs, malformed fences. |
| G06 | B P U | Write terminal output | Changed-cell ratio, ANSI bytes, write/flush calls and blocking; TestBackend → sink → PTY/real stdout measured separately. |
| G07 | B U | Validate visible terminal behavior | Input-to-pixels, tearing/flicker, repaint stalls, Unicode widths, resize, scroll; Ghostty/Kitty/other relevant terminals and multiplexers. |
| G08 | B P F U | Display local image previews | Decode/resize/base64/upload time, cache memory, image bytes/placements, clipping, overlays, stale results and exit cleanup; text fallback. |

### H. Repository discovery, reading, and search

Sources: [tool guide](../src/tools/AGENTS.md), [workspace.rs](../src/tools/workspace.rs), [fs_cache.rs](../src/tools/fs_cache.rs), [grep](../src/tools/grep), [AST search](../src/tools/ast_grep).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| H01 | B P F | Walk workspaces | Entries/second, metadata calls, I/O, memory; depth, wide directories, ignored/generated trees, symlinks, permission failures, cancellation. |
| H02 | B P F | Reuse directory listings | Cold/warm enumeration, cache retention and invalidation, external changes, many roots, slow filesystems; stale results versus speed. |
| H03 | B P Q | Find paths | Query time, ranking utility, output coverage and pagination; many similarly named paths, common/no-match queries, filtered and partial scans. |
| H04 | B P F | Search text | Literal/regex/multiple-pattern throughput, regex setup, context expansion, ranked/raw modes, pagination, huge/minified files and no matches. |
| H05 | B P F | Search/outline syntax trees | Read/parse/query/format time and memory by language; outline versus search, malformed code, tree limits, rewrite previews, deadline overshoot. |
| H06 | B P F | Read files and selectors | Time/bytes actually read, anchor/hash cost, allocations; tail/range/multi-file reads, long lines, binary rejection, bounded output. |
| H07 | B Q | Make results useful within limits | Relevant evidence returned per byte/token, path/line accuracy, omitted matches, follow-up calls; exact fixture oracle for completeness. |
| H08 | B F | Handle changing or hostile repositories | Replacements during reads, unreadable paths, symlink races, FIFOs, oversized inputs; bounded termination, containment, truthful partial metadata. |

### I. Editing, checkpoints, and restore

Sources: [hash_edit](../src/tools/hash_edit), [fs.rs](../src/tools/fs.rs), [checkpoints](../src/checkpoints), [session/checkpoint reference](features/sessions-context-cache.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| I01 | B P F | Apply anchored edits | Parse/validate/hash/patch/write time; file size, hunk count, multi-file changes, stale anchors, CRLF and Unicode. |
| I02 | B P F | Apply syntax-block edits | Language parsing and block resolution, ambiguous/invalid anchors, nested blocks; correct target and bounded resources. |
| I03 | B P F | Serialize conflicting file mutations | Lock wait/hold time, fair progress, same/different canonical paths, concurrent agents/processes; no lost edits. |
| I04 | B P F | Publish atomic file changes | Temporary-file/rename/sync cost, parent validation, permission errors, disk-full and interrupted publication; old/new/uncertain outcome. |
| I05 | B P | Capture file checkpoints | Snapshot reads, hashing, blob reuse, ledger append, disk growth; many files, repeated edits, eligibility and size limits. |
| I06 | B F Q | Restore selected files/turns | Planning and restore time, conflict detection, external edits, deleted/renamed files, partial failure; never overwrite unapproved state. |
| I07 | B P F | Track confirmed versus inferred effects | Mutation evidence, failed partial edits, shell uncertainty, restored files, compaction/pruning; complete truthful audit without extra sensitive data. |

### J. Shell commands and process ownership

Sources: [bash.rs](../src/tools/bash.rs), [process.rs](../src/tools/process.rs), [shell commands](features/tools-and-safety.md#shell-commands), [cleanup harness](../src/profiling/profile_harness.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| J01 | B P | Launch commands | Validation/protection/spawn/first-output overhead; trivial commands, ambient versus sanitized environment, shell startup profiles. |
| J02 | B P F | Capture large command output | stdout/stderr throughput, buffering, redaction, truncation, UI load, memory; floods, interleaving, missing newlines, binary/control bytes. |
| J03 | B F | Stop process trees | Deadline overshoot, terminate/kill stages, actual descendant exit, pipe closure; grandchildren, ignored signals, inherited pipes. |
| J04 | B F | Cancel blocked subprocess I/O | Stdin backpressure, stalled stdout/stderr, lock acquisition, cancellation; no indefinite join or orphan reader/writer. |
| J05 | B F | Repeated process lifecycle | Spawn/reap failures, descriptor/handle leaks, zombie count, rapid start/cancel loops, concurrent commands. |
| J06 | B U F | Show truthful command status | First progress, completed output, exit code/signal/timeout/cancel distinction, direct shell versus tool mode; meaningful error and retry path. |

### K. Code Mode orchestration

Sources: [Code Mode contract](features/code-mode.md), [engine.rs](../src/code_mode/engine.rs), [agent bridge](../src/agent/code_mode.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| K01 | B P | Enter and execute JavaScript | Runtime creation, compilation, execution, discovery calls, conversion and return serialization; small versus large batches. |
| K02 | B Q | Batch mechanical work versus direct calls | Same task/results: model round trips, elapsed time, tokens, host calls, error repair; batch size and returned detail. |
| K03 | B P F | Enforce memory/result limits | Large strings versus many small objects, encoded buffers, nested conversion, source/return/result caps; actual peak memory and clean failure. |
| K04 | B F | Enforce computation and cancellation budgets | Infinite loops, heavy serialization, host waits, protection/approval; distinguish JavaScript compute allowance from entire batch wall time. |
| K05 | B P F | Persist nested calls/results | Session-byte and per-batch budget costs, required-write failures, pending outer result; no execution without required call record. |
| K06 | B Q F | Recover partially completed batches | Successful edits before later failure/cancel/limit, unknown calls, withheld results; accurate execution evidence and no automatic replay of effects. |

### L. Parallel subagents and side conversations

Sources: [subagent guide](../src/subagents/AGENTS.md), [scheduler.rs](../src/subagents/scheduler.rs), [side conversation](features/side-agent.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| L01 | B P Q | Schedule bounded parallel tasks | Queue wait, utilization, total completion time, per-task slowdown; one worker through configured limit, uneven task lengths. |
| L02 | B P F | Scale child setup and nesting | Provider/profile/schema/session startup, memory/threads, depth/task ceilings, admission failure; no oversubscription or hidden widening. |
| L03 | B Q | Compare delegation with primary-only work | Same deliverable: verified success, elapsed time, tokens/cost, duplicate exploration, coordination and merge/review effort. |
| L04 | B F | Isolate child failures and controls | One child fails/hangs/cancels, targeted steering, sibling/parent progress, retained input, late completions and stable result identities. |
| L05 | B P Q | Aggregate child results | Output bounds, truncation, structured-schema validation, useful evidence retained, UI growth, correct total usage. |
| L06 | B P F U | Use side conversation during primary work | Primary/side input latency and contention, hidden side progress, reset/join/MCP cleanup, session isolation, stale output prevention. |

### M. Session storage, replay, and maintenance

Sources: [session guide](../src/sessions/AGENTS.md), [sessions/write.rs](../src/sessions/write.rs), [persistence.rs](../src/persistence.rs), [replay guide](features/session-replay-reuse.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| M01 | B P F | Append durable events | Redaction/serialization/lock/write/flush/sync/metadata cost per event/batch; record sizes, slow disk, competing writers. |
| M02 | B F | Fail each append/publication stage | Inject write, flush, sync, rollback, metadata errors; recoverable records, durable versus uncertain outcomes, no unsafe blind retries. |
| M03 | B P F | Load and hydrate saved sessions | Disk read/JSON parse/replay/UI ingestion separately; bytes, lines, event kinds, partial tails, corrupt middle records, unknown events. |
| M04 | B P F | List, preview, and switch sessions | Many sessions, stale/missing sidecars, rapidly changed selection, active background results; latency, bounded reads, right-session display. |
| M05 | B F | Coordinate leases and storage locks | Same-session multi-process admission, lease expiry/renewal, cancellation, pruning race; lock hold/wait, ownership and stale-lock recovery. |
| M06 | B P F | Prune retained history and blobs | Scan/delete/garbage-collection cost, archive size, shared blobs, active sessions, partial failures; no deletion of live/shared data. |
| M07 | B P F | Export session archive | Time/CPU/RSS/bytes, hash/compress cost, child/archive count, held-lock duration, cancellation, missing descendants, manifest completeness. |
| M08 | B F Q | Fork conversation rewind and resume | Prefix-copy time, inherited checkpoints/usage, preserved original, unsent prompt, partial fork failure; exact resumed task scope and history. |

### N. Compaction, summaries, and retained meaning

Sources: [compaction.rs](../src/compaction.rs), [auto compaction](../src/agent/runner/auto_compaction.rs), [summarizer](../src/summarizer.rs), [session contract](features/sessions-context-cache.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| N01 | B P | Generate and commit compaction | Snapshot/request/provider/archive/rotation/replay time separately; old history size, appended suffix, disk space and token reduction. |
| N02 | B F | Compact at safe boundaries | Near-limit preflight, tools finishing, steering arriving, cancellation, finite compaction allowance; original input submitted once. |
| N03 | B F | Fail compaction mid-flight | Provider error, oversized summary, snapshot change, archive/publication failure, crash; authoritative old/new generation and no lost suffix. |
| N04 | Q B | Preserve task meaning through compaction | Constraints, decisions, unresolved work, paths and evidence retained; independently checked continuation success after one/repeated summaries. |
| N05 | Q F | Preserve non-summary authority | Tool restrictions, acknowledged task scope, confirmed execution effects and usage survive rotation; summary cannot erase or upgrade them. |
| N06 | B P Q | Generate background summaries and titles | Added latency/cost/CPU, freshness, relevance, retries, cancellation, stale completion; primary responsiveness and no persistence interference. |

### O. MCP connections and remote tools

Sources: [MCP guide](../src/mcp/AGENTS.md), [client.rs](../src/mcp/client.rs), [http.rs](../src/mcp/http.rs), [stdio.rs](../src/mcp/stdio.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| O01 | B P F | Initialize servers and discover tools | Startup time, tool count/schema bytes, conversion cost, duplicate routes, one broken server among healthy servers. |
| O02 | B P | Call MCP tools | Dispatch/JSON framing/transport/remote execution/result projection; stdio versus HTTP, small/large results, cold/warm connection. |
| O03 | B P F | Overlap shared-client requests | Throughput, contention, request-ID routing, sibling fairness; tool calls must not accidentally serialize behind teardown/auth locks. |
| O04 | B F | Handle broken or hostile servers | Malformed/oversized frames, EOF, stalled stdin, unsolicited floods, HTTP errors; bounded buffers and failure of pending requests. |
| O05 | B F | Cancel, timeout, and teardown | Admission closure, sibling failures, notification-stream stop, HTTP DELETE, child exit and resource release; no reuse of timed-out connection. |
| O06 | B F | Authenticate and enforce approval | OAuth refresh contention, token rotation, denied/unapproved server, sensitive headers and error redaction; latency without weakening boundaries. |

### P. LSP diagnostics and lifecycle hooks

Sources: [LSP diagnostics](features/lsp-diagnostics.md), [hooks](features/tool-call-hooks.md), [child_pipe_writer.rs](../src/shell/child_pipe_writer.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| P01 | B P | Start/reuse language servers | First edit versus warm edit, workspace size, document bytes, full synchronization cost, idle shutdown/restart. |
| P02 | B Q F | Deliver fresh diagnostics after edits | Edit → matching-version diagnostics → bounded injection; rapid edits, late/unversioned results, unavailable server versus genuinely clean file. |
| P03 | B F | Isolate failing LSP servers | Malformed framing, blocked writes, crash, repeated failure disablement, cancellation and process cleanup; editor remains usable. |
| P04 | B P | Run lifecycle hooks | Per-phase added latency, subprocess setup, payload construction, stdin/stdout cost, many applicable hooks, output limits. |
| P05 | B F | Apply hook failure policies | Ignore/warn/block/fail, pre/post target distinctions, timeouts, cancellation, descendants; accurate `target_ran` and no silent side effects. |
| P06 | B Q F | Inject allowed hook context | Parsed context count/bytes, token growth, role validation, redaction, malformed output and payload-ref files; relevant context without leakage. |

### Q. Semantic protection, verification, and privacy

Sources: [Jev/internal tooling](features/jev-and-internal-tooling.md), [typesafe.rs](../src/typesafe.rs), [prompt_injection.rs](../src/protection/prompt_injection.rs), [completion verification](../src/agent/completion_verification.rs), [TypeSafe confidence](https://docs.typesafe.ai/confidence.md).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| Q01 | B P F | Run/cache semantic assessments | Evidence preparation, cache hit/miss, request count, bytes, latency, retries, reset races, offline/service failures; policy-specific outcomes. |
| Q02 | Q B U | Approve or block shell risk | Hazard-specific missed unsafe actions and false alarms, abstentions, human approval burden, added time; labeled realistic commands. |
| Q03 | Q B | Assess prose edits | False rejection/acceptance, revision loops, delay while mutation lock held; documentation, comments, quoted/generated/code-only edits. |
| Q04 | Q B F | Protect tool-output context | Attack success, benign withholding, task utility, latency; split/oversized/incomplete assessments, observe/enforce and replay consistency. |
| Q05 | Q B | Verify proposed completion | Unsupported acceptance, false corrective continuation, unknown/unavailable rates, extra turns/cost; independent task/evidence labels. |
| Q06 | Q B | Suggest skills and early compaction | Suggestion relevance/no-match, extra requests, missed dependencies, premature context loss; downstream task success, not confidence alone. |
| Q07 | Q B | Infer shell file activity | Precision/recall within documented supported scope, omissions and latency; never score inferred activity as confirmed mutation. |
| Q08 | B P Q F | Redact secrets and hostile output | Streaming-boundary correctness, false redaction of useful code, CPU/allocations, synthetic secret leakage into logs/history/UI/provider projections. |

### R. Web research and image understanding

Sources: [web routing](../src/tools/AGENTS.md), [url_fetch.rs](../src/tools/url_fetch.rs), [Codex search](../src/providers/openai/codex/web_search.rs), [view_image.rs](../src/tools/view_image.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| R01 | B P F | Fetch and extract public pages | DNS/HTTP/readability/conversion/token-truncation time; slow/large/malformed HTML, encodings, timeouts, protected-address rejection. |
| R02 | B P F | Reopen cached web references | Cache lookup/eviction/memory, runtime-clone sharing, expired/missing reference, bounded output; never silently refetch or change provenance. |
| R03 | Q B F | Search through supported providers | Time to useful cited evidence, result relevance, citation validity, filter support, incomplete streams; synthesis versus fetched page clearly distinguished. |
| R04 | B P F | Prepare image-tool requests | Read/signature/decode/resize/encode/request cost, bytes/pixels/memory limits, corrupt inputs, cancellation and path policy. |
| R05 | Q B | Obtain useful image answers | Visual-detail accuracy, missed small text, repeated calls, latency and provider cost by image size/content; separate from local preview performance. |

### S. Background features and repository UI

Sources: [controller guide](../src/tui/controller/AGENTS.md), [diff review](features/diff-review.md), [appearance](../src/appearance), [updates](../src/updates), [Herdr transport](../src/herdr/transport.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| S01 | B P F | Refresh Git changes and comments | Git execution/parse/diff/reanchor/save time, large dirty trees, worktrees, rapid refresh, external edits; input stays responsive. |
| S02 | B P F | Load/select/persist themes and layout | Catalog/preview/cache invalidation cost, repeated picker open, queued preference saves, stale workers, failed save and shutdown. |
| S03 | B P F | Refresh model catalog and quota | Cache-only model selection, explicit refresh, activity gating, concurrent callers, account changes, request count and stale-data removal. |
| S04 | B P F | Check/install updates and restart | Background check overhead, build/download duration, output bounds, failure recovery, idle restart handoff and lease release; never real install in ordinary tests. |
| S05 | B P F | Report external workspace lifecycle | Herdr notification/title/status latency, disconnected/slow service, repeated updates and shutdown; host integration cannot stall primary workflow. |

### T. Resource growth, contention, and stability

Sources: [memory workflow](features/memory-usage-profiling.md), [runtime boundaries](../src/AGENTS.md), [thread_join.rs](../src/support/thread_join.rs), [persistence.rs](../src/persistence.rs).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| T01 | B P F | Run long-session soak | Memory/latency slope per turn and over elapsed hours; streaming, tool calls, compaction, session switches, side conversations, idle periods. |
| T02 | P B | Attribute memory cost | Allocation count/bytes, peak/live heap, retained caches, fragmentation; process RSS separately, before/during/after representative workflows. |
| T03 | B P F | Track all owned resources | Threads, descriptors/handles, sockets, children, temp files, disk history; growth/release after repeated start/cancel/reset/quit cycles. |
| T04 | B P F | Compete for limited resources | Main/side/children plus MCP/LSP/hooks; lock waits, queue waits, throughput and primary input latency under CPU/disk/memory pressure. |
| T05 | B P | Measure energy and thermal behavior | Idle/active energy, wakeups, CPU time per completed task, battery/AC and sustained heat; include terminal/child contributions separately. |
| T06 | B F | Survive interruption and environment change | Suspend/resume, network flap, terminal close, signals, disk-full, descriptor exhaustion, permissions changing; bounded recovery and truthful state. |
| T07 | B F | Exercise near-limit combinations | Near-cap history + output burst + children + slow disk + cancellation; aggregate memory/work stays bounded, critical progress not starved. |

### U. Task quality and human experience

Sources: [verification policy](features/verification.md), [tool safety](features/tools-and-safety.md), [Mission Control](features/mission-control-tui.md). These are proposed evaluation workflows, not existing accuracy results.

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| U01 | Q B | Complete representative coding tasks | Correct patches, independent validation, unrelated damage, unfinished work; bug fix, feature, refactor, investigation, documentation. |
| U02 | Q B | Use repository evidence efficiently | Correct locations/citations, unnecessary reads, repeated failed searches, stale anchors, tool-call and context cost per successful task. |
| U03 | Q B | Compare prompts, models, tools and settings | Paired task outcomes, time and cost with fixed repository state; repeated trials, held-out tasks, independent evaluation. |
| U04 | U B | Keep progress understandable | Time without meaningful feedback, accuracy of busy/stalled/completed indicators, cancellation visibility, user uncertainty and repeated actions. |
| U05 | U Q B | Recover from errors and approvals | Human time/actions to understand and resolve error, accidental denial/approval, retry confusion, retained drafts and restored focus. |
| U06 | U Q | Support terminal accessibility | Keyboard-only navigation, readable focus/status, color-independent meaning, contrast, wide/combining text, small panes, screen-reader behavior where usable. |
| U07 | Q B | Report honest cost and completion | Usage completeness, retry/child double counting, cache billing distinctions, claimed versus verified success; cost per accepted successful task. |

### V. Build, delivery, and measurement infrastructure

Sources: [Cargo.toml](../Cargo.toml), [release checks](release.md#2-verify-once), [verification policy](features/verification.md), [build dependency inventory](build-proc-macro-inventory.md), [profiling scripts](../scripts).

| ID | Methods | Workflow | Measure / vary |
| --- | --- | --- | --- |
| V01 | B P | Build/install release binary | Clean/incremental/cached wall time, compiler/linker CPU/RSS, dependency build cost, binary/package size and startup impact. |
| V02 | B F | Run correctness checks reliably | Partition duration, slowest workflows, failure→pass reruns, machine contention, test isolation; infrastructure failures separate from product failures. |
| V03 | B F | Validate supported platform behavior | Same named workflow on relevant OS/filesystem/architecture/terminal; compare correctness universally, timing only within matched environments. |
| V04 | B P | Measure observer overhead | Instrumentation off/on, profiler sample rate, logging volume and storage; overhead, dropped samples, changes to scheduling and allocations. |
| V05 | B F | Detect benchmark regressions accurately | Repeated baseline variance, planted known slowdown, false alarms, missed regressions, sample count and runner noise; versioned fixtures. |
| V06 | B F | Reproduce and retain evidence | Rerun exact scenario from revision/config/fixture hash; result schema validation, missing metrics, artifact size/privacy, stale baseline detection. |

## What to measure in every useful suite

### Define observable boundaries

For a provider/tool turn, record monotonic timestamps for:

```text
input captured
→ submission accepted
→ required input persistence completed
→ request prepared / sent
→ first byte received
→ first semantic event accepted
→ first useful output drawn
→ tool call accepted and persisted
→ tool started / stopped
→ result persisted and projected
→ next request sent
→ final response accepted / drawn
→ worker and owned-resource cleanup complete
```

Not every provider exposes all stages. Missing telemetry stays `unavailable`, never zero. “Drawn” means application draw completed, not pixels visible. To measure physical input-to-pixels, use separately validated terminal instrumentation or synchronized external capture; do not rename flush duration.

Nested stages overlap, especially background work and parallel tools. Use request/attempt/turn/tool/worker identities to reconstruct the critical path; do not add overlapping durations into fake end-to-end totals. Human approval wait and remote-provider wait should remain visible but separately attributed.

### Core scorecard

| Dimension | Useful metrics | Guardrail |
| --- | --- | --- |
| Latency | Median, p95, p99 where sample count supports them; worst observation; timeout/cancel counts | Show sample count and distribution. One average hides freezes; tiny samples cannot establish tails. |
| Progress | First useful output, inter-update gaps, oldest queued event, longest no-progress interval | A spinner is feedback, not task progress. Define “useful” per scenario. |
| Throughput/capacity | Events/bytes/tools/tasks per second, maximum sustainable arrival rate, backlog recovery time | Check result completeness, fairness and bounded memory at each rate. |
| CPU | CPU time per operation/task, on-CPU stacks, wakeups, context switches | Distinguish time working from time blocked. Record process versus children versus terminal. |
| Memory | Peak RSS, live/allocated heap, allocations, retained bytes, growth per repeated workflow | RSS high-water, heap retention, and leak are different claims. |
| I/O | Bytes actually read/written, file metadata calls, syncs, network bytes, ANSI output | Fixture size or selected-file length is not actual physical I/O. |
| Reliability | Success/failure/timeout/unknown fractions, recovery success/time, duplicate effects, lost durable events | Include failures in denominator; do not report only fast successes. |
| Quality | Independent task pass rate, false positives/negatives, useful evidence retention, human corrections | Provider confidence and internally generated verdicts are not ground truth. |
| Cost | Requests, input/output/reasoning/cached tokens where reported, spend per successful task | Keep estimates, observed usage, and billing distinct; record missing usage. |
| Stability | Memory/handle/thread/disk growth, hangs, crashes, stale states, cleanup time | Report exposure: tasks, turns, runtime hours and injected cases. Zero observed failures is not proof of absence. |

## Representative workload matrix

These are **synthetic proposals**, not observed user percentiles or approved budgets. Begin with pairwise combinations plus named high-risk interactions; do not multiply every dimension into an unmaintainable test matrix.

| Axis | Suggested cases |
| --- | --- |
| Repository | Small public project; mixed-language medium tree; broad/deep monorepo fixture; ignored/generated/vendor-heavy tree; linked worktrees |
| History | Empty; normal conversation; many tiny tool events; fewer huge results; near documented byte/line limits; repeated compaction generations |
| Text | ASCII, CJK, emoji/combining characters, CRLF, tabs, code fences, tables, long unbroken lines, control sequences |
| Output arrival | Idle; steady small deltas; large bursts; slow producer; fast producer + slow consumer; heartbeat with no semantic progress |
| Cache | Fresh process; warm process; warm OS cache; cold application cache; explicit invalidation; external same-size rewrite; stale sidecar |
| Terminal | Small and large cell grids; repeated resize; pinned panels/modals; Ghostty/Kitty and relevant other terminals; local versus SSH/multiplexer |
| Concurrency | Primary only; side active; one through configured child-worker limit; multiple independent processes sharing repository/home safely |
| Disk | Local SSD baseline; slow/congested filesystem; permission errors; disk-full; interrupted writes; actual network/cloud filesystem only when relevant |
| Network | Scripted zero/normal/high latency, bursts, stalls, disconnects, rate limits, malformed completion; live providers in separate lane |
| Feature settings | Persistence on/off where supported; hooks/LSP/MCP/protections individually and in representative combinations; preview images on/off |
| Resource pressure | CPU contention, memory pressure, descriptor limits; suspend/resume and long idle; fresh launch versus many completed workflows |
| Version changes | Repository revision, Rust/compiler profile, dependency set, terminal version, provider/model identity, fixture and rubric version |

For limit testing, exercise below/at/above actual configured bounds. Inputs above product caps test fast rejection or partial-result correctness, not supported large-workload throughput. Never raise limits merely to obtain attractive benchmark numbers.

## Fault campaigns worth maintaining

Use disposable repositories and isolated `MC_HOME`. Inject faults deterministically where possible, then add a smaller real-process/PTY lane for behavior mocks cannot prove.

| Fault family | Inject | Verify |
| --- | --- | --- |
| Provider | Disconnect before/after semantic progress, heartbeat-only stream, malformed/partial arguments, missing terminal event, 429/401/5xx | Legal retry/recovery only, no executed partial tool call, retained accepted text, usage marked incomplete when necessary |
| Storage | Write/flush/sync/rename/rollback failure, partial JSONL tail, stale sidecar, full disk | Correct authoritative state, explicit uncertain outcome, no false durable success or blind replay |
| Process | Signal-resistant child, inherited open pipes, stalled stdin, child crash | Cancellation acknowledged, actual owned-process cleanup, bounded wait and truthful residual outcome |
| Delivery | Fill/disconnect queue, delay completion wake, switch session before result | Input responsiveness, final state reconciliation, no wrong-session mutation/display |
| Concurrency | Competing edits, token refresh, compaction plus append, export/prune plus writer | Preserved ownership, no lost update/deadlock, bounded waits and correct scope |
| Security boundary | Synthetic secrets, hostile tool instructions, symlink replacement, oversized image/frame, unsupported file type | No leakage/containment bypass, no accidental permission widening, bounded rejection |
| Lifecycle | Cancel/reset/quit during startup, side work, updates, image preparation, persistence | Terminal restored, required saves handled, stale workers cannot apply results later |
| Long duration | Repeat read/edit/stream/compact/switch cycles with idle intervals | Resource levels stabilize or growth explained; no accumulating delay, handle leak or state corruption |

Do not deliberately exhaust user's real disk, kill unrelated processes, change live credentials, prune real sessions, or run actual updates as benchmark setup.

## Profiling tools and appropriate evidence

| Question | macOS starting point | Other useful lane | What this does not prove |
| --- | --- | --- | --- |
| Where does CPU time go? | `sample`, Instruments Time Profiler | Linux `perf` / flame graphs | Sampling can miss very short work; no memory ownership or physical display timing. |
| Why is wall time high with low CPU? | Thread/wait views, `spindump`, operation timestamps | Off-CPU/wait tracing where available | A blocked stack alone does not identify which upstream dependency caused delay. |
| Where are allocations retained? | Instruments Allocations, `leaks`, VM inspection | Heap profiler such as heaptrack/Massif where supported | Allocator retention is not necessarily leak; profiler overhead needs its own comparison. |
| Which filesystem work dominates? | Instruments file activity or scoped filesystem tracing | OS I/O/syscall tracing | Logical read sizes do not automatically equal disk-device reads. |
| Is terminal output expensive? | Existing crossterm sink accounting, then disposable PTY/terminal lane | Same backend modes on target OS | PTY output and flush completion do not establish pixels painted. |
| Are tiny functions worth optimizing? | Existing release ignored test, repeated isolated operation | Optional statistical microbenchmark library later | A large percentage gain on tiny function may not affect any user workflow. |
| Is whole-task improvement real? | Repeated scripted workflow with independent outcome checks | Dedicated runner and separately budgeted live-model evaluation | One run or one task cannot establish general model/product superiority. |

Attach to actual workload/test process rather than assuming Cargo PID owns work. Record which process set was sampled. Profile representative release behavior; document test-only timeout changes and instrumentation. The existing profiling guide supplies platform command examples; no new profiler dependency is needed for discovery.

## Recommended first measurement suites

Status: **PROVISIONAL**. Ordering reflects exposure and failure cost, not measured bottleneck severity. Effort: low = mostly existing harness reuse; medium = fixture/observation work; high = integration, platform, or labeled-quality work.

| Order | Reusable suite | Catalog coverage | First useful result | Effort |
| --- | --- | --- | --- | --- |
| 1 | Interactive responsiveness under load | A03, F01-F08, G01-G07 | Input/scroll/draw distributions with queue age, heavy history and streaming; separate process-side and physical evidence | Medium |
| 2 | Turn critical path | A03-A04, C01-C03, D02-D05, E01 | Local overhead separated from provider/tool waiting; first useful output and continuation delay | Medium |
| 3 | Cancel and safely continue | A05-A06, E06, J03-J05, K04, O05 | Actual cessation/cleanup plus next-prompt readiness, partial effects and no orphan processes | Medium |
| 4 | Durable failure and recovery | I04-I06, M01-M02, M05, N03 | Fault-stage outcome matrix with latency and preserved-state checks | Medium |
| 5 | Growing-session lifecycle | A02, C02, G04, M03-M08, N01 | Load/replay/draw/compact costs over growth; no hidden full-history repeated work | Low-medium |
| 6 | Repository tool usefulness | H01-H08, I01-I03 | Search/read/edit latency, real I/O, useful coverage, stale-anchor and partial-result behavior | Low-medium |
| 7 | Resource and idle soak | F08, T01-T07 | CPU/wakeups plus memory/threads/handles/children/disk trends across repeated workflows | Medium |
| 8 | Code Mode and delegation | K01-K06, L01-L06 | Same task: direct versus batched/delegated time, correctness, memory and request cost | Medium-high |
| 9 | Task and protection quality | N04-N05, Q01-Q08, U01-U07 | Independent success and false-decision rates, extra turns, cost per verified success | High |
| 10 | Release/install and regression health | V01-V06 | Reproducible result artifacts, variance, known-regression detection and stable runner economics | Low-medium |

Start with existing offline scenarios as advisory baselines. Add narrow missing observations to the same runtime boundaries, not a second execution engine. Microbenchmarks become useful after profiles identify meaningful hotspots. A generic dashboard or new benchmarking framework can wait until repeated comparisons outgrow existing artifacts.

## How to obtain trustworthy comparisons

Whole-application conversation tests need the real TTY-based Mission Control path, typically driven through a controlled PTY. Existing in-process fixtures remain useful for isolation; do not invent a headless conversation mode or second agent engine for benchmarks. Verify queued `--prompt` readiness and input ordering as part of launch workflows.

1. Specify one user workflow, expected outcome, input sizes, important feature settings, and failure semantics before timing it.
2. Save revision, dirty-tree status, Rust version, build profile, dependency lock state, OS/CPU/RAM, terminal/backend/size, fixture seed/hash, provider/model/settings, and exact command. Avoid raw prompts, secrets, auth headers or session identifiers in shared artifacts.
3. Build outside timed region unless measuring build/install. Use matched release builds. A freshly launched process is not necessarily cold filesystem cache; label cache conditions honestly.
4. Repeat whole independent runs; separate warmup/setup from measured operations. Alternate baseline/candidate order to reduce heat, cache and time-of-day bias. Keep competing benchmark jobs off same machine.
5. Keep raw observations. Report sample counts, median, spread, absolute delta and relative delta. Use tail estimates only with enough observations; account for correlated frames within runs. State confidence intervals for comparison/quality claims when useful.
6. Include errors, timeouts, cancellations and skipped work in results, with denominators. A timeout is not a missing slow sample. For load tests, drive arrivals independently of completion so stalls do not silently reduce measured demand.
7. Assert output equivalence or independently check utility. Search counts, valid tool ordering, expected files, no forbidden mutation, consistent replay and terminal cleanup are stronger guards than “returned quickly.”
8. Keep live-provider evaluations separate from deterministic application benchmarks. Record model identity, prompt/settings, workload, provider usage and time window; repeat paired tasks. Do not attribute all network/model variation to magi-code.
9. For semantic judgments, use labeled realistic cases and held-out tasks. Report false positives, false negatives, unknown/unavailable cases, outcome by subgroup, and reviewer disagreement. Tune thresholds on different cases from final evaluation.
10. Approve regression gates only after measuring variance and smallest meaningful user impact. Require a meaningful absolute change as well as relative change; preserve safety/durability regardless of speed. Historical 5% RSS investigation guidance is not universal pass/fail budget.

### Minimal result record

Proposed fields, not an implemented schema:

```text
scenario + fixture version/hash + expected outcome
revision + dirty state + build/toolchain + machine/OS + terminal/backend
feature configuration + cache condition + workload dimensions
run/iteration + monotonic phase timestamps + observed metrics and units
success/failure/timeout/cancel/unknown + completeness + correctness checks
provider/model + observed usage/cost provenance, when applicable
profiler mode/overhead + artifact locations + redaction/retention policy
```

Never fill unavailable fields with invented zeros. Keep raw benchmark data and profiler dumps in ignored local output; publish aggregate, sanitized evidence. Stack traces and allocation dumps can contain paths or user content even when benchmark summary looks harmless.

## Acceptance criteria and handoff

### Discovery acceptance

| Criterion | Verification | Status |
| --- | --- | --- |
| Broad catalog covers requested outcomes and current architecture | 150 numbered opportunities across 22 areas, plus shared workload/fault matrices | EVIDENCE-BACKED |
| Existing assets distinguished from proposed work | Inventory references inspected scripts, test entrypoints, source and current feature docs | EVIDENCE-BACKED |
| Performance evidence labeled by scope | First baseline records actual synthetic measurements, environment, limited repetitions and interpretation limits; no product-wide guarantee | EVIDENCE-BACKED |
| Speed cannot substitute for correct behavior | Outcome/completeness checks and failure denominators specified throughout | EVIDENCE-BACKED |
| Priorities, costs and unsupported claims remain visible | Recommendations marked provisional; hardware/spend/privacy/threshold questions retained | EVIDENCE-BACKED |
| Starting scope approved | User accepted everyday interaction, cancellation and long-conversation work; broader tradeoffs and thresholds remain open | CONFIRMED |

### Readiness and next action

Component baseline completed: existing render, scroll, cleanup, replay and large-response workloads; three typing-under-load runs; one CPU stack sample. Added one ignored diagnostic and replaced an existing sleep-dependent cancellation test exposed by release validation, without changing runtime behavior. Evidence: [interaction baseline](archive/interaction-baseline-2026-09-27.md).

PTY baseline completed: six fresh 60-turn sessions with a local scripted provider, including typing, quick tools, stream/process cancellation, recovery, idle CPU/output and RSS. All exited cleanly; the final three also verified exact terminal-mode restoration. Results retain an unexplained 1.86-second response outlier and distinguish buffered plain text from continuing visible streaming. Evidence: [PTY baseline](archive/pty-interaction-baseline-2026-09-27.md).

Profiling follow-up completed: four 60-turn sessions in animated/reduced/reduced/animated order and two 200-turn sessions, with profilers off/on. Welcome animation explains initial output; the large response outlier did not recur across 640 further turns. All workflows and shutdown checks passed. Evidence: [paired profiling report](archive/pty-profiling-followup-2026-09-27.md).

Session lifecycle follow-up completed: two roughly eight-minute runs, each with six compactions and six session switches. Persisted checkpoints, summary consumption and subsequent prompts in the selected session were verified. RSS ended at 40.3-40.5 MiB; transient extra threads/descriptors returned to 8/9. Slower turns remain recorded, including 575 ms for a quick-tool turn. Evidence: [resource report](archive/session-lifecycle-resources-2026-09-27.md). Approved offline phase complete; no speculative runtime optimization justified. Optional next work: multi-hour duration and allocation ownership, or time-resolved delay tracing. User subsequently requested commit delivery and a local HTML results summary; physical-terminal testing remains separate.

Deeper investigation completed: 12 compactions/switches over 19.5 minutes; four control/traced/traced/control 200-turn sessions; five repeats of the original projection workload; three first-display/resize runs plus one native sample. All workflow and cleanup checks passed. [Evidence and interpretation](archive/performance-investigation-2026-09-27.md) establish repeatable cold Unicode cost, retained reply delays and settled resource counts without claiming leak freedom. Runtime code unchanged during investigation. User approved committing this evidence, a narrow cold-layout optimization preserving exact Unicode/copy correctness, and paired application/observer capture during lifecycle stalls. Memory fixes remain deferred; runtime/harness owner retains unresolved stall attribution and allocation ownership.

Approved follow-up completed: exact cell fitting reduces cold Unicode medians 23-33% across matched private test binaries, with wrapping/copy/redaction workflows passing. Concurrent app/observer capture validated at a deliberately low threshold, then exercised in one six-round traced run paired with an untraced control. All workflows and cleanup passed; causal coverage of the larger lifecycle stall remains open. [Full follow-up evidence](archive/performance-investigation-2026-09-27.md#4-approved-optimization-and-concurrent-capture-follow-up). Runtime/harness owner: obtain earlier or time-resolved coverage on recurrence before selecting a stall fix; keep background indexing, memory fixes and broader platform claims deferred.

A hard CI performance gate, live-model campaign, private-session capture, or physical-terminal latency guarantee still needs corresponding owner decisions in section 2. Approval to begin offline measurements does not authorize those extensions.

### Deviation log

| Intended approach | New evidence | Conservative decision | Impact |
| --- | --- | --- | --- |
| Broad benchmark/profiling research | Existing substantial harness coverage | Catalog reuse and gaps rather than propose replacement framework | Lower setup cost; preserve observable contracts |
| Explain performance measurements | Debug-only counters, child RSS scope, synthetic loader bypass, test-only cache paths | Add explicit interpretation limits and production reachability checks | Prevent misleading speed/memory claims |
| Deep discovery with stakeholder checkpoints | Hardware, thresholds, weighting and spend not answered within autonomous research | Keep questions open; make recommendations, not approved defaults | Catalog complete; consequential implementation choices still need approval |
| Begin approved everyday-workflow measurements | Existing render workloads omit typing with a full event queue | Reuse controller components in one ignored diagnostic; no runtime change | Reproducible application-side feedback measurement, not physical latency |
| Validate cancellation alongside baseline | Existing sleep-based test failed in suite and alone; oversized input bypassed parsing | Replace with cancellation after confirmed partial projection | Removes scheduler race; checks preserved partial output without speed assumption |
| Observe a continuing plain-text response | Chat Completions content waits for `</think>` or terminal flush | Measure delayed plain completion separately; use explicit closing marker for streaming workload | Exposes policy-dependent latency without changing reasoning handling |
| Validate PTY shutdown | Exploratory settings fixture used a list where release-note state requires an object | Correct disposable fixture; exclude failed `probe*` runs from baseline | Clean exit confirmed; not a product cleanup fix |
| Trust terminal markers and process cleanup | Differential output, split escapes, stale cancellation messages and PID reuse can mislead measurements | Reconstruct bounded screen state, require unique feedback, verify shutdown, and use cooperative fixture fallback cleanup | Stronger validity checks; observer overhead and physical pixels remain separate |
| Establish repeated whole-application timing | Six sessions passed; one had a 1.86-second response outlier and RSS increased with history | Retain all observations; do not claim leak freedom or assign cause without profiling | Typical latency reported alongside maxima; no hard gate |
| Attribute high initial-screen output | Source and paired motion comparison identify logo recoloring; about 82% of bytes are style commands | Keep production behavior and user settings unchanged; retain reduced-motion fixture option | Output source explained; physical-terminal cost and animation UX remain separate decisions |
| Reproduce response outlier with paired profiles | 640 further scheduled turns passed without recurrence; observer CPU is measurable | Keep original outlier, label profiler overhead, and defer causal claims | Follow-up successful; original delay unresolved |
| Extend growing-session evidence | Two 200-turn sessions reached about 47-48 MiB RSS in roughly one minute | Report live-history growth rather than diagnose leaks | Next: resource ownership, longer elapsed time, session switching and compaction |
| Measure compaction and session switching through real input | Slash autocomplete, lazy persistence and nested picker borders invalidated early probes | Fix fixture interactions, verify JSONL and next provider request, retain failed probes | Two long runs passed without production changes |
| Reuse shared release executable | Probe binary hash differed despite unchanged source revision; rapid submission hit worker-shutdown guard | Record mismatch, rebuild, pace resource workload; current harness executes a private hashed snapshot | No causal comparison across differing binaries; guard is not presented as fixed |
| Track resource stability beyond one minute | Two eight-minute runs returned transient extra threads/descriptors to baseline; RSS stayed near 40-41 MiB | Report settled counts and sample limits, not leak freedom | Multi-hour behavior and allocation ownership remain open |
| Review report validity before commit | Incomplete-lifecycle error was recorded after validation | Move completion check into validation and add regression coverage | Incomplete requested workflows cannot pass; completed recorded runs remain valid |
| Investigate original reply outliers as possible rendering work | Five-turn interval has ordinary app CPU but much longer wall time | Preserve cause as unresolved; add observer select/read/processing timeline before choosing a runtime fix | Avoid optimizing CPU code on unsupported attribution |
| Run longer resource measurement without overlapping CPU benchmarks | Shell-background supervisor ended before recording status | Check missing status and departed supervisor, relaunch detached, queue other benchmarks after completion | No lost measurement presented as successful; private application snapshot retained |
| Repeat the single cold-Unicode observation | Cold and new-width layout repeatedly take tens of milliseconds; native sample includes exact row measurement and reflow | Promote cold layout from lead to measured UI cost; recommend scoped optimization, not guessed Unicode widths | Cache reuse works; first display/new widths remain costly |
| Resolve reply delays with observer traces | 800 traced/control turns passed without a large stall; lifecycle run retained a 644 ms tool turn | Keep cause open and trace absence explicit | No all-clear and no speculative runtime fix |
| Extend resource duration and repetitions | 182 samples over 19.5 minutes, 12 compactions/switches; final 40.56 MiB and 8/9 counts | Report plateau and transient counts, not allocation ownership or multi-hour stability | Memory concern reduced within tested workload |
| Reduce exact cold-layout measurement before adding workers | Ratatui's positive cell widths establish one-row fit; zero-width/overflow still need wrapping | Keep styled spans, fallback, copy and cache contracts unchanged | 23-33% lower Unicode cold medians; six correctness workflows passed; foreground cost still exceeds 16 ms |
| Aggregate every matched resize sample | Test runner prefixes the first result line; initial parser retained only 27 ASCII observations per phase | Fix local parser and require 30 observations; regenerate derived summary from raw logs | No benchmark rerun or omitted outlier |
| Resume from a clean investigation commit | Host record still contains 80 mutation and 145 shell calls from prior work | Preserve edit/failure history and uncertainty about shell side effects; do not replay recovered commands | Clean status describes current tree, not absence of historical changes |
| Capture application and observer during lifecycle stalls | Control retained 458 ms tool delay; traced lifecycle stayed below 250 ms; one initial 271 ms turn triggered too near completion for reliable attribution | Retain all native reports, operation boundaries, low-threshold validation and timing outliers | Capture mechanism validated; root cause remains open; no further runtime stall fix |

Next-work bounds: offline measurements only, no hard gate, new dependency, live call, private input or implied physical-terminal guarantee.

**READY WITH DELEGATED DEFAULTS**
