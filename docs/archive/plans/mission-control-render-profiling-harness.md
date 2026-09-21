# Mission Control TUI Render Profiling Harness Plan

## Objective

Build a credential-free render profiling harness for Mission Control that measures the real frame pipeline enough to identify whether bottleneck is `render::draw`, Ratatui buffer diff, terminal writes/flush, or terminal/emulator paint ceiling.

## Documentation Decisions

- PRD: skipped. Existing completed `docs/prd/0056-cpu-hotspot-profiling-workflow.md` already covers credential-free CPU profiling workflow and Mission Control rendering scenarios. This plan extends that workflow with narrower render-pipeline instrumentation.
- ADR: skipped. Keep harness crate-private, test-only/maintainer-only, and avoid runtime architecture, persistence, CLI contract, or dependency changes.
- RFC: skipped. Approach is direct instrumentation of existing harness path; no unresolved competing design needs review.

## Observed Evidence

- Observed: live render path is `src/tui/controller/app.rs` calling `terminal.draw(|frame| render::draw(frame, &state))`.
- Observed: full frame render entry is `src/tui/render/mod.rs::draw`.
- Observed: existing profiling workflow lives in `scripts/profile_cpu.py`, `docs/features/cpu-hotspot-profiling.md`, `docs/features/cpu-benchmark-history.md`, and ignored tests in `src/test_support/profile_harness.rs`.
- Observed: existing CPU render scenarios measure state/transcript projection (`heavy_transcript_once`, `streaming_simulation_once`), not `terminal.draw`, Ratatui diff, stdout bytes, or flush time.
- Observed: Ratatui `Terminal::draw` does autoresize, render callback, `Terminal::flush`, cursor ops, buffer swap, and backend flush. `Terminal::flush` computes `Buffer::diff` then calls `Backend::draw`.
- Inferred: exact internal diff timing inside `Terminal::flush` is not exposed. Harness should use a controlled manual draw path with public `Terminal::get_frame`, `current_buffer_mut`, `Buffer::diff`, `backend_mut().draw`, `swap_buffers`, and `backend.flush` to isolate phases while preserving Ratatui buffer behavior.
- Unknown: terminal emulator paint cost remains outside process timing. Real backend mode can measure bytes/write/flush through stdout; visible paint must remain manually interpreted.

## Architecture

Add no new binary. Extend existing maintainer profiling surface:

- `src/test_support/profile_harness.rs`
  - Add render-specific ignored test(s), scenario builders, metrics structs, counting writer/backend helpers, and phase timer.
  - Keep under `#[cfg(test)]` through existing `src/test_support/mod.rs`.
- `scripts/profile_cpu.py`
  - Add render profiling scenario to `SCENARIOS` and preserve credential-stripped temp `MC_HOME` behavior.
  - Parse/write existing `profile_cpu ...` summary line and retain richer JSON/log output in `target/profiling/issue-48/` or `target/profiling/render/`.
- `docs/features/cpu-hotspot-profiling.md`
  - Add render-pipeline harness command, metric definitions, backend modes, and artifact paths.
- `docs/features/cpu-benchmark-history.md`
  - Add update rules/rows for render pipeline scenarios after first implementation run.

Default mode: `TestBackend` CPU-only, deterministic, credential-free, cargo-test friendly.

Optional mode: crossterm backend with `CountingWriter` around stdout or sink/PTY, gated by explicit env var so normal cargo tests never corrupt terminal output.

## Metrics Design

### `render::draw()` CPU time

What:
- Time only `render::draw(frame, &state)` inside controlled draw closure.

Where:
- `src/test_support/profile_harness.rs`, helper like `measure_render_frame(state, backend, area)`.

Why:
- Separates widget/layout/text projection CPU from Ratatui diff and terminal I/O.

Acceptance criteria:
- Results include min/p50/p95/max/avg `render_draw_ms` per scenario.
- Timing excludes scenario state mutation unless a separate `state_update_ms` field is explicitly added.

Guardrails:
- Do not move production render code or add instrumentation to `src/tui/render/mod.rs` unless test-only visibility forces a tiny crate-private helper.
- Do not add I/O, logging, or allocations inside production render path.

Verification:
```sh
cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
```

### Ratatui buffer diff cost

What:
- In controlled manual draw path, clone current buffer after render, run `previous_buffer.diff(&current_buffer)` under `Instant`, record `diff_cells` and `diff_ms`, then pass same updates to backend draw.

