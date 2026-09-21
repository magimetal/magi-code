# Shell Module Audit Findings Remediation Plan

## Objective
Fix verified `src/shell/` audit findings without widening cwd/root access, changing public shell signatures, adding dependencies, or introducing async.

## Documentation Decision
- PRD: skipped. Bugfix/refactor/security hardening; no new product surface.
- ADR: skipped. Stays inside established blocking shell/runtime architecture.
- RFC: skipped. Single obvious remediation path for correctness/security findings; low-risk refactors only.

## Observed Dependency Checks
- `src/login.rs`: `login_openai_codex_with_controls` and `capture_loopback_or_manual_code` read cancellation with `Ordering::SeqCst`. Flag only signals cancellation; no data protected by atomic ordering observed.
- `src/compaction.rs`: `CompactSessionJob` owns `EffectiveConfig`, `Settings`, `Session`, `PathBuf`, cancellation, and custom instructions. `compact_session(job)` consumes owned job and then borrows fields internally. Caller clones in `src/shell/mod.rs` because shell state must retain active config/session after `/compact`.
- `CHANGELOG.md`: existing changelog file present; update `[Unreleased]`.

## Finding Disposition
| Finding | Disposition | Reason |
| --- | --- | --- |
| F-1 | Fix | Add newline/carriage-return command separators to cwd-scope preflight tokenization. |
| F-2 | Fix | Scan embedded path fragments in option/assignment tokens. |
| F-3 | Fix | Ensure input read error cancels and joins OAuth worker. |
| F-4 | Fix | Ensure worker panic/result-channel failure joins before return. |
| NEW-1 | Fix | Ensure worker-returned `Err(String)` joins before return. |
| NEW-2 | Fix | Ensure progress receive failure joins before return. |
| F-5 | Fix | Downgrade this standalone cancellation flag to `Ordering::Relaxed` at store/load sites. |
| F-6 | Fix | Remove tokenization `Vec<String>` allocation. |
| F-7 | Skip | `CompactSessionJob` owns `Session`/`EffectiveConfig`; shell state must retain originals, so clone removal is non-surgical API churn. |
| F-8 | Fix | Perform small required extraction of auth/compact helpers; no behavior or public API changes. |

Net result: 9 findings fixed, 1 finding intentionally skipped with dependency-backed rationale.

## Task Sequence

### Task 1 — Harden shell token splitting for newline separators (F-1)
- What: Add `\n` and `\r` to shell separator handling.
- Where: `src/shell/runtime.rs`, `shell_like_tokens`.
- Why: Bash treats newline as command separator; current preflight can miss unsafe `cd` after newline.
- Acceptance criteria:
  - `preflight_bash_cwd_scope("echo ok\ncd subdir", true, true)` rejects with unsafe cd target.
  - Existing cwd-scope rejection messages preserved.
- Guardrails:
  - Do not weaken shell expansion checks.
  - Do not allow `cd` targets that would change runtime cwd outside managed shell behavior.
- Verification: `cargo test --quiet shell::runtime::tests::bash_cwd_scope_preflight_rejects_newline_cd_separator`.
- Risk: Low. More conservative splitting may reject commands previously accepted only because scanner missed command boundary.

### Task 2 — Scan option/assignment embedded path candidates (F-2)
- What: Replace single `cwd_scope_path_candidate(&str) -> &str` assumption with path-fragment scanning for raw word plus fragments after `=` and compact option prefixes as needed for `-C../repo`.
- Where: `src/shell/runtime.rs`, `has_parent_directory_component`, `is_absolute_or_drive_qualified_path`, helper tests.
- Why: Forms like `--config=/tmp/x`, `OUT=../x`, and `-C../repo` currently hide path escapes inside one shell token.
- Acceptance criteria:
  - `preflight_bash_cwd_scope("tool --config=/tmp/x", false, true)` rejects absolute path.
  - `preflight_bash_cwd_scope("OUT=../x echo ok", true, true)` rejects parent traversal.
  - `preflight_bash_cwd_scope("git -C../repo status", true, true)` rejects parent traversal.
  - Windows drive prefixes like `C:\\path` remain detected as drive-qualified paths, not split incorrectly on `:`.
