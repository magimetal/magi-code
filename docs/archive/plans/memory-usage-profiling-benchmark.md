# Memory Usage Profiling / Benchmark Plan

## Objective

Add a credential-free memory usage profiling/benchmark workflow parallel to the existing CPU workflow, using the current synthetic profiling scenarios as workloads and writing comparable local artifacts under `target/profiling/`.

## Evidence

- Observed: `scripts/profile_cpu.py` is the existing stdlib driver. It runs ignored Rust tests, strips credential-looking env vars, seeds temporary `MC_HOME`, writes JSON/Markdown to `target/profiling/issue-48/`, and supports `--self-test`, `--scenario`, `--all`, `--iterations`, `--min-seconds`, `--out-dir`, and `--json`.
- Observed: CPU scenario tests live in `src/test_support/profile_harness.rs` as ignored `profile_cpu_*` tests for startup discovery, provider SSE parsing, heavy transcript rendering, TUI streaming simulation, TUI effects, and tool timeout cleanup.
- Observed: CPU workflow docs live in `docs/features/cpu-hotspot-profiling.md`; CPU history lives in `docs/features/cpu-benchmark-history.md`; feature index link lives in `docs/features/README.md`.
- Observed: default CPU artifacts stay ignored under `target/profiling/issue-48/`.
- Inferred: memory parity can reuse existing CPU profiling scenarios as deterministic workloads instead of adding duplicate Rust harness tests.

## Documentation Decisions

- PRD: skipped. Maintainer-only profiling script/docs; no new user-facing runtime behavior, CLI contract, provider behavior, or product surface.
- ADR: skipped. Reuses existing test-support/script/docs architecture; no new subsystem, persistence model, external dependency, public API, binary target, or runtime boundary.
- RFC: skipped. One obvious low-risk approach: external stdlib driver records process max RSS around existing scenarios.

## Tasks

### Task 1 — Add memory profiling driver

**What**
- Create `scripts/profile_memory.py` using Python stdlib only.
- Mirror `scripts/profile_cpu.py` CLI shape where useful: `--repo`, `--scenario`, `--all`, `--iterations`, `--min-seconds`, `--out-dir`, `--json`, `--self-test`.
- Use same `SCENARIOS` mapping to existing ignored tests:
  - `startup_discovery` -> `profile_cpu_startup_discovery`
  - `provider_sse_parser` -> `profile_cpu_sse_parser`
  - `rendering_heavy_transcript` -> `profile_cpu_rendering_heavy_transcript`
  - `tui_streaming_simulation` -> `profile_cpu_tui_streaming_simulation`
  - `tui_effects` -> `profile_cpu_tui_effects`
  - `tool_timeout_cleanup` -> `profile_cpu_tool_timeout_cleanup`
- Warm release test build before measurement so max RSS mostly reflects scenario execution, not compilation.
- Set the existing harness environment variables exactly like CPU script: `PROFILE_CPU_ITERATIONS`, `PROFILE_CPU_MIN_SECONDS`, `MAGI_CODE_PROFILE_CPU`, and isolated `MC_HOME`.
- Run each measured scenario in an isolated helper process so `resource.getrusage(RUSAGE_CHILDREN).ru_maxrss` is per scenario, not cumulative across all scenarios.
- Keep warm build in the parent process; measured helper runs exactly one scenario command, waits for it, then reads `resource.getrusage(RUSAGE_CHILDREN)` before exiting.
- Normalize `ru_maxrss` units to bytes: Linux reports KiB; Darwin reports bytes.
- Parse existing `profile_cpu` output line for workload metadata and add memory fields: `max_rss_bytes`, `max_rss_mb`, `elapsed_ms`, scenario artifact path, and stdout tail.
- Default output directory: `target/profiling/memory`.
- Write `profile-results.json`, `profile-summary.md`, and `<scenario>.log`.

**Where**
- `scripts/profile_memory.py`
- Reuse patterns from `scripts/profile_cpu.py`

**Why**
- Gives maintainers memory regression numbers for same hot paths already covered by CPU profiling without widening Rust API or adding benchmark dependencies.

**Acceptance criteria**
- `python3 scripts/profile_memory.py --self-test` passes without credentials/network.
- `python3 scripts/profile_memory.py --repo . --scenario provider_sse_parser --iterations 1 --json` writes JSON with `max_rss_bytes` and `max_rss_mb`.
- `python3 scripts/profile_memory.py --repo . --all --iterations 1` writes `target/profiling/memory/profile-results.json`, `profile-summary.md`, and one log per scenario.
- Script strips same credential-looking env vars as CPU script and uses temp `MC_HOME` per scenario.
- No third-party Python packages, new Rust dependencies, new public exports, or new binary targets.

**Guardrails**
- Do not add Criterion, DHAT, jemalloc, heaptrack integration, or OS-specific required tooling.
- Do not read `~/.mc/auth.json`, provider API keys, OAuth records, live provider captures, or model-catalog network data.
- Do not measure compilation memory as the primary result; keep warmup explicit.
- Do not rename existing CPU harness tests for this feature.

**Verification**
```sh
python3 scripts/profile_memory.py --help
python3 scripts/profile_memory.py --self-test
python3 scripts/profile_memory.py --repo . --scenario provider_sse_parser --iterations 1 --json
```

### Task 2 — Add memory profiling workflow docs

**What**
- Create `docs/features/memory-usage-profiling.md`.
- Document default command, artifact layout, scenarios, memory metrics, platform caveats, and comparison method.
- State that memory scenarios reuse CPU harness workloads but measure peak RSS externally.
- Include optional platform-specific deeper inspection commands as non-default:
  - macOS: `/usr/bin/time -l`, `leaks`, Instruments Allocations.
  - Linux: `/usr/bin/time -v`, `heaptrack`, `valgrind massif` if available.