Where:
- `src/test_support/profile_harness.rs`, helper maintaining previous `ratatui::buffer::Buffer` per scenario.

Why:
- Measures same Ratatui diff algorithm and changed-cell count independent of backend writes.

Acceptance criteria:
- Results include `diff_cells`, `diff_ms`, and `changed_cell_ratio` (`diff_cells / area_cells`).
- Resize scenario resets or resizes previous buffer deliberately and labels first frame after resize as full-redraw.

Guardrails:
- Do not claim this is internal `Terminal::flush` timing unless implementation uses a controlled draw path that owns the diff call.
- Do not compare buffers with different areas without explicit resize handling.

Verification:
```sh
cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
```

### stdout write cost

What:
- Implement `CountingWriter<W: Write>` recording bytes, write calls, write duration, flush calls, and flush duration.
- Use `CrosstermBackend<CountingWriter<_>>` for ANSI byte and flush measurements.
- Provide two modes:
  - `sink`: counts bytes generated without real terminal syscall cost.
  - `real`: wraps `std::io::stdout()` behind explicit env/manual command for actual stdout flush time.

Where:
- `src/test_support/profile_harness.rs` for writer/backend wrappers.
- `scripts/profile_cpu.py` for optional env pass-through only when requested.

Why:
- Distinguishes Ratatui diff size from terminal write/flush overhead.

Acceptance criteria:
- Results include `stdout_bytes`, `write_calls`, `write_ms`, `flush_calls`, `flush_ms` for crossterm modes.
- Default `TestBackend` results mark stdout fields as unavailable/zero with backend mode label.

Guardrails:
- Real stdout mode must be ignored/env-gated and documented as manual; never run by default `--all` if it can pollute terminal/cargo output.
- Do not enter alternate screen or raw mode in cargo-test default path.
- Do not write ANSI output to normal test stdout except through explicit real-backend command.

Verification:
```sh
PROFILE_TUI_RENDER_BACKEND=crossterm-sink cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
PROFILE_TUI_RENDER_BACKEND=crossterm-real cargo test --release profile_tui_render_pipeline_real -- --ignored --nocapture
```

### Total `terminal.draw()` wall time

What:
- Measure mandatory `terminal_draw_ms` around real `Terminal::draw(|frame| render::draw(frame, &state))` for every default `TestBackend` scenario.
- Keep controlled phase instrumentation separate as `controlled_draw_ms` so render/diff/backend/write sub-phases can be isolated without pretending to be the production call.
- For crossterm sink/real modes, report `terminal_draw_ms` when setup can use a fixed viewport/TTY-safe path; otherwise mark unavailable with backend-specific reason.

Where:
- `src/test_support/profile_harness.rs`.

Why:
- Captures end-to-end process-side frame cost through Ratatui `Terminal::draw`: autoresize, render callback, diff/flush, cursor operations, buffer swap, and backend flush.

Acceptance criteria:
- Results include mandatory `terminal_draw_ms` and `frames_per_sec` for every default `TestBackend` scenario.
- Results include `controlled_draw_ms` separately when phase timing is enabled; it must not be substituted for `terminal_draw_ms`.
- Crossterm sink/real modes either report `terminal_draw_ms` with fixed viewport/TTY-safe setup or mark it unavailable with explicit reason.

Guardrails:
- Do not claim controlled manual draw equals `Terminal::draw`; it is phase instrumentation only.
- Do not hide measurement overhead; warm up first frame and report frame count.
- Do not present synthetic frames/sec as GPU terminal paint FPS.
- Crossterm real mode must require explicit env/manual TTY use; default tests stay `TestBackend`.

Verification:
```sh
cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
rg -n "terminal_draw_ms|controlled_draw_ms|frames_per_sec" target/profiling/issue-48/tui-render-pipeline.json target/profiling/issue-48/tui_render_pipeline.log
```

### Frame rate

What:
- Compute `frames_per_sec = frames / elapsed_s` per scripted scenario after warmup.

Where:
- `src/test_support/profile_harness.rs` and `scripts/profile_cpu.py` summaries.

Why:
- Gives a comparable throughput metric across runs and after optimizations.

Acceptance criteria:
- Results include scenario frame count, warmup count, duration, and frames/sec.
- History docs explain same-machine/profile comparison only.

Guardrails:
- Label as scripted render throughput, not display refresh rate.
- Do not add mandatory performance gates in CI.

Verification:
```sh
python3 scripts/profile_cpu.py --repo . --scenario tui_render_pipeline --min-seconds 3
```

## Scenarios

### 1. Idle

