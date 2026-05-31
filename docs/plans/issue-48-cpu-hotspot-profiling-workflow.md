# Issue #48 / PRD-0056 CPU Hotspot Profiling Workflow Plan

## Objective

Implement credential-free CPU hotspot profiling workflow for `magi-code`, capture issue #48 baseline numbers, name file/function hotspots with evidence, rank CPU-reduction follow-ups, document before/after comparison method, and open PR from branch `issue-48`.

## Current Evidence

- Issue #48 asks for reproducible CPU profiling across idle TUI, streaming simulation, TUI effects, rendering-heavy transcript, provider SSE parsing, tool timeout cleanup, and startup scans.
- PRD-0056 is Draft before implementation; plan requires moving it to Active before implementation work starts and to Completed only after all verification, baseline, hotspot, and secret-scan evidence exists.
- Repository constraints: one `magi-code` binary only, blocking/synchronous runtime, no widened tool/cwd safety, provider auth separation, TUI state display-only, no serialized render state.
- Existing public library exports intentionally exclude provider/TUI/tool internals, so profiling harness should stay crate-private instead of widening public API.

## ADR Decision

No ADR needed for this plan as long as implementation adds only maintainer docs, stdlib scripts, crate-private `#[cfg(test)]`/ignored profiling harnesses, synthetic local fixtures, temp-`MC_HOME` isolation, and ignored `target/profiling/` artifacts. Stop for architecture/DOCUMENT_AUTHORING mode if implementation requires persistent telemetry, mandatory benchmark gates, a durable artifact-retention policy outside committed summary docs + ignored `target/`, new runtime/TUI/provider boundaries, new Cargo binary target, live network/model-catalog refresh as part of default profiling, provider credential discovery, or new external dependency.

## Scope

In:
- Maintainer-facing profiling docs and feature-doc index/README links.
- Credential-free local profiling harnesses and synthetic fixtures.
- Baseline table and hotspot report for issue #48 maintainer machine, with baseline numbers for every PRD-0056 in-scope scenario before PRD completion.
- Before/after comparison instructions for later optimization PRs.
- PRD-0056 status/index updates when implementation starts/completes.

Out:
- CPU optimizations beyond trivial harness fallout.
- Live-provider default profiling, credential-bearing fixtures, OAuth/API-key reads, network calls, model-catalog refreshes, or reads from `~/.mc/auth.json`.
- Runtime telemetry, CI performance gates, public exports, new binary targets, async conversion.

## Implementation Tasks

### Task 1 — Add crate-private profiling harness surface

**What**
- Add a crate-private test-only profiling module, e.g. `src/profile_harness.rs`, wired from `src/lib.rs` as `#[cfg(test)] mod profile_harness;`.
- Implement ignored tests with deterministic synthetic scenarios and timing output:
  - `profile_cpu_startup_discovery`
  - `profile_cpu_sse_parser`
  - `profile_cpu_rendering_heavy_transcript`
  - `profile_cpu_tui_streaming_simulation`
  - `profile_cpu_tui_effects`
  - `profile_cpu_tool_timeout_cleanup`
- Output one stable line per scenario with scenario name, iterations, elapsed wall time, primary metric, artifact hint, and top internally measured counters if cheap.
- For startup profiling, seed local settings, session, prompt, skill, instruction, and model-cache/catalog fixture data inside a temporary `MC_HOME`; never refresh the live model catalog.
- Every harness scenario must run with temp `MC_HOME`, synthetic settings/cache/session data, no `~/.mc/auth.json` reads, no provider env credential lookup, and no live network access.

**References**
- `src/lib.rs`
- `src/providers/stream.rs`
- `src/tui/state/mod.rs`
- `src/tui/render/mod.rs`
- `src/tui/effects.rs`
- `src/rendering/markup.rs`
- `src/rendering/highlight.rs`
- `src/tools/bash.rs`
- `src/tools/process.rs`
- `src/shell/runtime.rs`
- `src/config/mod.rs`
- `src/instructions/mod.rs`
- `src/skills/mod.rs`
- `src/sessions/mod.rs`
- `src/model_catalog.rs`

**Acceptance criteria**
- Each PRD-0056 in-scope synthetic scenario has a runnable ignored harness except idle real-terminal TUI, which is documented and baselined as a manual/real-TTY macOS run in Task 5.
- Harness runs with `cargo test --release profile_cpu -- --ignored --nocapture` on clean checkout without provider credentials, `~/.mc/auth.json`, provider env credential lookup, live network, or model-catalog refresh.
- Harness uses temp `MC_HOME` plus synthetic local settings/cache/session/model-cache fixtures for startup and runtime scenarios.
- No public crate exports added for profiling.
- Harness does not write sessions/auth/settings outside isolated temp dirs or `target/profiling/`.

