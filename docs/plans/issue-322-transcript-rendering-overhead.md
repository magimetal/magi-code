# Issue #322 Transcript Rendering Overhead Fix Plan

## Objective

Reduce cumulative and per-character work in streamed thinking/assistant transcript paths without changing visible transcript semantics. Add deterministic before/after evidence for scaling, writes, and flushes. Closes #322 in the implementation PR.

## Documentation decisions

- PRD: skipped. Issue is an implementation-level performance repair with explicit acceptance criteria, not a new user-facing product surface.
- ADR: skipped. Keep existing blocking runtime, output-event contract, redaction boundary, and TUI ownership. No new subsystem, persistence format, or dependency is required.
- RFC: skipped. Existing code and issue define one narrow optimization path; unresolved measurement details belong in the focused regression harness, not governance docs.

## Prerequisites and repository evidence

- Observed: `gh auth status` passed for authenticated `magimetal` account.
- Observed: `git rev-parse --is-inside-work-tree` returned `true`; current branch is `issue-322`; worktree was clean.
- Observed: issue #322 is open, labeled `enhancement`, titled `Measure and reduce per-delta transcript rendering overhead`.
- Observed: `src/tui/state/output_events.rs::append_thinking_delta` appends to `active_thinking_text`, then sanitizes/reformats the full accumulated string on every delta.
- Observed: `src/cli/output.rs::assistant_delta` converts every borrowed `&str` to `String` before dispatching to `CliRenderer`.
- Observed: `src/output/renderers/rich.rs` writes each assistant/thinking Unicode scalar separately and flushes thinking output on every delta.
- Observed: `src/output/renderers/plain.rs` also flushes thinking output on every delta; assistant batching already uses `ASSISTANT_FLUSH_BYTE_THRESHOLD`.
- Observed: existing renderer tests already use a private `CountingWriter` in `src/output/renderers/plain.rs`; existing TUI tests cover split-secret thinking previews and authoritative reconciliation.
- Inferred: benchmark/check should extend existing unit-test infrastructure rather than add a dependency or binary. Cargo has no benchmark dependency configured.

## Implementation tasks

### 1. Add deterministic performance evidence first

- **What:** Add a small counting-writer/regression check for fixed representative text streamed with coarse and tiny chunks. Measure output equivalence, write calls/bytes, flush calls, and a work proxy for TUI thinking updates. Capture current baseline before optimization and after optimization in PR description.
- **Where:** Prefer focused tests under `src/output/renderers/cli.rs` or a shared renderer test module; add TUI scaling coverage beside existing tests in `src/tui/state/tests/activity.rs`. Reuse or relocate the existing test-only `CountingWriter` only if needed; do not add a benchmark crate.
- **Why:** Acceptance requires evidence that fixed text no longer scales quadratically and that writes/flushes materially decrease.
- **Acceptance criteria:** Fixed text streamed as 1-byte/many chunks produces identical sanitized output to larger chunks; tests expose pre-fix cumulative-work behavior or assert bounded/proportional work after fix; counts are deterministic and suitable for PR before/after reporting.
- **Guardrails:** Keep test data credential-free but include Unicode, multiline text, split redaction markers, and divergent authoritative completion. Do not make wall-clock thresholds the sole regression gate.
- **Verification:** Run focused test names with `cargo test ... --lib -- --nocapture` and record baseline/post-fix count output in PR body.

### 2. Make Mission Control thinking updates incremental

- **What:** Replace full-summary sanitize/reformat on each `ThinkingSummaryDelta` with incremental state updates. Preserve a streaming redaction/sanitization boundary across deltas, append only newly visible text to the active `thinking:` transcript row, and perform one authoritative sanitize/reconciliation at `ThinkingSummaryComplete`.
- **Where:** `src/tui/state/output_events.rs`: `append_thinking_delta`, `reconcile_active_thinking_summary`, `reconcile_thinking_summary`, stream-boundary cleanup; `src/tui/state/mod.rs` for any required active-thinking redactor state. Reuse `crate::output::StreamingRedactor` and existing transcript sanitization helpers rather than inventing a second redaction implementation.
- **Why:** Current full-string sanitization and replacement costs O(n) per delta, producing O(n²) total work for many small chunks.
- **Acceptance criteria:** Fixed text total update work is proportional to text size/chunk count, not cumulative text length; one active thinking transcript row remains; final authoritative text replaces or appends exactly according to current prefix/divergence rules; split secrets never appear in transcript; hard boundaries clear live buffers; cache invalidation remains correct.
- **Guardrails:** Preserve transcript ordering, `active_thinking_transcript_index` behavior, bounded transcript eviction/index normalization, Unicode/control sanitization, redaction boundaries, and divergent completion semantics. Do not persist TUI state or alter provider events.
- **Verification:** Add/adjust tests for 1-byte deltas, Unicode/multiline deltas, split secrets, empty/whitespace deltas, matching completion, suffix completion, divergent completion, and hard boundary followed by completion. Run focused `src/tui/state` tests.

### 3. Remove avoidable assistant delta ownership allocation

