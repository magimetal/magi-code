# Rust Audit Recommended-Order Minimal Execution Plan

## Status update — 2026-06-14
Implemented Phases 1-3 with scoped code changes and tests. Phase 4 assessment found no evidence-backed production optimization to make. Phase 5 trimmed unused `syntect` loader features, removed `yaml-rust`, kept `bincode` through `syntect` packdumps and `fff-search`/`heed`, and passed `cargo deny`.

## Objective
Implement recommended Rust audit fixes in priority order, separating immediately actionable correctness/cancellation repairs from measurement-only and dependency-assessment follow-ups.

## Documentation decisions
- PRD: skipped — internal reliability/performance/dependency audit repair; no new user-facing feature or product scope.
- ADR: skipped — fixes stay within current synchronous Rust 2024 CLI architecture and existing persistence/config/provider boundaries.
- RFC: skipped — user approved recommended order; no unresolved competing approach.

## Observed starting points
- Observed: `src/config/paths.rs::McPaths::resolve` accepts `MC_HOME` as raw `PathBuf`, including empty/relative/file-like values.
- Observed: session replay uses bounded `src/context/mod.rs` limits, but `src/sessions/mod.rs` still has unbounded tolerant convenience reads and diagnostics can grow with every malformed line.
- Observed: OAuth callback query decoding lives in `src/login.rs::decode_pct` and currently lossily accepts invalid UTF-8/percent sequences.
- Observed: `src/providers/claude_code.rs::write_prompt_to_child` performs blocking stdin write before stream loop cancellation polling.
- Observed: settings update paths have an in-process file lock, session append has an in-process file lock, auth writes do not have an equivalent lock.
- Observed: `src/tui/mod.rs::refresh_git_pane` runs `git::collect_status` / `git::collect_diff` synchronously on the UI loop; `src/tui/git.rs` already bounds command output and process time.
- Observed: `deny.toml` already records current advisory ignores for `syntect`/`fff-search` transitive advisories.

## Cross-cutting guardrails
- Keep runtime blocking/synchronous; no async runtime.
- Preserve CLI/config/session JSON formats unless task explicitly fixes invalid input handling.
- Add focused regression tests with each fix.
- Remove touched dead imports/exports/unused helpers.
- Use fake secrets only; never add credential fixtures.

## Phase 1 — Deterministic correctness fixes now

### Task 1.1 — Validate `MC_HOME`
- What: Reject empty, relative, and existing non-directory `MC_HOME`; keep default `~/.mc` path unchanged.
- Where: `src/config/paths.rs::McPaths::resolve`; config tests in `src/config/mod.rs` or path-local tests if split.
- Why: Prevent accidental writes under current directory or invalid path roots when env is malformed.
- Acceptance criteria: empty `MC_HOME` errors with env name; relative `MC_HOME` errors; existing file path errors; absolute missing/existing directory still resolves; default no-env behavior unchanged.
- Guardrails: Do not create full runtime dirs during resolve; `ensure_runtime_dirs` remains creation point.
- Verification: `cargo test config::tests::mc_home`; `cargo test paths -- --nocapture` if path-local tests exist.

### Task 1.2 — Bound malformed session read diagnostics
- What: Cap tolerant-read diagnostics and keep replay/listing scans bounded; replace any newly found unbounded tolerant read in replay/TUI paths with bounded APIs.
- Where: `src/sessions/mod.rs` (`SessionReadDiagnostic`, `read_events_tolerant`, `read_events_tolerant_bounded`, `read_recent_events_tolerant`); `src/context/mod.rs` replay tests; `src/tui/sessions/commands.rs` preview tests only if touched.
- Why: A corrupted JSONL with many bad lines must not allocate one diagnostic per line forever.
- Acceptance criteria: malformed line diagnostics stop at a fixed cap and include omitted-count summary; valid events still load; replay still emits one warning via `src/agent/session_persistence.rs`; existing bounded byte/line errors stay intact.
- Guardrails: Do not silently treat strict `read_events()` parse errors as success; do not change JSONL schema.
- Verification: `cargo test sessions::tests::tolerant_session_read_caps_malformed_diagnostics`; `cargo test context::tests::conversation_replay`; `cargo test session_preview -- --nocapture`.

