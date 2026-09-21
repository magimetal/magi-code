# Issue 240: In-Process Grep Engine Plan

## Objective
Replace `grep` tool internals with native `grep-regex` + `grep-searcher` + `ignore` engine. Preserve tool params, provider schema, dispatch behavior, touched-path tracking, and output content format.

Observed:
- Current entrypoint: `src/tools/grep.rs` `ToolRuntime::grep(args, cancellation)`.
- Current params: `src/tools/args.rs` `GrepArgs { pattern, path, limit, context }`; default limit is `100` when absent.
- Current output content lines use `push_grep_match`: `{relpath}:{line_no}:{line}`. Current rg path emits ripgrep-compatible `path:line:line`; native implementation must preserve visible content shape for both no-context and context output. Context separators from `rg` are not part of the required preserved shape; native output remains newline-joined match/context lines in `{relpath}:{line_no}:{line}` form.
- `tool_display.rs` calls `push_meta_value(... exit_code ...)`; missing `exit_code` is ignored.
- `WorkspaceWalker` exists on `ToolRuntime` and current grep fallback already consumes it.
- `ignore = "0.4"` and `crossbeam-channel = "0.5"` already exist in `Cargo.toml`.
- `cargo search` on 2026-07-07 reports latest: `grep-regex = "0.1.14"`, `grep-searcher = "0.1.16"`, `grep-matcher = "0.1.8"`, `memmap2 = "0.9.11"`.

## Documentation Decisions
- PRD: skipped. Issue is internal engine replacement; user-facing surface must stay unchanged.
- RFC: skipped. Issue prescribes engine, strategy set, file policy, and sanitization behavior.
- ADR: skipped. Dependency and implementation choices are scoped to existing tool architecture; no new runtime architecture, persistence, CLI contract, or provider schema.

## Guardrails
- No new Cargo binary target.
- No async runtime, no tokio.
- No cwd/root access widening.
- Preserve `GrepArgs`, capability schema, dispatch arm, and touched-path tracking.
- Preserve `ToolResult` struct shape and content line format. Metadata intentionally changes per issue plan requirements: `engine="native"`; rg-only process keys are removed. Display/summary code must tolerate missing `exit_code`.
- Use `WorkspaceWalker`; do not reintroduce ad hoc directory walking.
- Reject FIFOs, sockets, devices before reading.
- Keep engine blocking/synchronous.
- Remove dead rg code and rg-specific tests after replacement.

## Implementation Sequence

### 1. Add native engine dependencies
What:
- Add to `[dependencies]` in `Cargo.toml`:
  - `grep-regex = "0.1.14"`
  - `grep-searcher = "0.1.16"`
  - `grep-matcher = "0.1.8"`
  - `memmap2 = "0.9.11"`

Where:
- `Cargo.toml`
- `Cargo.lock`

Why:
- Provides ripgrep-family matcher/searcher primitives and mmap support required by issue #240.

Acceptance criteria:
- `cargo check` resolves new crates.
- No dependency used for async runtime or new process spawning.

Guardrails:
- Do not add rayon/threadpool crate unless implementation proves std scoped threads insufficient.
- Do not remove existing `ignore` dependency; `WorkspaceWalker` owns walking.

Verification:
- `cargo check`

### 2. Split grep module without changing public tool surface
What:
- Replace monolithic `src/tools/grep.rs` with module directory:
  - `src/tools/grep/mod.rs`: `ToolRuntime::grep` entrypoint, `push_grep_match`, result metadata assembly, tests that need runtime.
  - `src/tools/grep/engine.rs`: native engine types and strategy runners.
  - `src/tools/grep/matcher.rs`: regex sanitization and matcher build.
  - `src/tools/grep/reader.rs`: file reading policy and special-file rejection.

Where:
- Move current `src/tools/grep.rs` content into `src/tools/grep/mod.rs` and delete old file only via normal module migration.
- Confirm `src/tools/mod.rs` still declares `mod grep;` and Rust resolves directory module.

Why:
- Keeps `ToolRuntime::grep` at same module boundary while isolating engine logic for focused tests.

Acceptance criteria:
- `ToolRuntime::grep(&self, GrepArgs, &AgentCancellation)` signature unchanged.
- `GrepArgs`, `src/tools/capability.rs`, and `src/tools/dispatch.rs` unchanged except tests if needed.

