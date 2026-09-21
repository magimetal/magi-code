# Implementation Plan: `src/hooks/mod.rs` Rust Audit Fixes

## Objective
Fix 9 confirmed Rust code-quality findings in `src/hooks/mod.rs` with sequenced, incremental changes. Each step must leave crate compiling and tests passing.

## Scope
- Primary: `src/hooks/mod.rs`
- New internal modules allowed under `src/hooks/`: `runtime.rs`, `command.rs`, `payload.rs`, `affected_paths.rs`, `provider_context.rs`, `tests.rs`
- Context only: `src/config/hooks.rs`, `src/output.rs`, `src/tools/process.rs`, `src/lib.rs`, `Cargo.toml`

## Global Guardrails
- No new dependencies.
- No async runtime. Keep blocking/threaded model.
- No public API changes; `src/lib.rs` remains `mod hooks;`.
- Preserve hook JSON envelope shape unless finding explicitly requires changed field values.
- Preserve redaction behavior and no secret leakage in diagnostics/tests.
- Keep durable payload writes through `crate::persistence::atomic_write_with_permissions`.
- Add focused regression tests with each behavior fix.
- After each step, run:
  ```bash
  cargo fmt --check && cargo check && cargo test --quiet && cargo clippy -- -D warnings
  ```
  Note: repo custom guidance prefers `cargo test --quiet` for full suite to avoid harness output limits.

## Current Evidence
- Observed: `HookRuntime::run_phase` spans `src/hooks/mod.rs:657-925` and contains duplicated failure-policy handling.
- Observed: `HookRuntime::apply_policy` at `src/hooks/mod.rs:951-989` always returns `context_items: Vec::new()`.
- Observed: `HookRuntime::run_command` at `src/hooks/mod.rs:1024-1174` spawns stdin writer and discards `JoinHandle`.
- Observed: `HookPayloadArtifacts::drop` at `src/hooks/mod.rs:1375-1381` ignores cleanup errors.
- Observed: oversized payload path at `src/hooks/mod.rs:1418-1558` serializes inline envelope, then body, then ref envelope.
- Observed: `payload_ref_root` at `src/hooks/mod.rs:1681-1686` joins raw `session_id` as path segment.
- Observed: `affected_paths_for_call` at `src/hooks/mod.rs:1701-1718` reads only `request.path`; `read` source is `request.path` at `src/hooks/mod.rs:1737-1744`.
- Observed: inline tests start at `src/hooks/mod.rs:1954` and dominate module.

## Ordered Tasks

### Step 1 — Fix multi-path `read` affected paths (Finding 1)
What:
- Update `affected_paths_for_call` in `src/hooks/mod.rs:1701-1718` to collect raw path strings by tool:
  - For `call.name == "read"`, prefer `arguments["paths"]` array of strings.
  - Keep `arguments["path"]` fallback for legacy/single-path payloads.
  - Normalize each raw path with existing `normalize_affected_path`.
  - Cap final output with `MAX_AFFECTED_PATHS`.
- Change `affected_path_source("read", ...)` source string from `"request.path"` to `"request.paths"` only for multi-path entries if implementation can preserve per-entry source; otherwise use `"request.paths"` for read and update tests accordingly. Keep other tools as `"request.path"`.

Where:
- `src/hooks/mod.rs`: `affected_paths_for_call`, `affected_path_source`, test helper `affected_path_values`, affected-path tests.

Why:
- Hook audit payloads currently omit read targets for real `read` calls using `paths: [...]`, reducing policy/audit visibility.

Acceptance criteria:
- New test creates two existing files and calls `affected_paths_for_call`/`build_payload` with `call("read", json!({"paths":["a.txt","b.txt"]}))`; output contains both paths in order.
- Existing single-path read behavior still passes via `json!({"path":"file.txt"})`.
- Cap behavior covered with > `MAX_AFFECTED_PATHS` entries.
- Non-string entries ignored, not panicked.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet hooks::tests::affected_paths && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Output-format risk: `affected_paths[].source` may change for `read`; keep explicit and tested.