### Task 1.3 — Make OAuth percent decoder deterministic
- What: Replace lossy percent decoding with strict query-component decoding for OAuth callback parsing.
- Where: `src/login.rs::parse_query`, `decode_pct`, callback parser tests.
- Why: Invalid callback query bytes should fail predictably instead of mutating into replacement chars or ambiguous values.
- Acceptance criteria: valid `%XX` and `+` decoding still works; malformed `%` escape returns callback parse error; invalid UTF-8 percent bytes return callback parse error; state mismatch/error redaction still hides OAuth code.
- Guardrails: Do not add a URL parser dependency for this small callback-only path; do not log auth code or token values.
- Verification: `cargo test login::tests::callback_parser_validates_state_and_redacts_failures`; `cargo test login::tests::callback_parser_rejects_malformed_percent_encoding`; `cargo test login::tests::callback_parser_rejects_invalid_utf8_query_values`.

## Phase 2 — Cancellation / data-loss fixes now

### Task 2.1 — Make Claude Code stdin write cancellation-aware
- What: Move prompt stdin write behind a small cancellable helper: writer thread owns the blocking pipe write, main thread polls `AgentCancellation` / child exit / writer completion, cancellation terminates the child process tree and bounded-joins the writer.
- Where: `src/providers/claude_code.rs` (`stream_cancellable`, `write_prompt_to_child`, tests); reuse `src/tools/process.rs::terminate_child_tree_and_wait`.
- Why: A child that stops reading stdin can currently block before normal stream cancellation checks begin.
- Acceptance criteria: cancellation before write exits without writing; cancellation during blocked stdin write returns cancellation and terminates fake child tree; writer join is bounded and cannot hang caller; normal prompt write test still passes; stdout/stderr bounds unchanged.
- Guardrails: Do not read Claude credential files; do not route API keys into Claude Code; do not introduce async runtime; do not leave detached writer threads for successful writes.
- Verification: `cargo test claude_code_spawn_writes_prompt_to_stdin`; `cargo test claude_code_cancellation_before_stdin_write_terminates_child`; `cargo test claude_code_cancellation_during_stdin_write_terminates_child`.

### Task 2.2 — Finish auth/settings/session locking policy
- What: Document and enforce current in-process lock policy consistently: settings read-modify-write and session append already locked; add auth-file lock around `read_auth`/`write_auth` read-modify-write paths and lock `write_settings` if it remains a direct whole-file writer.
- Where: `src/config/auth.rs`; `src/config/settings.rs`; `src/sessions/mod.rs` tests only for regression evidence; callers in `src/login.rs` / logout path if helper signature changes.
- Why: Concurrent login/logout/settings writes in one process should not drop unrelated provider records or settings fields.
- Acceptance criteria: `remove_provider_auth` and token persistence hold auth lock across read+write; parallel auth updates preserve both provider records in test; direct `write_settings` uses same keyed lock as preserving update path or is made private if unused outside tests; session append lock behavior remains unchanged.
- Guardrails: This is in-process locking only; do not claim cross-process file locking; do not change auth JSON permissions.
- Verification: `cargo test config::auth -- --nocapture`; `cargo test config::settings -- --nocapture`; `cargo test sessions::tests::session_append_lock` if exact test exists, otherwise `cargo test sessions -- --nocapture`.

## Phase 3 — TUI responsiveness fixes now, no broad rewrite

### Task 3.1 — Run Git refresh off the UI loop and coalesce requests
- What: Add one background Git refresh worker path with request ids; coalesce repeated refreshes so only latest requested status/diff updates state.
- Where: `src/tui/mod.rs` (`TuiEvent`, event loop, `refresh_git_pane` call sites); `src/tui/git.rs` (`GitRefreshReason`, result DTO if useful); `src/tui/state/git_state.rs` status flags; `src/tui/input/*` only if status text/action names need update.
- Why: `git status`/`git diff` should not stall keystrokes or rendering on large repos.
- Acceptance criteria: requesting refresh marks pane loading and returns immediately; worker sends result through `TuiEvent`; stale result ids are ignored; repeated status/diff requests collapse to latest reason; existing git parser/output cap tests still pass.
- Guardrails: Keep `src/tui/git.rs` command timeout/output caps; do not perform git work from render functions; do not persist Git pane UI state.
- Verification: `cargo test tui::git -- --nocapture`; `cargo test tui::tests::git_refresh_result_updates_pane`; `cargo test tui::tests::stale_git_refresh_result_is_ignored`; `cargo test tui::tests::git_refresh_requests_are_coalesced`.

