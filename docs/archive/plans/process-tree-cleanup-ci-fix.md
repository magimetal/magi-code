# Process Tree Cleanup CI Fix Plan

## Objective
Fix CI `cargo test` failures caused by unreliable process-tree termination in shell-backed tools. The implementation must not treat direct-child exit as proof that descendants are gone.

## Scope
In scope:
- `src/tools/process.rs`
- `src/tools/bash.rs`
- `src/tools/grep.rs`
- `src/tools/mod.rs` only for regression coverage if needed

Out of scope:
- Source edits during planning
- CI workflow changes
- async/runtime conversion
- broad shell sandbox redesign
- cwd/root-access policy changes
- new dependencies unless `/bin/kill` proves insufficient during implementation

## Root Cause / Constraint
- **Observed:** `bash.rs` and `grep.rs` spawn Unix children in a new process group and call process cleanup on timeout/truncation.
- **Observed:** Review blocker: a direct child can exit while descendants remain alive, so helper success cannot be based only on `child.try_wait()` / `child.wait()`.
- **Inferred:** Cleanup must continue to signal/poll the process group for a bounded window even if the direct child has already exited.

## Task 1 — Harden Unix process-group cleanup helper
### What
Update `src/tools/process.rs` so timeout/truncation cleanup is bounded and process-group-oriented:
1. Use `/bin/kill -TERM -- -<child_pid>` for Unix process-group termination.
2. Poll every ~10ms and store the direct child `ExitStatus` if `child.try_wait()` observes it.
3. Do **not** return merely because the direct child exited; continue bounded process-group cleanup because descendants may still be alive.
4. After ~50ms TERM grace, send `/bin/kill -KILL -- -<child_pid>` unless process-group signaling reports no such process.
5. Treat no-such-process from `/bin/kill` as an acceptable race/success condition.
6. Poll for up to ~200ms after KILL; target total cleanup time <=300ms.
7. Return the stored direct-child `ExitStatus` if observed; otherwise return a clear bounded-cleanup error/status path that does not block indefinitely.
8. Keep non-Unix fallback bounded around direct-child kill + `try_wait`.

Suggested API shape:
- Add `terminate_child_tree_and_wait(child: &mut Child) -> anyhow::Result<Option<ExitStatus>>` or equivalent in `src/tools/process.rs`.
- Keep/remove old `terminate_child_tree` based on actual usage; avoid unused exports.

### References
- `src/tools/process.rs`: current `terminate_child_tree`, process cleanup helpers, `read_bounded_pipe`
- `src/tools/bash.rs`: timeout/truncation cleanup loop
- `src/tools/grep.rs`: rg timeout/truncation cleanup loop

### Acceptance Criteria
- Unix signals use `--` before the negative pgid.
- Direct-child exit is stored but never treated as proof the process group is gone.
- TERM grace is ~50ms, polling is ~10ms, KILL grace is ~200ms, total cleanup target is <=300ms.
- KILL is sent after TERM grace unless no-such-process already proves the group is gone.
- No-such-process is handled as an acceptable race, not a hard failure.
- No timeout/truncation cleanup path uses unbounded `child.wait()`.

### Guardrails
- Do not introduce async runtime code.
- Do not use `unsafe` for signal handling.
- Do not add broad dependencies for one signal call unless the standard `/bin/kill` approach is proven insufficient.
- Do not weaken timeout/truncation safety; descendants must be killed, not merely ignored.

### Verification
Implementation phase should run:
```bash
cargo test tools::tests::bash_timeout_terminates_process_tree -- --nocapture
cargo test tools::tests::ffgrep_rg_with_fake_binary_bounds_high_output_as_successful_truncation -- --nocapture
cargo test tools::tests::ffgrep_rg_with_fake_binary_times_out -- --nocapture
```

## Task 2 — Update bash cleanup and reader joining
### What
In `src/tools/bash.rs`, replace timeout/truncation cleanup blocks with the bounded helper. Use the helper's observed direct-child status if available; otherwise preserve existing timeout/truncation response semantics without blocking.

Ensure stdout/stderr reader joins cannot block on surviving descendants after cleanup. If reader threads/channels are joined or drained, they must be bounded/non-blocking relative to the <=300ms cleanup target.

