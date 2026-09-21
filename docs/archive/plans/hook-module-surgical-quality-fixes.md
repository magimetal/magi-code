# Hook Module Surgical Code-Quality Fixes Plan

## Objective

Implement three verified, surgical `src/hooks/mod.rs` quality fixes without changing hook payload schema, JSONL lifecycle records, CLI behavior, config/env behavior, or runtime architecture. Decide scope for W-1 module split.

## Evidence Snapshot

- **Observed:** `src/hooks/mod.rs` is a single 3483 LOC hook runtime module; no project rule requires module-size splitting.
- **Observed:** `HookFailureCategory` at `src/hooks/mod.rs:86-93` derives `Debug, Clone, PartialEq, Eq`; enum variants are fieldless and eligible for `Copy`.
- **Observed:** Redundant clones exist at `src/hooks/mod.rs:182` (`diagnostic.category.clone()`) and `src/hooks/mod.rs:1008` (`category.clone()`).
- **Observed:** `HookRuntime::new` and `HookRuntime::new_with_tool_settings` canonicalize `cwd` at `src/hooks/mod.rs:570` and `src/hooks/mod.rs:585`.
- **Observed:** `HookRuntime::build_payload` calls `affected_paths_for_call(&self.cwd, ...)` at `src/hooks/mod.rs:1430`, so runtime path passes already-canonical `self.cwd`.
- **Observed:** Test helper `build_payload` at `src/hooks/mod.rs:1580` calls `affected_paths_for_call(cwd, ...)` directly, so `normalize_affected_path` at `src/hooks/mod.rs:1785` defensively canonicalizes arbitrary caller `cwd`.
- **Observed:** `normalize_write_affected_path` at `src/hooks/mod.rs:1823-1828` performs `fs::symlink_metadata(candidate)` before `candidate.canonicalize()`, creating a TOCTOU window.
- **Observed:** Existing Unix regression test `affected_paths_omit_targets_under_symlink_parent_escape` at `src/hooks/mod.rs:2529` covers write/edit targets under symlink parents escaping `cwd`.

## Scope Decision: W-1 Module Split

**Decision: defer W-1 to separate PR.**

Why:
- This PR targets C-1, W-2, and C-2 only; module splitting would dominate diff and review risk.
- `src/hooks/mod.rs` is cohesive hook runtime/payload/path logic despite size.
- Project guidance favors surgical changes, minimal file count, and no speculative abstractions.
- Security-sensitive path change (C-1) should be reviewable alone with focused test evidence.

Acceptance for deferral: plan explicitly excludes new `src/hooks/{types,runtime,payload,paths,redact,context}.rs` files and keeps all edits in `src/hooks/mod.rs` unless verification exposes directly related dead code.

## Implementation Tasks

### 1. C-1: Remove TOCTOU symlink probe from write affected-path normalization

- **What:** Delete `fs::symlink_metadata(candidate)` symlink probe before `candidate.canonicalize()` in `normalize_write_affected_path`.
- **Where:** `src/hooks/mod.rs:1816-1846`, function `normalize_write_affected_path`.
- **Why:** Separate symlink metadata probe can race with later canonicalization. `canonicalize()` already resolves symlinks; containment check on canonical target enforces cwd boundary for existing targets.
- **Exact change:**
  - Remove lines equivalent to:
    ```rust
    if fs::symlink_metadata(candidate)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return None;
    }
    ```
  - Keep existing `if let Ok(canonical) = candidate.canonicalize()` branch and `!allow_absolute && !canonical.starts_with(cwd)` guard unchanged.
  - Keep fallback branch for non-existing targets unchanged.
- **Acceptance criteria:**
  - Existing symlink escape test still returns empty affected paths for `write link/new.txt` and `edit link/edit.txt` when absolute paths are disallowed.
  - Existing file/symlink targets that canonicalize outside `cwd` remain rejected by `canonical.starts_with(cwd)`.
  - Non-existing write targets still use lexical normalization plus nearest existing ancestor canonicalization.
- **Guardrails:**
  - Do not alter `display_affected_path` output.
  - Do not change `AffectedPath` JSON fields or schema values.
  - Do not relax `allow_absolute_paths` policy.
  - Do not add new dependency or async/runtime code.
- **Verification:**
  - `cargo test --lib hooks::tests::affected_paths_omit_targets_under_symlink_parent_escape`
  - `cargo test --lib hooks`

### 2. W-2: Add `Copy` to `HookFailureCategory` and remove redundant clones

- **What:** Make fieldless `HookFailureCategory` cheaply copyable and use copy semantics at call sites.
- **Where:**
  - `src/hooks/mod.rs:86` derive list for `HookFailureCategory`.
  - `src/hooks/mod.rs:182` in `HookLifecycleRecord::failed`.
  - `src/hooks/mod.rs:1008` in `HookRuntime::diagnostic`.