### Task 3.2 — Tighten bounded Git cleanup only if gap remains
- What: Audit `src/tui/git.rs::run_bounded_command` after Task 3.1; only change cleanup if timed-out process/pipe reader join can still block UI worker beyond the existing timeout.
- Where: `src/tui/git.rs` tests around timeout and capped reads.
- Why: Worker thread should also have bounded cleanup, not just bounded command execution.
- Acceptance criteria: timeout test proves fake git exits/gets killed and reader joins return; stdout/stderr truncation metadata preserved.
- Guardrails: Do not replace git implementation or add dependency.
- Verification: `cargo test tui::git::tests::git_command_timeout`; `cargo test tui::git::tests::git_command_output_is_capped`.

## Phase 4 — Measure before optimizing; stop at assessment unless data proves need

Assessment artifact path for Phase 4/5 no-change decisions: append dated notes under `## Assessment Results` in this plan file. If implementation opens issues instead, link exact issue URLs from that same section.

### Task 4.1 — Fsync batching assessment only
- What: Measure cost of per-event `sync_data` in `src/sessions/mod.rs::append_event_line_durably`; do not change durability policy without numbers.
- Where: `src/sessions/mod.rs`; optional measurement helper under `scripts/` only if reusable evidence capture is needed.
- Why: Batching can lose recent events on crash; needs evidence before trading durability.
- Acceptance criteria: recorded command, fixture size, current per-append latency, and recommendation in this plan's `## Assessment Results`: keep as-is or open separate implementation issue.
- Guardrails: No production durability change in this task; no batching unless measured result proves current sync cost dominates relevant flow and user accepts data-loss tradeoff.
- Verification: `cargo test sessions -- --nocapture`; measurement command recorded in `## Assessment Results`, not production change.

### Task 4.2 — Session picker scan assessment only unless regression found
- What: Confirm `src/tui/sessions/commands.rs::session_picker_rows` uses metadata list and lazy bounded previews; inspect for remaining full JSONL scans on modal open.
- Where: `src/tui/sessions/commands.rs`; `src/sessions/mod.rs`.
- Why: Audit item may already be mostly fixed; avoid churn without failing evidence.
- Acceptance criteria: structural search shows modal open does not preload every preview or full session events; if false, implement bounded scan fix in same files.
- Verification: `cargo test session_picker_rows_do_not_preload_every_preview`; `rg -n "read_events\(|read_events_tolerant\(" src/tui src/sessions src/context`.

### Task 4.3 — Transcript/activity render measurement only
- What: Profile representative render inputs before changing `src/tui/render/transcript.rs`, `src/tui/render/activity.rs`, or `src/tui/transcript_cards.rs`.
- Where: `src/tui/render/transcript.rs`, `src/tui/render/activity.rs`, `src/tui/transcript_cards.rs`; existing profiling fixture `scripts/fixtures/cpu_profiling/rendering_transcript.md`.
- Why: Rendering optimizations can destabilize display; optimize only measured hot spots.
- Acceptance criteria: measurement identifies exact function/allocation hotspot or records no production change in this plan's `## Assessment Results`.
- Guardrails: Do not change rendering output without snapshot/buffer tests; no production optimization without measured hotspot.
- Verification: `cargo test tui::render -- --nocapture`; profiling command recorded in `## Assessment Results` if run.

### Task 4.4 — Provider body rebuild assessment only
- What: Inspect `src/providers/openai.rs`, `src/providers/openai_stream.rs`, and `src/agent/mod.rs::build_provider_request` for repeated request-body rebuilds; change only if tests expose avoidable repeated serialization in active loops.
- Where: `src/providers/openai.rs`; `src/providers/openai_stream.rs`; `src/agent/mod.rs`; `src/agent/provider_stream.rs` only if projection loop evidence points there.
- Why: Provider-visible payload shape is contract-sensitive.
- Acceptance criteria: either no change with evidence recorded in `## Assessment Results`, or a targeted cache/refactor with request-body equality tests.
- Guardrails: Do not change provider-visible JSON shape; do not cache secrets in new long-lived structures; no optimization without measured/structural repeated-build evidence.
- Verification: `cargo test providers::openai -- --nocapture`; `cargo test agent::tests::request_token_projection_cache -- --nocapture` if touched.

## Phase 5 — Dependency follow-up; assessment first