**Guardrails**
- Do not read `~/.mc/auth.json`, `OPENAI_API_KEY`, `MC_API_KEY`, configured provider API-key env vars, or any provider credential source.
- Do not refresh the live model catalog or perform DNS/network access during default profiling.
- Do not change provider ordering, tool cleanup semantics, TUI serialization, auth handling, or runtime behavior for profiling convenience.
- Do not add Criterion or any new dependency unless mode boundary/ADR need is explicitly raised.
- Do not add `[[bin]]`, `src/bin/*`, or mention an in-repo `mc` binary.

**Verification**
```sh
cargo test --release profile_cpu -- --ignored --nocapture
cargo test profile_cpu -- --ignored --nocapture
```

### Task 2 — Add secret-free synthetic fixtures/data generation

**What**
- Add local fixture streams and startup/cache/session data only where static fixtures make reproduction clearer, likely under `scripts/fixtures/cpu_profiling/`:
  - Responses SSE with text deltas, tool-call argument deltas, response items, usage, terminal completion.
  - Chat Completions SSE with small deltas, streamed tool_calls, usage, `[DONE]`.
  - Rendering transcript seed with markdown headings/lists, Rust code fence, diff fence, long transcript turns.
  - Startup seed data: synthetic `settings.json`, prompt/instruction/skill/session metadata, and local model-cache/catalog fixtures under temp `MC_HOME` paths.
- Prefer generated synthetic content in harness for large payloads; commit only small readable fixtures.

**References**
- `scripts/fixtures/prompt_cache_audit/` for existing fixture style.
- `src/providers/stream.rs`
- `src/tui/render/transcript.rs`
- `src/rendering/markup.rs`

**Acceptance criteria**
- Fixtures contain no bearer headers, OAuth tokens, API keys, account IDs, auth codes, credential bodies, passwords, real auth paths, provider env names used as lookup sources, or real user transcripts.
- Startup fixtures are synthetic and prove local cache discovery without live model-catalog refresh.
- SSE fixture shapes exercise both Responses and Chat Completions parser paths.
- Rendering fixture includes markdown, code fence, diff, and long transcript content.

**Guardrails**
- Do not copy live provider captures.
- Do not include real repository/user transcript text beyond synthetic examples.

**Verification**
```sh
rg -n "Bearer|Authorization|sk-[A-Za-z0-9]|api[_-]?key[=:]|x-api-key|access[_-]?token[=:]|refresh[_-]?token[=:]|oauth[_-]?token|account[_-]?id[=:]|accountId[=:]|auth[_ -]?code[=:]|password[=:]|credential[_ -]?bod" scripts/fixtures/cpu_profiling src/profile_harness.rs
cargo test --release profile_cpu_sse_parser -- --ignored --nocapture
cargo test --release profile_cpu_rendering_heavy_transcript -- --ignored --nocapture
```
Expected secret scan: no matches except intentionally documented redaction-test placeholders if added with clear `fake` marker.

### Task 3 — Add stdlib profiling driver script

**What**
- Add `scripts/profile_cpu.py` using Python stdlib only.
- Script responsibilities:
  - Validate repo root and required files.
  - Print platform metadata: date, OS, architecture, CPU brand if available, Rust/Cargo versions, git commit, profile mode.
  - Run every selected scenario with a temp `MC_HOME` populated only with synthetic settings/cache/session fixtures.
  - Seed startup profiling with local cache/catalog fixtures and disable live model-catalog refresh.
  - Refuse to read `~/.mc/auth.json`, provider API-key env vars, OAuth records, or network resources.
  - Run selected ignored harness scenario(s) through `cargo test --release ... -- --ignored --nocapture`.
  - Write JSON and Markdown summaries under `target/profiling/issue-48/` by default.
  - Provide `--self-test`, `--scenario`, `--all`, `--iterations`, `--min-seconds`, `--out-dir`, and `--json` options.
  - Never read `~/.mc/auth.json`, provider env vars, provider settings that trigger credential lookup, model-catalog network refreshes, or any network resources.
- Keep profiler sampling commands in docs, not hidden behind script magic.

**References**
- `scripts/audit_prompt_cache.py`
- `scripts/check_prompt_cache_live.py`
- `.gitignore` (`/target/` already ignored)

**Acceptance criteria**
- `python3 scripts/profile_cpu.py --self-test` passes without network/credentials.
- `python3 scripts/profile_cpu.py --repo . --all --min-seconds 3` runs every default credential-free scenario except manual idle real-terminal TUI and writes `target/profiling/issue-48/profile-results.json` plus `profile-summary.md`.
- Script-created scenario environments use temp `MC_HOME`, synthetic settings/cache/session/model-cache data, and no credential source lookup.

