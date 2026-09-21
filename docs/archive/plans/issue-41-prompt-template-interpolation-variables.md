# Plan: Issue #41 Prompt Template Interpolation Variables

## Objective
Implement GitHub issue #41 and PRD-0055 by adding three strict runtime prompt-template variables: `{{has_ripgrep}}`, `{{operating_system}}`, and `{{terminal_environment}}`. Preserve existing `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` behavior, keep unknown/malformed template syntax loud, update user docs, changelog, and prepare a PR with `Closes #41`.

## Issue / PRD Summary
- **Issue:** #41 — enhance system prompt with injectable interpolation.
- **URL:** https://github.com/magimetal/magi-code/issues/41
- **State / labels:** OPEN, no labels observed.
- **PRD:** PRD-0055 `docs/prd/0055-prompt-template-interpolation-variables.md`.
- **Related docs:** PRD-0018 `docs/prd/0018-runtime-prompt-template-files.md`; ADR-0013 `docs/adr/0013-runtime-markdown-prompt-templates.md`.
- **User-visible result:** prompt templates can include concise local runtime facts without hardcoding machine-specific prose.

## Current Branch / Repo Status
- **Observed command:** `pwd && git status --short --branch && gh issue view 41 --json number,title,state,labels,body,url`
- **Observed result:** working directory is `/Users/magimetal/.supacode/repos/magi-code/issue-41`; branch `issue-41...origin/main [behind 1]`; existing changes before this plan: `M docs/prd/README.md`, `?? docs/prd/0055-prompt-template-interpolation-variables.md`.
- **Planning constraint:** do not overwrite PRD/index work. Implementation should inspect branch divergence before commit/push, but do not rebase/merge unless maintainer instructs.

## ADR Decision
No new ADR expected. PRD-0055 keeps work inside the existing ADR-0013 runtime markdown prompt-template architecture. Reassess only if implementation introduces a broader template engine, persistent environment registry, provider/session architecture changes, or new prompt precedence semantics.

## Current Evidence
- `src/agent/prompt.rs` renders system fragments with `TemplateValues { tools_list, skills_list }` and currently accepts only exact `TOOLS_LIST` / `SKILLS_LIST` in `system.md`, `tools.md`, `skills.md`, and `compact.md` rendering.
- `src/agent/prompt.rs::build_system_prompt_from_templates` assembles rendered `system.md`, `tools.md`, optional subagents section, `skills.md`, then dynamic `AGENTS.md` instructions.
- `src/subagents/profiles.rs::render_subagents_template` is a separate renderer that supports only `{{LIST_SUBAGENTS}}` for `prompts/subagents.md` / user override.
- `prompts/system.md`, `prompts/tools.md`, and `prompts/skills.md` are bundled defaults; only `tools.md` and `skills.md` currently use template variables.
- `README.md` links detailed prompt docs but only lists `~/.mc/prompts/*.md` in config essentials.
- `docs/features/instructions-prompts-skills-and-agents.md` currently documents supported variables as `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` in `subagents.md`.
- `src/tools/grep.rs` detects ripgrep availability by attempting to spawn `rg`; prompt facts should use similarly local bounded detection without shell/network/credential reads.

## Implementation Tasks

### 1. Add failing prompt-renderer tests for new runtime fact variables
- **What:** Add tests before implementation proving each new variable renders in system prompt fragments and strict diagnostics remain exact.
- **References:**
  - `src/agent/prompt.rs` test module
  - `docs/prd/0055-prompt-template-interpolation-variables.md` acceptance criteria
- **Acceptance criteria:**
  - Test `runtime_fact_variables_render_in_system_prompt_fragments` fails before implementation and passes after.
  - Test covers `{{has_ripgrep}}`, `{{operating_system}}`, and `{{terminal_environment}}` in at least `system.md`; add `tools.md` / `skills.md` coverage if renderer scoping makes that non-obvious.
  - Test uses injected deterministic fact values; no dependency on developer machine OS, terminal, or installed `rg`.
  - Existing `TOOLS_LIST` and `SKILLS_LIST` tests still pass without expected output changes.
  - Unknown-variable test expected supported-variable list includes new lowercase runtime facts plus existing uppercase list variables for the system renderer.
  - Whitespace/case typo tests cover `{{HAS_RIPGREP}}`, `{{has_ripgrep }}`, and `{{ terminal_environment }}` as errors.
  - Malformed syntax tests still cover missing closing braces and stray closing braces.
- **Guardrails:**
  - Do not make variable matching case-insensitive.
  - Do not accept whitespace inside `{{...}}` unless docs and tests are intentionally changed; PRD expects exact syntax.
  - Do not use process environment mutation where a pure helper can accept test inputs.
