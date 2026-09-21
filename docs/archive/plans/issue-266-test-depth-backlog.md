# Issue 266 Test-Depth Backlog Implementation Plan

## Scope

Implement incremental low-priority backlog for GitHub issue #266. Keep changes surgical. Fuzz targets remain out of scope unless implementation proves near-zero maintenance cost; default is no fuzz target in this slice.

## Documentation decisions

- PRD: skipped. This is test-depth/hardening backlog, not new product behavior.
- ADR: skipped. No new subsystem, persistence model, dependency architecture, or runtime architecture change. `proptest` is dev-only test dependency.
- RFC: skipped. Each item has bounded acceptance path; unresolved highlight semantic rework is handled as documented limitation unless a trivial same-slice fix appears.

## Key assumptions

- Observed: `docs/plans/` exists and is historical sequencing; this plan is handoff artifact only, not shipped truth.
- Observed: `validate_session_id` rejects empty, `..`, separators, absolute paths, and non `[A-Za-z0-9_-]` chars in `src/sessions/read.rs`.
- Observed: `SessionManager::path_for_valid_id` revalidates ids before joining root with `{id}.jsonl` in `src/sessions/manager.rs`.
- Observed: `recent_events_context` currently drops `read_recent_events_tolerant(...).diagnostics` in `src/context/mod.rs`.
- Observed: `read_recent_events_tolerant` streams whole file but bounds retained valid event bytes and malformed bytes; it does not seek from tail.
- Observed: `src/rendering/highlight.rs` tests pin theme-color-derived roles that are semantically wrong.

## Cross-cutting guardrails

- Do not change runtime from blocking/synchronous.
- Do not add a Cargo binary target.
- Do not widen cwd/root access, shell execution, session path access, or safety surfaces.
- Keep tests near changed modules. Use `tests/foundation.rs` only if public crate behavior requires it.
- Remove unused imports/helpers after edits.
- Red/green each non-trivial item with focused tests when feasible.

## Dependency-ordered tasks

### 1. Add property tests for session id/path normalization

**What**
- Add `proptest = "1"` under `[dev-dependencies]` in `Cargo.toml`.
- Add focused property tests near current session id/path tests.
- Assert accepted ids only contain `[A-Za-z0-9_-]`, are non-empty, and produce `root/{id}.jsonl` paths that remain under the session root after normalization.
- Assert rejected ids do not become accepted by `SessionManager::open` and cannot produce a manager path without validation.

**Where**
- `Cargo.toml` `[dev-dependencies]`.
- `src/sessions/read.rs` test module for `validate_session_id` properties.
- `src/sessions/manager.rs` test module for `path_for_valid_id`/`open` root containment properties.

**Why**
- Issue acceptance says property tests for session id/path normalization first. This protects session JSONL path boundary from traversal regressions.

**Acceptance criteria**
- Property tests cover arbitrary input strings, not just hand-picked cases.
- Every id accepted by `validate_session_id` round-trips unchanged and uses only allowed ASCII chars.
- Every manager path for an accepted id starts with the configured root and ends with `{id}.jsonl`.
- Unsafe sample and generated rejected ids remain rejected by `open`/`path_for_valid_id`.

**Guardrails**
- Do not weaken validation to make tests pass.
- Do not canonicalize paths by requiring files/directories to exist; use path component checks or lexical normalization that does not touch filesystem.
- Do not expose `path_for_valid_id` publicly.

**Verification**
- `cargo test validate_session_id --quiet`
- `cargo test session_open_rejects_unsafe_ids_before_joining_paths --quiet`
- `cargo test --quiet`

### 2. Introduce typed env-lock guard

