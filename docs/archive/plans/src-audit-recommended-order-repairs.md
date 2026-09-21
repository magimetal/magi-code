# src Audit Recommended-Order Repair Plan

## Status update — 2026-06-13

Implementation pass applied approved recommended-order repairs in source and CI. Dependency review commands recorded accepted current native/build-script/proc-macro/pre-1.0 surfaces: `cargo tree -e features`, `cargo tree -i cc`, `cargo tree -i git2`; direct pre-1.0 dependencies `tachyonfx` and `fff-search` remain accepted because they are intentional TUI effects/search capabilities and no concrete advisory/source/license failure required churn. Native/build-script transitive dependencies remain accepted pending `cargo deny check` evidence; no speculative dependency replacement performed.

Batch 8 native/pre-release review recorded repo-local policy in `deny.toml` because current `cargo-deny 0.19.8` supports source/advisory/license/wildcard/duplicate checks but no dedicated native/build-script/proc-macro or pre-release-version lint. Evidence commands run: `cargo deny check --hide-inclusion-graph` passed with duplicate warnings only; `cargo tree -i cc` shows `cc` from `blake3`, `libgit2-sys`, `libz-sys`, `lmdb-master-sys`, `onig_sys`, and `ring`; `cargo tree -i git2` shows `git2` only through `fff-search`; `cargo tree -i notify` shows `notify v9.0.0-rc.4` only through `fff-search`/`fff-notify-debouncer-full`; `cargo tree -e features` confirms `fff-search` enables `git2` vendored libgit2, `notify` macOS FSEvents, `heed`/LMDB, and `blake3` build-script paths. Accepted risk: `fff-search` stays because it backs fffind/ffgrep search capability; `syntect`/`onig_sys` stays because it backs syntax highlighting; `notify v9.0.0-rc.4` stays because it is transitive through `fff-search` and passes current source/advisory/license policy. Dependency churn was limited to evidence-backed direct dependency cleanup: `chrono` now disables default features and explicitly enables `clock`, `serde`, and `std` to avoid unintended default feature surface; `thiserror` was bumped to v2, with `Cargo.lock` updated accordingly. Remaining duplicate warning for `thiserror` v1/v2 is accepted because `thiserror` v1 remains transitive through `fff-search`/`dirs v5` on `--target all`, so no speculative replacement was performed.

## Objective

Implement approved `rust-code-quality` repair order for `src/` without broad rewrites. Correctness, cancellation, bounded subprocess behavior, and user-visible diagnostics come first; performance/dependency cleanup follows.

## Observed context

- Observed: crate is Rust 2024, single binary/library package; CI runs fmt/check/test/clippy, no `cargo deny` gate yet.
- Observed: `src/providers/claude_code.rs` polls stdout forever while child stays alive and silent; no explicit provider-level idle/wall timeout exists there.
- Observed: `src/self_update.rs::run_cargo_install` uses `Command::output()`, so updater child output and runtime are unbounded before existing post-hoc truncation.
- Observed: `src/tui/mod.rs::open_model_picker` always sends `CatalogForUi { stale: false, ... }` even when model catalog notices came from stale-cache fallback.
- Observed: `src/sessions/mod.rs::session_activity_time` still flows through `read_events_tolerant()` and allocates all events for list ordering fallback.
- Observed: `src/agent/provider_stream.rs::ContextProjectionTracker` repeatedly tokenizes accumulated assistant text during streaming projection.
- Inferred: cancellation worker ownership spans `src/providers/transport.rs` detached blocking workers and `src/subagents/mod.rs` detached scheduler workers; fixes should preserve blocking runtime and avoid async migration.

## Documentation decisions

- PRD: skipped — approved audit repair order, mostly correctness/performance/internal hardening.
- ADR: `docs/adr/0036-add-cargo-deny-supply-chain-ci-gate.md` — supply-chain gate changes CI/test governance.
- RFC: skipped — user approved order; no unresolved competing approach needing review.

## Cross-cutting rules

- Add focused regression tests before or with each fix.
- Keep runtime synchronous/blocking; do not introduce async runtime.
- Preserve provider/tool/TUI/session public behavior unless task explicitly fixes wrong behavior.
- Do not widen cwd/root/session access, subagent limits, provider credential routing, or tool schemas except supply-chain CI additions.
- Remove dead imports/exports/allowances touched by each task.
- Use fake secrets only; never fixture real credentials.

## Task 1 — Claude Code timeout/hang

