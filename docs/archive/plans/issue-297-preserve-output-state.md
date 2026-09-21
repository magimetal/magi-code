# Issue 297 — Preserve Lifecycle and Authoritative Output State

## Objective

Resolve [#297](https://github.com/magimetal/magi-code/issues/297): prevent compaction lifecycle loss under TUI channel pressure, preserve authoritative thinking completion in plain output, stop experimental TUI2 from accepting unused execution configuration, and truncate workspace rows by terminal cell width.

## Scope and documentation decision

- **PRD:** skipped. Bugfix restores display/runtime truth; no new product capability.
- **RFC:** skipped. Existing event, renderer, CLI validation, and Unicode dependencies provide one bounded implementation path.
- **ADR:** skipped. No durable schema, dependency, async-runtime, or architecture-boundary change. TUI2 remains display-only.
- **Out of scope:** general TUI redesign, starting provider runs from TUI2, TUI focus/layout persistence, provider/session JSONL changes, new dependencies.

## Observed

- `src/tui/controller/app/compaction.rs` drops every compaction `Started`, `FinalPreview`, and `Finished` activity event with ignored `try_send` results. `src/tui/mod.rs::send_critical` defines bounded critical delivery for final state.
- `src/tui/worker.rs::send_completion` already stores terminal worker result for fallback reconciliation, but `WorkerFinalEvent::CompactionFinished` has no activity-terminal data. If activity events drop, `apply_worker_final_event` can restore transcript/status but not Activity Tree terminal state.
- `src/output/renderers/plain.rs::render_thinking_complete` emits only a completion suffix. A divergent authoritative completion therefore leaves displayed streaming content unreconciled.
- `src/tui2/mod.rs` discards `TuiSessionConfig` runtime/session fields, drains all `TuiEvent` variants without state application, and owns an unused `RuntimeBridge`/`Tui2OutputSink`. `src/cli/mod.rs` still loads runtime configuration and creates a session before calling it.
- `src/tui2/workspace.rs::WorktreeItem::render` truncates by scalar count. Project already depends directly on `unicode-width` and `unicode-segmentation`; `src/tui/state/activity_state.rs` demonstrates width-safe grapheme truncation.

## Implementation tasks

### 1. Make compaction terminal lifecycle authoritative

**What**

- Represent compaction terminal display data alongside `WorkerFinalEvent::CompactionFinished`: stable activity id, terminal status, metadata, and redacted optional final preview.
- In compaction worker, send `Started` through critical delivery when possible, keep preview best-effort only, and build one authoritative terminal record for every success, empty-summary, cancellation, and error path before `send_completion`.
- Apply that terminal record from both normal `TuiEvent::RunFinished` handling and worker-outcome fallback. If `Started` never reached UI, synthesize/reconcile a `Compaction` node before applying final preview/status so it never degrades to `Diagnostic`.
- Preserve ordering: `Started` precedes any preview; terminal reconciliation sets the same activity id to `Success`, `Failed`, or `Canceled`; completion status/transcript behavior remains unchanged.

**Where**

- `src/tui/controller/app/compaction.rs`
- `src/tui/worker.rs`
- `src/tui/controller/drain.rs`
- `src/tui/state/activity_state.rs` only if a focused terminal reducer is needed
- `src/tui/tests.rs`, `src/tui/worker.rs` tests

**Why**

Final compaction truth must survive a full bounded channel. Dropped preview text may reduce immediacy but must not leave a running activity or omit completed/failed/canceled outcome.

**Acceptance criteria**

- Saturating activity queue cannot prevent one compaction node from reaching terminal status.
- Success keeps redacted summary preview; empty result ends `Failed` with no-checkpoint metadata; cancellation ends `Canceled`; non-cancel error ends `Failed` with redacted error preview.
- Fallback after failed `send_completion` rebuilds transcript/status and compaction Activity Tree state without duplicate activity nodes.
- No blocking/unbounded channel, extra worker, or TUI-specific session persistence is introduced.

**Verification**

- Add deterministic bounded-channel tests covering dropped preview, queued saturation, normal terminal composite event, and worker-outcome fallback.
- `cargo test --quiet compaction_activity`
- `cargo test --quiet compaction_finished`
- `cargo test --quiet apply_worker_final_event_records_compaction`

### 2. Reconcile divergent authoritative thinking in plain renderer

**What**

- Retain streaming thinking fast path when authoritative completion starts with emitted redacted text.
- When it differs, write a clearly delimited authoritative replacement/supersession block after streamed content rather than silently emitting an empty suffix.
- Keep redaction at both streaming and authoritative boundaries; preserve newline/flush state so subsequent assistant/tool output remains separated.

**Where**

- `src/output/renderers/plain.rs`

**Why**

Terminal `ThinkingSummaryComplete` is authoritative. Current prefix-only logic makes CLI transcript show stale streamed reasoning with no indication final summary differs.

**Acceptance criteria**

- Matching prefix output remains suffix-only with one thinking block.
- Streamed `A` followed by authoritative `B` visibly identifies `B` as authoritative; stale `A` is not presented as final truth.
- Divergent output and replacement text remain redacted, line-delimited, and flushed.

**Guardrails**

- Do not buffer all thinking until completion or change `OutputEvent`/provider/session contracts.
- Do not expose raw secret material in mismatch diagnostics.

**Verification**

- Add renderer unit tests for exact-prefix suffix, divergent replacement, and redacted divergent completion.
- `cargo test --quiet plain_renderer`

### 3. Make TUI2 explicitly workspace-only

**What**

- Change `--tui-experimental` help/README wording to state it is workspace-only and provider/session execution is unavailable.
- In CLI validation, reject provider/runtime-only flags for experimental mode: `--provider`, `--model`, `--api-key`, `--continue`, `--resume`, and `--no-session`, using usage errors that direct users to `--tui` for agent execution.
- Dispatch experimental TUI before runtime config/auth/skill/session construction. Pass only `McPaths` (after normal TTY and runtime-directory setup) to TUI2.
- Simplify `src/tui2/mod.rs` to own only workspace-shell data: remove its unused event channel, event-drain no-op, `RuntimeBridge`, and `Tui2OutputSink` imports/types. Keep workspace selector, persistence, tab navigation, and terminal lifecycle intact.

**Where**

- `src/cli/mod.rs`
- `src/cli/validation.rs`
- `src/tui2/mod.rs`
- `src/cli/mod.rs` tests
- `README.md`

**Why**

TUI2 currently implies readiness by accepting and constructing runtime/session data that it intentionally discards. Explicit CLI rejection and a workspace-only boundary prevent false execution state without duplicating stable Mission Control.

**Acceptance criteria**

- `magi-code --tui-experimental` opens workspace shell without loading provider config or creating a session.
- Each rejected runtime flag returns usage error naming `--tui-experimental` and directs execution to `--tui`.
- TUI2 contains no unused runtime output sink or ignored `TuiEvent` match.
- README/help describe experimental scope accurately.

**Guardrails**

- Do not begin provider execution from TUI2.
- Do not persist tab/focus/layout state or credentials in `workspaces.json`.
- Do not change stable `--tui` behavior.

**Verification**

- Extend CLI parser/validation tests for every rejected experimental-only runtime flag and unchanged `--tui` acceptance.
- `cargo test --quiet tui_experimental_launch`
- `cargo test --quiet clap_definition_is_valid`
- `cargo run --bin magi-code -- --help` and inspect experimental help text.

### 4. Truncate TUI2 worktree rows by display width

**What**

- Replace `chars().count()`/`take()` in `WorktreeItem::render` with a local display-width truncation helper using `UnicodeSegmentation::graphemes(true)` and `UnicodeWidthStr::width`.
- Return empty text at zero width; otherwise reserve one terminal cell for ellipsis when truncation occurs and never emit text wider than list row. Handle narrow widths without underflow.
- Add focused helper tests for ASCII, CJK, combining marks, ZWJ emoji, and narrow columns.

**Where**

- `src/tui2/workspace.rs`

**Why**

Ratatui buffer positions are terminal cells, not Unicode scalar positions. Scalar truncation permits wide glyph overflow and can split visible grapheme clusters.

**Acceptance criteria**

- Produced row text width is at most requested width for ASCII, CJK, combining, and emoji fixtures.
- No test fixture emits replacement characters or splits a grapheme cluster.
- Existing ASCII truncation still ends in `…` when it truncates.

**Guardrails**

- Reuse existing direct Unicode dependencies; do not add dependencies or modify worktree discovery/persistence.
- Keep text styles and selected-row painting unchanged.

**Verification**

- `cargo test --quiet tui2::workspace`
- Add/run exact workspace truncation test names.

### 5. Finish release workflow after code verification

**What**

- Re-read all changed files and remove unused imports/types/exports created by Tasks 1–4.
- Add a concise `CHANGELOG.md` `Unreleased / Fixed` entry referencing issue #297.
- Commit only verified changes using local commit style, push current `issue-297` branch, then open linked PR with `Closes #297`, scope summary, and actual verification results.

**Where**

- Changed source/tests, `CHANGELOG.md`, Git/GitHub current branch.

**Why**

Issue-fix workflow requires changelog, evidence-backed commit, remote branch, and linked PR closure.

**Acceptance criteria**

- Working tree contains only intended issue files before commit.
- Commit message follows recent conventional style and changelog names user impact.
- PR body contains `Closes #297`; PR URL is reported.

**Guardrails**

- Never commit provider credentials, session data, or generated local state.
- Do not push or create PR until all required checks pass.

**Verification**

```sh
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy --all-targets --all-features -- -D warnings
git diff --check
git status --short
gh pr create --base main --head issue-297 --fill --body "Closes #297\n\n<verified summary and checks>"
```

## Risks and controls

- **Channel saturation:** final event delivery can time out. Keep terminal state in `WorkerOutcomeState` and make fallback apply same compaction activity reducer.
- **Duplicate lifecycle application:** normal composite-event and fallback paths must be mutually exclusive via existing `final_event_sent`/`outcome_reconciled` bookkeeping; tests must assert one node.
- **Authoritative thinking redaction mismatch:** compare the redacted emitted buffer to redacted completion; never use unredacted source text for reconciliation display.
- **CLI contract change:** experimental mode rejects formerly ignored flags. This is intentional correctness; document it and test stable `--tui` separately.
- **Unicode cell width:** `unicode-width` behavior is terminal-width policy; exact ZWJ rendering varies by terminal. Bound helper output by same width API used by project and test grapheme integrity.

## Final acceptance matrix

- Compaction terminal Activity Tree state cannot be lost under channel pressure.
- Plain CLI distinguishes divergent authoritative thinking completion.
- Experimental TUI is visibly and structurally workspace-only; no phantom runtime/session setup.
- TUI2 worktree labels fit terminal cell budget without splitting graphemes.
- Focused regression tests plus `cargo fmt --check`, `cargo check`, `cargo test --quiet`, and strict all-target Clippy pass before commit.
- Changelog, commit, push, and linked `Closes #297` PR follow only after verified implementation.