- **Verification:**
  - `cargo test runtime_fact_variables_render_in_system_prompt_fragments`
  - `cargo test unknown_variable_is_actionable_error`
  - `cargo test malformed_variable_is_actionable_error`
  - `cargo test prompt_template_variable_spacing_is_rejected` after adding/renaming the whitespace regression test.

### 2. Add crate-private runtime fact value model and deterministic helpers
- **What:** Extend `TemplateValues` or a small crate-private helper to include runtime fact strings with testable pure functions.
- **References:**
  - `src/agent/prompt.rs` (`TemplateValues`, `render_fragment`, tests)
  - `src/tools/grep.rs` for existing local `rg` availability precedent
- **Acceptance criteria:**
  - `{{has_ripgrep}}` renders as documented prose, e.g. `ripgrep is available` or `ripgrep is not available`.
  - `{{operating_system}}` renders stable friendly names for known Rust target OS values: `macOS`, `Linux`, `Windows`; fallback documented for unknown values, e.g. `the operating system is <target_os>`.
  - `{{terminal_environment}}` renders a bounded summary from allowlisted terminal indicators only: `TERM_PROGRAM`, `TERM`, `COLORTERM`.
  - Missing terminal indicators render a documented fallback such as `terminal environment is unspecified`.
  - Fact collection is local and bounded: no provider/network calls, no credential file reads, no shell invocation, no full environment dump, no unbounded command output.
  - Tests cover `rg` available/unavailable by dependency injection, OS known/fallback mapping, terminal present/fallback mapping.
- **Guardrails:**
  - Do not include `SHELL`, usernames, home paths, tokens, API keys, or arbitrary environment variables in terminal output.
  - Do not add public crate exports for fact helpers.
  - Do not store runtime facts in settings, auth, session JSONL, or cache metadata separately; rendered prompt text already participates in existing prompt-sensitive behavior.
  - Do not execute `which`, `where`, or a shell pipeline; if using command detection, call `rg --version` directly with stdout/stderr to null or inject path-check/spawn abstraction for tests.
- **Verification:**
  - `cargo test runtime_fact_values_report_ripgrep_availability`
  - `cargo test operating_system_value_uses_friendly_names_and_fallback`
  - `cargo test terminal_environment_uses_allowlist_and_unspecified_fallback`

### 3. Extend system template rendering without changing prompt assembly semantics
- **What:** Wire runtime fact values into existing system prompt fragment rendering while preserving load precedence, order, cache sensitivity, and list variables.
- **References:**
  - `src/agent/prompt.rs` (`build_system_prompt_from_templates`, `render_fragment`, `load_compact_prompt`)
  - `src/agent/mod.rs` (`Agent::new_with_prompt_dir_and_subagents`)
  - PRD-0018 / ADR-0013 prompt assembly order
- **Acceptance criteria:**
  - `system.md`, `tools.md`, and `skills.md` support `{{has_ripgrep}}`, `{{operating_system}}`, and `{{terminal_environment}}` using the same values for one prompt assembly.
  - Existing `{{TOOLS_LIST}}` and `{{SKILLS_LIST}}` render unchanged.
  - Final prompt section order remains: system, tools, optional subagents section, skills, dynamic `AGENTS.md` instructions.
  - Rendered system prompt text differs when injected fact values differ; existing cache-sensitive behavior can observe the changed prompt string.
  - Classic interactive shell, `--print`, Mission Control TUI, and subagent runs inherit behavior through existing `Agent::new_with_prompt_dir_and_subagents` path.
  - `compact.md` behavior is intentionally decided and tested: either keep runtime fact vars unsupported there with clear docs, or support the same strict fact vars without changing compaction semantics. Prefer no new compact docs unless implementation makes them valid.
- **Guardrails:**
  - Do not change user prompt directory resolution, bundled fallback behavior, `MC_HOME`, or `AGENTS.md` discovery order.
  - Do not add template loops, conditionals, filters, includes, defaults, escaping, expressions, or arbitrary env interpolation.
  - Do not change provider request schemas, tool permissions, session replay, or context budget policy.
- **Verification:**
  - `cargo test system_prompt_includes_agents_tools_subagents_and_skill_names_in_order`
  - `cargo test user_overrides_take_precedence_independently`
  - `cargo test missing_user_overrides_fall_back_to_bundled_defaults`
  - `cargo test rendered_system_prompt_changes_when_runtime_facts_change` after adding this regression test.

