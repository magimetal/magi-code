# Verified Rust Findings Fix Plan

## Objective

Fix verified Rust audit findings for compaction session snapshots and context-cache file fingerprints, then update changelog, commit, push, and open PR.

## Observed Facts

- `src/compaction.rs` currently reads `run.session.read_events_tolerant()?.events.len()` before building compaction replay.
- `build_compaction_request()` calls `build_conversation_replay(Some(session))`, causing a second JSONL read with bounded replay limits.
- `src/context/replay.rs` bounded replay exists through `build_conversation_replay_with_limits()` and `Session::read_events_tolerant_bounded()`.
- Compaction checkpoints persist `cutoff_event_count`, but replay currently starts after checkpoint `event_index + 1`, so appends between snapshot and checkpoint append can be hidden by the later checkpoint event.
- `src/context/cache.rs` uses `stable_hash()` from `src/hash.rs` for `FileFingerprint.content_hash`; final cache key is SHA-256, but fingerprint component is 64-bit non-cryptographic.
- `sha2` already exists in `Cargo.toml`; no dependency needed.

## Documentation Decision

- PRD: skipped. Bug/security hardening restores intended persistence/cache behavior; no new product surface.
- ADR: skipped. Uses existing session replay/checkpoint and SHA-256 dependency architecture.
- RFC: skipped. One clear repair path; no unresolved design choice.

## Tasks

### 1. Build compaction request from one bounded session snapshot

- **What:** Replace the unbounded pre-read and second replay read in compaction with one bounded tolerant snapshot used for both request construction and `cutoff_event_count`.
- **Where:** `src/compaction.rs`; add a small helper near `build_compaction_request()` and expose a replay-from-events helper from `src/context/replay.rs` through `src/context/mod.rs` as `pub(crate)`.
- **Helper contract:** `build_conversation_replay_from_events(session_id: &str, events: &[SessionEvent]) -> ConversationReplay` must not read from disk; it must share checkpoint/builder logic with `build_conversation_replay_with_limits()` so snapshot replay cannot drift.
- **Why:** Prevents unbounded JSONL materialization and ensures compaction summary input exactly matches persisted cutoff count.
- **Acceptance criteria:**
  - `compact_session_with_provider()` no longer calls `read_events_tolerant()`.
  - Compaction uses `read_events_tolerant_bounded(...)` limits equivalent to normal replay.
  - Request replay items and cutoff count come from the same `Vec<SessionEvent>` snapshot.
  - Existing compaction prompt/replay/tool behavior remains unchanged for normal sessions.
- **Guardrails:**
  - No new dependency.
  - Do not widen provider request shape or tool behavior.
  - Do not hold a session append lock across provider streaming unless snapshot approach proves insufficient.
- **Verification:**
  - Add/update unit test in `src/compaction.rs` proving provider request excludes an event appended after snapshot construction while checkpoint cutoff equals snapshot length.
  - Run `cargo test compaction_request_uses_prompt_replay_tool_items_and_no_tools`.

### 2. Make compaction replay honor `cutoff_event_count`

- **What:** Change latest checkpoint replay boundary from `checkpoint.event_index + 1` to `checkpoint.cutoff_event_count`, with validation that cutoff is not greater than checkpoint event index or total event count.
- **Where:** `src/context/replay.rs`; checkpoint validation stays in `src/sessions/mod.rs` unless extra diagnostics need event slice context.
- **Why:** If other events append while provider summarizes the earlier snapshot, the checkpoint event lands after those unsummarized events. Replaying from `cutoff_event_count` preserves those concurrent events instead of hiding them behind the checkpoint.
- **Acceptance criteria:**
  - Summary represents events before cutoff.
  - Events from cutoff up to checkpoint event are replayed normally.
  - The compaction event itself remains ignored as local replay metadata.
  - Malformed checkpoints with impossible cutoff are ignored with bounded diagnostic.
- **Guardrails:**
  - Preserve existing valid historical checkpoints where `cutoff_event_count == event_index`.
  - Do not change JSONL schema version unless unavoidable.
  - Do not expose compaction summary secrets; keep existing sanitization.
- **Verification:**
  - Add replay test in `src/context/tests` for `summary + concurrent user event + compaction checkpoint` where concurrent event remains provider-visible.
  - Add malformed cutoff test if validation added.
  - Run `cargo test context::tests::conversation_replay_uses_latest_valid_compaction_as_hard_boundary`.

### 3. Migrate file fingerprint content hash to SHA-256

