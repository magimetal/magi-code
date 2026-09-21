# Herdr Follow-Up Turn Status Regression Plan

## Objective

Fix Herdr status reporting so every primary user turn reports `working` at start and returns to `idle` on assistant completion, including follow-up turns in the same magi-code process.

## Evidence Snapshot

- **Observed:** `src/agent/mod.rs::run_print_with_tools_streaming_output_cancellable` creates `HerdrTurnReporter::start(...)` for each non-subagent `AgentRunRequest`, emits `working/thinking` at turn start, and calls `herdr_turn.done()` before the normal completion break.
- **Observed:** `src/agent/tool_lifecycle.rs::run_tool_lifecycle` reports `working/tool` through the same turn reporter when tools start.
- **Observed:** `src/agent/runner.rs::run_provider_once_streaming` creates a new `HerdrReporter` from env/settings on every provider run.
- **Observed:** `src/herdr.rs::HerdrReporter::new_with_transport` initializes `seq` to `AtomicU64::new(1)` for every reporter instance.
- **Observed:** Herdr accepts hook reports only when `seq` is strictly newer for the same source: `repos/herdr/src/terminal/state.rs::accept_hook_report` rejects `seq <= last_seq`.
- **Inferred:** First magi-code turn sends accepted `seq` values like 1 (`working`) then 2 (`idle`). Follow-up turn creates a fresh reporter and sends `seq = 1`, which Herdr rejects as stale, so visible state stays idle instead of returning to working.
- **Unknown:** Exact user surface is likely Mission Control or shell follow-up turns, but shared runner behavior makes fix apply to all primary follow-up turns.

## Documentation Decision

- PRD: skipped. Bugfix restores existing documented Herdr lifecycle behavior; no new product scope.
- ADR: skipped. No architecture, persistence, dependency, config, protocol, or public API change required.
- RFC: skipped. Root cause has one direct fix; no unresolved design choice needs review.

## Implementation Tasks

### 1. Make Herdr sequence process-monotonic

- **What:** Change Herdr lifecycle `seq` allocation from per-reporter counter to process-wide monotonic counter.
- **Where:** `src/herdr.rs`
  - `static NEXT_REPORT_ID`
  - `HerdrReporter { seq: Arc<AtomicU64>, ... }`
  - `HerdrReporter::new_with_transport`
  - `HerdrReporter::report`
- **Why:** Herdr rejects non-increasing `seq` values for a source. New reporter instances per follow-up run must still produce strictly increasing `seq` values.
- **Acceptance criteria:**
  - Two separately constructed `HerdrReporter` instances produce strictly increasing `params.seq` values for same source.
  - Cross-reporter monotonicity test asserts both reports use `params.source == "custom:magi-code"`, because Herdr sequence rejection is keyed by source.
  - Existing same-reporter sequence behavior remains increasing.
  - `id` generation remains unique and unrelated to state ordering.
- **Guardrails:**
  - Do not broaden Herdr protocol or add fields.
  - Do not remove `seq`; Herdr rejects unsequenced follow-up reports once source has a sequence.
  - Do not persist sequence to disk; process-level monotonic sequence is enough for in-process follow-up turns.
  - Do not change messages, states, `source`, `agent`, socket path resolution, env/settings gating, or best-effort error handling.
- **Verification:**
  - Add/adjust `src/herdr.rs` unit test proving fresh reporters produce `seq` values `n` then `n+1` or at least second > first.
  - Run `cargo test herdr`.

### 2. Preserve lifecycle wiring and subagent suppression

- **What:** Keep existing turn lifecycle points intact; verify no accidental behavior change while editing sequence storage.
- **Where:**
  - `src/agent/mod.rs::HerdrTurnReporter::start` usage near run start
  - `src/agent/tool_lifecycle.rs::run_tool_lifecycle`
  - `src/agent/tests.rs::herdr_primary_lifecycle_reports_thinking_tool_done_in_order`
  - `src/agent/tests.rs::herdr_subagent_invocation_reports_nothing_even_with_parent_reporter`
- **Why:** Regression is ordering/sequence, not missing lifecycle callbacks. Preserving lifecycle prevents initial-turn breakage.
- **Acceptance criteria:**
  - Primary turn still reports `working/thinking`, optional `working/tool`, then `idle/done`.
  - Subagent invocation still reports nothing even if parent reporter exists.
  - Follow-up turn with a newly constructed reporter would no longer be stale in Herdr because `seq` is newer.
- **Guardrails:**
  - Do not move Herdr reporting into TUI-only code.
  - Do not pass parent Herdr reporting into subagents.
  - Do not change provider request, session JSONL, stdout/stderr, or TUI event semantics.
- **Verification:**
  - Run `cargo test herdr_primary_lifecycle_reports_thinking_tool_done_in_order herdr_subagent_invocation_reports_nothing_even_with_parent_reporter` if Cargo accepts multiple filters; otherwise run targeted tests separately or use `cargo test herdr`.

### 3. Remove touched dead code

- **What:** Remove any imports/fields made unused by replacing per-reporter sequence storage.
- **Where:** `src/herdr.rs`
- **Why:** Avoid dead `Arc<AtomicU64>` sequence field/imports after switch to static sequence allocation.
- **Acceptance criteria:**
  - No unused import/field warnings from touched Herdr code.
  - `HerdrReporter` still derives/clones correctly for existing call sites.
- **Guardrails:**
  - Do not delete test-only recording transport or socket abstraction; current tests depend on them.
- **Verification:**
  - `cargo check`
  - `cargo fmt --check`

## Suggested Fix Shape

- Add `static NEXT_REPORT_SEQ: AtomicU64 = AtomicU64::new(1);` in `src/herdr.rs`.
- Remove `seq: Arc<AtomicU64>` from `HerdrReporter` if no longer needed.
- In `HerdrReporter::report`, allocate `let seq = NEXT_REPORT_SEQ.fetch_add(1, Ordering::Relaxed);`.
- Keep `NEXT_REPORT_ID` for JSON-RPC request ids.
- Add unit helper in tests to parse `params.seq` and `params.source` from recorded lines.
- In the cross-reporter regression test, assert both sources are `custom:magi-code` and second `seq` is greater than first.

## Verification Commands

```bash
cargo test herdr
cargo check
cargo fmt --check
```

Optional narrow checks after test name confirmed:

```bash
cargo test herdr_sequence_is_process_monotonic_across_reporters
cargo test herdr_primary_lifecycle_reports_thinking_tool_done_in_order
cargo test herdr_subagent_invocation_reports_nothing_even_with_parent_reporter
```

## Risks / Unknowns

- **Risk:** Static sequence counters make exact `seq` values order-dependent across tests. Avoid tests asserting fixed absolute seq values after first call; assert relative monotonicity.
- **Risk:** `NEXT_REPORT_ID` and new `NEXT_REPORT_SEQ` both use `Relaxed`; acceptable because only uniqueness/monotonic fetch order is needed, not memory synchronization.
- **Unknown:** If a new magi-code process in same Herdr pane starts after previous process, sequence resets. Existing report says regression happens on follow-up turns in same session/process, so process-global counter fixes reported scope without persistence.

## Ready For Implementation

YES