- Make default path credential-free/offline like CPU docs.

**Where**
- `docs/features/memory-usage-profiling.md`

**Why**
- Maintainers need reproducible instructions and interpretation rules, not only a script.

**Acceptance criteria**
- Docs include command:
  `python3 scripts/profile_memory.py --repo . --all --iterations 1`
- Docs list default artifacts:
  - `target/profiling/memory/profile-results.json`
  - `target/profiling/memory/profile-summary.md`
  - `target/profiling/memory/<scenario>.log`
- Docs explain `max_rss_bytes`/`max_rss_mb`, same-machine comparison, warm build behavior, and >5% peak RSS increase as investigation trigger.
- Docs clearly label optional live-provider/memory-inspector work as non-default and secret-sensitive.

**Guardrails**
- Do not imply memory numbers are comparable across OSes, allocators, Rust versions, or debug/release profiles.
- Do not require optional OS tools for default workflow.
- Do not document `mc` as in-repo binary.

**Verification**
```sh
rg -n "profile_memory.py|max_rss|RSS|target/profiling/memory|credential-free|same machine" docs/features/memory-usage-profiling.md
```

### Task 3 — Add memory benchmark history doc

**What**
- Create `docs/features/memory-benchmark-history.md` parallel to CPU history.
- Include regenerate command, artifact paths, run sources table, scenario history table, delta/update rules, and missing-field handling.
- Initial history can start empty or with the first measured local run if implementation executes one; never infer platform/commit values.

**Where**
- `docs/features/memory-benchmark-history.md`

**Why**
- CPU already has long-lived regression comparison history; memory needs same durable comparison place.

**Acceptance criteria**
- History doc links to `memory-usage-profiling.md` as canonical workflow.
- Update rules say add rows, do not overwrite history, record missing fields as `unknown`, and investigate >5% peak RSS increase versus previous comparable run.
- Scenario table columns include `scenario`, `run`, `elapsed ms`, `iterations`, `max RSS MB`, `primary metric`, `metric value`.

**Guardrails**
- Do not commit raw profiling artifacts from `target/`.
- Do not fabricate benchmark history values.

**Verification**
```sh
rg -n "Memory Benchmark History|profile_memory.py|max RSS|unknown|5%" docs/features/memory-benchmark-history.md
```

### Task 4 — Link docs from feature index and repo notes

**What**
- Update `docs/features/README.md` to add memory profiling/benchmark docs near CPU profiling.
- Add a short `AGENTS_CUSTOM.MD` note under profiling knowledge after implementation, e.g. default memory artifacts live in `target/profiling/memory/` and canonical docs live in `docs/features/memory-usage-profiling.md` / `memory-benchmark-history.md`.

**Where**
- `docs/features/README.md`
- `AGENTS_CUSTOM.MD`

**Why**
- Makes workflow discoverable to maintainers and future agents.

**Acceptance criteria**
- Feature index contains links to both memory docs.
- Custom note names script and default artifact path.

**Guardrails**
- Do not edit generated `AGENTS.md` files directly.
- Do not add root README links unless maintainer docs table is intentionally expanded; current CPU docs are indexed in `docs/features/README.md`.

**Verification**
```sh
rg -n "Memory|memory-usage-profiling|memory-benchmark-history|profile_memory.py" docs/features/README.md AGENTS_CUSTOM.MD
```

### Task 5 — Verify full implementation

**What**
- Run focused script/docs checks, then standard repo checks if implementation touched Rust or shared docs enough to warrant full verification.

**Where**
- Whole repository, scoped to changed files.

**Why**
- Confirms script runs, docs point at real commands, and no secret-looking values entered fixtures/docs.

**Acceptance criteria**
- Help and self-test pass.
- One scenario run produces memory JSON/Markdown/log artifacts.
- Secret scan finds no real credential-looking content in new script/docs.
- If only Python/docs changed, Rust compile is optional but `cargo fmt --check` should still be run before handoff because repo standard verification includes it and it is cheap.

**Guardrails**
- Do not run full profiling with long `--min-seconds` by default during implementation; keep verification short.
- Do not treat memory thresholds as CI gates.

**Verification**
```sh
python3 scripts/profile_memory.py --help
python3 scripts/profile_memory.py --self-test
python3 scripts/profile_memory.py --repo . --scenario provider_sse_parser --iterations 1 --json
rg -n "Bearer|Authorization|sk-[A-Za-z0-9]|api[_-]?key[=:]|x-api-key|access[_-]?token[=:]|refresh[_-]?token[=:]|oauth[_-]?token|account[_-]?id[=:]|accountId[=:]|auth[_ -]?code[=:]|password[=:]|credential[_ -]?body" scripts/profile_memory.py docs/features/memory-usage-profiling.md docs/features/memory-benchmark-history.md || true
cargo fmt --check
```

## Risks / Unknowns

- Unknown: `ru_maxrss` units and child-process aggregation differ by OS; script must normalize Darwin vs Linux and document remaining platform caveats.
- Unknown: measuring through `cargo test` may still include Cargo wrapper/test harness overhead; warm build reduces compilation noise but does not isolate allocations to individual Rust functions.
- Risk: memory benchmark values are noisy across OS, allocator, Rust version, and test ordering. Mitigation: compare same machine/profile only and use >5% increase as investigation trigger, not hard failure.
- Risk: reusing `profile_cpu_*` test names looks odd in memory docs. Mitigation: explicitly state they are shared synthetic workloads; avoid duplicate Rust harness until evidence says memory-specific workloads are needed.

## Ready Criteria

Implementation ready when tasks above are complete, short memory scenario run succeeds, docs are linked, artifacts are written under `target/profiling/memory/`, and no credential-looking content appears in new script/docs.
