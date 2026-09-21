# Skills Audit Fixes Plan

## Objective

Repair 7 verified `src/skills/mod.rs` audit findings in priority order with surgical Rust changes, focused tests, full crate verification, and risk controls.

## Evidence Snapshot

- **Observed:** `src/skills/mod.rs::parse_skill_markdown` uses LF-only markers: `text.starts_with("---\n")` and `rest.find("\n---\n")`.
- **Observed:** `src/skills/mod.rs::discover_root` inserts loaded skills by `skill.name` without same-root collision diagnostics.
- **Observed:** `src/skills/mod.rs::SkillRoots::from_paths` uses `dirs::home_dir().unwrap_or_else(|| PathBuf::from("."))`.
- **Observed:** stable TUI config stores `discovered_skills` with full bodies even though `/skills` toggles only need name/path/frontmatter.
- **Observed:** `src/skills/mod.rs::load_skill` validates path metadata, then reopens path with `fs::read_to_string`.
- **Observed:** `src/skills/mod.rs::collect_shallow_skill_files` calls `exists()` for `SKILL.md` after `read_dir` already collected entries.
- **Observed:** `Skill.frontmatter` is `BTreeMap<String, serde_json::Value>` even though parser only inserts strings.
- **Observed:** root changelog file is `CHANGELOG.md`.

## Documentation Decisions

- PRD: skipped. Internal bugfix/perf/style repairs; no new product surface.
- RFC: skipped. Approved findings have direct repairs; no competing design decision.
- ADR: skipped. No new architecture, dependency, persistence model, config format, or public contract.
- Changelog: root `CHANGELOG.md` exists. Add one `[Unreleased] -> Fixed` bullet only if implementation convention requires code changes to be release-noted.

## Global Guardrails

- Keep changes minimal and local to listed files.
- Keep `parse_skill_markdown` function name and input parameter unchanged; O1 intentionally changes returned frontmatter map type to `BTreeMap<String, String>`.
- Preserve skill discovery root priority: repo > additional paths in listed order > `~/.mc/skills` > legacy `~/.agents/skills`.
- Do not make same-root collisions fatal.
- Do not strip skill bodies from non-TUI runtime/tool paths.
- Do not edit generated `AGENTS.md` files.
- Remove dead imports after type changes, especially `serde_json::Value` where no longer needed.

## Ordered Implementation Tasks

### Task 1 — Preflight skill surface

- **What:** Re-read all touched skill/discovery/TUI/frontmatter consumers.
- **Where:** `src/skills/mod.rs`, `src/cli/mod.rs`, `src/tui/mod.rs`, `src/tui/controller/app.rs`, `src/agent/prompt.rs`, `src/tools/skill.rs`, `src/tui/input/autocomplete_sources.rs`, `src/subagents/tests.rs`.
- **Why:** Prevent missed struct literals or consumer updates.
- **Acceptance criteria:** All `Skill { ... frontmatter ... }`, `frontmatter.get("description")`, and TUI `discovered_skills` paths identified before edits.
- **Guardrails:** No production edits before this read.
- **Verification:** `rg 'frontmatter|Skill \{|Value::String|serde_json::Value::as_str|discovered_skills' src/skills src/agent src/tools src/tui src/tui2 src/cli src/subagents`.
- **Risk:** Low; planning safety step only.

### Task 2 — S1: CRLF frontmatter marker parsing

- **What:** Accept CRLF and LF frontmatter markers.
- **Where:** `src/skills/mod.rs::parse_skill_markdown`.
- **Why:** Windows-authored `SKILL.md` files currently lose prompt-visible descriptions silently.
- **Change:** Normalize line endings once at parse entry or parse marker lines with `lines()`. Simplest: `let normalized = text.replace("\r\n", "\n");` then run existing marker logic against normalized text.
- **Acceptance criteria:** CRLF frontmatter returns `description` and body; malformed frontmatter still errors; no signature change.
- **Guardrails:** Do not add YAML parser or new schema support.
- **Verification:** Add `parse_skill_markdown_accepts_crlf_frontmatter`; run `cargo test skills::tests::parse_skill_markdown_accepts_crlf_frontmatter`.
- **Risk:** Low. If normalization changes CRLF body to LF, document expected body in test.

### Task 3 — S2: Same-root same-name collision diagnostics

- **What:** Emit a `SkillDiagnostic` when two files in one root load with the same `Skill.name`.
- **Where:** `src/skills/mod.rs::discover_root`.
- **Why:** Same-root `groupA/review/SKILL.md` and `groupB/review/SKILL.md` currently overwrite with no diagnostic.
- **Change:** Track `seen_in_root: BTreeMap<String, PathBuf>` inside `discover_root`. After `load_skill`, if name seen, push diagnostic naming skill name, previous path, and current path. Then keep existing deterministic later-wins insert.
- **Acceptance criteria:** Diagnostic names both paths; existing cross-root priority behavior unchanged; collision remains non-fatal.
- **Guardrails:** Do not emit same-root diagnostic for cross-root overwrites.
- **Verification:** Add `discover_root_reports_same_root_skill_name_collision`; run:
  - `cargo test skills::tests::discover_root_reports_same_root_skill_name_collision`
  - `cargo test skills::tests::nested_skill_collision_preserves_root_priority`