**Guardrails**
- No third-party Python packages.
- No default network calls, DNS lookups, live model-catalog refreshes, or provider credential env reads.
- No deletion/cleanup beyond writing inside chosen output directory.

**Verification**
```sh
python3 scripts/profile_cpu.py --help
python3 scripts/profile_cpu.py --self-test
python3 scripts/profile_cpu.py --repo . --all --min-seconds 3
```

### Task 4 — Document full workflow and platform commands

**What**
- Add `docs/features/cpu-hotspot-profiling.md`.
- Update `docs/features/README.md` feature map and root `README.md` feature docs table.
- Documentation must include:
  - Required default tools: Rust/Cargo, `python3`; macOS built-ins `sample`/`spindump`; Linux `perf`; optional Instruments, FlameGraph, `hyperfine`.
  - Default credential-free command path using `scripts/profile_cpu.py`.
  - macOS sampling examples for harness runs and real-terminal idle TUI.
  - Linux `perf record/report/script` examples and optional flamegraph command path.
  - Manual idle TUI constraints: real macOS terminal required, `--tui --no-session`, isolated temp `MC_HOME`, no prompt submission, no provider login, no provider request, and no model-catalog refresh.
  - Linux `perf` examples are parity documentation unless actually run; Linux caveat/status cannot replace the issue #48 maintainer-machine baseline.
  - Artifact layout under `target/profiling/issue-48/` and committed summary table expectations.
  - Hotspot report table with exact columns: `scenario`, `source file`, `function/symbol`, `metric type`, `metric value`, `profiler artifact`, `impact`, `confidence`, `follow-up priority`.
  - Before/after comparison method with same-machine rerun guidance, command list, baseline table fields, hotspot table fields, and delta notes.
  - Optional live-provider profiling clearly non-default and skippable.

**References**
- `docs/features/README.md`
- `README.md`
- `docs/prd/0056-cpu-hotspot-profiling-workflow.md`
- `docs/features/prompt-cache-audit-scripts.md` for maintainer script doc style.

**Acceptance criteria**
- Docs name exact commands, platform requirements, artifacts, and expected outputs for macOS and Linux.
- Docs separate required credential-free workflow from optional live-provider/GUI checks.
- Docs include required hotspot table columns exactly: `scenario`, `source file`, `function/symbol`, `metric type`, `metric value`, `profiler artifact`, `impact`, `confidence`, `follow-up priority`.
- Docs explain how future optimization PRs rerun same scenarios and compare baseline/result deltas.
- README links to new feature doc.

**Guardrails**
- Do not document `mc` as in-repo binary.
- Do not imply Linux profiler commands were executed if no Linux host was used; document Linux caveat separately and do not use it to replace maintainer-machine baseline evidence.
- Do not turn performance thresholds into CI gates.

**Verification**
```sh
rg -n "CPU Hotspot|cpu-hotspot|profile_cpu.py|sample|spindump|perf|before/after|credential-free" README.md docs/features docs/prd/0056-cpu-hotspot-profiling-workflow.md
```

### Task 5 — Run baseline and collect hotspot evidence

**What**
- Run default workflow on maintainer machine and preserve generated artifacts under `target/profiling/issue-48/`.
- Collect baseline numbers before PRD completion for every PRD-0056 in-scope scenario:
  - startup discovery
  - provider SSE parser
  - rendering-heavy transcript
  - active TUI streaming simulation
  - TUI effects
  - bash/tool timeout cleanup
  - idle Mission Control TUI manual real-terminal macOS run
- Idle Mission Control TUI baseline must be collected manually in a real macOS terminal with isolated temp `MC_HOME`, `--tui --no-session`, no prompt/provider submission, no provider login, no credential env lookup, and no live model-catalog refresh.
- Linux profiler execution status may be documented as unexecuted/parity-only, but that caveat cannot replace any issue #48 maintainer-machine baseline number.
- Record baseline table in `docs/features/cpu-hotspot-profiling.md` with required columns:
  - `scenario`
  - `date/time`
  - `machine/OS/arch`
  - `Rust version/profile`
  - `command`
  - `duration/iterations`
  - `primary metric`
  - `result`
  - `artifact path`
  - `notes`
- Collect file/function hotspot evidence from profiler output:
  - macOS: `sample`/Instruments/spindump stack summaries.
  - Linux if available: `perf report`/collapsed stacks/flamegraph.
  - Harness timing where OS profiler cannot resolve enough symbols.