### Task 5.1 — Reassess `deny.toml` advisory ignores
- What: Run current supply-chain check and verify whether `RUSTSEC-2025-0141` / `RUSTSEC-2024-0320` still require ignores.
- Where: `deny.toml`, `Cargo.toml`, `Cargo.lock` only if evidence-backed dependency update is available.
- Why: Advisory ignores should stay explicit, current, and justified.
- Acceptance criteria: `cargo deny` result recorded in this plan's `## Assessment Results`; remove ignore only if dependency graph no longer needs it; update reason text only with evidence.
- Guardrails: Do not replace `syntect` or `fff-search` speculatively; do not broaden ignore list without advisory id and reason.
- Verification: `cargo deny check --hide-inclusion-graph`; `cargo tree -i bincode`; `cargo tree -i yaml-rust`.

### Task 5.2 — Review `syntect` / `fff-search` feature surface
- What: Assess current direct feature usage and transitive native/pre-release surface; change features/deps only if current graph has removable unused direct feature or advisory/license/source failure.
- Where: `Cargo.toml`, `Cargo.lock`, `deny.toml`.
- Why: Dependency churn has compile-time and functionality risk; needs graph evidence.
- Acceptance criteria: keep current deps if graph is intentional and deny passes, with evidence recorded in this plan's `## Assessment Results`; otherwise make smallest feature/dependency edit and run full dependency gate.
- Guardrails: Do not remove syntax highlighting/search capabilities without explicit approval; do not chase transitive pre-1.0/native crates unless policy/advisory evidence requires action.
- Verification: `cargo tree -e features -i syntect`; `cargo tree -e features -i fff-search`; `cargo deny check --hide-inclusion-graph`.

## Assessment Results

### 2026-06-14
- Phase 4.1 fsync batching: measured 200 JSONL-style append+flush+fsync operations with `python3` temp-file harness; 125 bytes/line, median 0.020ms, p95 0.029ms, max 0.049ms on this machine. Recommendation: keep per-event `sync_data`; no durability tradeoff justified.
- Phase 4.2 session picker scan: `cargo test session_picker_rows_do_not_preload_every_preview -- --nocapture` passed. `rg -n "read_events\(|read_events_tolerant\(" src/tui src/sessions src/context` shows `src/tui/sessions/commands.rs` uses tolerant reads only in lazy preview loading, not modal row construction. No production change.
- Phase 4.3 render measurement: `cargo test tui::render -- --nocapture` passed 97 tests, 1 ignored; `cargo test optimization_harness_measures_large_activity_detail_render -- --ignored --nocapture` reported `lines=5000 rendered=5000 elapsed=1.547458ms`. No rendering optimization justified.
- Phase 4.4 provider body rebuild: `cargo test providers::openai -- --nocapture` passed 35 tests, 1 ignored; `cargo test optimization_harness_measures_large_chat_body_construction -- --ignored --nocapture` reported `tool_pairs=2000 messages=4001 elapsed=15.392ms`. No provider-visible payload refactor justified.
- Phase 5.1 dependency advisories: `cargo deny check --hide-inclusion-graph` passed. `cargo tree -i bincode` still shows `bincode v1.3.3` via `heed-types -> heed -> fff-search` and `syntect`; `cargo tree -i yaml-rust` reports no `yaml-rust` package in the dependency graph after trimming unused `syntect` loader features. Keep existing explicit `bincode` advisory ignore while required by current transitive graph.
- Phase 5.2 feature surface: `cargo tree -e features -i syntect` shows `syntect` built with `default-syntaxes`, `default-themes`, `regex-onig`, and packdump support only; unused YAML/plist loader features are disabled. `cargo tree -e features -i fff-search` shows direct default feature only. `cargo deny` passed with `bincode` still present through `syntect` packdumps and `fff-search`/`heed`; no further dependency config change.

## Final verification after implementation batches
- Always: `cargo fmt --check`; `cargo check`.
- After Phase 1-3 source changes: run touched targeted tests listed above.
- If dependency files change: `cargo deny check --hide-inclusion-graph`.
- Recommended full confidence before handoff: `cargo test --quiet` and `cargo clippy --all-targets --all-features -- -D warnings`.

## Recommendation
Do Phases 1-3 now. Stop Phase 4 at measurement unless profiling proves a specific bottleneck. Stop Phase 5 at assessment unless `cargo deny` or `cargo tree` shows actionable dependency evidence.