- **Risk:** Low. Tests with exact diagnostic counts may need targeted updates only where collision is newly intentional.

### Task 4 — S4: Missing home must not become CWD-relative legacy root

- **What:** Remove `PathBuf::from(".")` fallback when home directory is absent.
- **Where:** `src/skills/mod.rs::SkillRoots::from_paths`.
- **Why:** Missing home must not make legacy skills load from `./.agents/skills`.
- **Change:** Add tiny helper, e.g. `fn legacy_agents_skills_root(home: Option<PathBuf>) -> PathBuf`, called with `dirs::home_dir()`. `Some(home)` returns `home/.agents/skills`; `None` returns inert sentinel path that code never creates.
- **Acceptance criteria:** `None` helper test proves path is not relative and does not end up as `.agents/skills` under cwd; `Some(home)` behavior unchanged.
- **Guardrails:** Do not change `SkillRoots` fields to `Option`; no dependency injection beyond tiny helper.
- **Verification:** Add `legacy_agents_skills_root_without_home_is_not_cwd_relative`; run `cargo test skills::tests::legacy_agents_skills_root_without_home_is_not_cwd_relative`.
- **Risk:** Low. Sentinel path must be deterministic and never created.

### Task 5 — P1: Stable TUI stores metadata-only discovered skills

- **What:** Strip bodies from the full discovered skill set before moving it into `TuiSessionConfig`.
- **Where:** `src/cli/mod.rs` TUI branch; storage fields at `src/tui/mod.rs::TuiSessionConfig` and `src/tui/controller/app.rs::MissionControlApp`.
- **Why:** `/skills` toggle re-filters from all discovered skills but only needs name/path/frontmatter, not full bodies.
- **Change:** Add `SkillDiscovery::metadata_only(&self) -> Self` or equivalent local CLI map. Use `let discovered_skills_for_tui = discovered_skills.metadata_only();` for TUI config only. Keep `skills = filter_enabled_skills(...)` unchanged.
- **Acceptance criteria:** TUI `discovered_skills` keeps all skill names/frontmatter/paths with empty bodies; enabled `skills` still filtered metadata-only; toggle can disable/enable skills and refresh autocomplete.
- **Guardrails:** Do not strip bodies before print/interactive/tool runtime paths.
- **Verification:** Add unit test for `SkillDiscovery::metadata_only` if helper added. Run:
  - `cargo test tui::input::autocomplete_sources::tests::skill_autocomplete_candidates_use_enabled_skill_discovery_and_refresh_in_place`
  - `cargo test tui::tests::submit_skills_opens_modal_and_toggle_persists_for_fresh_load`
  - `cargo test skills::tests::filter_enabled_skills_strips_bodies_but_preserves_prompt_metadata`
- **Risk:** Medium. Body stripping at wrong point would break `skill` tool output; keep copy scoped to TUI config.

### Task 6 — S3: Same-handle skill load validation/read

- **What:** Validate size from the opened file handle and read from that same handle.
- **Where:** `src/skills/mod.rs::load_skill`.
- **Why:** Current metadata check and read reopen path separately, leaving TOCTOU race.
- **Change:** Use `std::fs::File` and `std::io::Read`. Preserve `symlink_metadata` for symlink/non-regular rejection, then `File::open`, `file.metadata()` for size, and `file.read_to_string(&mut text)`.
- **Acceptance criteria:** Oversized files rejected before parse; symlink and non-regular skill files still rejected; UTF-8 errors still surface; no unbounded alternate read path.
- **Guardrails:** Do not weaken symlink guard while fixing size/read race.
- **Verification:** Add direct `load_skill_rejects_oversized_skill_file` and Unix `load_skill_rejects_symlink_skill_file`; run:
  - `cargo test skills::tests::load_skill_rejects_oversized_skill_file`
  - `cargo test skills::tests::load_skill_rejects_symlink_skill_file`
  - `cargo test skills::tests::discover_skills_rejects_oversized_skill_file_non_fatally`
- **Risk:** Medium. Switching to handle-based read can accidentally follow symlinks unless existing symlink metadata check remains.

### Task 7 — P2: Remove redundant `exists()` during discovery

- **What:** Reuse `read_dir` entries to detect `SKILL.md` instead of extra `exists()` probes.
- **Where:** `src/skills/mod.rs::collect_shallow_skill_files`.
- **Why:** Discovery already has entries; repeated `exists()` adds syscalls per candidate directory.
- **Change:** For each top-level directory, read its entries once. If any entry filename is `SKILL.md`, push it as direct skill. For nested directory entries, read nested entries and detect `SKILL.md` by filename. Keep one-level depth only.
- **Acceptance criteria:** Direct layout and one-level grouped layout still discovered; too-deep layout still ignored; file-type/read-dir diagnostics preserved.
- **Guardrails:** Do not follow symlinks; do not expand discovery depth.
- **Verification:** Run:
  - `cargo test skills::tests::nested_skill_layouts_are_discovered_across_all_roots`
  - `cargo test skills::tests::additional_skill_paths_are_discovered_between_mc_and_repo_priority`