### Step 2 — Preserve successful context injections through Continue policies (Finding 2)
What:
- Change `HookRuntime::apply_policy` signature to accept `context_items: Vec<ProviderConversationItem>`.
- On `HookFailurePolicy::Ignore` and `Warn`, return accumulated `context_items` unchanged.
- On `Block` and `Fail`, return `context_items: Vec::new()`.
- Update all `apply_policy(...)` call sites in `run_phase` to pass current `context_items`.
- Leave inline Warn/Ignore branches that `continue` unchanged, since they already preserve context.

Where:
- `src/hooks/mod.rs`: `run_phase` cancellation/payload-build/preflight/run failure branches, `apply_policy`.

Why:
- Successful provider-visible context from earlier after-hooks can be dropped when later failure returns through `apply_policy` with Continue outcome.

Acceptance criteria:
- New Unix test configures two `after_tool` hooks:
  1. First hook emits valid `context_items` and succeeds.
  2. Second hook returns failure with `failure_policy: Warn` through an `apply_policy` path, preferably preflight rejection or runner error.
- Outcome is `HookAction::Continue`.
- Outcome has one diagnostic for second hook.
- Outcome retains first context item.
- Existing Fail/Block tests still prove context is empty on terminal action.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet provider_context_injection && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Security/output risk: do not preserve context on `Block`/`Fail`; tests must assert clearing remains.

### Step 3 — Validate payload-ref `session_id` path segment (Finding 3)
What:
- Add private helper near `payload_ref_root`:
  - `fn valid_payload_ref_session_id(session_id: &str) -> bool`
  - Accept UUIDs through `uuid::Uuid::parse_str(session_id).is_ok()` or conservative hex/`-` shape already used by session IDs.
  - Reject `/`, `\\`, `.`, `..`, empty, whitespace, and any path separator/control chars.
- Update `payload_ref_root` to return `None` or fallback to `no-session` when metadata `session_id` is invalid; prefer `None` only if caller should use temp fallback.
- Keep `canonical_dir.starts_with(canonical_root)` in `write_payload_ref` as defense-in-depth.

Where:
- `src/hooks/mod.rs`: `payload_ref_root`, new helper, tests around explicit hook context metadata.

Why:
- Raw `session_id` currently becomes a filesystem segment. Upstream UUID validation exists, but local invariant should prevent traversal if upstream changes.

Acceptance criteria:
- Unit test with `session_id = "../escape"` and session path under temp verifies `payload_ref_root(Some(&context))` does not produce a path containing `..` or escaping segment; expected behavior documented in assertion.
- Unit test with valid UUID returns `session_dir/hook-payloads/<uuid>`.
- Existing oversized payload ref test still passes.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet payload_ref && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Behavior risk: invalid IDs should not fail normal hooks; fallback path avoids breaking sessions with absent ID.

### Step 4 — Surface payload-ref cleanup warnings (Finding 4)
What:
- Add cleanup warning collection for payload refs without changing successful hook behavior.
- Minimal implementation path:
  - Add helper `cleanup_payload_ref_path(path: &Path) -> Option<String>` that attempts `remove_file` and parent `remove_dir`, returning redacted warning text on error.
  - Use helper in `HookPayloadArtifacts::drop` and in explicit cleanup path after ref-envelope-too-large branch.
  - Store warnings in a lightweight shared sink (`Arc<std::sync::Mutex<Vec<String>>>`) inside `HookPayloadArtifacts`, passed back to `build_payload` owner, or simpler: include warnings in `HookPayloadArtifacts` and drain before drop when explicit cleanup is needed.
  - Surface warning as `HookDiagnostic` with `HookFailureCategory::Runner` and `HookFailurePolicy::Warn` only when hook otherwise continues. Do not convert successful hook into Block/Fail.
- If direct lifecycle surfacing is too invasive, record cleanup warning in diagnostics from `run_phase` after `run_command` and before returning outcome.

Where:
- `src/hooks/mod.rs`: `HookPayloadArtifacts`, `build_payload`, explicit cleanup at `src/hooks/mod.rs:1457-1460`, `run_phase` post-command handling.

Why:
- Payload refs may contain full unredacted tool request/result data. Silent cleanup failure hides residual sensitive files.

Acceptance criteria:
- New test forces cleanup failure and asserts a diagnostic message contains `hook payload ref cleanup incomplete` or equivalent sanitized warning.
- Existing `oversized_full_payload_uses_payload_ref_and_spawns_hook` still passes and verifies ref path no longer exists in normal cleanup.
- Warning text redacts paths/text through existing `redact_sensitive_text` before user/session exposure.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet payload_ref && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Cross-platform filesystem permissions differ. Gate non-removable cleanup test with `#[cfg(unix)]` if it relies on directory modes.
- Avoid making best-effort cleanup warning fail hook execution.