### References
- `src/tools/bash.rs`: loop watching stdout/stderr truncation and timeout
- `src/tools/process.rs`: bounded cleanup helper and pipe-reading behavior
- `src/tools/mod.rs`: `bash_timeout_terminates_process_tree`

### Acceptance Criteria
- Timeout still sets `timed_out = true` and returns `exit_code: null`.
- Truncation still marks tool failure for bash and preserves truncation metadata.
- Reader joins/drains do not wait indefinitely for pipe EOF from surviving descendants.
- The late-marker test cannot observe descendant writes after timeout.

### Guardrails
- Do not change bash cwd preflight behavior.
- Do not change stdout/stderr byte limits.
- Do not change command validation or metadata schema except if unavoidable for error reporting.

### Verification
Implementation phase should run:
```bash
cargo test tools::tests::bash_timeout_terminates_process_tree -- --nocapture
```

## Task 3 — Update rg-backed grep cleanup and reader joining
### What
In `src/tools/grep.rs`, replace rg truncation and timeout cleanup branches with the bounded helper. Preserve existing semantics:
- local stdout truncation with returned lines is successful truncation
- true timeout remains unsuccessful
- content is still capped to requested `limit`

Ensure reader joins/drains cannot block on surviving rg descendants after cleanup.

### References
- `src/tools/grep.rs`: `ffgrep_rg_with_bin`
- `src/tools/process.rs`: bounded cleanup helper and pipe-reading behavior
- `src/tools/mod.rs`: fake-rg truncation and timeout tests

### Acceptance Criteria
- Fake high-output rg test completes in <1s.
- Fake high-output rg result remains `success == true`, `truncated == true`, `timed_out == false`, and returns exactly 5 lines.
- Fake sleeping rg timeout test remains unsuccessful with `timed_out == true`.
- Reader joins/drains do not wait indefinitely for pipe EOF from surviving descendants.

### Guardrails
- Do not alter Rust fallback grep behavior.
- Do not increase rg timeout.
- Do not remove output bounding.

### Verification
Implementation phase should run:
```bash
cargo test tools::tests::ffgrep_rg_with_fake_binary_bounds_high_output_as_successful_truncation -- --nocapture
cargo test tools::tests::ffgrep_rg_with_fake_binary_times_out -- --nocapture
```

## Task 4 — Tighten regression coverage if existing tests do not prove the blocker
### What
If existing tests do not fail before the fix or do not assert descendant cleanup strongly enough, add a small Unix-only regression test in `src/tools/mod.rs` or `src/tools/process.rs` proving a process-group descendant cannot write after bounded cleanup, even when the direct child exits first.

### References
- `src/tools/mod.rs`: existing Unix shell/process tests
- `src/tools/process.rs`: helper under test

### Acceptance Criteria
- Test is Unix-gated with `#[cfg(unix)]`.
- Test uses temporary files/relative paths only.
- Test models direct-child exit before descendant exit.
- Test uses short bounded sleeps and does not add multi-second CI delay.

### Guardrails
- Do not require tools unavailable on Ubuntu CI beyond `/bin/sh`, `/bin/bash`, and `/bin/kill`.
- Do not make tests depend on precise scheduler timing beyond the documented bounded cleanup windows.

### Verification
Implementation phase should run targeted tests first, then broader checks:
```bash
cargo test tools::tests::bash_timeout_terminates_process_tree -- --nocapture
cargo test tools::tests::ffgrep_rg_with_fake_binary_bounds_high_output_as_successful_truncation -- --nocapture
cargo test tools::tests::ffgrep_rg_with_fake_binary_times_out -- --nocapture
cargo test
```

## Final Implementation Verification
After targeted tests pass, run:
```bash
cargo test
cargo fmt --check
cargo clippy -- -D warnings
```

## Risks / Unknowns
- **Unknown:** Exact stderr text/exit code from `/bin/kill` for no-such-process on Ubuntu CI; implementation should classify that case deliberately.
- **Inferred:** Process-group polling via `/bin/kill -0 -- -<pgid>` may be needed to distinguish group disappearance from direct-child exit.
- **Inferred:** Reader joins are a secondary hang vector if descendants inherit pipe fds; joins must be bounded or occur only after group cleanup.
- **Inferred:** If `/bin/kill` remains flaky, next step is evaluating a small direct-syscall crate (`nix` or equivalent), but not as the first move.