Guardrails:
- Do not change tool params, serde deny-unknown-fields behavior, provider schema, or dispatch touched-path logic.

Verification:
- `cargo check`
- Existing grep capability/dispatch tests still pass.

### 3. Implement matcher builder and regex sanitization
What:
- Build matcher through:
  - `RegexMatcherBuilder::new()`
  - `.case_insensitive(false)`
  - `.multi_line(true)` so `^`/`$` remain line-anchor compatible with grep/ripgrep expectations while `SearcherBuilder::multi_line(false)` remains line-oriented.
  - `.line_terminator(Some(b'\n'))`
  - `.build(pattern)``
- Sanitization flow:
  1. `sanitize_braces(pattern)` escapes stray braces while preserving valid quantifiers like `{2}`, `{2,4}`, `{2,}`, hex escapes like `\x{1F600}`, and Unicode properties like `\p{L}` / `\P{Greek}`.
  2. Try compile sanitized pattern.
  3. If compile error indicates unopened/unclosed group, run `escape_unescaped_parentheses` and try compile again.
  4. If still failing, compile `regex::escape(original_pattern)` as literal fallback.

Where:
- `src/tools/grep/matcher.rs`
- Unit tests in same file/module.

Why:
- Matches omp behavior and avoids model-generated regex brace/paren mistakes becoming hard failures.

Acceptance criteria:
- Valid quantifiers survive unchanged.
- `\x{1F600}`, `\p{L}`, `\P{Greek}` survive unchanged.
- Stray braces in cases like `${x}` are escaped and compile.
- Unclosed group parse error is rescued by escaping literal parens.
- Total regex failure falls back to literal string search.

Guardrails:
- Literal fallback must use original user pattern, not sanitized mutation, so literal semantics remain intuitive.
- Do not make grep case-insensitive.
- Add explicit `^needle$` parity test so matcher anchors stay line-oriented.

Verification:
- Focused unit tests for `sanitize_braces`, `escape_unescaped_parentheses`, and fallback matching.

### 4. Implement file reader policy with special-file safety
What:
- Implement constants:
  - `MAX_FILE_BYTES = 4 * 1024 * 1024`
  - `SMALL_FILE_READ_BYTES = 128 * 1024`
- Implement `read_file_bytes(path) -> ReadOutcome`:
  - Call `symlink_metadata`/metadata before `File::open`; if `metadata.file_type().is_file() == false`, skip without opening.
  - `NotFound` / `PermissionDenied` => skipped.
  - Other metadata/open/stat/read errors => error unless fallback path documents safe skip.
  - size `0` => empty `Vec<u8>`.
  - size `<= SMALL_FILE_READ_BYTES` => `Vec<u8>` read.
  - size `<= MAX_FILE_BYTES` and above small threshold => mmap via `memmap2`, fallback to `read_to_end` on mmap failure.
  - size `> MAX_FILE_BYTES` => prefix-only mmap/read first `MAX_FILE_BYTES`; mark `truncated=true`, `limit_reason="bytes"` unless second pass scans full file.
- For oversized files, implement two-pass policy from issue: prefix search first; only perform full read/mmap if prefix indicates a possible needed result and safe policy allows it. Keep final read bounded; do not scan unbounded special files.

Where:
- `src/tools/grep/reader.rs`

Why:
- Prevents FIFO/socket/device hangs and implements requested memory policy.

Acceptance criteria:
- FIFO/socket/device path returns skipped/empty result, no block because file type is checked before open.
- Small test file exercises Vec branch.
- Large test file exercises mmap branch or mmap-fallback branch deterministically via helper abstraction.
- Oversized file exercises prefix-only branch; if full file is not scanned, `bytes_scanned` caps at prefix, `truncated=true`, `limit_reason="bytes"`.

Guardrails:
- Direct root that is neither file nor directory yields empty grep result, not read attempt.
- Never follow special files into blocking reads.
- `unsafe` mmap use must be contained and justified; no broad unsafe blocks.

Verification:
- Unit tests for reader branches.
- Unix FIFO test behind `#[cfg(unix)]` using `std::os::unix::fs::FileTypeExt`/`mkfifo` via safe test helper if available, or `Command::new("mkfifo")` in test only with skip if absent.