### Step 5 — Bound stdin writer thread cleanup (Finding 5)
What:
- Retain the stdin writer `JoinHandle` in `HookRuntime::run_command` instead of discarding it.
- After channel completion/timeout logic, attempt to join completed writer without blocking indefinitely.
- Because Rust `JoinHandle::join` has no timeout, use existing `stdin_rx` as bounded completion signal; only call `join()` after receiver indicates completion/disconnect or after `stdin_done`/`stdin_error` is known.
- If `recv_thread_completion_with_timeout` times out, leave documented detached fallback with warning `hook stdin writer still blocked after cleanup`; do not call blocking `join()` in that case.
- Capture panic as `stdin_error = Some("hook stdin writer panicked")` if join returns `Err`.

Where:
- `src/hooks/mod.rs`: `run_command` around stdin writer spawn and cleanup.
- Optional shared helper in `src/tools/process.rs` only if existing helper shape fits; no dependency/new abstraction.

Why:
- Discarding `JoinHandle` makes panics invisible and can leave blocked writer threads harder to reason about.

Acceptance criteria:
- Existing `large_full_payload_to_non_reading_hook_times_out_instead_of_blocking_stdin` still passes under 3 seconds.
- New regression test uses non-reading child plus large stdin and asserts outcome is `Timeout` or `Stdin`, no hang, sanitized output.
- If a deterministic panic path is practical via helper extraction, add unit test for panic-to-stdin-error; otherwise document untested panic path in code comment.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet large_full_payload_to_non_reading_hook_times_out_instead_of_blocking_stdin && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Never call `JoinHandle::join()` unless completion is observed; otherwise this fix can reintroduce hook hangs.

### Step 6 — Avoid double serialization for oversized full payloads (Finding 6)
What:
- Rework `HookRuntime::build_payload` to fast-path `HookPayloadMode::Full` likely-oversized payloads:
  - Build `request` and `result_payload` once.
  - Build `body = payload_body(&request, result_payload.as_ref())` once.
  - Serialize `body_text` once before constructing full inline envelope when payload mode is Full and body size is plausibly over `HOOK_MAX_STDIN_BYTES`.
  - If `body_text.len()` plus known envelope overhead cannot fit, write payload ref directly and build small reference envelope.
  - Preserve existing behavior for redacted mode and small payloads.
- Keep digest from the same `body_text` bytes written to disk.
- Add a `#[cfg(test)]` instrumentation-only helper if needed to prove large full payload path avoids second body serialization, but prefer structural test plus code review if instrumentation would pollute production code.

Where:
- `src/hooks/mod.rs`: `build_payload`, `payload_body`, payload-ref branch tests.

Why:
- Current oversized full mode clones/serializes large JSON repeatedly before moving it to payload ref.

Acceptance criteria:
- Existing `oversized_full_payload_uses_payload_ref_and_spawns_hook` still passes.
- New test verifies payload-ref envelope shape unchanged:
  - `payload.status == "referenced"`
  - `payload_ref.bytes` equals body file byte length before cleanup when inspected in hook.
  - `payload_ref.digest_sha256` matches payload body bytes.
  - `request.status == "moved_to_payload_ref"`.
- Code path visibly serializes large full `body` once before write; no second `serde_json::to_string(&body)` for same body.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet oversized_full_payload_uses_payload_ref_and_spawns_hook && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Payload envelope is hook-facing output. Preserve keys and status strings exactly.

### Step 7 — Deduplicate `run_phase` failure/policy handling before split (Finding 8)
What:
- Extract one private helper inside `impl HookRuntime` for repeated failure handling, without changing data shapes:
  - Inputs should include phase, call, hook, hook index, started lifecycle record, activity, category/detail or `HookRun`, elapsed, current vectors.
  - Helper records lifecycle failure, emits activity failure, records context-injection `HookFailed` when phase/hook enable injection, applies failure policy.
  - Return either `ControlFlow<HookOutcome>` or small private enum to indicate `Continue` vs return outcome.