- **Why:** Removes needless clone calls and matches local pattern used by nearby fieldless enums (`HookPhase`, `HookLifecycleStatus`, `HookContextInjectionStatus`).
- **Exact change:**
  - Change derive to `#[derive(Debug, Clone, Copy, PartialEq, Eq)]`.
  - Change `Some(diagnostic.category.clone())` to `Some(diagnostic.category)`.
  - Change `category: category.clone(),` to `category,`.
- **Acceptance criteria:**
  - Code compiles without moved-value errors.
  - JSON lifecycle `category` values remain identical because `as_str()` mapping is unchanged.
- **Guardrails:**
  - Do not change `HookFailureCategory::as_str` signature unless compiler requires it; no behavior need.
  - Do not alter failure policy or diagnostic text construction.
- **Verification:**
  - `cargo check`
  - `cargo clippy --lib --bins -- -D warnings`

### 3. C-2: Keep defensive cwd canonicalization; add narrow clarifying comment only if desired

- **What:** Do not move or remove `let cwd = cwd.canonicalize().ok()?;` in `normalize_affected_path`. Optionally add one short comment explaining why it remains.
- **Where:** `src/hooks/mod.rs:1778-1797`, function `normalize_affected_path`; runtime canonicalization at `src/hooks/mod.rs:570`, `src/hooks/mod.rs:585`; runtime call at `src/hooks/mod.rs:1430`.
- **Why:** Runtime path already passes canonical `self.cwd`, but test/helper/direct internal callers pass arbitrary `cwd`. The extra stat-like canonicalization is low cost per hook payload and preserves defensive contract.
- **Recommended exact change:** Leave logic unchanged. If implementer wants audit closure, add one line above canonicalization:
  ```rust
  // Defensive for test/helper callers; HookRuntime stores canonical cwd.
  ```
- **Acceptance criteria:**
  - No behavior change in affected path normalization.
  - `build_payload` test helper and direct `affected_paths_for_call` tests continue to work with non-canonical temp paths.
  - Audit finding is closed as consciously accepted defensive work, not accidental double-work.
- **Guardrails:**
  - Do not push canonicalization into `affected_paths_for_call` unless tests prove no caller regression.
  - Do not add a second API or boolean flag for canonical cwd.
  - Do not optimize away correctness guard for a negligible filesystem call.
- **Verification:**
  - `cargo test --lib hooks`
  - `cargo clippy --lib --bins -- -D warnings`

### 4. Post-edit dead-code and scope check

- **What:** Confirm no unused imports, dead helpers, or broader refactor fallout from surgical edits.
- **Where:** `src/hooks/mod.rs`; secondary scan `src/config/hooks.rs` only if compiler/clippy reports hook config fallout.
- **Why:** `fs` import remains used elsewhere in `src/hooks/mod.rs`; removing `symlink_metadata` should not remove `fs` import.
- **Acceptance criteria:**
  - No unused import warnings.
  - No new files created for W-1 split.
  - No changes to `src/config/hooks.rs` unless verification exposes directly related compile issue.
- **Guardrails:**
  - Do not touch payload schemas, lifecycle record fields, config serialization, README, PRD, ADR, or RFC for this surgical fix.
- **Verification:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo clippy --lib --bins -- -D warnings`

## Final Verification Commands

Run from repo root:

```sh
cargo test --lib hooks::tests::affected_paths_omit_targets_under_symlink_parent_escape
cargo test --lib hooks
cargo fmt --check
cargo check
cargo clippy --lib --bins -- -D warnings
```

If platform is non-Unix, first command may not run the Unix-only symlink test; on macOS it must run.

## Risks and Mitigations

- **Risk:** Removing symlink probe might allow non-existing path under symlink parent through fallback. **Mitigation:** Existing fallback canonicalizes nearest existing ancestor; for `cwd/link/new.txt`, nearest existing ancestor is symlink `cwd/link`, canonicalizes outside `cwd`, and remains rejected by `parent_canonical.starts_with(cwd)`.
- **Risk:** `Copy` derive could mask ownership expectations. **Mitigation:** Enum is fieldless, crate-private, and identical to nearby Copy enums; serialization text path unchanged.
- **Risk:** C-2 could tempt broader path API refactor. **Mitigation:** Leave canonicalization in place; one comment maximum; no API shape change.
- **Risk:** W-1 module split could hide correctness fix in large diff. **Mitigation:** Defer split; create separate PR only if future hooks work needs repeated conflicts or focused ownership boundaries.

## Documentation Decisions

- PRD: skipped — bugfix/style/perf cleanup restoring/clarifying existing behavior, no product scope change.
- ADR: skipped — no architecture, persistence, config format, dependency, or runtime model change.
- RFC: skipped — one obvious surgical path; no stakeholder design decision needed.
