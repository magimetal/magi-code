# Plan: Gitignore-Respecting TUI File Autocomplete Setting

## Objective
Add a user-visible `settings.json` option controlling whether Mission Control `@file` autocomplete excludes files matched by `.gitignore`, defaulting to `true`, while preserving existing cwd scoping, bounded traversal, and TUI-local autocomplete behavior.

## Recommended Setting Key
Use `file_autocomplete_respects_gitignore`.

Rationale: existing `settings.json` keys use snake_case (`no_color`, `session_titles`, `custom_providers`, `disabled_skills`, `selected_primary_agent`). The proposed hyphenated `fuzzy-finding-respects-git-ignore` would conflict with repository convention and is broader than the feature surface. Do not add an alias unless compatibility evidence appears; this is a new setting.

## Task 1: Add settings/config surface

### What
Add a boolean settings field that defaults to `true` when absent and is carried into runtime effective config for TUI startup.

### References
- `src/config/mod.rs`
  - `Settings`
  - `EffectiveConfig`
  - `EffectiveConfig::load`
  - `load_effective_provider_selection`
  - config tests near `settings_no_color_applies_when_env_is_absent`

### Acceptance Criteria
- `serde_json::from_str::<Settings>("{}")` yields `file_autocomplete_respects_gitignore == true`.
- Explicit `{"file_autocomplete_respects_gitignore": false}` parses as `false`.
- `EffectiveConfig::load` and `load_effective_provider_selection` preserve the parsed value.
- Default serialization omits the field if the project prefers compact defaults, or documents it in examples if retained; choose one consistent with existing serde patterns.

### Guardrails
- Do not introduce env-var or CLI flag precedence for this setting.
- Do not store secrets or auth-adjacent material.
- Do not break unknown top-level settings preservation.
- Do not rename existing settings keys.

### Verification
- Targeted tests in `src/config/mod.rs`:
  - default true parse
  - explicit false parse
  - effective config load propagates value
- Command: `cargo test config::tests::file_autocomplete -- --nocapture` or exact generated test names.

## Task 2: Thread the setting into TUI candidate generation

### What
Update Mission Control startup so file autocomplete candidate discovery receives the configured boolean. Preserve existing slash command candidates and existing autocomplete state behavior.

### References
- `src/tui/mod.rs`
  - `MissionControlApp::run`
  - `tui_file_autocomplete_candidates`
  - `tui_file_autocomplete_candidates_with_limits`
- `src/tui/autocomplete.rs` only if candidate behavior needs no structural change; likely no changes required there.

### Acceptance Criteria
- `MissionControlApp::run` calls file candidate discovery with `self.config.file_autocomplete_respects_gitignore`.
- Existing behavior remains available when the setting is `false`.
- No autocomplete state is persisted to sessions/provider payloads/settings/cache.

### Guardrails
- Do not change prompt submission semantics or accepted `@relative/path` tag format.
- Do not widen traversal outside active cwd.
- Do not recompute candidates on every keypress as part of this change; keep startup bounded behavior unless separately requested.

### Verification
- Existing autocomplete unit tests still pass.
- Add/adjust tests in `src/tui/mod.rs` to exercise true/false candidate generation directly.

## Task 3: Implement gitignore-aware traversal

### What
Replace or wrap the current `walkdir` file candidate scan with a helper that can either:
1. use `.gitignore` rules when `file_autocomplete_respects_gitignore == true`, or
2. use the existing `walkdir` behavior when false.

Recommended implementation: add the `ignore` crate and use `ignore::WalkBuilder` for the gitignore-respecting path. Configure it to keep current semantics unless ignored by gitignore:
- `follow_links(false)`
- deterministic sort by file name if supported by the builder
- do not exclude hidden files merely because they are dotfiles (`hidden(false)`)
- disable non-requested filters if necessary (`.ignore(false)`, `git_global(false)`, `git_exclude(false)`) unless maintainers intentionally choose full Git ignore semantics
- preserve `max_candidates` and `max_visited_entries`
- canonicalize/strip-prefix exactly as the current helper does before returning slash-normalized relative files

### References
- `Cargo.toml` dependencies (`walkdir` currently present; `ignore` absent)
- `src/tui/mod.rs`
  - constants `MAX_FILE_AUTOCOMPLETE_CANDIDATES`, `MAX_FILE_AUTOCOMPLETE_VISITED_ENTRIES`
  - `tui_file_autocomplete_candidates_with_limits`
  - `slash_normalized_relative_path`

### Acceptance Criteria
- With default/true setting, files matching `.gitignore` patterns do not appear in `@file` autocomplete candidates.
- Ignored directories are pruned so ignored child files also do not appear.
- With false setting, ignored files appear as they do today, subject to cwd scope, regular-file filtering, symlink handling, and limits.
- Hidden files remain eligible unless ignored by `.gitignore`, preserving existing `walkdir`-based behavior.
- Symlinked files are still not followed/listed.
- Traversal remains deterministic and bounded.