- Guardrails:
  - Do not parse full shell grammar.
  - Keep detection conservative and local to cwd-scope preflight.
  - Do not add dependency.
- Verification: `cargo test --quiet shell::runtime::tests::bash_cwd_scope_preflight_rejects_embedded_option_and_assignment_paths`.
- Risk: Medium. Naive `=` splitting can false-positive on non-path values; acceptable for security preflight, but avoid broad token interpretation beyond requested cases.

### Task 3 — Remove `shell_like_tokens` allocation (F-6)
- What: Change `shell_like_tokens` to return an iterator or inline split/trim/filter chain in `preflight_bash_cwd_scope`.
- Where: `src/shell/runtime.rs`, `shell_like_tokens` and caller.
- Why: Current helper allocates `Vec<String>` every preflight.
- Acceptance criteria:
  - No `Vec<String>` allocation in shell tokenization path.
  - Existing and new runtime tests pass.
- Guardrails:
  - Keep helper readable; no custom lexer.
  - Preserve token trim semantics except added newline/carriage-return separators.
- Verification: `cargo test --quiet shell::runtime::tests`.
- Risk: Low. Lifetime/iterator signature change isolated to private helper.

### Task 4 — Guarantee OAuth worker cleanup on all interactive login exits (F-3, F-4, NEW-1, NEW-2)
- What: Restructure `handle_login_builtin_interactive` so cancellation signal, `manual_tx` drop, `result_rx.recv()`, and `handle.join()` happen before returning for input read errors, progress channel errors, result channel errors, worker panic, and worker-returned errors.
- Where: `src/shell/mod.rs`, `handle_login_builtin_interactive`; add focused tests in existing `#[cfg(test)]` module.
- Why: Current `?` paths can leave login worker detached or return before join.
- Acceptance criteria:
  - Input read error path sets cancel and joins worker.
  - `progress_rx.recv()` failure path joins worker and reports existing/better error.
  - `result_rx.recv()` failure path joins worker and reports missing-result or panic error deterministically.
  - Worker `Err(String)` path joins before returning error.
- Guardrails:
  - Preserve `/login openai-codex` user messages and manual paste behavior.
  - Do not block indefinitely in tests; use controllable fake login worker seam if needed, kept test-only or private.
  - Do not alter `ShellState`, `handle_builtin`, or `LineReader` public signatures.
- Verification: `cargo test --quiet shell::tests::interactive_login_worker_joins_on_input_error shell::tests::interactive_login_worker_joins_on_progress_failure shell::tests::interactive_login_worker_joins_before_worker_error shell::tests::interactive_login_worker_joins_on_panic`.
- Risk: Medium. Joining order can deadlock if manual sender remains open; drop `manual_tx` before waiting for result/join.

### Task 5 — Relax cancellation atomic ordering (F-5)
- What: Because load side uses `SeqCst` but cancellation flag does not synchronize data, change shell store and login loads to `Ordering::Relaxed`.
- Where: `src/shell/mod.rs` `cancel.store`, `src/login.rs` cancellation `load` sites in `login_openai_codex_with_controls` and `capture_loopback_or_manual_code`.
- Why: `SeqCst` is stronger than needed for a standalone cancellation flag.
- Acceptance criteria:
  - All cancellation load/store sites for this OAuth path use `Ordering::Relaxed`.
  - Login cancellation tests still pass.
- Guardrails:
  - Do not weaken correctness if future code depends on cancellation ordering; keep change scoped to this cancellation flag.
  - Do not touch unrelated atomics.