### 5. Implement grep-searcher sink and output formatting
What:
- Implement `MatchCollector` sink using `grep_searcher` APIs:
  - `SearcherBuilder::new()`
  - `.binary_detection(BinaryDetection::quit(b'\x00'))`
  - `.line_number(true)`
  - `.multi_line(false)`
  - `.before_context(context)`
  - `.after_context(context)`
  - `.build()`
- Collect output lines as exact `push_grep_match(matches, cwd, file, line_no, line)` strings.
- Track:
  - `matches_returned`
  - `truncated`
  - `timed_out`
  - `files_scanned`
  - `bytes_scanned`
  - `limit_reason`

Where:
- `src/tools/grep/engine.rs`
- `src/tools/grep/mod.rs`

Why:
- Preserves current provider-visible content while changing implementation engine.

Acceptance criteria:
- Content remains newline-joined `{relpath}:{line_no}:{line}`.
- Context lines match old behavior for before/after context.
- Binary files stop via NUL detection and do not emit partial garbage.
- `metadata.engine == "native"`.
- Metadata includes `matches_returned`, `truncated`, `timed_out`, `files_scanned`, `bytes_scanned`, `limit_reason`.
- Metadata drops process-only keys: `exit_code`, `stderr`, `stderr_truncated`, `cleanup_warning`. This is an intentional metadata contract change requested by issue plan requirements; `ToolResult` shape and content output shape remain preserved.

Guardrails:
- Do not change `ToolResult` struct or display contract.
- Do not add rg-compatible fake exit codes.

Verification:
- Runtime tests compare output shape against known files, including no-context and context golden cases derived from current rg/fallback-visible `path:line:text` shape.
- `tool_display.rs` test updated or added showing grep block with `engine="native"` and no `exit_code` still formats.
- `tool_summary_metadata` test added for native grep without `exit_code`, because summary path also pushes exit code if present.

### 6. Implement strategy selector
What:
- Native magi-code selector follows issue's OMP adaptation, not the initial generic wording:
  - `limit == None` => parallel strategy; returned output still capped by preserved default `100`.
  - `Some(1..=64)` => sequential ordered early-stop.
  - `Some(65..)` => windowed ordered streaming because large explicit limits require path-ordered bounded streaming in magi-code.
- Preserve current default-limit behavior strictly: absent limit selects parallel engine from raw `args.limit`, then applies `requested_limit = args.limit.unwrap_or(100)` before final output.

Where:
- `src/tools/grep/engine.rs`
- `src/tools/grep/mod.rs`

Why:
- Satisfies issue strategy requirements while keeping current tool default output behavior.

Acceptance criteria:
- Tests can force/observe each strategy.
- Default `limit: None` returns max 100 lines and `truncated=true` when more exist.
- `limit <= 64` stops scanning after enough matches, in path order.
- `limit > 64` uses 512-file windows and preserves path order within each window.

Guardrails:
- Do not expose strategy selector as new tool param.
- Do not change `limit == 0` validation; `GrepArgs::validate` still rejects it.

Verification:
- Strategy-specific tests with deterministic file names and match counts.

### 7. Implement sequential strategy
What:
- Use materialized `WorkspaceWalker` entries in current order.
- For direct file path, scan that one file after special-file guard.
- For directory path, walk with:
  - `include_files = true`
  - `include_dirs = false`
  - `skip_dirs = &[".git", "target"]`
  - `cancel_interval = 32`
- Stop immediately when match limit reached.

Where:
- `src/tools/grep/engine.rs`

Why:
- Small limits should be ordered and cheap.

Acceptance criteria:
- `limit=1` scans no files after first match file when possible.
- Results are path ordered.
- `truncated=true`, `limit_reason="matches"` when stopped by limit.

Guardrails:
- Per-file loop calls `cancellation.check()`.
- Walker cancellation remains active.

Verification:
- Test with 3 files, `limit=1`, assert first path only returned and files scanned bounded.

### 8. Implement parallel strategy with std scoped threads
What:
- Use `std::thread::scope` and existing `crossbeam-channel` if result channel ergonomic; no new threadpool/rayon dep.
- Compute worker count from `std::thread::available_parallelism()`, bounded by file count.
- Split file list into chunks; each scoped worker scans files and sends file-level result batches.
- Aggregate unordered batches and apply requested/default result cap in caller.