- Record hotspot table in `docs/features/cpu-hotspot-profiling.md` with required columns: `scenario`, `source file`, `function/symbol`, `metric type`, `metric value`, `profiler artifact`, `impact`, `confidence`, `follow-up priority`.

**References**
- `target/profiling/issue-48/` generated artifacts, not committed.
- `docs/features/cpu-hotspot-profiling.md`
- Hotspot surfaces from PRD-0056 Technical Surface.

**Acceptance criteria**
- Baseline table has numeric or profiler-derived result values for every PRD-0056 in-scope scenario; idle TUI uses manual real-terminal macOS baseline, not an automation caveat.
- Linux caveat/status is documented honestly and does not substitute for maintainer-machine baseline evidence.
- Hotspot findings cite exact source files/functions/symbols and profiler artifact references in the required hotspot table columns.
- Priority order distinguishes high-impact/low-risk work from risky architectural changes.
- No artifact or summary leaks secrets.

**Guardrails**
- Do not optimize during baseline collection.
- Do not commit raw large profiler artifacts.
- Do not claim Linux execution unless actually run on Linux.

**Verification**
```sh
python3 scripts/profile_cpu.py --repo . --all --min-seconds 10
rg -n "Baseline|Hotspot|Priority|Before/after|src/.+::|scenario|source file|function/symbol|metric type|metric value|profiler artifact|confidence|follow-up priority" docs/features/cpu-hotspot-profiling.md
rg -n "Bearer|Authorization|sk-[A-Za-z0-9]|api[_-]?key[=:]|x-api-key|access[_-]?token[=:]|refresh[_-]?token[=:]|oauth[_-]?token|account[_-]?id[=:]|accountId[=:]|auth[_ -]?code[=:]|password[=:]|credential[_ -]?bod" docs/features/cpu-hotspot-profiling.md target/profiling/issue-48 || true
```

### Task 6 — Update PRD-0056 lifecycle status and traceability

**What**
- When implementation starts, move PRD-0056 from Draft to Active and update `docs/prd/README.md` index before implementation changes are considered complete for review.
- Keep PRD-0056 Active during implementation, harness/script/doc work, baseline collection, hotspot analysis, and verification.
- Move PRD-0056 to Completed only after every acceptance criterion is satisfied, every PRD in-scope scenario has baseline evidence, required hotspot table columns are populated, before/after method exists, secret scans pass or have explained fake-marker exceptions, and full verification including `cargo clippy --all-targets -- -D warnings` is complete.
- Cross-link new feature doc from PRD Technical Surface or Rollout section.
- Leave Related ADRs as no ADR required unless mode-boundary condition appears.

**References**
- `docs/prd/0056-cpu-hotspot-profiling-workflow.md`
- `docs/prd/README.md`
- `docs/features/cpu-hotspot-profiling.md`

**Acceptance criteria**
- PRD body status and README index status match: Active before implementation completion, Completed only after final verification and baseline/hotspot evidence exist.
- Acceptance checklist reflects delivered state.
- Related ADR section explicitly states no ADR required and why.

**Guardrails**
- Do not mark Completed until baseline numbers for every PRD-0056 in-scope scenario, hotspot evidence, priority order, before/after method, secret scans, and full verification including `cargo clippy --all-targets -- -D warnings` exist.
- Do not add ADR by stealth; if ADR needed, stop for DOCUMENT_AUTHORING/architecture dispatch.

**Verification**
```sh
rg -n "0056|CPU Hotspot Profiling Workflow|Status:|Related ADRs|cpu-hotspot-profiling" docs/prd/0056-cpu-hotspot-profiling-workflow.md docs/prd/README.md docs/features/cpu-hotspot-profiling.md
```

### Task 7 — Full verification and dead-code check

**What**
- Run formatting, focused harness checks, full tests, and clippy.
- Inspect changed imports/exports and remove unused items.
- Confirm no new public exports without tests.

**References**
- `src/lib.rs`
- New `src/profile_harness.rs`
- Modified docs/scripts/fixtures.

**Acceptance criteria**
- Verification commands pass or failures are documented with exact blocker output.
- No unused imports/exports or dead profiling helpers remain.
- `tests/foundation.rs` does not need updates because no public exports are added.

**Guardrails**
- Do not silence warnings with `allow` except narrow `#[cfg(test)]` harness necessities that are justified by actual compiler output.
- Do not use `as any`/equivalent hiding; Rust warnings must be real-fixed.

**Verification**
```sh
cargo fmt --check
python3 scripts/profile_cpu.py --self-test
cargo test --release profile_cpu -- --ignored --nocapture
cargo test
cargo clippy --all-targets -- -D warnings
cargo run --bin magi-code -- --help
```