- **What:** Add a borrowed assistant-delta rendering path through the CLI sink/renderer so `&str` can reach the renderer without constructing an owned `OutputEvent::AssistantDelta` for every callback. Keep owned `OutputEvent` handling for general event dispatch and preserve the normalized event contract elsewhere.
- **Where:** `src/cli/output.rs::CliOutputSink::assistant_delta`; `src/output/renderers/cli.rs::CliRenderer`; renderer-specific assistant-delta methods in `src/output/renderers/plain.rs` and `src/output/renderers/rich.rs` as needed.
- **Why:** Current `text.to_string()` allocates for each borrowed assistant delta before the renderer can process it.
- **Acceptance criteria:** Normal CLI streaming output remains byte-equivalent, including redaction, indentation, ordering, tool boundaries, and completion behavior; focused test or instrumentation demonstrates no per-delta event-owned `String` allocation on this path.
- **Guardrails:** Do not change `OutputEvent` serialization, provider event ownership, session persistence, stdout/stderr routing, or assistant flush policy as part of this task. Do not duplicate rendering semantics between owned and borrowed paths; delegate both to one implementation.
- **Verification:** Run existing plain/rich redaction and ordering tests plus new borrowed-path equivalence test.

### 4. Batch renderer writes and reasoning flushes

- **What:** Replace rich renderer per-scalar formatted writes with contiguous writes split only where indentation/newline state requires it. Add bounded thinking flush accounting using the existing assistant threshold or a clearly named shared reasoning threshold; flush on newline/threshold, section transitions, tool events, completion, and finish. Apply same bounded policy to plain thinking output.
- **Where:** `src/output/renderers/rich.rs::write_assistant_visible`, `write_thinking_visible`, `render_thinking_delta`, `flush_thinking`; `src/output/renderers/plain.rs::render_thinking_delta` and related thinking flush helpers; shared constants in `src/output/renderers/mod.rs` if one threshold is used.
- **Why:** Formatted writes per Unicode scalar inflate write-call count, while flush-per-thinking-delta harms interactive throughput. Bounded flushing preserves visible latency without unbounded buffering.
- **Acceptance criteria:** Representative Unicode and multiline output is byte-equivalent; indentation after newlines is unchanged; redaction remains correct across delta boundaries; thinking flushes materially decrease for many small deltas; newline/threshold/section/completion boundaries still make output visible promptly.
- **Guardrails:** Do not split UTF-8 bytes; preserve Unicode scalar output and line state. Never delay tool/diagnostic/assistant section ordering. Do not use unbounded buffers or introduce async/background output. Keep assistant’s existing bounded flush behavior unless evidence requires a directly related correction.
- **Verification:** Extend `CountingWriter` to count write calls and flushes; test rich and plain renderers at 1-byte and larger chunk sizes. Run focused renderer tests.

### 5. Update changelog and implementation handoff artifacts

- **What:** Add one `CHANGELOG.md` Unreleased Fixed entry describing issue #322’s transcript rendering overhead reduction and preserved output/redaction behavior. Do not add benchmark numbers until implementation produces them.
- **Where:** `CHANGELOG.md` under `## [Unreleased]` / `### Fixed`.
- **Why:** Repository workflow requires changelog update before commit and performance change needs release traceability.
- **Acceptance criteria:** Entry references issue #322 and accurately describes shipped behavior; no secrets or unsupported measurements are documented.
- **Guardrails:** Do not rewrite historical entries or claim latency/scaling results not backed by recorded checks.
- **Verification:** Read changed changelog and include its path in commit/PR summary.

## Verification sequence

1. Re-read all changed files and inspect `git diff`.
2. Run focused TUI regression tests, likely `cargo test thinking_summary --lib` plus exact new incremental/scaling test names.
3. Run focused renderer tests, likely `cargo test renderer --lib` or exact rich/plain test names; include `-- --nocapture` for count evidence.
4. Run `cargo fmt --check`.
5. Run `cargo check`.
6. Run `cargo test --quiet`.
7. Run `cargo clippy -- -D warnings`.
8. If release-mode measurement is implemented, run the exact deterministic release command documented by the test/harness and record before/after counts; do not substitute a noisy wall-clock claim.
9. Confirm no secret-like test fixtures, tokens, or credentials entered output, logs, changelog, or PR.

## Commit, push, and PR sequence

- Update changelog and code only after focused checks pass; resolve all broader check failures before commit.
- Review recent commit style, create one focused commit referencing issue #322, then push current `issue-322` branch. Do not force-push.
- Create linked PR with `gh pr create`; title states transcript rendering overhead fix. Body must include `Closes #322`, issue acceptance mapping, changed files, deterministic before/after measurements, verification commands/results, and remaining risk.
- PR must explicitly state output byte equivalence cases: Unicode, multiline, redaction boundaries, and divergent completion; state that interactive flush policy remains bounded.

## Risks and unknowns

- Unknown: exact `StreamingRedactor` API may require a small state field or helper to support incremental thinking transcript appends without exposing held-back tails.
- Unknown: rich renderer contiguous-write implementation may need separate prefix/text/suffix writes for indentation; count improvement must be measured rather than assumed.
- Risk: changing thinking redaction from cumulative sanitization to streaming emission could expose split credentials or alter control-character handling if boundary tests are incomplete.
- Risk: too-large reasoning threshold could increase visible latency; newline, section, completion, and finish flushes are mandatory and count tests must cover threshold behavior.
- Risk: owned `OutputEvent` path and borrowed CLI path could diverge; both must share renderer logic and have output-equivalence coverage.

## Ready-for-implementation criteria

YES. Issue, prerequisites, target paths, scope boundaries, documentation decisions, acceptance criteria, focused regression strategy, broader Rust verification, changelog requirement, and commit/push/PR sequence are defined. Implementation executor must resolve noted API unknowns through local code inspection and tests, not by widening scope.