**What**
- Replace bare `MutexGuard` return with an `EnvGuard` RAII wrapper in `src/test_support/env.rs`.
- Move mutation methods onto `EnvGuard`: `set_var`, `remove_var`, and a helper for restoring captured values if needed.
- Keep `SavedEnvVar` working by tying capture/restore to the guard: preferred API `EnvGuard::save(name)` returns `SavedEnvVar<'_>` that restores via the same guard on drop, or `EnvGuard::capture`/`restore` equivalent.
- Update all test callers that currently use `env_lock()`, `set_env_var`, and `remove_env_var` to mutate through the guard.
- Add/keep compile-time enforcement by removing public free mutation fns or making them private methods only reachable through `EnvGuard`.

**Where**
- `src/test_support/env.rs`.
- Current callers found in `src/cli/mcp.rs`, `src/config/auth.rs`, `src/config/mod.rs`, and any additional `src/**` hits from a fresh grep.

**Why**
- Current comment says callers hold the global env lock, but type system does not enforce it. Rust 2024 makes process env mutation safety explicit; test helper should encode the safety invariant.

**Acceptance criteria**
- No test code calls `std::env::set_var` or `std::env::remove_var` outside `src/test_support/env.rs`.
- No test code calls free `set_env_var`/`remove_env_var`; env mutation requires `&EnvGuard` or guard methods.
- `SavedEnvVar` restores on drop while lock is still held by construction.
- Existing env-isolation tests still pass.

**Guardrails**
- Do not hold more than the existing global env mutex; preserve serial env mutation behavior.
- Avoid broad test rewrites; update call sites mechanically.
- Do not introduce async, background threads, or new dependencies.

**Verification**
- `cargo test env --quiet` where matching tests exist.
- `cargo test config --quiet`
- `grep -R "std::env::set_var\|std::env::remove_var\|set_env_var(\|remove_env_var(" src tests` should show only allowed helper internals or no hits for removed free fns.
- `cargo test --quiet`

### 3. Add bounded tail read for recent session context and surface diagnostics

**What**
- Add a context-specific bounded tail read path instead of using the current whole-file scan in `recent_events_context`.
- Preferred shape: add `Session::read_recent_events_tolerant_tail(max_events, max_retained_bytes, max_read_bytes) -> anyhow::Result<TolerantSessionEvents>` in `src/sessions/read.rs`, implemented with `File::metadata`, `Seek`, and `Read` to inspect at most the final `max_read_bytes` of the JSONL file.
- For files larger than the tail window, seek to `len - max_read_bytes`, discard the first partial line, and add a diagnostic that older session lines were omitted by the bounded tail window. Then parse complete tail lines with the existing tolerant diagnostic cap and retained event byte/count limits.
- Keep existing `read_recent_events_tolerant(max_events, max_bytes)` behavior for callers that intentionally scan whole sessions unless a fresh search proves it is only used by recent-context tests.
- Change `recent_events_context` to use the bounded tail helper with the existing `10_000` event and `2 * 1024 * 1024` byte budget.
- Surface diagnostics from the bounded tail helper. Preferred low-blast shape: introduce `RecentEventsContext { text: String, diagnostics: Vec<SessionReadDiagnostic> }` plus `recent_events_context_report(...) -> anyhow::Result<RecentEventsContext>`, then keep `recent_events_context(...) -> anyhow::Result<String>` as a text-only wrapper if existing callers still need it.
- Update tests that currently call `recent_events_context` to use report shape where diagnostic assertions matter.
- Add focused regressions for both malformed legacy lines and large valid JSONL files: recent context must read bounded tail content, not scan/retain from entire file silently.

**Where**
- `src/sessions/read.rs` for bounded tail read helper and tests around tolerant recent reads.
- `src/context/mod.rs` for report type/API and bounded helper call.
- `src/context/tests/replay.rs` around `recent_events_context_tolerates_malformed_legacy_line` and bounded context tests.
- Check production construction paths in `src/agent/mod.rs` before changing exports; observed grep did not find direct production use of `recent_events_context` beyond tests, but implementation must re-run search.

**Why**
- Current recent-context path scans every valid JSONL line to discover the tail and drops diagnostics. Bounded tail read caps IO for large sessions and surfaced diagnostics make corruption/truncation visible without poisoning provider-visible text.