**What**
Add bounded idle/wall timeout handling to Claude Code provider streaming and terminate the child process tree on timeout, cancellation, parser error, or broken stream.

**Where**
- `src/providers/claude_code.rs`: `stream_cancellable`, `wait_for_child_after_stream`, `spawn_stdout_line_reader`, tests.
- Reuse `src/tools/process.rs::terminate_child_tree_and_wait`.

**Why**
Silent or wedged `claude -p --output-format stream-json` currently can hold a magi-code turn forever. Timeout must release caller and clean child process tree.

**Acceptance criteria**
- Fake Claude process that starts but emits no stdout returns deterministic timeout error.
- Timeout path calls process-tree termination; descendant marker test proves child tree does not keep running on Unix.
- Cancellation while Claude Code is active returns cancellation promptly and terminates child tree.
- Valid streaming JSON still emits assistant deltas and `Done` unchanged.
- Stderr remains bounded/redacted.

**Guardrails**
- Do not read Claude credential files or alter Claude Code auth behavior.
- Do not route API keys into Claude Code.
- Keep test timeout injection private/test-only; production constants remain local.

**Verification**
- `cargo test claude_code -- --nocapture`
- `cargo test claude_code_timeout_terminates_process_tree -- --nocapture`
- `cargo test claude_code_cancellation_terminates_process_tree -- --nocapture`

## Task 2 — Provider/subagent cancellation worker ownership

**What**
Make spawned provider/subagent workers owned and observable enough that cancellation paths cannot leave scheduler state unresolved or detached workers accumulating without bounds.

**Where**
- `src/providers/transport.rs`: `run_provider_header_wait_with_idle_timeout`, `stream_reader_with_idle_timeout`, worker spawn helpers/tests.
- `src/subagents/mod.rs`: `SubagentScheduler::spawn_worker`, `SubagentScheduler::run`, cancellation/stall tests.
- `src/agent/cancellation.rs` only if a tiny helper is needed.

**Why**
Detached workers make cancellation correctness hard to prove and can mask leaks/hangs behind channels disconnecting.

**Acceptance criteria**
- Provider header wait returns promptly on cancellation and does not block caller behind blocking `send()`/`read()` worker.
- Provider stream read timeout/cancel emits existing user-facing error categories; no raw body/credential leakage.
- Subagent scheduler owns worker handles or equivalent completion accounting; all started tasks finish, fail, or are marked canceled/stalled before output assembly.
- Parent cancellation propagates to prepared child tokens and no unstarted task is left as missing result.
- Existing subagent concurrency/depth limits remain unchanged.

**Guardrails**
- Do not introduce async runtime or unbounded channels.
- Do not block forever joining a worker that may be inside OS/network I/O; use existing reqwest wall timeout and explicit scheduler result accounting.
- Do not change provider response item ordering or subagent result JSON shape except if a missing-result bug is fixed with existing status fields.

**Verification**
- `cargo test providers::transport -- --nocapture`
- `cargo test subagents::tests::cancellation -- --nocapture`
- `cargo test subagents::tests::scheduler -- --nocapture`

## Task 3 — `--update` bounded process execution

**What**
Replace updater `Command::output()` with bounded stdout/stderr pipe readers and a finite updater timeout. Kill process tree on timeout.

**Where**
- `src/self_update.rs`: `run_cargo_install`, `CommandOutput`, updater tests.
- `src/tools/process.rs`: reuse existing bounded reader/termination helpers; expose `pub(crate)` helper only if needed.

**Why**
`cargo install` can emit unbounded output or hang; post-hoc truncation happens too late to protect memory/runtime.

**Acceptance criteria**
- Updater stdout/stderr are bounded while process runs, not after full collection.
- Timeout returns actionable sanitized error and terminates process tree.
- Existing success, up-to-date, non-zero status, SSH guidance, and redaction tests keep passing.
- Huge fake cargo output cannot allocate beyond configured bound; output says truncated.

**Guardrails**
- Do not change authenticated SSH install command.
- Do not add network tests.
- Do not leak tokens/URLs from cargo/git output.

**Verification**
- `cargo test self_update -- --nocapture`
- `cargo test updater_bounds_child_output -- --nocapture`
- `cargo test updater_timeout_terminates_process_tree -- --nocapture`

## Task 4 — TUI stale model catalog guard

**What**
Carry stale-cache state from model catalog aggregation into TUI model picker instead of hardcoding `stale: false`.