- Replace duplicated policy matches in preflight, `Ok(run)` failure, and `Err(error)` branches.
- Keep cancellation and payload-build branches compatible; include them only if helper remains simple.

Where:
- `src/hooks/mod.rs`: `run_phase`, `apply_policy`, new helper near `diagnostic`.

Why:
- Reduces branch drift before file split; later organization step becomes lower risk.

Acceptance criteria:
- Existing lifecycle, activity, provider-context, policy tests pass unchanged.
- New helper has one clear call pattern; no new public types.
- JSON/session payload field names and statuses unchanged.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet hook_runtime && cargo test --quiet provider_context_injection && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Refactor-only step: no behavior changes intended. If tests fail due to output ordering, fix helper to preserve current ordering.

### Step 8 — Split hooks module by existing seams (Finding 7) and relocate tests (Finding 9)
What:
- Convert `src/hooks/mod.rs` into thin module/re-export glue. Keep module private to crate.
- Create files with existing responsibility seams, no new abstraction layer:
  - `src/hooks/runtime.rs`: `HookRuntime`, `HookOutcome`, `HookAction`, `HookDiagnostic`, policy/lifecycle/activity orchestration, `synthetic_text_call` if runtime-facing.
  - `src/hooks/command.rs`: `HookRun`, `HookRuntime::run_command` or private free helper for subprocess execution.
  - `src/hooks/provider_context.rs`: `HookContextInjectionStatus`, `HookContextInjectionRecord`, parser/result structs, injection record helpers.
  - `src/hooks/payload.rs`: payload envelope structs/helpers, payload refs, redaction payload helpers, `build_payload` implementation.
  - `src/hooks/affected_paths.rs`: `AffectedPath`, path policy/source/resolution, normalization helpers.
  - `src/hooks/tests.rs`: tests that span seams; alternatively place seam-local tests inside each file. Keep tests under `src/hooks/`, not `tests/`, because they inspect crate-private internals.
- In `mod.rs`, declare modules and `pub(crate) use` only symbols needed by other crate modules:
  - likely `HookRuntime`, `HookOutcome`, `HookAction`, `HookDiagnostic`, `HookFailureCategory`, `HookLifecycleRecord`, `HookContextInjectionRecord`, `HookPhase`, `synthetic_text_call` only if externally used.
- Use `pub(super)` for cross-hook module internals instead of `pub(crate)` where possible.

Where:
- `src/hooks/mod.rs`
- New: `src/hooks/runtime.rs`, `src/hooks/command.rs`, `src/hooks/provider_context.rs`, `src/hooks/payload.rs`, `src/hooks/affected_paths.rs`, `src/hooks/tests.rs`
- Check references from `src/output.rs` to `crate::hooks::HookPhase` and `HookDiagnostic`.

Why:
- Current `mod.rs` mixes runtime orchestration, subprocess execution, provider-context parsing, payload-ref filesystem writes, affected-path normalization, redaction, and 43 inline tests. Split improves reviewability without changing architecture.

Acceptance criteria:
- All 43 existing hook tests still run after relocation.
- `cargo check` confirms no public API exposure changes beyond crate-private module layout.
- `src/hooks/mod.rs` contains only module declarations, re-exports, and truly shared constants/types if needed.
- No behavior changes in this step; git diff should show moves plus import visibility fixes.
- No dead imports/exports remain.

Verification:
```bash
cargo fmt --check && cargo check && cargo test --quiet hooks:: && cargo test --quiet && cargo clippy -- -D warnings
```

Risk notes:
- Move in small chunks if needed: provider context first, affected paths second, payload third, command fourth, runtime last.
- Use compiler errors as move checklist; do not widen visibility to `pub` unless crate callers require it.

## Final Verification
Run full command chain after Step 8:
```bash
cargo fmt --check && cargo check && cargo test --quiet && cargo clippy -- -D warnings
```

## Implementation Readiness
Ready for one sequential `TARS-Code-Writing-Execution` agent. Recommended order is fixed: Findings 1, 2, 3, 4, 5, 6, 8, then 7+9.

## Documentation Decision
- PRD: skipped; internal code-quality fixes, no new user-facing feature.
- ADR: skipped; no architecture decision beyond internal module split inside existing private `hooks` module.
- RFC: skipped; findings are confirmed with direct repair paths, no unresolved design choice.
