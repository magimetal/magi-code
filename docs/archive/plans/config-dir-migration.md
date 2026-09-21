# Plan: Default Config Directory Migration

## Objective

Change default magi-code config root from `~/.mc` to `~/.magi-code` and auto-migrate existing default config on first launch.

## Evidence

- Observed: `src/config/paths.rs::McPaths::resolve()` is default root source of truth.
- Observed: `MC_HOME` currently overrides default root and validates absolute directory path.
- Observed: runtime child paths derive from `McPaths::from_root()`.
- Observed: hardcoded `~/.mc` user-facing strings exist in `src/config/mod.rs`, `src/skills/mod.rs`, `src/instructions/mod.rs`, `evals/magi-code-evals/src/providers/claude_code.rs`, `README.md`, and docs/features files.
- Inferred: migration must run inside `McPaths::resolve()` before callers read settings/auth/sessions.
- Unknown: no current production migration helper or persisted marker exists.

## Documentation Decisions

- PRD: skipped. Scope already defined by user/custodian; no product ambiguity remains.
- RFC: skipped. Custodian supplied final migration decisions; no open approach tradeoff remains.
- ADR: skipped. Although default-root migration affects durable local state location, custodian supplied final design and implementation stays inside existing `McPaths` config-root boundary without new dependency, schema, data model, or cross-package contract.

## Implementation Tasks

### 1. Update default root and migration flow

What: change `McPaths::resolve()` default branch to use `~/.magi-code` and attempt one-time migration from `~/.mc`.

Where: `src/config/paths.rs::McPaths::resolve()`.

Why: all config/settings/auth/session paths flow through this root; migration must happen before reads.

Logic:

```rust
None => {
    let home = dirs::home_dir()
        .ok_or_else(|| anyhow::anyhow!("could not resolve home directory for ~/.magi-code"))?;
    default_root_with_migration(&home)?
}
```

Add private helper signatures in same file:

```rust
fn default_root_with_migration(home: &std::path::Path) -> anyhow::Result<PathBuf>;
fn migrate_legacy_default_root(legacy_root: &std::path::Path, new_root: &std::path::Path) -> anyhow::Result<()>;
fn copy_dir_all(src: &std::path::Path, dst: &std::path::Path) -> std::io::Result<()>;
```

Flow for `default_root_with_migration`:

1. `let new_root = home.join(".magi-code");`
2. `let legacy_root = home.join(".mc");`
3. If `new_root.exists()`: return `new_root`.
4. If `!legacy_root.exists()`: return `new_root`.
5. If `legacy_root.exists()` and `!legacy_root.is_dir()`: return `new_root` without migration.
6. Call `migrate_legacy_default_root(&legacy_root, &new_root)?`.
7. Return `new_root`.

Flow for `migrate_legacy_default_root`:

1. Try `fs::rename(legacy_root, new_root)` first.
2. If rename succeeds: return `Ok(())`.
3. If rename fails: recursively copy `legacy_root` into a temporary sibling such as `home/.magi-code.tmp-<pid>` using `copy_dir_all`.
4. Remove any stale temp sibling first only when it matches generated temp path and is under same parent.
5. Rename temp sibling to `new_root` only after full copy succeeds.
6. After successful temp rename, call `fs::remove_dir_all(legacy_root)` so secrets are not intentionally duplicated.
7. If copy fails: remove temp sibling best-effort, leave `legacy_root` intact, and return error; do not leave partial `new_root`.
8. If copy succeeds but legacy removal fails: return error with context naming both paths and secret-duplication risk.

Implementation notes:

- Keep temp name scoped to same parent as `new_root`; no new dependency needed. Example: `home.join(format!(".magi-code.tmp-{}", std::process::id()))`.
- Before renaming temp to final, re-check `new_root.exists()` and fail rather than overwrite if another process created it during migration.


Guardrails:

- Do not run migration when `MC_HOME` is set.
- Do not overwrite or merge into existing `~/.magi-code`.
- Do not add new dependency; use `std::fs` and existing `anyhow`.
- Do not migrate files from non-directory `~/.mc`.
- Do not change child path names (`cache`, `state`, `sessions`, `skills`, `prompts`, `subagents`, `primary-agents`, `AGENTS.md`, `settings.json`, `auth.json`, `mcp-tokens/`, `workspaces.json`).
- Do not leave partial `~/.magi-code` after failed copy fallback.
- Do not remove `~/.mc` unless final `~/.magi-code` exists with copied contents.

Acceptance criteria:

- Fresh default root resolves to `$HOME/.magi-code`.
- Existing `$HOME/.mc` migrates to `$HOME/.magi-code` when new root absent.
- `MC_HOME=/absolute/path` resolves exactly to that path and does not touch legacy/default dirs.
- Existing `$HOME/.magi-code` prevents migration even if `$HOME/.mc` exists.
- Failed copy fallback leaves no partial `$HOME/.magi-code` and leaves `$HOME/.mc` intact.