**Where**
- `src/model_catalog.rs`: `AggregatedCatalogForUi`, stale-cache fallback branches in `load_aggregated_catalog_with_models_dev`.
- `src/tui/mod.rs`: `open_model_picker`, `TuiEvent::ModelCatalog` tests.

**Why**
Mission Control currently can display stale cached model data as fresh. User may select unavailable/outdated models without warning.

**Acceptance criteria**
- `AggregatedCatalogForUi` exposes `stale: bool` or equivalent internal signal.
- Any provider stale-cache fallback sets aggregate stale true.
- TUI sends actual stale value to `CatalogForUi` and keeps notice text.
- Status text remains `model catalog loaded from stale cache` when stale.

**Guardrails**
- Do not make TUI own catalog semantics.
- Do not alter cache format unless a schema bump is unavoidable; stale is response metadata, not persisted state.
- Do not block TUI thread while loading catalogs.

**Verification**
- `cargo test model_catalog -- --nocapture`
- `cargo test tui::tests::model_catalog_stale_cache_sets_stale_status -- --nocapture`

## Task 5 — Supply-chain gate

**What**
Add a minimal repository supply-chain check and wire it into CI.

**Where**
- New `deny.toml` at repo root if no policy exists.
- `.github/workflows/ci.yml`: install/run `cargo deny check` in Rust checks.
- `Cargo.toml`/`Cargo.lock`: only if `cargo deny` reveals actionable direct dependency issue.

**Why**
CI currently catches compiler/test/clippy regressions but not advisories, duplicate-risk bans, disallowed sources, or license policy drift.

**Acceptance criteria**
- CI runs `cargo install cargo-deny --locked` and `cargo deny check` after checkout/toolchain setup.
- Policy checks advisories and registry/source trust at minimum.
- License/bans config is as strict as current dependency graph allows without speculative dependency churn.
- If local `cargo deny` unavailable, implementation documents exact install/check command and relies on CI install step.

**Guardrails**
- Do not replace dependencies in this task unless gate fails with high-confidence advisory/source/license issue.
- Do not add broad `skip` entries without reason comments.
- Keep release build behavior unchanged.

**Verification**
- `cargo deny check` if installed locally after config is added.
- `cargo check`
- CI dry readback: `.github/workflows/ci.yml` contains cargo-deny install/check steps.

## Task 6 — Session listing cold-start optimization

**What**
Remove full event allocation from session listing/activity ordering paths. Use file metadata where acceptable and streaming timestamp scan where exact latest event time is required.

**Where**
- `src/sessions/mod.rs`: `session_activity_time`, `latest_valid_event_timestamp`, `list`, `most_recent`, tests.
- `src/cli/mod.rs`: `--continue`/resume call sites if contract requires exact latest event time.
- `src/tui/sessions/` only if session picker still triggers full reads for list ordering.

**Why**
Cold start over many large JSONL session files should not deserialize every event just to list or continue sessions.

**Acceptance criteria**
- `session_activity_time` no longer calls `read_events_tolerant()` or builds `Vec<SessionEvent>`.
- Latest-event fallback uses `latest_event_timestamp_bounded()` or a forward streaming scan with O(1) retained events.
- UI/session listing paths use `list_metadata_activity()` where exact JSONL event timestamp is not required.
- `most_recent()` behavior remains deterministic with id tie-breaker.
- Malformed JSONL diagnostics remain available for explicit session read/replay paths.

**Guardrails**
- Do not silently skip corrupt lines in full replay paths.
- Do not change session file format.
- Do not add sidecar index/cache files for this repair.

**Verification**
- `cargo test sessions -- --nocapture`
- `cargo test continue_uses_most_recent_session_by_latest_event_timestamp -- --nocapture`
- Structural check: `rg -n "read_events_tolerant\(|read_events\(" src/sessions src/cli src/tui` and inspect remaining listing/startup calls.

## Task 7 — Streaming/tool-loop token projection optimization

**What**
Reduce repeated full-message tokenization during streaming and avoid cloning full provider requests for cache hits in tight tool-loop projection paths.

**Where**
- `src/agent/provider_stream.rs`: `ContextProjectionTracker`.
- `src/agent/mod.rs`: `RequestTokenProjectionCache`.
- `src/context/tokens.rs`: only if a small helper is needed for projected deltas/fingerprints.

**Why**
Large streaming responses and multi-iteration tool loops can repeatedly tokenize/clone accumulated data, causing avoidable CPU/memory overhead in active turns.