- **Risk:** Low. Main risk is skipping direct skills while refactoring entry reuse.

### Task 8 — O1: Store skill frontmatter as strings

- **What:** Change frontmatter type from `BTreeMap<String, serde_json::Value>` to `BTreeMap<String, String>`.
- **Where:**
  - `src/skills/mod.rs`: `Skill` field, parser insert, tests.
  - `src/agent/prompt.rs::render_skills_list`: use `.get("description").map(String::as_str)`.
  - Test struct literals in `src/agent/prompt.rs`, `src/tools/skill.rs`, `src/tui/input/autocomplete_sources.rs`, `src/subagents/tests.rs`.
- **Why:** Parser only emits strings; JSON value type is over-typed and adds boilerplate.
- **Acceptance criteria:** No skill-frontmatter `Value::String` construction remains; prompt descriptions render identically; `cargo check` compiles all touched tests.
- **Guardrails:** Do not change `SkillDiscovery` semantics or prompt output format.
- **Verification:** `cargo check`; run:
  - `cargo test agent::prompt::tests::skills_list_is_deterministic_and_empty_is_none`
  - `cargo test agent::prompt::tests::skills_list_uses_name_fallback_for_empty_or_whitespace_descriptions`
- **Risk:** Medium compile churn, low runtime risk because field is crate-internal.

### Task 9 — Changelog decision/update

- **What:** Either update root changelog or document skip in implementation summary.
- **Where:** `CHANGELOG.md` under `[Unreleased]`.
- **Why:** Changelog location requested; release note may be expected for bugfix batch.
- **Acceptance criteria:** If updated, one concise `### Fixed` bullet covers skill discovery frontmatter/collision/size/TUI metadata fixes; historical sections untouched.
- **Guardrails:** No broad changelog rewrite.
- **Verification:** `git diff -- CHANGELOG.md` if edited.
- **Risk:** Low. Potential merge conflict near `[Unreleased]`.

### Task 10 — Final hygiene and verification

- **What:** Remove dead code/imports, format, compile, lint, and test.
- **Where:** repo root.
- **Why:** Type and discovery changes can leave unused imports and hidden regressions.
- **Acceptance criteria:** All 7 findings fixed; focused tests added where required; no dead imports/helpers; full verification passes or failures are reported with exact evidence.
- **Guardrails:** Do not chase unrelated warnings except those caused by changes.
- **Verification commands:**
  - `cargo fmt --check`
  - `cargo check`
  - `cargo clippy -- -D warnings`
  - `cargo test skills::tests`
  - `cargo test --quiet` (harness-safe full-suite equivalent of requested `cargo test`)
  - `git diff --check`
  - `git status --short --branch`
- **Risk:** Medium. Full suite may expose unrelated failures; report exact failing command/output.

## Finding Risk Assessment

| Finding | Risk | Impact | Mitigation |
|---|---:|---|---|
| S1 CRLF frontmatter | Low | CRLF body may normalize to LF. | Test exact expected body; keep signature unchanged. |
| S2 same-root collision | Low | New diagnostics can affect exact-count tests. | Add collision-specific test; keep overwrite behavior. |
| S4 missing home | Low | Sentinel could be poorly chosen. | Helper-test `None`; ensure path is not relative/cwd-based. |
| P1 TUI body retention | Medium | Body stripping too early would break `skill` tool. | Strip only TUI config copy; test metadata-only helper. |
| S3 TOCTOU | Medium | Symlink/non-regular checks can regress. | Preserve `symlink_metadata`; add symlink regression test. |
| P2 redundant exists | Low | Direct/nested discovery can regress. | Run existing nested/direct discovery tests. |
| O1 string frontmatter | Medium | Compile-touch across tests and prompt consumer. | Update all literals/consumer; run `cargo check` early. |

## Completion Checklist

- S1 CRLF frontmatter test passes.
- S2 same-root collision diagnostic test passes.
- S4 helper test proves missing home cannot become cwd-relative.
- P1 TUI receives metadata-only discovered skills; toggle/autocomplete behavior preserved.
- S3 same-handle size/read implemented; oversized and symlink tests pass.
- P2 discovery still finds direct and one-level grouped skills without `exists()` probes.
- O1 `Skill.frontmatter` is `BTreeMap<String, String>`; consumers/tests updated.
- Changelog path identified as `CHANGELOG.md`; entry added or skip rationale recorded.
- `cargo fmt --check`, `cargo check`, `cargo clippy -- -D warnings`, `cargo test skills::tests`, and `cargo test --quiet` pass.

## Ready for Implementation

YES.