What:
- Build default `MissionControlState`, draw one warmup frame, then redraw unchanged state for N frames.

Where:
- `src/test_support/profile_harness.rs::render_scenario_idle`.

Why:
- Establishes baseline no-change diff cost; expected changed cells near zero after warmup.

Acceptance criteria:
- Reports warmup separately from steady-state frames.
- Steady-state diff cells are low or explained by cursor/blink/time-varying state.

Guardrails:
- Freeze state; no clock-driven toast/cursor mutation during scenario.

Verification:
```sh
cargo test --release profile_tui_render_pipeline_idle -- --ignored --nocapture
```

### 2. Streaming burst

What:
- Start with synthetic prompt, then per frame apply batches of `OutputEvent::AssistantDelta` and `ActivityEvent::{Started,Delta,Finished}` before drawing.

Where:
- Reuse patterns from `streaming_simulation_once` in `src/test_support/profile_harness.rs`.

Why:
- Models active provider/tool stream without credentials or network.

Acceptance criteria:
- Uses only synthetic events and no provider transport.
- Reports state update count, frames, diff cells, render/diff/write/flush timing.

Guardrails:
- Do not invoke provider code, login, model catalog refresh, or session persistence.

Verification:
```sh
cargo test --release profile_tui_render_pipeline_streaming -- --ignored --nocapture
```

### 3. Heavy transcript

What:
- Seed many user/assistant turns using `scripts/fixtures/cpu_profiling/rendering_transcript.md`, then draw heavy transcript frames.

Where:
- Reuse `RENDERING_TRANSCRIPT` fixture in `src/test_support/profile_harness.rs`.

Why:
- Targets known heavy path from CPU history: markdown/code/diff transcript projection.

Acceptance criteria:
- Covers markdown heading/list, Rust code fence, diff fence, and long transcript.
- Reports cold vs warm cache frames or clearly labels cache state.

Guardrails:
- Do not commit real transcripts.
- Do not remove existing `profile_cpu_rendering_heavy_transcript`; this is a complementary pipeline scenario.

Verification:
```sh
cargo test --release profile_tui_render_pipeline_heavy_transcript -- --ignored --nocapture
```

### 4. Scroll

What:
- Seed heavy transcript, mutate `state.transcript_scroll` and/or right-pane detail scroll each frame, draw after each mutation.

Where:
- `src/test_support/profile_harness.rs` using existing `MissionControlState` scroll fields.

Why:
- Measures diff churn and render cost from scroll behavior.

Acceptance criteria:
- Reports frames for scroll down/up and changed-cell counts.
- Confirms no event loop/input code required.

Guardrails:
- Keep scroll mutation inside display state only; no controller input simulation needed unless already available.

Verification:
```sh
cargo test --release profile_tui_render_pipeline_scroll -- --ignored --nocapture
```

### 5. Resize

What:
- Draw same state across fixed areas like `80x24`, `120x40`, `160x50`, and a small terminal size.

Where:
- `src/test_support/profile_harness.rs`, using `TestBackend::resize`/`Terminal::resize` or fresh fixed-area terminals per size.

Why:
- Separates resize/full-redraw cost from steady-state frame cost.

Acceptance criteria:
- Reports first frame after resize separately from steady frames at same size.
- Handles buffer area mismatch explicitly.

Guardrails:
- Do not rely on host terminal size for default TestBackend mode.

Verification:
```sh
cargo test --release profile_tui_render_pipeline_resize -- --ignored --nocapture
```

### 6. Modal open

What:
- Open representative modal states already supported by `MissionControlState` (help/session/model/login/custom provider where fixture-safe), draw baseline then modal frame.

Where:
- `src/test_support/profile_harness.rs`; inspect `src/tui/state/modal.rs` and existing render modal tests for state setup.

Why:
- Measures overlay `Clear`, full-screen redraw area, and modal render impact.

Acceptance criteria:
- At least one modal scenario reports diff cells and draw timings.
- Setup avoids disk/network/session commands unless seeded in temp fixtures.

Guardrails:
- Do not call command handlers that perform login, network, or real session mutation.

Verification:
```sh
cargo test --release profile_tui_render_pipeline_modal -- --ignored --nocapture
```

## Synthetic Event/Data Feeding

What:
- Reuse `OutputEvent` and `ActivityEvent` reducers already used by `heavy_transcript_once` and `streaming_simulation_once`.
- Reuse existing fixture `scripts/fixtures/cpu_profiling/rendering_transcript.md`.
- Add small helper builders only in `src/test_support/profile_harness.rs` for deterministic Mission Control states.