**Acceptance criteria**
- Streaming projection does not tokenize the entire accumulated assistant text every `RECOUNT_BYTES`; final exact projection remains correct before `Done`/tool transition.
- Token usage events remain monotonic enough for UI progress and still replaced by provider exact/partial usage when available.
- Request projection cache avoids storing/cloning the full `ProviderRequest` when a lightweight stable key/fingerprint is sufficient.
- Tests prove projection calls/bytes scale with deltas or bounded recount windows, not total accumulated text every time.

**Guardrails**
- Do not change provider-visible payloads.
- Do not claim exact token counts for streaming estimates when provider exact usage has not arrived.
- Do not add dependencies for hashing/token projection unless existing std/sha helpers are insufficient.

**Verification**
- `cargo test agent::provider_stream -- --nocapture`
- `cargo test context::tokens -- --nocapture`
- `cargo test request_token_projection_cache -- --nocapture`

## Task 8 — Native/pre-release dependency review

**What**
Review current dependency graph for native/build-script/proc-macro/pre-release risk and make only high-confidence repo-local changes.

**Where**
- `Cargo.toml`, `Cargo.lock`.
- `deny.toml` from Task 5.
- `.github/workflows/ci.yml` only if gate needs explicit target/tool setup.

**Why**
Native/build-script dependencies affect binary distribution and CI reproducibility; pre-release/0.x direct dependencies need intentional acceptance or replacement.

**Acceptance criteria**
- Dependency review evidence is recorded in the PR description or a status note on this plan, including commands run and accepted native/pre-1.0 risks.
- Capture current direct and transitive native/build-script/proc-macro surfaces with `cargo tree`/`cargo metadata` evidence.
- Direct pre-1.0 dependencies are either accepted with reason (`tachyonfx`, `fff-search` if still present) or replaced only when a maintained stable alternative exists and tests stay green.
- Native dependencies are not removed speculatively; any defer is explicit with reason.
- `deny.toml` includes targeted comments/skips for accepted risk, not silent broad allowance.

**Guardrails**
- Do not churn dependency versions without advisory/license/source evidence.
- Do not replace TUI/search dependencies as part of this repair unless they fail the supply-chain gate.
- Do not edit `Cargo.lock` by hand.

**Verification**
- `cargo tree -e features`
- `cargo tree -i cc` if `cc` remains in lockfile.
- `cargo tree -i git2` if `git2` remains in lockfile.
- `cargo deny check` if available.
- `cargo check`

## Task 9 — Low pedantic cleanup

**What**
Apply narrow clippy/pedantic cleanup in audited low-risk files and remove dead imports/exports surfaced by previous tasks.

**Where**
- `src/context/tokens.rs`
- `src/tools/browser.rs`
- `src/tools/fs.rs`
- `src/tools/fff.rs`
- Any files touched by Tasks 1–8 with new unused imports/allowances.

**Why**
Keep cleanup after correctness/dependency work so style edits do not obscure bug fixes.

**Acceptance criteria**
- No new broad `#[allow(...)]` attributes.
- Dead imports, dead helper functions, and obsolete exports touched by repair work are removed.
- Pedantic changes are readability-preserving; no clever rewrites.
- Existing tool schemas/output contracts remain unchanged.

**Guardrails**
- Do not run repo-wide style rewrites unrelated to audited files.
- Do not change public API solely to satisfy pedantic lint.
- Do not remove items without `rg` reference check.

**Verification**
- `cargo clippy --all-targets --all-features -- -D warnings`
- Optional targeted inspection: `cargo clippy --all-targets --all-features -- -W clippy::pedantic` and only fix audited low-risk items.
- `rg -n "allow\(dead_code\)|unused" src/context src/tools src/providers src/agent src/subagents src/tui`

## Final verification bundle

Run after all repair tasks:

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy --all-targets --all-features -- -D warnings
cargo deny check # if configured/installed; CI installs it after Task 5
```

## Risks / deferrals

- Provider blocking reads cannot be forcibly interrupted safely on all platforms; rely on reqwest wall timeout plus caller cancellation return, and never block caller waiting for an uninterruptible worker.
- Dependency replacement is deferred unless `cargo deny` or dependency review finds concrete advisory/license/source/native risk.
- Exact streaming token counts remain provider-owned; local projection stays estimate until provider usage arrives.

## Ready for implementation

YES