### 4. Preserve and align `{{LIST_SUBAGENTS}}` behavior
- **What:** Keep subagent metadata template rendering strict and preserve `{{LIST_SUBAGENTS}}`; only add runtime fact vars to `subagents.md` if implementation intentionally shares renderer support and PRD docs say they are valid there.
- **References:**
  - `src/subagents/profiles.rs` (`render_subagents_template`, tests around `subagents.md`)
  - `prompts/subagents.md`
  - `docs/features/parallel-subagents.md` if variable behavior is documented there
- **Acceptance criteria:**
  - Existing `{{LIST_SUBAGENTS}}` behavior remains unchanged in bundled and user override `subagents.md`.
  - Unsupported variable diagnostics for `subagents.md` name the fragment and supported variables.
  - If runtime fact vars are made valid in `subagents.md`, docs explicitly list that scope and tests cover `{{LIST_SUBAGENTS}}` plus one runtime fact in same template.
  - If runtime fact vars remain scoped to system prompt fragments only, docs state `{{LIST_SUBAGENTS}}` is subagents-template-specific and no PRD acceptance criterion is violated because subagent system prompts use the shared assembled system prompt.
- **Guardrails:**
  - Do not expose subagent prompt bodies in parent prompt metadata.
  - Do not weaken profile diagnostics, symlink rejection, or metadata-only parent exposure.
  - Do not refactor the subagent renderer unless needed for correctness; surgical preservation is preferred.
- **Verification:**
  - `cargo test rendered_parent_metadata_uses_prompt_template_and_placeholder`
  - `cargo test rendered_parent_metadata_excludes_prompt_bodies`
  - Add/adjust `cargo test subagents_template_supported_variables_are_actionable` if diagnostics change.

### 5. Update bundled prompt copy only if useful, not required
- **What:** Decide whether bundled defaults should immediately use the new variables, then make the minimal prompt copy change.
- **References:**
  - `prompts/system.md`
  - `prompts/tools.md`
  - `prompts/skills.md`
  - PRD-0055 open question about bundled prompt usage
- **Acceptance criteria:**
  - If bundled `prompts/system.md` uses new variables, add a compact system-information block with all three variables and update tests/snapshots by exact rendered text behavior.
  - If bundled defaults do not use new variables, user overrides can still render them and docs examples show usage.
  - No machine-specific hardcoded facts are added to bundled prompts.
- **Guardrails:**
  - Keep prompt copy small; avoid broad behavioral prompt rewrites unrelated to issue #41.
  - Do not add secrets or full environment data to bundled prompt text.
- **Verification:**
  - `cargo test bundled_tools_prompt_lists_canonical_bash_tool_with_description`
  - `cargo test runtime_fact_variables_render_in_system_prompt_fragments`
  - Manual `git diff -- prompts/system.md prompts/tools.md prompts/skills.md` review for surgical copy.

### 6. Update user-facing documentation and changelog
- **What:** Document supported variables, scope, rendered meaning, strict errors, and PRD-linked changelog entry.
- **References:**
  - `README.md`
  - `docs/features/instructions-prompts-skills-and-agents.md`
  - `CHANGELOG.md`
  - `docs/prd/0055-prompt-template-interpolation-variables.md`
- **Acceptance criteria:**
  - Feature docs list all supported variables: `{{has_ripgrep}}`, `{{operating_system}}`, `{{terminal_environment}}`, `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` with scope per fragment.
  - Docs include example rendered meanings, exact/case-sensitive syntax, no-whitespace rule, and unsupported/malformed error behavior.
  - Docs state runtime facts are local/bounded and terminal summary uses only allowed non-secret indicators.
  - README either links to the detailed docs with a concise prompt-template variable note or expands the `~/.mc/prompts/*.md` row enough to make the new surface discoverable.
  - Changelog gets a concise entry referencing PRD-0055 and issue #41; no mention of in-repo `mc` binary.
- **Guardrails:**
  - Do not document arbitrary environment interpolation.
  - Do not imply variables are available in unsupported fragment types.
  - Do not claim live provider/network behavior is involved.
- **Verification:**
  - `rg "has_ripgrep|operating_system|terminal_environment|TOOLS_LIST|SKILLS_LIST|LIST_SUBAGENTS" README.md docs/features/instructions-prompts-skills-and-agents.md CHANGELOG.md`
  - Manual docs readback against PRD-0055 acceptance criteria.

### 7. Run focused and full verification
- **What:** Prove implementation behavior and repository health before commit.
- **References:**
  - `src/agent/prompt.rs`
  - `src/subagents/profiles.rs` if touched
  - `README.md`
  - `docs/features/instructions-prompts-skills-and-agents.md`
  - `CHANGELOG.md`