### Task 8 — Commit and open PR

**What**
- Review diff and status.
- Commit implementation with message referencing issue #48 and PRD-0056.
- Open PR from `issue-48` with summary, verification, baseline artifact notes, and `Closes #48`.

**References**
- `git status --short`
- `git diff --stat`
- GitHub issue #48
- PRD-0056

**Acceptance criteria**
- PR body links PRD-0056 and new profiling docs.
- PR body lists commands run and baseline/hotspot summary.
- PR body states whether Linux profiler commands were executed or documented-only.
- PR includes no raw secrets or large profiler artifacts.

**Guardrails**
- Do not commit `target/profiling/` raw artifacts.
- Do not commit if verification has unexplained failures.

**Verification / PR commands**
```sh
git status --short
git diff --stat
git diff --check
git add README.md docs/features/README.md docs/features/cpu-hotspot-profiling.md docs/prd/0056-cpu-hotspot-profiling-workflow.md docs/prd/README.md scripts/profile_cpu.py scripts/fixtures/cpu_profiling src/lib.rs src/profile_harness.rs
git commit -m "Add CPU hotspot profiling workflow"
gh pr create --title "Add CPU hotspot profiling workflow" --body-file /tmp/issue-48-pr-body.md
```

## PRD-0056 Acceptance Mapping

| PRD-0056 acceptance item | Plan coverage |
| --- | --- |
| Commands/platform/artifacts documented | Task 4 |
| Default no credentials/network | Tasks 1, 2, 3, 4 require temp `MC_HOME`, synthetic fixtures, no `~/.mc/auth.json`, no provider env credential lookup, no live network, no model-catalog refresh |
| Startup scan measurement | Task 1 `profile_cpu_startup_discovery` with local settings/session/cache/model-cache fixtures; Task 5 baseline |
| Idle Mission Control TUI scenario | Task 4 manual real macOS terminal docs; Task 5 required manual baseline with isolated temp `MC_HOME` and no provider submission |
| Active streaming simulation | Task 1 `profile_cpu_tui_streaming_simulation`; Task 5 baseline |
| TUI effects scenario | Task 1 `profile_cpu_tui_effects`; Task 5 baseline |
| Rendering-heavy transcript | Task 1 `profile_cpu_rendering_heavy_transcript`; Task 2 fixture; Task 5 baseline |
| Provider SSE parser fixtures | Task 1 `profile_cpu_sse_parser`; Task 2 fixtures |
| Bash/tool timeout cleanup | Task 1 `profile_cpu_tool_timeout_cleanup`; Task 5 baseline |
| Baseline numbers with metadata | Task 5 requires every PRD-0056 in-scope scenario before completion; Linux caveat cannot replace maintainer baseline |
| File/function hotspot evidence | Task 5 required hotspot table columns: scenario, source file, function/symbol, metric type, metric value, profiler artifact, impact, confidence, follow-up priority |
| CPU-reduction priority order | Task 5 docs |
| Before/after comparison method | Task 4 docs |
| Secret-free fixtures/artifacts | Tasks 2, 3, 5 secret scans with credential/env/auth/model-cache/network guardrails |
| Optional live-provider/GUI checks non-default | Task 4 |
| No product/runtime semantics required | ADR decision + guardrails in Tasks 1, 4, 6 |
| PRD lifecycle correctness | Task 6 requires Active before implementation completion and Completed only after baseline/hotspot/verification evidence |
| Full clippy verification | Task 7 requires `cargo clippy --all-targets -- -D warnings` |

## Key Assumptions
- macOS maintainer machine is available for first baseline and `sample`/real-terminal TUI checks; this required baseline must include idle Mission Control TUI in a real macOS terminal with isolated temp `MC_HOME` and no provider submission.
- Linux profiler commands can be documented even if not executed in this PR; docs must label execution status honestly, and Linux caveats cannot replace issue #48 maintainer-machine baseline numbers.
- `target/` ignored artifacts plus committed summary docs satisfy PRD-0056 without creating a new retention policy.
- Rust unit/ignored test harnesses are acceptable for profiling internals without exposing public APIs.

## Open Risks / Unknowns

- OS profiler symbol quality may require `RUSTFLAGS="-C force-frame-pointers=yes"`; if so document command variant, do not make it a CI gate.
- Real-terminal idle TUI profiling cannot be validated in non-TTY automation; must be run manually on maintainer machine.
- Tool-timeout scenario spawns processes; harness must prove no child process remains.
- Baseline numbers are machine-specific; future PRs must compare relative deltas on same machine/config when possible.
