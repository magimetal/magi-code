# Rust Hardening Repairs Implementation Plan

## Objective
Make the six audited Rust hardening repairs concrete, testable, and implementation-ready while preserving the synchronous Rust 2021 CLI architecture.

## Scope and Constraints
- Repository: `/Users/magimetal/Dev/magi-code`.
- Primary files: `src/tools/mod.rs`, `src/agent.rs`, `src/context/mod.rs`, `src/sessions/mod.rs`, `src/cli/mod.rs`, `src/output.rs`, `tests/foundation.rs`, `README.md`, `Cargo.toml` only if unavoidable.
- Keep changes minimal. No PRD/ADR. No async runtime. No broad `allow` attributes.
- Prefer `std`; add `libc` only if the Unix process-group path is materially worse without it. Do not add heavier dependencies for convenience.

## Observed Starting Points
- `ToolRuntime::bash` kills only the direct `/bin/bash -lc` child on timeout.
- Bash cwd preflight is explicitly not an OS sandbox.
- `ffgrep_rg` uses `Command::output()`, so `rg` stdout/stderr are collected before line limiting.
- `record_context_cache` uses a hard-coded provider id.
- `Session::read_events()` uses `fs::read_to_string`; `latest_event_timestamp`, context assembly, and session listing paths currently flow through full reads.
- Dead-code allowances exist in `src/agent.rs`, `src/tools/mod.rs`, and `src/output.rs`.

## Ordered Tasks

### Task 1 — Add targeted regression tests first
**What**
Add focused tests for each repair before implementing fixes. For tests that require internal seams, add the smallest private helper signature needed in the same patch, then assert the current behavior fails for the audited reason.

**References**
- `src/tools/mod.rs` tests for bash timeout, bash preflight wording/behavior, and `ffgrep_rg` streaming/timeout.
- `src/context/mod.rs` tests for provider-aware cache keys and bounded context reads.
- `src/sessions/mod.rs` tests for bounded recent/latest JSONL readers and latest timestamp.
- `src/cli/mod.rs` and `tests/foundation.rs` for session listing/latest-session behavior.

**Acceptance criteria**
- Bash timeout test creates a descendant process that writes a marker after the timeout window; after timeout plus a short grace period, the marker is absent and `metadata.timed_out == true`.
- `ffgrep_rg` tests are concrete despite production `Command::new("rg")`: introduce a narrowly scoped private helper, e.g. `ffgrep_rg_with_bin(..., rg_bin: &Path)`, have production `ffgrep_rg` call it with `Path::new("rg")`, and call the helper from tests with temp fake `rg` scripts.
- Fake `rg` test A emits more than `limit` matching lines and proves returned output is line/byte bounded, reports truncation, and does not use unbounded collection.
- Fake `rg` test B sleeps past the timeout and proves `metadata.timed_out == true`, output is bounded, and the child is terminated/handled deterministically.
- Session tests prove latest/recent APIs avoid full `read_events()` paths, including `latest_event_timestamp` and session-listing/latest-session selection.
- Provider cache test proves same model/messages/system with different providers yields different keys/entries.
- Dead-code cleanup is covered by clippy, not by adding wider lint suppressions.

**Guardrails**
- Do not rely on external `rg` availability for the new `ffgrep_rg` tests.
- Avoid global `PATH` mutation in parallel tests; use the private helper rather than environment interception.
- Keep wall-clock timeouts short and deterministic.

**Verification**
- Pre-fix targeted failures:
  - `cargo test bash_timeout_terminates_process_tree -- --nocapture`
  - `cargo test ffgrep_rg -- --nocapture`
  - `cargo test context_cache -- --nocapture`
  - `cargo test session -- --nocapture`
- Failures must be from audited behavior, not compile errors or test harness races.

### Task 2 — Harden bash timeout process termination
**What**
Make bash timeout terminate the spawned shell and descendants.

**References**
- `src/tools/mod.rs`: `ToolRuntime::bash` and bash tests.
- `Cargo.toml` only if `libc` is needed for Unix process-group signal handling.

**Acceptance criteria**
- On Unix, start bash in its own process group and on timeout signal the group, not only the direct child. Document Unix-only expectations in code comments/tests.
- Non-timeout stdout/stderr/exit-code behavior remains unchanged.
- Timeout result keeps `metadata.timed_out == true` and no successful exit code.
- If `unsafe`/`pre_exec` is used, it is isolated with a `SAFETY:` comment.
- Non-Unix fallback is explicit and tested/skipped with a clear reason; do not claim full process-tree termination where unsupported.