Verification:

- Focused unit tests under task 5.
- `cargo test --lib config`.

### 2. Update user-facing diagnostics

What: replace hardcoded `~/.mc` references in config errors with `~/.magi-code`.

Where: `src/config/mod.rs`:

- `missing_auth_error()` OpenAI Codex message: `~/.mc/auth.json` → `~/.magi-code/auth.json`.
- `missing_auth_error()` Claude Code fallback message: `~/.mc/auth.json` → `~/.magi-code/auth.json`.
- `missing_auth_error()` Anthropic message: `~/.mc/auth.json` → `~/.magi-code/auth.json`.
- `missing_auth_error()` generic provider message: `~/.mc/auth.json` → `~/.magi-code/auth.json`.
- `ConfigError::MissingProvider`: `~/.mc/settings.json` → `~/.magi-code/settings.json`.
- `ConfigError::MissingModel`: `~/.mc/settings.json` → `~/.magi-code/settings.json`.

Why: errors should point users to active default location after migration.

Guardrails:

- Do not alter provider auth semantics.
- Do not route `MC_API_KEY`, `OPENAI_API_KEY`, or `--api-key` differently.
- Do not expose credential values in diagnostics.

Acceptance criteria:

- `grep "~/.mc" src/config/mod.rs` returns no matches.
- Error messages still mention `MC_HOME` only where override behavior is documented/tested.

Verification:

- `cargo test --lib config`.

### 3. Update comments and source diagnostics

What: update user-facing comments/source diagnostics that name the default config root.

Where:

- `src/skills/mod.rs::discover_skills()` comment: `~/.mc/skills` → `~/.magi-code/skills`.
- `src/instructions/mod.rs` discovery-order comment: `~/.mc/AGENTS.md` → `~/.magi-code/AGENTS.md`.
- `evals/magi-code-evals/src/providers/claude_code.rs` auth diagnostic: `~/.mc/auth.json` → `~/.magi-code/auth.json`.

Why: source comments and eval diagnostics should reflect active default path.

Guardrails:

- Comment/diagnostic-only change; do not change discovery logic except through `McPaths` root passed by caller.
- Do not change eval auth search precedence unless tests require it.

Acceptance criteria:

- `grep -R "~/.mc" src evals/magi-code-evals/src` returns no matches except intentional legacy migration code/tests in `src/config/paths.rs`.

Verification:

- `cargo check`.

### 4. Update README and feature docs

What: update default config path docs from `~/.mc` to `~/.magi-code` and document automatic first-launch migration.

Where:

- `README.md`
- `docs/features/configuration.md`
- Other current user-facing feature docs containing `~/.mc`, including at least:
  - `docs/features/security.md`
  - `docs/features/commands-and-interfaces.md`
  - `docs/features/prompt-cache-audit-scripts.md`
  - `docs/features/sessions-context-cache.md`
  - `docs/features/provider-authentication.md` if grep finds matches
  - `docs/features/instructions-prompts-skills-and-agents.md` if grep finds matches
  - `docs/features/troubleshooting.md` if grep finds matches
- `config/example.settings.json` if example absolute paths include `/Users/example/.mc/...`.

Do not update historical governance artifacts unless user explicitly asks:

- `docs/prd/**`
- `docs/adr/**`
- `docs/rfc/**`
- `CHANGELOG.md`
- generated `AGENTS.md`

Required content updates:

- Runtime state defaults to `~/.magi-code`.
- `MC_HOME` remains override for isolated profiles/tests.
- Existing `~/.mc` auto-migrates on first launch only when `MC_HOME` is unset and `~/.magi-code` does not exist.
- If both dirs exist, no migration occurs; `~/.magi-code` is used.
- Path tables/examples use `~/.magi-code/...`.
- `$MC_HOME/mcp-tokens/<server>.json` references remain as-is where override-relative path is intended.
- Generated `AGENTS.md` files are not modified.

Why: docs must match CLI behavior and prevent users from editing stale files.

Guardrails:

- Do not change install commands, provider examples, or unrelated feature docs.
- Do not modify generated root or hierarchical `AGENTS.md` files.

Acceptance criteria:

- `grep -R "~/.mc" README.md docs/features config/example.settings.json` returns no matches except intentionally documented legacy migration mentions.
- `grep -R "~/.mc" docs/prd docs/adr docs/rfc CHANGELOG.md` may still return historical records; leave those unchanged.
- Migration note clearly says `MC_HOME` disables migration.

Verification:

- Manual read of edited sections.

### 5. Add focused unit tests

What: add config path tests for new default root and migration behavior.

Where: existing test module in `src/config/paths.rs` if present; otherwise add `#[cfg(test)] mod tests` at bottom of `src/config/paths.rs`.