Where:
- `src/test_support/profile_harness.rs`.

Why:
- Keeps harness credential-free and aligned with current CPU profiling workflow.

Acceptance criteria:
- Harness runs with no `auth.json`, no API keys, no OAuth, no network.
- All scenario content is synthetic.

Guardrails:
- Do not use real provider SSE/live events for render harness.
- Do not read `~/.mc` outside temp `MC_HOME` seeded by script.

Verification:
```sh
python3 scripts/profile_cpu.py --self-test
python3 scripts/profile_cpu.py --repo . --scenario tui_render_pipeline --min-seconds 1
```

## Output Format and History

What:
- Emit one stable summary line for existing parser:
  - `profile_cpu scenario=tui_render_pipeline iterations=<n> elapsed_ms=<ms> primary_metric=frames metric_value=<n> artifact=<path> counters=frames_per_sec:<x>,avg_render_us:<x>,avg_diff_us:<x>,avg_diff_cells:<x>,avg_stdout_bytes:<x>,avg_flush_us:<x>`
- Emit richer JSON lines or file per scenario:
  - `target/profiling/issue-48/tui-render-pipeline.json`
  - fields: schema version, backend mode, terminal area, scenario, frames, warmup frames, min/p50/p95/max/avg for render/diff/backend_write/flush/total, diff cells stats, stdout byte stats, git commit/platform/rustc via script.
- Update Markdown summary with render metrics table.

Where:
- `src/test_support/profile_harness.rs` prints compact lines.
- `scripts/profile_cpu.py` writes JSON/Markdown artifacts.
- `docs/features/cpu-benchmark-history.md` records comparable history after first run.

Why:
- Existing workflow can compare runs while richer artifacts answer bottleneck question.

Acceptance criteria:
- `profile-results.json` includes render scenario without breaking existing scenarios.
- Render artifact contains all required metrics.

Guardrails:
- Do not store large terminal frame dumps by default.
- Do not commit generated `target/profiling/**` artifacts.

Verification:
```sh
python3 scripts/profile_cpu.py --repo . --scenario tui_render_pipeline --min-seconds 3 --json
jq '.scenarios[] | select(.scenario == "tui_render_pipeline")' target/profiling/issue-48/profile-results.json
```

## Integration Tasks

### Task 1 — Add render metric types and controlled draw helper

What:
- Add `RenderFrameStats`, `RenderScenarioSummary`, percentile helpers, and controlled draw function in `src/test_support/profile_harness.rs`.
- Controlled draw should measure render, diff, backend draw/write, backend flush, and total wall time.

Where:
- `src/test_support/profile_harness.rs`.

Why:
- Single measurement seam prevents scenario-specific inconsistent timing.

Acceptance criteria:
- Helper works with `TestBackend` and crossterm counting backend.
- Helper compiles under tests only.

Guardrails:
- No public exports from `src/lib.rs`.
- No production render path instrumentation.

Verification:
```sh
cargo test --release profile_tui_render_pipeline_idle -- --ignored --nocapture
```

### Task 2 — Add scenario builders and ignored tests

What:
- Add ignored tests for aggregate and/or per-scenario filters:
  - `profile_tui_render_pipeline`
  - `profile_tui_render_pipeline_idle`
  - `profile_tui_render_pipeline_streaming`
  - `profile_tui_render_pipeline_heavy_transcript`
  - `profile_tui_render_pipeline_scroll`
  - `profile_tui_render_pipeline_resize`
  - `profile_tui_render_pipeline_modal`

Where:
- `src/test_support/profile_harness.rs`.

Why:
- Maintainers can run one full render suite or isolate bottleneck scenarios.

Acceptance criteria:
- All tests are `#[ignore]` with diagnostic-only reason.
- Default backend is `TestBackend`.

Guardrails:
- Do not remove existing CPU profiling tests or change their metric meanings.

Verification:
```sh
cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
cargo test --release profile_cpu -- --ignored --nocapture
```

### Task 3 — Add counting backend/writer modes

What:
- Add a counting writer for crossterm byte/write/flush metrics.
- Add backend-mode env parsing: `PROFILE_TUI_RENDER_BACKEND=test|crossterm-sink|crossterm-real`.
- Gate real mode behind separate ignored test or explicit env var.

Where:
- `src/test_support/profile_harness.rs`.

Why:
- Needed to quantify stdout cost without making real terminal use mandatory.

