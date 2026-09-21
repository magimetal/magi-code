# Issue 312 Plan: Replayable bounded session history

## Objective

Resolve [#312](https://github.com/magimetal/magi-code/issues/312): keep compacted sessions replayable without loading unbounded history; put real byte/line bounds on metadata, title, listing, and recent-context reads; preserve durable JSONL history without secret leakage.

## Evidence

- **Observed:** `src/context/replay.rs::build_conversation_replay_with_limits` calls `Session::read_events_tolerant_bounded`; `src/sessions/read.rs` rejects primary JSONL above 100,000 lines / 32 MiB before replay can use a later compaction checkpoint.
- **Observed:** `/compact` only appends a checkpoint (`src/compaction.rs`, `src/sessions/write.rs::record_session_compaction`). Original oversized JSONL remains primary, so later replay still hits its read limit.
- **Observed:** stale/missing metadata rebuild and `session_title_metadata` scan from file start with 100,000-line / 64-MiB limits (`src/sessions/metadata.rs`); `recent_events_context_report` already uses a 2-MiB tail window (`src/context/mod.rs`).
- **Observed:** metadata sidecars are non-authoritative and existing JSONL is authoritative under ADR-0037. ADR-0030 requires raw transcript preservation.
- **Inferred:** physical rotation is smaller and safer than segmentation/manifest routing: primary `<id>.jsonl` remains existing active-session format, replay sees one bounded file, and immutable archive JSONL preserves every historical event.

## Decision

Use **physical compaction with immutable history rotation**:

1. A successful `/compact` writes current active `<id>.jsonl` into a session-id-scoped archive under sessions root, then atomically replaces active `<id>.jsonl` with one valid compaction checkpoint carrying generated summary and `cutoff_event_count: 0`.
2. Future appends target new active JSONL. Repeated compaction archives each active generation and starts another bounded primary. Archives retain standard JSONL events, remain outside normal top-level session discovery, and are never provider replay input.
3. Rotation holds existing process-local and cross-process session locks. Archive copy and directory sync finish before atomic active-file replacement. Failure before replacement leaves old active JSONL usable; sidecar failure leaves JSONL usable and rebuildable.
4. Existing oversized legacy JSONL remains untouched. If it cannot be replayed within declared budget and has not already been rotated, return one bounded/redacted recovery diagnostic naming only operation and session-file category, state history is preserved, and direct user to `/new` plus inspection/backup of durable JSONL. Do not silently discard or synthesize old provider context.

This is a persistence-model change and materially refines ADR-0030. It needs an ADR before implementation. No PRD/RFC: bounded recovery bugfix has one selected design; no new product scope or open technical proposal remains.

## Tasks

### 1. Record physical-history decision and user-visible recovery contract

- **What:** Create ADR-0052 (next sequential number) documenting active JSONL rotation, archive layout/lifecycle, crash ordering, legacy oversized-session behavior, and relationship to ADR-0030/0037. Mark ADR-0030 superseded only if ADR policy requires it; otherwise add explicit refinement link. Update ADR index. Update session feature documentation and changelog.
- **Where:** `docs/adr/0052-physical-session-history-rotation.md`, `docs/adr/README.md`, `docs/features/sessions-context-cache.md`, `CHANGELOG.md` under `Unreleased > Fixed`.
- **Why:** Issue explicitly requires chosen physical-size strategy and migration/recovery documentation. ADR rubric requires persistent-storage decisions to be recorded.
- **Acceptance:** Docs state active `.jsonl` is replay source, archive JSONL is preserved audit history, archive data is not provider input, old oversized files are not rewritten silently, and recovery diagnostics contain no transcript/credential data. Changelog cites issue #312 and ADR.
- **Guardrails:** No PRD/RFC. Do not claim archive format as external public API. Do not expose session content, absolute session paths, credentials, tokens, provider bodies, or archive filenames in diagnostics.
- **Verification:** Read changed docs; `git diff --check`.

### 2. Add safe archive/rotation persistence primitives

- **What:** Add crate-private session-history paths and rotation routine. Under existing append locks, copy/sync active JSONL to validated id-scoped archive, atomically replace primary with serialized compaction event, sync directory, then refresh metadata. Keep current append redaction, rollback, and lock semantics intact.
- **Where:** `src/sessions/write.rs`, `src/sessions/manager.rs`, `src/sessions/metadata.rs`, `src/sessions/mod.rs`; extend `src/sessions/prune.rs` to remove verified archive history only after primary deletion succeeds under lock.
- **Why:** Bounds future replay physical I/O while retaining every raw historical event.
- **Acceptance:**
  - After successful compaction, top-level `<id>.jsonl` contains valid checkpoint plus only post-compaction events; replay reads no archive.
  - Archived JSONL byte-for-byte preserves pre-rotation durable history; top-level `SessionManager::list` and `most_recent` ignore archive files.
  - Archive copy failure leaves old active JSONL and metadata valid; active replacement failure never leaves an empty/truncated primary.
  - Metadata sidecar marker tracks replacement primary; stale/missing sidecar rebuild remains best-effort.
  - Pruning deletes archive history only for a successfully removed, validated primary session and never follows unvalidated ids/paths.
- **Guardrails:** No new dependency, no JSONL event schema break, no deletion/rewrite of archive history during rotation, no bypass of `Session::append_owned_batch`, `CrossProcessFileLock`, or process-local append lock. Keep archive directory outside top-level `.jsonl` discovery.
- **Verification:** Focused tests for successful rotation, append after rotation, repeated rotation, copy/replace failure recovery, concurrent append/rotation serialization, archive exclusion from listing, and prune cleanup. `cargo test --quiet sessions`.

### 3. Make compaction perform rotation only after summary generation succeeds

- **What:** Change compaction persistence so `compact_session_with_provider` generates and validates summary from bounded active-session snapshot, then invokes physical rotation instead of merely appending a checkpoint. Preserve current provider/model validation and cancellation behavior.
- **Where:** `src/compaction.rs`, `src/sessions/write.rs::record_session_compaction`, `src/sessions/metadata.rs::{CompactionCheckpoint,validate_compaction_checkpoint}`, focused tests in `src/compaction.rs` and `src/context/tests/replay.rs`.
- **Why:** Current append-only checkpoint leaves primary file physically oversized and unreplayable.
- **Acceptance:**
  - Successful `/compact` preserves provider replay semantics: one latest summary first, then ordered post-compaction user/assistant/tool records.
  - Checkpoint in rotated primary validates with `cutoff_event_count = 0`; legacy append-only checkpoints continue to validate/replay unchanged.
  - Failed/cancelled summary generation does not rotate, archive, or mutate active JSONL.
  - A rotated active JSONL always fits replay limits immediately after rotation; subsequent oversized active suffix has deterministic bounded failure rather than unbounded allocation.
- **Guardrails:** Do not make compaction automatic. Do not make archive history provider-visible. Do not accept malformed checkpoint summary/provider/model. Do not weaken secret redaction or user-triggered compaction semantics.
- **Verification:** Existing compaction and replay-boundary tests plus new physical-rotation tests: `cargo test --quiet compaction`; `cargo test --quiet context::tests::conversation_replay_uses_latest_valid_compaction_as_hard_boundary`; `cargo test --quiet context::tests::conversation_replay_repeated_compaction_uses_only_latest_summary_and_suffix`.

### 4. Unify bounded read outcomes and legacy oversized recovery diagnostics

- **What:** Define crate-private read limits/outcomes by operation (`replay`, `metadata`, `title`, `recent-context`) and use bounded byte/line readers rather than whole-file reads where each operation only needs a tail/small metadata result. Make budget exceedance a typed, capped, redacted diagnostic outcome consumable by callers.
- **Where:** `src/sessions/read.rs`, `src/sessions/metadata.rs`, `src/context/replay.rs`, `src/context/mod.rs`, and `src/agent/subdir_instructions.rs` only where it consumes session history.
- **Why:** Current independently implemented scans reject or surface paths differently; a file-size precheck alone does not define bounded diagnostics or all allocation behavior.
- **Acceptance:**
  - Replay loads only bounded active JSONL and returns one actionable legacy-over-limit diagnostic/error without transcript bytes or secrets.
  - Metadata/listing/title reads apply declared byte/line budgets; valid sidecar avoids JSONL scan; missing/stale oversized sidecar rebuild yields bounded sanitized diagnostic and does not make unrelated session listing fail.
  - Recent-context retains existing 2-MiB tail behavior and uses same capped diagnostic rules.
  - Diagnostic text identifies operation plus safe session-file category/short id at most; no full JSONL line, raw malformed payload, provider body, credential, archive path, or unbounded error chain leaks.
- **Guardrails:** Do not change strict `read_events()` audit semantics without an explicit caller need. Do not use `BufRead::lines()` on an unbounded line before applying per-operation budget. Do not make metadata authoritative or use archive JSONL for normal replay/list/title paths.
- **Verification:** Add oversized legacy replay, metadata/list/title, malformed-line redaction, diagnostic-cap, and recent-tail tests. `cargo test --quiet sessions`; `cargo test --quiet context`.

### 5. Cover TUI/session-switch boundary and remove obsolete paths

- **What:** Verify session picker/switch paths honor bounded replay behavior and surface compact recovery error without partially switching state. Remove imports/helpers made obsolete by shared bounded-read API.
- **Where:** `src/tui/sessions/commands.rs` only if shared API changes its existing bounded switch load; `src/sessions/read.rs`, `src/sessions/metadata.rs`, `src/context/replay.rs` imports/tests.
- **Why:** Mission Control directly loads bounded event history after metadata selection; an oversized session must fail safely, not leave partial UI state or a divergent limit policy.
- **Acceptance:** TUI session switch leaves prior session/UI state intact on bounded recovery error; valid rotated session loads normally; no dead imports, unused exports, or duplicate limit constants remain.
- **Guardrails:** No TUI redesign. Keep existing `SESSION_SWITCH_MAX_EVENTS`/`SESSION_SWITCH_MAX_BYTES` contract unless shared policy replaces it with equivalent declared limits.
- **Verification:** Relevant `src/tui/sessions/commands.rs` tests; `cargo test --quiet tui`; compiler/clippy clean.

### 6. Final verification and delivery

- **What:** Re-read all changed files, run focused tests then standard Rust checks, update changelog, commit, push current `issue-312` branch, and open linked PR.
- **Where:** Changed files, `CHANGELOG.md`, current branch `issue-312`, GitHub PR.
- **Why:** Issue-fix workflow requires evidence before commit and PR must close issue.
- **Acceptance:** Working tree contains only intended changes; commit follows recent `fix:` pattern; push succeeds; PR body includes `Closes #312`, physical-rotation/migration summary, files changed, and exact verification results.
- **Guardrails:** Do not commit before verification evidence. Do not print credentials. Do not alter branch/worktree setup. Do not claim checks not run.
- **Verification:**
  ```sh
  cargo fmt --check
  cargo test --quiet sessions
  cargo test --quiet context
  cargo test --quiet compaction
  cargo test --quiet
  cargo check
  cargo clippy -- -D warnings
  git diff --check
  cargo run --bin magi-code -- --help
  ```
  Then `git status --short`, `git diff --check`, `git push origin issue-312`, and `gh pr create` with `Closes #312`.

## Risks / Unknowns

- **Risk:** Copy-then-replace rotation temporarily duplicates large history. This preserves durability and avoids a missing primary, but may fail for low disk space. Return bounded operation diagnostic and leave active file unchanged.
- **Risk:** Archive cleanup broadens pruning. Delete only id-scoped archive after primary deletion succeeds under same session lock; never recursive-delete unvalidated path input.
- **Risk:** Existing oversized legacy files without usable checkpoint cannot regain exact provider context within finite replay budget. Preserve file and give explicit recovery behavior; do not invent a lossy summary silently.
- **Unknown:** Exact archive path naming should be settled in ADR before code. It must stay outside root discovery and be derivable from validated session id.
- **Unknown:** ADR policy may require ADR-0030 status change rather than a refinement link; decide in document task using `docs/adr/README.md` revision policy.

## Prerequisites

- **Observed:** Repository check passed (`git rev-parse --is-inside-work-tree` → `true`); current branch is `issue-312`; working tree was clean during planning.
- **Observed:** `gh auth status` passed for authenticated `magimetal` account; repository is `magimetal/magi-code`; origin uses SSH.
- **Observed:** Issue #312 is open, labeled `bug`, and has no issue-linked commits in current history.

## Documentation Decision

- **PRD:** Skipped. Existing-session recovery/performance bugfix; no new product surface.
- **RFC:** Skipped. Physical rotation selected; no remaining proposal gate.
- **ADR:** Required during execution: persistence model and ADR-0030 behavior materially change. Current planning-only scope does not author ADR.

## Implementation Readiness

Ready after ADR decision task confirms archive naming and ADR-0030 relationship. No production code, tests, configuration, or current branch state changed by this planning phase.