- **Acceptance criteria:**
  - All new targeted tests pass.
  - Existing prompt-template, subagent-template, and docs-visible variable behavior remains valid.
  - Full Rust verification passes before commit.
  - Dead imports, dead helpers, unused exports, and unused tests are removed.
- **Guardrails:**
  - Do not commit if verification fails.
  - Do not hide warnings with `allow`, `as any`-style escapes, or test-only public exports.
  - Do not run live provider/OAuth tests as part of default verification.
- **Verification:**
  ```bash
  cargo fmt --check
  cargo test runtime_fact_variables_render_in_system_prompt_fragments
  cargo test runtime_fact_values_report_ripgrep_availability
  cargo test operating_system_value_uses_friendly_names_and_fallback
  cargo test terminal_environment_uses_allowlist_and_unspecified_fallback
  cargo test unknown_variable_is_actionable_error
  cargo test malformed_variable_is_actionable_error
  cargo test system_prompt_includes_agents_tools_subagents_and_skill_names_in_order
  cargo test rendered_parent_metadata_uses_prompt_template_and_placeholder
  cargo test
  cargo clippy -- -D warnings
  ```
  Optional script-safe smoke after tests:
  ```bash
  cargo run --bin magi-code -- --help
  ```

### 8. Execute git-issue-fix PR workflow after verification
- **What:** Follow implementation workflow notes from `git-issue-fix`: verify tooling/auth, commit, push, and open PR linked to issue #41.
- **References:**
  - GitHub issue #41
  - `CHANGELOG.md`
  - Recent commit history from `git log --oneline -5`
- **Acceptance criteria:**
  - Before PR work, run `gh auth status` and `git rev-parse --is-inside-work-tree`.
  - Inspect `git status --short --branch`; account for branch being behind `origin/main` by 1 before push/PR. If push is rejected or history policy is unclear, stop and report blocker rather than force-pushing.
  - Commit includes implementation, tests, docs, and changelog only; pre-existing PRD files are either intentionally included by maintainer direction or left untouched.
  - Commit message follows repository style, e.g. `feat: add prompt template runtime facts`.
  - Push current branch.
  - Create PR with title/body summarizing issue #41, PRD-0055 scope, tests run, risk notes, and `Closes #41`.
- **Guardrails:**
  - Do not force-push without explicit permission.
  - Do not include OAuth/API credentials, terminal env dumps, or real secret-looking values in commit, tests, changelog, or PR body.
  - Do not mark PRD-0055 Completed unless all acceptance criteria are implemented and docs/index lifecycle update is explicitly included.
- **Verification:**
  ```bash
  gh auth status
  git rev-parse --is-inside-work-tree
  git log --oneline -5
  git diff --check
  git status --short --branch
  git push
  gh pr create --title "Add prompt template runtime facts" --body "$(cat /tmp/issue-41-pr-body.md)"
  ```

## Final Verification Checklist
- `{{has_ripgrep}}` renders available/unavailable prose from local bounded detection.
- `{{operating_system}}` renders stable friendly OS text with fallback.
- `{{terminal_environment}}` renders allowlisted terminal summary or unspecified fallback.
- `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` behavior remains unchanged where valid.
- Unknown, misspelled, whitespace-padded, and malformed variables fail with fragment name, offending token, and supported-variable list.
- README, feature docs, and changelog mention the new variable surface accurately.
- No new public crate export, binary target, credential storage, provider/network call, prompt precedence change, or general templating language is introduced.

## Risks / Unknowns
- **Observed:** branch is behind `origin/main` by 1 and has pre-existing PRD/index edits; implementation must avoid accidental overwrite or force-push.
- **Observed:** system and subagent template rendering are separate; diagnostics may drift unless either shared carefully or tested separately.
- **Inferred:** terminal env output can accidentally leak host detail if implemented as broad env dump; keep strict allowlist.
- **Unknown:** whether bundled `prompts/system.md` should immediately include all three variables. PRD says optional; safest implementation can expose variables and document examples unless maintainer wants default prompt copy changed.
- **Risk:** adding runtime command detection for `rg` could become slow or platform-fragile. Keep it direct, bounded, no shell, and test through injection.

## Plan Self-Review
- Each task includes What, References, Acceptance criteria, Guardrails, and Verification.
- Scope matches PRD-0055 and issue #41 without adding template language features.
- Verification includes focused tests, docs checks, changelog, full Rust checks, and PR workflow.
- ADR remains unnecessary unless implementation crosses PRD out-of-scope architecture boundaries.