Test cases:

1. `resolve_uses_new_default_root_without_legacy`
   - Use temp home directory.
   - Ensure `MC_HOME` unset in test scope.
   - Set HOME equivalent using existing project test pattern, or call `default_root_with_migration(&home)` directly if env mutation is already avoided.
   - Assert returned root equals `home.join(".magi-code")`.
   - Assert no directories are created just by resolving when neither legacy nor new root exists.

2. `resolve_migrates_legacy_default_root_when_new_root_missing`
   - Create `home/.mc/settings.json` and `home/.mc/auth.json` with sentinel contents.
   - Call `default_root_with_migration(&home)`.
   - Assert returned root equals `home/.magi-code`.
   - Assert sentinel files exist under `.magi-code`.
   - Assert `.mc` no longer exists after successful migration.

3. `resolve_skips_migration_when_new_root_exists`
   - Create both `home/.mc/settings.json` and `home/.magi-code/settings.json` with different sentinel contents.
   - Call helper.
   - Assert `.magi-code` content unchanged.
   - Assert `.mc` still exists.

4. `resolve_respects_mc_home_without_migration`
   - Use existing environment-lock/helper pattern from current `MC_HOME` tests.
   - Set temp `HOME` containing `.mc/settings.json` if project test helpers support isolated `HOME`; otherwise assert with filesystem paths available through existing `McPaths::resolve()` test setup.
   - Set `MC_HOME` to absolute temp path.
   - Assert resolved root equals `MC_HOME` path.
   - Assert temp `HOME/.mc` remains untouched.
   - Assert temp `HOME/.magi-code` does not exist.

5. `copy_fallback_uses_temp_and_cleans_up_on_success`
   - Factor fallback copy into private helper if needed, for example `copy_legacy_root_via_temp(legacy_root, new_root)`.
   - Unit-test helper with nested sentinel files.
   - Assert final `.magi-code` contains nested sentinel files after fallback helper succeeds.
   - Assert temp sibling is absent after success.
   - Assert `.mc` is removed only after final root exists.

6. `copy_fallback_failure_leaves_legacy_and_no_partial_new_root`
   - If portable failure injection is practical, force `copy_dir_all` failure through invalid/unreadable nested entry.
   - Assert `.mc` remains.
   - Assert `.magi-code` absent.
   - Assert temp sibling absent or best-effort cleaned.
   - If portable failure injection is not practical on supported platforms, document manual review in test comment and keep success-path fallback test mandatory.

Preferred minimal test design:

- Test private `default_root_with_migration(&home)` for migration cases to avoid mutating process-wide HOME.
- Keep one existing `MC_HOME` resolve test as proof override still wins.
- If current tests use environment mutation, serialize with existing project lock/helper instead of adding new crate.

Why: migration handles secrets and filesystem mutation; regressions risk data loss or stale auth lookup.

Guardrails:

- Tests must use temporary directories only.
- Tests must not touch real `~/.mc` or `~/.magi-code`.
- Tests must not require network or provider credentials.
- Do not add test dependency unless project already has one for temp dirs; otherwise use existing temp helper/pattern.

Acceptance criteria:

- New tests fail before paths.rs migration change and pass after.
- Existing `MC_HOME` tests still pass.

Verification:

- `cargo test --lib config`.

## Full Verification

Run after implementation:

```sh
cargo fmt --check && cargo check && cargo test --lib config && cargo clippy -- -D warnings
```

Also run targeted grep checks:

```sh
grep -R "~/.mc" README.md docs/features src evals/magi-code-evals/src config/example.settings.json
```

Expected grep result: only intentional legacy-migration documentation references remain in README/docs and `src/config/paths.rs` migration code/tests; no stale source diagnostics/comments remain. Historical docs are intentionally excluded from required updates: `docs/prd/**`, `docs/adr/**`, `docs/rfc/**`, `CHANGELOG.md`.

## Risks / Controls

- Risk: copy fallback temporarily duplicates secrets. Control: prefer `fs::rename`; copy to temp sibling, atomically rename temp into final root, remove legacy dir immediately after successful finalization, and surface error if removal fails.
- Risk: failed fallback creates partial new default dir and blocks later migration. Control: never copy directly into final `~/.magi-code`; cleanup temp on failure and leave legacy intact.
- Risk: accidental overwrite of existing `~/.magi-code`. Control: skip migration if new root exists.
- Risk: `MC_HOME` users get unexpected migration. Control: migration only in `None` env branch.
- Risk: process-wide HOME/env mutation in tests. Control: test helper directly for migration; reuse existing env-isolation pattern only for override tests.
- Risk: generated docs drift. Control: skip generated `AGENTS.md` per task constraint.

## Ready Criteria

Implementation ready when all tasks above are complete, verification commands pass, and docs clearly state new default plus legacy migration rule.