- Verification: `cargo test --quiet login::tests shell::tests`.
- Risk: Low. Pure flag polling does not require inter-thread data visibility; risk limited to future maintainers assuming stronger semantics.

### Task 6 — Preserve `/compact` clones; document skip for F-7
- What: Leave `state.current_session.clone()` and `state.config.clone()` in place. Add no code unless implementation reviewer insists on a short inline comment.
- Where: `src/shell/mod.rs` `handle_compact_builtin`; dependency checked in `src/compaction.rs`.
- Why: `CompactSessionJob` consumes owned `Session` and `EffectiveConfig`; shell state must retain originals after compaction.
- Acceptance criteria:
  - No attempted borrow-based compaction rewrite.
  - Plan/PR notes state F-7 intentionally skipped as structurally required.
- Guardrails:
  - Do not change `compact_session` API for this audit batch.
- Verification: `cargo test --quiet shell::tests::compact_builtin`.
- Risk: Low. Avoids larger API churn for low-value clone removal.

### Task 7 — Minimal shell module organization cleanup (F-8)
- What: Extract interactive auth helpers into `src/shell/auth.rs` and compact handler into `src/shell/compact.rs`, re-exporting only inside `shell` module.
- Where: `src/shell/mod.rs`, new `src/shell/auth.rs`, new `src/shell/compact.rs`.
- Why: `mod.rs` currently mixes REPL, auth prompts, builtins, and compaction; separating low-level helpers improves maintainability.
- Acceptance criteria:
  - `mod.rs` keeps public `ShellState` and `handle_builtin` signatures unchanged.
  - Extraction is limited to moving existing helper code plus imports.
- Guardrails:
  - Do not move TUI/CLI shared contracts.
  - Do not extract unrelated REPL loop code.
- Verification: `cargo test --quiet shell::tests`.
- Risk: Medium. File moves can create churn; mitigate by moving only auth/compact helper bodies and keeping visibility crate-private/private.

### Task 8 — Update changelog
- What: Add `[Unreleased]` `Fixed` bullets for shell cwd preflight hardening, interactive login worker joining, and cancellation ordering cleanup/refactor as applicable.
- Where: `CHANGELOG.md`.
- Why: Repo tracks user-visible fixes in changelog.
- Acceptance criteria:
  - `[Unreleased]` contains concise `Fixed` entry/entries.
  - No version/date changes.
- Guardrails:
  - Do not mention secrets, OAuth codes, tokens, or account ids.
- Verification: `grep -n "Shell\|login\|cwd" CHANGELOG.md`.
- Risk: Low.

### Task 9 — Full verification pass
- What: Run formatter, typecheck, tests, clippy.
- Where: repo root.
- Why: Prove changes preserve project contracts.
- Acceptance criteria:
  - `cargo fmt --check` passes.
  - `cargo check` passes.
  - `cargo test --quiet` passes.
  - `cargo clippy -- -D warnings` passes.
- Guardrails:
  - Use `cargo test --quiet` per repo guidance to avoid bounded-output broken pipe.
- Verification commands:
  ```bash
  cargo fmt --check
  cargo check
  cargo test --quiet
  cargo clippy -- -D warnings
  ```
- Risk: Medium. Full suite may expose unrelated failures; record separately with evidence if encountered.

## Overall Risk Assessment
- Highest risk: Task 4 join/cancel restructuring. Deadlock possible if sender lifetimes are wrong. Mitigate with tests for all non-Ok paths and explicit `drop(manual_tx)` before waits.
- Security risk: Task 2 conservative path scanning may reject more shell commands. Acceptable because preflight is a security boundary and constraints forbid widening cwd/root access.
- Scope risk: Task 7 extraction may exceed expected size. If it requires public signature changes or broad visibility churn, stop and report blocker; do not silently skip F-8.
- External dependency risk: F-5 touches `src/login.rs`; verify login tests. F-7 deliberately skipped because `CompactSessionJob` ownership makes clone removal non-surgical.
