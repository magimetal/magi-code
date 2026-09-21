# Project-Scoped Settings JSON Implementation Plan

## Objective

Add cwd-local `.magi-code/settings.json` as higher-priority non-secret settings source. Merge local JSON into global `~/.magi-code/settings.json` at read time. Writes remain global-only.

## Evidence Snapshot

- **Observed:** `McPaths::resolve()` currently selects global root from `MC_HOME` or `~/.magi-code`; `McPaths::from_root(root)` builds global `settings_file` and is used heavily in tests.
- **Observed:** `read_settings(paths)` reads exactly `paths.settings_file`, deserializes into `Settings`, then validates.
- **Observed:** runtime re-read sites already call `read_settings(&paths)`, so read-path merge changes propagate without touching every caller.
- **Observed:** write paths (`write_settings`, `update_settings_preserving_unknown_top_level_fields`) write `paths.settings_file`; requested behavior keeps them global-only.
- **Inferred:** JSON-level merge before typed deserialization best preserves existing legacy migration, defaults, validation, unknown-field ignore behavior, and map semantics with minimal call-site churn.

## Documentation Decision

- PRD: skipped. User requested focused implementation plan only, with confirmed approach and scope boundaries.
- RFC: skipped. Option A is already selected; no open technical decision remains.
- ADR: skipped. Change stays inside existing config/settings architecture and does not alter persistence schema for writes.

## Task 1: Add optional cwd-local settings path to `McPaths`

### What

Add `local_settings_file: Option<PathBuf>` to `McPaths`.

- `McPaths::from_root(root)` sets `local_settings_file: None`.
- `McPaths::resolve()` computes cwd-only local path as `current_dir/.magi-code/settings.json`.
- Store `Some(path)` only when file exists at resolution time.

### Where

- `src/config/paths.rs`: `McPaths` struct, `from_root`, `resolve`.
- Existing tests using `McPaths::from_root(temp)` must remain unchanged.

### Why

Keeps local-settings discovery centralized in path resolution. Preserves test fixtures and writer behavior because test-created/global-only paths have no local file unless explicitly opted in.

### Acceptance criteria

- `McPaths::resolve()` exposes cwd `.magi-code/settings.json` when present.
- `McPaths::resolve()` exposes `None` when cwd local file is absent.
- `McPaths::from_root(_)` always defaults `local_settings_file` to `None`.
- No upward directory traversal occurs.

### Guardrails

- Do not search parent directories.
- Do not change `root`, `settings_file`, `auth_file`, state/cache/session paths, or `MC_HOME` semantics.
- Do not make local path writable through existing settings write APIs.

### Verification

- Add focused unit test for `McPaths::from_root` default.
- Add focused unit test around `McPaths::resolve()` using temp cwd if existing test utilities support cwd/env isolation.
- Run `cargo test config::paths` or nearest existing path/settings test target.

## Task 2: Add JSON deep-merge helper in settings read path

### What

Add helper:

```rust
fn deep_merge_json(base: &mut serde_json::Value, override_val: &serde_json::Value)
```

Rules:

- Object + object: recursively merge keys.
- Map-like settings (`mcp_servers`, `custom_providers`) naturally union by object keys; same key uses local value.
- Arrays replace entirely.
- Scalars/null replace entirely.

### Where

- `src/config/settings.rs`: near settings JSON read helpers/tests.

### Why

JSON merge before typed deserialization gives local overrides for partial nested settings while preserving existing serde defaults, migrations, validators, and field naming.

### Acceptance criteria

- Nested object fields merge recursively.
- Arrays replace rather than concatenate.
- Scalars replace.
- Same-key object values from local override global.

### Guardrails

- Do not implement field-specific merge logic.
- Do not merge after deserialization; that risks losing unknown/legacy JSON context before migration.
- Do not preserve local unknown fields in global writes; writes remain typed/global behavior already present.

### Verification

- Add pure helper tests in `src/config/settings.rs` for object recursion, array replacement, scalar replacement, and same-key override.

## Task 3: Merge local JSON inside `read_settings`

### What

Change `read_settings(paths)` to:

1. Read global text from `paths.settings_file` via existing `read_settings_text_or_empty`.
2. Parse global into `serde_json::Value` using existing error style.
3. If `paths.local_settings_file` is `Some(path)` and file exists, read and parse local JSON.
4. Deep-merge local JSON into global JSON.
5. Deserialize merged value into `Settings`.
6. Run existing `validate_settings` unchanged.

### Where

- `src/config/settings.rs`: `read_settings`, parse/error helper code if needed.

### Why

All startup and runtime re-read callers keep one API. Local overrides become effective everywhere `read_settings` is used: CLI startup, TUI modals/auth/compaction, shell auth/compact, agent runner, model catalog, MCP CLI, dump prompt, login, command runtime, sessions commands.

### Acceptance criteria

- Missing local file behaves identically to current single-global read.
- Local-only field works when global is empty/missing.
- Global-only fields remain when local omits them.
- Local scalar overrides global scalar.
- Local nested object partial override keeps global sibling fields.
- Invalid local JSON returns error naming local file path.
- Existing validation still rejects invalid merged settings.