**Guardrails**
- Do not kill unrelated process groups.
- Do not add async runtime machinery.
- Do not hide process-kill errors that affect result correctness.

**Verification**
- `cargo test bash_timeout_terminates_process_tree -- --nocapture`
- `cargo test bash_captures_stdout_stderr_and_exit_code`
- `cargo test bash_rejects_obvious_cwd_escape_constructs_before_execution`
- `cargo test bash_allows_safe_relative_commands`

### Task 3 — Clarify bash confinement contract
**What**
Keep the conservative cwd preflight but remove/avoid any wording that implies OS sandboxing.

**References**
- `src/tools/mod.rs`: `ToolCapability::Bash` description and `preflight_bash_cwd_scope`.
- `README.md` if bash safety is documented there.

**Acceptance criteria**
- User-facing text says bash uses cwd-scoped execution plus conservative preflight, not a complete filesystem sandbox.
- Existing unsafe escape patterns remain rejected; safe relative commands still pass.
- Any extra denials are narrowly tested.

**Guardrails**
- Do not build a shell parser.
- Do not overclaim confinement.

**Verification**
- `cargo test bash_rejects_obvious_cwd_escape_constructs_before_execution`
- `cargo test bash_allows_safe_relative_commands`
- Manual source/readback check of changed tool/README wording.

### Task 4 — Stream/bound and timeout `ffgrep_rg`
**What**
Replace unbounded `Command::output()` in the ripgrep path with bounded pipe reads and timeout handling.

**References**
- `src/tools/mod.rs`: `ToolRuntime::ffgrep`, `ffgrep_rg`, new private `ffgrep_rg_with_bin`, `ffgrep_fallback`, ffgrep tests.

**Acceptance criteria**
- No `Command::output()` remains in `ffgrep_rg`/helper; stdout is read from a pipe and stopped after `limit.unwrap_or(100)` result lines plus a small bounded byte margin for the current line/context.
- Stderr is also bounded; do not allow unbounded stderr collection.
- A finite internal timeout is enforced; timeout metadata is reported.
- Metadata includes engine, exit code when available, returned line count, truncation status, and timeout status.
- `rg` exit code `1` remains “no matches,” not a tool failure.
- Missing `rg` still returns `Ok(None)` and falls back to Rust search.
- Fake-`rg` tests using `ffgrep_rg_with_bin` cover excessive output and sleep/timeout behavior without depending on installed `rg`.

**Guardrails**
- Do not read all stdout/stderr into memory before applying limits.
- Do not change public `ffgrep` arguments unless backward compatible.
- Do not introduce async runtime or heavyweight dependencies.

**Verification**
- `cargo test ffgrep_rg -- --nocapture`
- `cargo test ffgrep -- --nocapture`
- Structural check: `grep -n "Command::output\|\.output()" src/tools/mod.rs` and inspect that no `ffgrep_rg` path uses it.

### Task 5 — Make context cache provider-aware end-to-end
**What**
Remove the hard-coded provider id from agent cache recording and pass the active provider identity into cache-key generation.

**References**
- `src/agent.rs`: `record_context_cache`, streaming/run call sites.
- `src/providers/*` or caller/config path if provider identity is already available there.
- `src/context/mod.rs`: `ContextCache::key` tests.
- `src/cli/mod.rs` if provider id must be threaded from CLI configuration.

**Acceptance criteria**
- Identical cache inputs with different active providers generate different keys.
- Provider id comes from actual provider/config selection, not a constant.
- No secrets or tokens enter cache keys/events.
- Existing cache behavior is otherwise unchanged.

**Guardrails**
- Do not redesign provider architecture; pass a string/id through the smallest viable seam.
- Do not break existing provider tests or scripted providers.

**Verification**
- `cargo test context_cache -- --nocapture`
- If provider traits/signatures change: `cargo check`

### Task 6 — Bound session reads for context and listing paths
**What**
Add bounded JSONL readers and migrate paths that only need latest/recent events away from `read_events()`.

**References**
- `src/sessions/mod.rs`: `Session::read_events`, `latest_event_timestamp`, `session_activity_time`, session listing/latest-session selection.
- `src/context/mod.rs`: `latest_compaction_summary`, `recent_events_context`, `session_context_block`, `compact_session`.
- `src/cli/mod.rs`: `.read_events()` call sites for session display/listing/continuation.
- `src/agent.rs`, `tests/foundation.rs`: call sites surfaced by grep.