Where:
- `src/tools/grep/engine.rs`

Why:
- Runtime is blocking/synchronous; scoped std threads fit project architecture and avoid new runtime dependency.

Acceptance criteria:
- `limit=None` selects parallel strategy.
- Results are aggregated successfully; ordering not asserted except content presence.
- Shared stop/backpressure exists for preserved default cap: use `AtomicBool` cancellation-like stop flag or bounded channel so workers stop soon after aggregator has enough matches.
- Cancellation checked before/after each file and inside sink if supported.
- No async/tokio/rayon added.

Guardrails:
- Do not mutate shared `Vec` from workers; use channel or per-worker return aggregation.
- Bounded channel or shared stop flag prevents full-repo scan after default cap is reached.
- Propagate first hard error; skipped files do not fail grep.

Verification:
- Test with enough files to exercise multiple workers; assert all expected matches present up to default cap.

### 9. Implement windowed strategy
What:
- For `limit > 64`, process walker entries in windows of `GREP_STREAM_WINDOW = 512`.
- Within each window, preserve path order in emitted results.
- May scan files in window concurrently, but reorder by original index before appending.
- Stop after limit reached.

Where:
- `src/tools/grep/engine.rs`

Why:
- Large ordered results avoid full-repo memory blowup while preserving path order within bounded windows.

Acceptance criteria:
- `limit=65` selects windowed strategy.
- File results are ordered by path/walker order within windows.
- More than 512 files uses second window and stops once limit reached.

Guardrails:
- Keep window size constant `512`.
- Do not materialize extra full copies beyond walker Vec plus current window results.

Verification:
- Test with 520 tiny files and matches; assert first/last around boundary order and limit behavior.

### 10. Wire ToolRuntime output contract
What:
- `ToolRuntime::grep` should:
  1. Resolve path using existing `resolve_existing_path` and `ExistingPathPolicy::grep(self.grep_absolute_paths)`.
  2. `cancellation.check()`.
  3. Call native engine with cwd canonical, workspace walker, raw pattern, resolved path, raw limit, context default `0`, cancellation.
  4. Return `ToolResult { tool_name: "grep", success: !timed_out, content, metadata, display: default }`.
- Preserve content join behavior.

Where:
- `src/tools/grep/mod.rs`

Why:
- Keeps provider-visible contract unchanged except metadata engine value and removed rg keys requested by issue.

Acceptance criteria:
- Same grep params accepted/rejected as before.
- Same dispatch touched-path tracking when explicit `path` supplied.
- Content format unchanged.
- `metadata.engine == "native"`.

Guardrails:
- Do not change `src/tools/args.rs`, `src/tools/capability.rs`, or dispatch unless tests reveal compile-only import fallout.

Verification:
- Existing dispatch/capability tests pass.
- New parity tests cover default path, explicit path, context, limit.

### 11. Remove rg and fallback dead code
What:
- Delete:
  - `grep_rg`
  - `grep_rg_with_bin`
  - `grep_rg_success`
  - `grep_fallback`
  - `grep_fallback_with_limits`
  - `GrepFallbackLimits` and `DEFAULT_GREP_FALLBACK_LIMITS` from `src/tools/args.rs` if no remaining callers exist
  - fallback line reader structs/functions if replaced
  - `BoundedChildProcessLimits` / `run_bounded_child_process` imports from grep
  - `Command`, `Stdio`, Unix `CommandExt`, process timeout imports from grep
- Replace rg cleanup warning test with native metadata/display test.
- Remove rg-specific metadata references from grep implementation.

Where:
- `src/tools/grep/mod.rs` and new submodules.
- Tests in `src/tools/grep/*`.

Why:
- Dead code removal prevents dual-engine drift and satisfies issue requirement: no external binary.

Acceptance criteria:
- No `rg` command spawn in grep module.
- No calls to `run_bounded_child_process` from grep.
- `grep_rg_success` no longer referenced.

Guardrails:
- Do not remove `run_bounded_child_process` globally; other tools may use it.
- Verify references before deleting helpers.

Verification:
- `grep -R "grep_rg\|grep_fallback\|grep_rg_success" src tests` returns no live references except changelog/docs if any.
- `cargo check`.