- **What:** Replace `stable_hash(&content)` in `FileFingerprint::from_path()` with existing `Sha256` digest and store lowercase hex string in `content_hash`. Keep unrelated `stable_hash` uses that are not cache file fingerprints.
- **Where:** `src/context/cache.rs`, `src/hash.rs`, `src/lib.rs`.
- **Why:** Removes 64-bit non-cryptographic collision surface from context-cache file fingerprint material while keeping final key SHA-256.
- **Acceptance criteria:**
  - `FileFingerprint.content_hash` is deterministic lowercase 64-char SHA-256 hex.
  - `ContextCache::key_for_material()` includes SHA-256 fingerprint material.
  - `src/context/cache.rs` no longer imports or calls `stable_hash`.
  - Keep `src/hash.rs` and `mod hash;` if non-cache call sites remain, such as TUI transcript cache markers.
  - No new dependency; reuse `sha2` and existing `hex::lower_hex`.
- **Guardrails:**
  - Accept public `FileFingerprint.content_hash` type change only if needed; document in changelog under `Changed` or `Fixed`.
  - Do not alter `ContextCache` key validation: still 64 lowercase hex chars.
  - Do not read files more than current `from_path()` already does.
- **Verification:**
  - Add/update `src/context` cache test asserting known content SHA-256 fingerprint and changed cache key when file content changes.
  - Run targeted context cache tests.
  - Review with `ffgrep "stable_hash" src` and confirm `src/context/cache.rs` has no `stable_hash` import/use while unrelated TUI markers may remain.

### 4. Update changelog

- **What:** Add `CHANGELOG.md` Unreleased entry.
- **Where:** `CHANGELOG.md` under `## [Unreleased]`, likely `### Fixed`.
- **Why:** User requested changelog update before commit/PR.
- **Acceptance criteria:**
  - Notes mention bounded single-snapshot compaction replay/cutoff behavior.
  - Notes mention SHA-256 context-cache file fingerprints.
- **Guardrails:**
  - Keep current changelog style: concise bullets, grouped sections.
  - Do not modify version metadata.
- **Verification:**
  - Manual read of `CHANGELOG.md` diff.

### 5. Run verification gates

- **What:** Run focused tests first, then broader Rust checks.
- **Where:** Repository root.
- **Why:** Proves bug repairs and catches API/type fallout.
- **Acceptance criteria:** all commands pass or failures are reported with exact blocker.
- **Guardrails:**
  - Use `cargo test --quiet` for full suite per repo guidance.
  - Do not suppress clippy warnings.
- **Verification sequence:**
  1. `cargo test compaction --quiet`
  2. `cargo test context::tests --quiet`
  3. `cargo fmt --check`
  4. `cargo check`
  5. `cargo clippy -- -D warnings`
  6. `cargo test --quiet`

### 6. Review implementation changes before git operations

- **What:** Review diff for correctness, scope, dead code, and verification evidence.
- **Where:** `git diff`, changed source/tests/changelog.
- **Why:** User requested orchestrated plan and implementation/review before PR.
- **Acceptance criteria:**
  - No `stable_hash` reference remains in context-cache fingerprint code; any remaining `stable_hash` uses are verified unrelated to file fingerprint/cache keys.
  - No unrelated files staged.
  - Tests cover each verified finding.
- **Guardrails:**
  - Do not commit if verification has untriaged failures.
  - Do not include secrets or local-only artifacts.
- **Verification:**
  - `git status --short`
  - `git diff --stat`
  - Optional execution-review subagent after implementation.

### 7. Branch, commit, push, PR

- **What:** Commit verified fixes and open PR. Create or switch to preferred branch before committing.
- **Where:** Git/GitHub workflow from repo root.
- **Why:** User requested commit, push, PR; preferred branch is `fix/compaction-cache-fingerprints`.
- **Acceptance criteria:**
  - Branch is `fix/compaction-cache-fingerprints` unless existing repo state blocks it.
  - Commit includes only relevant source/tests/changelog changes.
  - Branch pushed to `origin` without force.
  - PR created against default branch with summary and test evidence.
- **Guardrails:**
  - Inspect recent commit style before commit message.
  - Never force push.
  - Verify `gh auth status` before PR creation; if unavailable, return compare URL fallback.
- **Verification:**
  - `git switch -c fix/compaction-cache-fingerprints` if not already on that branch; if branch exists, `git switch fix/compaction-cache-fingerprints` after preserving local changes.
  - `git rev-parse --abbrev-ref HEAD`
  - `git log -5 --oneline`
  - `git status --short`
  - `git push -u origin fix/compaction-cache-fingerprints`
  - `gh pr create --base <default> --title "Fix compaction snapshots and cache fingerprints" --body-file -`

## Risks / Unknowns

- **Risk:** `FileFingerprint.content_hash` is public through `magi_code::context`; changing from `u64` to `String` may affect external users. Impact is justified by verified fingerprint collision finding; changelog must mention it.
- **Risk:** Replay boundary change must not drop legacy checkpoints. Tests must cover old `cutoff_event_count == event_index` behavior.
- **Unknown:** Existing hidden tests may construct `FileFingerprint` with numeric `content_hash`; implementation should update visible tests and let `cargo check` reveal fallout.

## Ready For Implementation

YES