**Acceptance criteria**
- Preserve `Session::read_events()` for explicit full-history tests/commands.
- Add bounded APIs such as `read_recent_events(max_events, max_bytes)` and `latest_event_timestamp_bounded()`/streaming latest scan that do not allocate the whole JSONL file.
- `latest_event_timestamp` and session listing/latest-session selection no longer call full `read_events()`; if a full scan is needed to find max timestamp, it must stream line-by-line with bounded memory.
- `latest_compaction_summary`, `recent_events_context`, and `session_context_block` use bounded/reverse/recent readers and stop after summary/recent-token needs are met.
- `compact_session` may continue full-history reading only with an explicit comment because compaction summarizes the source history.
- JSONL parse errors still report file and line number.
- Acceptance explicitly fails if new context/listing code calls `.read_events()` without a documented full-history reason.

**Guardrails**
- Do not skip corrupt lines silently.
- Do not replace `read_to_string` with another full-file buffer in bounded paths.
- Keep reverse reading simple; if reverse byte scanning is too risky, use forward streaming with bounded retained state.

**Verification**
- `cargo test session -- --nocapture`
- `cargo test context -- --nocapture`
- `cargo test continue_uses_most_recent_session_by_latest_event_timestamp -- --nocapture`
- Structural check: `grep -R "read_events()" -n src/context/mod.rs src/sessions/mod.rs src/cli/mod.rs src/agent.rs` and inspect each remaining call for full-history justification.

### Task 7 — Remove stale dead-code allowances narrowly
**What**
Remove obsolete `#[allow(dead_code)]` attributes; keep only item-scoped, justified allowances where compatibility requires them.

**References**
- `src/agent.rs`: sink/run helper allowances.
- `src/tools/mod.rs`: `ToolRuntime::dispatch` allowance.
- `src/output.rs`: existing allowance.
- Search result from `grep -R "allow(dead_code)" src tests`.

**Acceptance criteria**
- Stale allows are removed.
- Remaining allows are item-scoped and have a brief reason comment.
- No crate/module-level dead-code suppression is added.

**Guardrails**
- Do not delete public/test-facing APIs without confirming no imports/call sites rely on them.

**Verification**
- `grep -R "allow(dead_code)" src tests`
- `cargo clippy -- -D warnings`

### Task 8 — Final verification
**What**
Run targeted and full verification after implementation.

**References**
- All modified files.

**Acceptance criteria**
- All six repairs meet their task-level acceptance criteria.
- Formatting, build, tests, and clippy pass.
- Structural checks confirm no unbounded `ffgrep_rg` stdout/stderr capture and no unjustified full session reads in context/listing paths.
- No unrelated refactors or new broad dependencies.

**Verification command sequence**
1. Targeted commands from Tasks 1–7.
2. `cargo fmt --check`
3. `cargo check`
4. `cargo test`
5. `cargo clippy -- -D warnings`

## Rollback Notes
- Revert by repair area if needed: bash process group, bash wording, `ffgrep_rg`, provider cache, session readers, dead-code cleanup.
- If Unix process-group implementation is unstable, keep contract clarification and tests marked with explicit platform skip while reverting only the process-group helper.
- If reverse bounded JSONL reading is risky, use forward streaming with bounded retained state before considering additional dependencies.

## Risks and Unknowns
- **Unknown:** Exact non-Unix support expectations. Current `/bin/bash` implies Unix-like behavior; document fallback rather than overclaiming.
- **Inferred:** `libc` may be justified for `setsid`/`setpgid`/`killpg`; heavier crates are not justified unless the std/minimal-libc path proves worse.
- **Observed:** Session listing currently depends on `latest_event_timestamp`; this path must be covered by bounded/streaming reads.
- **Observed:** Fake-`rg` testing needs a private helper because production uses hard-coded `Command::new("rg")`.

## Self-Review Checklist
- [x] All six repairs have concrete tasks, files, acceptance criteria, guardrails, and verification.
- [x] `ffgrep_rg` timeout/streaming tests specify a fake `rg` strategy that does not depend on global `PATH` or installed `rg`.
- [x] Bounded session reads include `latest_event_timestamp` and session listing/latest-session paths.
- [x] Structural verification covers unbounded stdout/stderr collection and unjustified `read_events()` calls.
- [x] Unix-only bash process-group expectations and dependency limits are explicit.