### 12. Focused tests
What:
Add/port tests for acceptance criteria:
- Strategy selector:
  - parallel: `limit=None`, unordered aggregation, default cap 100.
  - sequential: `limit=1` or `64`, ordered early stop.
  - windowed: `limit=65`, 512-file window ordering.
- File policy:
  - small file read branch.
  - large mmap branch with threshold-sized fixture.
  - oversized prefix branch >4 MiB.
  - direct FIFO/socket/device skip on Unix.
- Sanitization:
  - `{2,4}` quantifier preserved.
  - `\x{1F600}` preserved.
  - `\p{L}` preserved.
  - stray `${x}` escaped.
  - unclosed/unopened group parse error rescued by `escape_unescaped_parentheses`.
  - literal fallback after total regex failure.
- Tool behavior:
  - gitignore exclusion port from old fallback test.
  - list_files cache remains uncontaminated.
  - no-context output golden: `{relpath}:{line_no}:{line}`.
  - context output golden: all emitted lines use `{relpath}:{line_no}:{line}`.
  - `^needle$` line-anchor parity.
  - context lines.
  - limit/truncation metadata.
  - default limit 100.
  - output parity `{relpath}:{line_no}:{line}`.
  - `tool_display.rs` handles missing `exit_code` for native grep.
  - `tool_summary_metadata` handles missing `exit_code` for native grep.

Where:
- `src/tools/grep/mod.rs` for runtime-level tests.
- `src/tools/grep/matcher.rs`, `reader.rs`, `engine.rs` for focused unit tests.
- `src/tool_display.rs` existing grep display test.

Why:
- Direct coverage for issue acceptance criteria and safety regressions.

Acceptance criteria:
- Tests fail against old rg/fallback implementation where applicable and pass native engine.

Guardrails:
- Keep fixtures tempdir-based.
- Avoid slow megabyte tests beyond one >4 MiB sparse/controlled file.
- Gate Unix special-file test with `#[cfg(unix)]`.

Verification:
- `cargo test --quiet grep`
- `cargo test --quiet tool_display::tests::formats_grep_skill_and_subagents_metadata`

## Risks / Controls
- mmap platform behavior: contain unsafe mmap in reader helper, fallback to `read_to_end`, test both branch selection and output.
- Binary detection: `BinaryDetection::quit(b'\x00')` may drop file-level matches after NUL; add binary fixture test.
- Regex semantics: `grep-regex` uses ripgrep ecosystem matcher; sanitization must not alter valid user regexes. Tests cover quantifiers, hex, properties, stray braces.
- Context line numbering: grep-searcher sink APIs can expose context differently than current hand-rolled reader. Add explicit before/after context line-number assertions.
- Default limit vs strategy selector: issue says no match limit selects parallel; current surface says default limit 100. Preserve both by selecting on raw `args.limit` and applying default output cap.
- Oversized prefix policy underdefined: prefix-only scans must set `truncated=true`, `limit_reason="bytes"` when the full file is not scanned; tests assert no silent false negatives.
- Performance regression: std scoped threads avoid dependency churn but no persistent pool. Shared stop/backpressure prevents default-cap searches from scanning entire huge repos after enough output collected.
- Cargo.lock churn: expected due new crates; keep dependency set limited.

## Verification Commands
Run incrementally:
```bash
cargo check
cargo test --quiet grep
cargo test --quiet tool_display::tests::formats_grep_skill_and_subagents_metadata
```

Final verification:
```bash
cargo fmt --check
cargo check
cargo clippy -- -D warnings
cargo test --quiet
cargo run --bin magi-code -- --help
```

## Implementation Handoff Checklist
- [ ] Dependencies added and compile.
- [ ] `ToolRuntime::grep` delegates to native engine only.
- [ ] `WorkspaceWalker` consumed for directory scans.
- [ ] Three strategies implemented and tested.
- [ ] File reader thresholds and special-file skip implemented and tested.
- [ ] Regex sanitization and literal fallback implemented and tested.
- [ ] `ToolResult` struct shape and content line format preserved; metadata intentionally native-only.
- [ ] `tool_display` block and summary paths tested without `exit_code`.
- [ ] Metadata switched to native contract; rg-specific metadata removed.
- [ ] Dead rg/fallback helpers removed after reference check.
- [ ] Focused tests plus final verification pass.

## Ready for Implementation
YES