Acceptance criteria:
- `test` mode produces CPU/diff/frame metrics.
- `crossterm-sink` mode produces ANSI byte metrics without terminal pollution.
- `crossterm-real` mode is opt-in and documented.

Guardrails:
- Do not enable alternate screen/raw mode in default test mode.
- Do not write to real stdout unless env explicitly requests it.

Verification:
```sh
PROFILE_TUI_RENDER_BACKEND=test cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
PROFILE_TUI_RENDER_BACKEND=crossterm-sink cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
```

### Task 4 — Integrate script workflow

What:
- Add `tui_render_pipeline` to `scripts/profile_cpu.py::SCENARIOS`.
- Preserve temp `MC_HOME`, stripped credential env, and artifact-writing behavior.
- Optionally add `--render-backend` flag that maps only safe modes by default.

Where:
- `scripts/profile_cpu.py`.

Why:
- Keeps new harness part of existing maintainer benchmark workflow.

Acceptance criteria:
- `python3 scripts/profile_cpu.py --repo . --scenario tui_render_pipeline --min-seconds 3` writes JSON/Markdown summary.
- `--all` includes safe TestBackend render pipeline scenario only.

Guardrails:
- Do not pass through credential-looking env vars.
- Do not make real crossterm stdout mode part of default `--all`.

Verification:
```sh
python3 scripts/profile_cpu.py --self-test
python3 scripts/profile_cpu.py --repo . --scenario tui_render_pipeline --min-seconds 3
python3 scripts/profile_cpu.py --repo . --all --min-seconds 1
```

### Task 5 — Update docs/history guidance

What:
- Update `docs/features/cpu-hotspot-profiling.md` with render pipeline commands, metrics, backend modes, and interpretation.
- Update `docs/features/cpu-benchmark-history.md` with render harness update rules and first comparable rows after implementation run.

Where:
- `docs/features/cpu-hotspot-profiling.md`
- `docs/features/cpu-benchmark-history.md`

Why:
- Prevents rediscovery and makes future optimization PRs comparable.

Acceptance criteria:
- Docs explain credential-free default and optional real terminal backend.
- Docs explain `render_draw_ms`, `diff_ms`, `diff_cells`, `stdout_bytes`, `flush_ms`, `terminal_draw_ms`, `frames_per_sec`.
- History docs state compare same machine/Rust/profile/terminal area only.

Guardrails:
- Do not document required credentials or network.
- Do not imply terminal emulator paint time is fully measured by process flush time.

Verification:
```sh
rg -n "tui_render_pipeline|render_draw_ms|diff_cells|stdout_bytes|frames_per_sec|crossterm" docs/features scripts/profile_cpu.py
```

### Task 6 — Regression and dead-code cleanup

What:
- Run focused tests, fmt, and dead-code checks after implementation.
- Remove unused helpers/imports and any abandoned earlier measurement approach.

Where:
- `src/test_support/profile_harness.rs`
- `scripts/profile_cpu.py`
- docs touched above.

Why:
- Keeps maintainer-only harness from becoming stale/noisy.

Acceptance criteria:
- No unused imports, dead helpers, or unreferenced scenario names remain.
- Existing profiling workflow still works.

Guardrails:
- Do not broaden public API to satisfy dead-code warnings.
- Do not delete existing profiling fixtures without reference check.

Verification:
```sh
cargo fmt --check
cargo test --release profile_tui_render_pipeline -- --ignored --nocapture
cargo test --release profile_cpu -- --ignored --nocapture
python3 scripts/profile_cpu.py --self-test
python3 scripts/profile_cpu.py --repo . --scenario tui_render_pipeline --min-seconds 1
cargo check
```

## Risks / Unknowns

- Risk: internal Ratatui diff timing is private in normal `Terminal::draw`. Mitigation: use controlled draw path with explicit `Buffer::diff` call and label metric accurately.
- Risk: real crossterm stdout mode can corrupt cargo output or current terminal. Mitigation: env-gated/manual only, default uses TestBackend/crossterm sink.
- Risk: cache warmness changes heavy transcript results. Mitigation: explicit warmup frames and cold/warm labels.
- Risk: frames/sec in harness may be mistaken for display refresh. Mitigation: docs label it scripted throughput; terminal paint remains external.
- Unknown: exact terminal emulator paint ceiling. Harness provides bytes/flush and wall time, not GPU paint telemetry.

## Ready For Implementation

YES. Existing PRD covers workflow, no ADR/RFC needed if implementation stays crate-private/test-only and default credential-free.