### Guardrails

- Do not change `write_settings` or `update_settings_preserving_unknown_top_level_fields`.
- Do not create `.magi-code/` or local settings file automatically.
- Do not swallow local parse errors.
- Do not add auth/secret settings behavior.

### Verification

- `cargo test config::settings`
- Focused tests listed in Task 4.

## Task 4: Add merge behavior regression tests

### What

Add settings tests covering confirmed behavior.

### Where

- Prefer `src/config/settings.rs` existing settings test module.
- Use temp dirs/files and `McPaths::from_root(temp)` plus explicit `paths.local_settings_file = Some(local_path)` if struct mutability permits; otherwise construct `McPaths` through existing helpers with minimal changes.

### Why

Feature is read-path behavior. Tests must fail if merge precedence, array replacement, map union, or error attribution regresses.

### Acceptance criteria

Cover these cases:

1. Scalar override: global `no_color: true`, local `no_color: false` => `false`.
2. Nested keep: global `tools.read.allow_absolute_paths: true`, local omits `tools` => global value remains.
3. Map union/override: global `mcp_servers.server1`, local `server2` and `server1` override => both keys exist; `server1` uses local value.
4. Vec replace: global `skills.additional_paths: ["a"]`, local `["b"]` => `["b"]`.
5. Local-only: global empty/missing, local `no_color: true` => `true`.
6. Global-only: local empty/missing => global values remain.
7. Missing local file => same result as current global-only behavior.
8. Invalid local JSON => error includes local path.
9. `McPaths::from_root` default local path is `None`.
10. Writes stay global-only: with `paths.local_settings_file = Some(local)`, `write_settings` or update helper changes global file and leaves local file unchanged.
11. No upward traversal: parent contains `.magi-code/settings.json`, child cwd does not; `McPaths::resolve()` yields no local settings path.
12. Optional no-op safety: if local path equals global `settings_file`, read path does not double-apply or fail unexpectedly.

### Guardrails

- Do not mutate process cwd/env without existing lock pattern.
- Do not require real `~/.magi-code`.
- Do not add broad integration fixtures if focused unit tests cover behavior.

### Verification

- `cargo test config::settings`
- If path tests live separately: `cargo test config::paths`

## Task 5: Update user-facing docs for precedence and write behavior

### What

Document local settings semantics:

- Global path: `~/.magi-code/settings.json` or `MC_HOME/settings.json`.
- Local path: `<cwd>/.magi-code/settings.json`.
- Precedence: defaults < global settings < cwd-local settings < env/CLI where existing effective config already gives env/CLI higher priority.
- Merge: objects deep-merge, arrays replace, scalars replace.
- Writes: CLI/settings writers still modify global only; local file is hand-edited.
- Scope: cwd only, no parent traversal.

### Where

- `docs/features/configuration.md`: canonical settings/precedence documentation.
- `README.md`: settings/configuration summary or link target if it currently owns local-settings guidance.
- `config/example.settings.json`: leave global example intact unless it already documents precedence nearby.

### Why

Users need exact operational model. Local file can be committed per project, but should not be mistaken for write target or parent-directory discovery.

### Acceptance criteria

- README or canonical configuration docs state local file supersedes global values.
- README or canonical configuration docs state missing local file preserves current behavior.
- README or canonical configuration docs state writes remain global-only.
- README or canonical configuration docs state cwd-only lookup and no parent traversal.

### Guardrails

- Do not document secrets in settings.
- Do not imply local settings are auto-created.
- Do not promise upward traversal or per-worktree discovery beyond cwd.

### Verification

- Manual README review.
- `cargo fmt --check` unaffected; docs-only formatting check not needed beyond readable Markdown.

## Task 6: Full verification and dead-code cleanup

### What

Run final checks and remove any unused imports/helpers introduced during implementation.

### Where

- Whole repo.

### Why

Settings read path is startup-critical. Merge code touches central config behavior used by CLI, TUI, shell, agent, model catalog, login, and MCP commands.

### Acceptance criteria

- Formatting passes.
- Type check passes.
- Test suite passes.
- Clippy passes without warnings.
- No unused imports, unused helpers, or dead code remain.

### Guardrails

- Use `cargo test --quiet` for full suite if plain `cargo test` output causes harness broken pipe.
- Do not change unrelated provider/auth/session behavior to satisfy tests.

### Verification

```bash
cargo fmt --check
cargo check
cargo test --quiet
cargo clippy -- -D warnings
```

## Implementation Notes

- Suggested merge order: global base, local override.
- Suggested parse helper should attach path context to both global and local parse failures so invalid local file clearly names `<cwd>/.magi-code/settings.json`.
- Because `local_settings_file` is captured at `McPaths::resolve()` time, runtime re-reads reflect local overrides for that resolved cwd path. If local file is created after process start and `local_settings_file` was `None`, it will not be considered until paths are resolved again; this matches requested "Some only if file exists at resolution time" design.

## Ready For Implementation

YES