### Guardrails
- Do not implement a hand-rolled `.gitignore` parser; edge cases and negation rules are a trap wearing a tiny hat.
- Do not add background indexing or persistent caches.
- Do not follow symlinks or relax canonical `starts_with(root)` checks.
- Do not alter tool filesystem permissions; this is TUI display-only candidate filtering.

### Verification
- Add targeted tests in `src/tui/mod.rs`:
  - `.gitignore` containing `target/` excludes `target/generated.rs` when true.
  - `.gitignore` containing `*.log` excludes `debug.log` when true.
  - negation such as `*.log\n!important.log` allows `important.log` if supported by chosen walker.
  - false setting includes ignored files.
  - dotfile like `.github/workflows/ci.yml` remains included when not ignored.
  - existing symlink test still passes.
- Commands:
  - `cargo test tui::tests::tui_file_autocomplete -- --nocapture`
  - `cargo test autocomplete -- --nocapture`

## Task 4: Update docs and config examples

### What
Document the new setting in user-facing configuration material and example settings.

### References
- `README.md`
  - Configuration path table and example `~/.mc/settings.json`
  - Mission Control TUI `@filename` autocomplete description
  - Settings/env/auth table if a row is appropriate
- `config/example.settings.json`
- Optional: `docs/prd/0038-at-filename-file-tag-autocomplete.md` revision/completion note only if maintainers want the completed PRD to record this follow-up; not required for implementation.

### Acceptance Criteria
- README states the default is `true`.
- README states setting `"file_autocomplete_respects_gitignore": false` makes autocomplete include gitignored files, still bounded and cwd-scoped.
- Example settings includes the field near other non-secret UI/runtime options.
- Documentation does not claim file contents are attached or tool permissions changed.

### Guardrails
- Do not mention an `mc` binary target; use `magi-code` if commands are needed.
- Do not add secrets to examples.
- Do not overpromise full Git behavior if implementation only respects repository `.gitignore` and not global excludes.

### Verification
- Manual read-through of README/config example snippets.
- Command: `cargo test --test foundation` if README expectations are covered there; otherwise no docs-specific command required.

## Task 5: Run focused and broad verification

### What
Run targeted tests first, then standard project checks appropriate for a small Rust user-visible config/TUI change.

### References
- `src/config/mod.rs`
- `src/tui/mod.rs`
- `src/tui/autocomplete.rs`
- `README.md`
- `config/example.settings.json`
- `Cargo.toml` / `Cargo.lock` if adding `ignore`

### Acceptance Criteria
- Targeted config and TUI tests pass.
- Formatting is clean.
- The crate checks with no compiler errors.
- Clippy warnings are not introduced.

### Guardrails
- Do not run live provider/OAuth/network smoke tests for this change.
- Do not add async runtime or background threads.
- Keep dependency addition limited to `ignore` if chosen; no fuzzy-matching dependency is needed.

### Verification Commands
- `cargo test tui::tests::tui_file_autocomplete -- --nocapture`
- `cargo test autocomplete -- --nocapture`
- `cargo test config::tests::file_autocomplete -- --nocapture` (or exact test names added)
- `cargo fmt --check`
- `cargo check`
- `cargo clippy -- -D warnings`
- Optional final confidence: `cargo test`

## Risks / Open Decisions
- **Dependency decision:** Adding `ignore` is the safest way to correctly handle `.gitignore` patterns, directory pruning, and negations. This should not require an ADR because it is a focused implementation dependency for an existing feature, not a new indexing architecture.
- **Filter semantics:** Decide whether “respects `.gitignore`” means only repo `.gitignore` files, or the broader Git ignore stack (`.git/info/exclude`, global excludes). Recommendation: start with repo `.gitignore` plus parent `.gitignore` behavior; document exact semantics.
- **Default visibility:** Default `true` changes the current shipped behavior by hiding ignored files. This matches the user request, but tests should explicitly lock in the default.
- **Candidate snapshot timing:** Candidates are currently built once on TUI startup. Changes to `.gitignore` or files while the TUI is running may not be reflected until restart; document as existing limitation or leave unchanged.

## ADR / PRD Verdict
- **PRD:** No new PRD required. PRD-0038 explicitly left gitignore behavior as an open question, and this is a scoped follow-up within the completed autocomplete feature.
- **ADR:** No new ADR required if implementation uses a focused walker dependency and preserves current TUI-local, cwd-scoped, bounded architecture. Create an ADR only if the implementation introduces persistent indexing, background file watchers, a broad filesystem policy change, or a materially larger dependency/architecture decision.