**Acceptance criteria**
- Recent context reads at most the configured tail byte window for large files, plus minimal metadata/seek overhead.
- Recent context text remains unchanged for normal small valid sessions.
- Malformed legacy lines in the bounded tail window still do not poison context.
- Diagnostics from malformed/read-failed lines and tail-window truncation are available from recent-context API.
- Provider-visible context does not leak malformed raw line content.
- Bounded retention behavior remains covered by existing/updated tests.

**Guardrails**
- Do not inject diagnostics into provider-visible text unless an existing caller explicitly expects it; prefer structured diagnostics.
- Do not replace all session reads with tail-window behavior; full replay paths must still see complete sessions.
- Do not add unbounded allocation for tail reads; cap buffer size by `max_read_bytes` and bail on invalid zero limits.
- Do not change replay diagnostics semantics outside recent-context path.

**Verification**
- `cargo test recent_events_context_tolerates_malformed_legacy_line --quiet`
- `cargo test bounded_context_reads_keep_recent_events --quiet`
- `cargo test context --quiet`
- `cargo test --quiet`

### 4. Handle highlight semantic role mismatch by documenting limitation; attempt rework only after tiny feasibility check

**What**
- Do a bounded feasibility check in `src/rendering/highlight.rs`: determine whether existing syntect API usage can expose scopes without replacing the highlighter pipeline. If not trivial, do not rework parser/highlighter architecture in this issue.
- Update code comments and tests so they no longer claim RGB roles are semantic roles.
- Rename/adjust tests to document current limitation: roles are theme-color buckets, not syntax scopes. Assert fallback and non-fallback behavior, plus explicit limitation text or test names for common Rust tokens.
- If scope-based role mapping is trivial within same file, implement `ScopeStack`/scope-to-`DisplayRole` mapping and update tests to assert correct semantic roles: keyword -> `Keyword`, string -> `String`, comment -> `Comment`.

**Where**
- `src/rendering/highlight.rs` comments, `role_for_style`, and tests.
- `src/rendering/mod.rs` only if DisplayRole docs need a small clarification; avoid enum churn.

**Why**
- Existing tests pin wrong semantic behavior and could block future correct highlighting. Acceptance allows either rework or documented limitation.

**Acceptance criteria**
- Tests no longer assert `fn` maps to `String`, string literal maps to `Comment`, or comment maps to `Operator` as desired semantics.
- Either semantic role mapping is corrected with tests, or the limitation is explicitly documented in code/tests.
- Rendering still returns non-fallback spans for recognized Rust and fallback spans for missing/unknown languages or budget overflow.

**Guardrails**
- Do not destabilize TUI/CLI rendering color pipeline for low-priority backlog.
- Do not add new highlighting dependency.
- Do not broaden syntax highlighting budgets.
- Do not block issue acceptance on full syntect parser rewrite.

**Verification**
- `cargo test rendering::highlight --quiet` or exact highlight test names.
- `cargo test recognized_language_uses_non_fallback_roles --quiet`
- `cargo test unknown_and_missing_language_fall_back --quiet`
- `cargo test --quiet`

## Parallel implementation grouping

- Group A: Session property tests (`Cargo.toml`, `src/sessions/read.rs`, `src/sessions/manager.rs`). Must land first because it adds `proptest` and satisfies first acceptance item.
- Group B: Typed env guard (`src/test_support/env.rs`, env-mutation call sites). Can run parallel with Group C/D after dependency lock coordination with Group A.
- Group C: Recent context diagnostics (`src/context/mod.rs`, `src/context/tests/replay.rs`). Independent from Groups A/B/D.
- Group D: Highlight limitation/rework (`src/rendering/highlight.rs`). Independent from Groups A/B/C.

Avoid parallel edits to `Cargo.toml` from multiple groups. Only Group A owns dependency changes.

## Final verification

Run after all groups merge:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

## Ready for implementation

YES. Item 3 now includes bounded tail read plus surfaced diagnostics. Item 4 has an explicit documented-limitation fallback acceptance path.
