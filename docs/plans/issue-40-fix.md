# Issue #40 Fix Plan: `#` Context Injection Tags

## Issue Context

- Issue: #40
- Title: `use #for injecting certain additional context bits into a prompt`
- Objective: add predefined prompt context tags expanded after prompt submission, with Mission Control autocomplete.
- Initial tags: `#tree` runs `tree`; `#git-status` runs `git status`.
- Required workflow: preflight repo/GitHub status, implement, verify, update `CHANGELOG.md`, commit, push, open PR with `Closes #40`.

## PRD-0054 Alignment

- Source of acceptance: `docs/prd/0054-hash-context-injection-tags.md`.
- PRD status at planning time: `Draft`; make it `Active` before code work starts, then `Completed` only after implementation and verification meet all acceptance criteria.
- `docs/prd/README.md` already indexes PRD-0054; keep index status synchronized when PRD status changes.
- ADR decision: ADR not needed if implementation stays inside existing blocking runtime, existing shell/tool bounds, existing shared provider/session path, existing TUI autocomplete model, no new dependency, no config/settings/persistence schema, and no new provider/session middleware architecture. Create/update ADR only if those boundaries change.

## PRD Acceptance Mapping Summary

| PRD-0054 acceptance area | Plan coverage |
| --- | --- |
| Exact `#tree` / `#git-status` expansion, duplicates once, first-seen order, unknown tags ignored | Tasks 2, 3 |
| Existing bash/shell cwd preflight, timeout, process cleanup, output bounds, visible failure context | Tasks 2, 6 |
| Shared behavior across top-level user-submitted print mode, classic shell, and Mission Control before provider request construction | Task 3 |
| Session replay/provider truth and context budget sees expanded prompt | Task 3 |
| Mission Control `#` autocomplete plus no regressions for `/`, `@`, `$` | Task 4 |
| README/feature docs/changelog describe tags, timing, cwd, bounds, failures | Task 5 |
| Automated parser/format/failure/provider/budget/autocomplete verification plus manual TTY caveat | Tasks 2, 3, 4, 6 |
| Preflight git/GitHub status and PR body issue-fix checklist | Tasks 1, 6 |

## Current Code Surface

- Autocomplete parsing/sources: `src/tui/input/autocomplete.rs`, `src/tui/input/autocomplete_sources.rs`, `src/tui/input/mod.rs`.
- TUI rendering/help: `src/tui/render/prompt.rs`, `src/tui/input/keybindings.rs`, `docs/features/mission-control-tui.md`.
- Shared top-level provider/session path: `src/agent/runner.rs`, `src/agent/mod.rs`, plus print/classic/TUI callers.
- Existing shell safety/bounds: `src/tools/bash.rs`, `src/shell/runtime.rs`, `src/tools/args.rs`.
- Similar PRDs/features: `docs/prd/0038-at-filename-file-tag-autocomplete.md`, `docs/prd/0039-skill-tag-autocomplete.md`.

## Implementation Decisions To Lock During Code Work

- Token boundaries: recognize only literal standalone tokens `#tree` and `#git-status`. Exact rule: tag starts at `#`; byte before `#` must be start-of-prompt or a non-identifier byte where identifier is `[A-Za-z0-9_-]`; byte after the tag must be end-of-prompt or a non-identifier byte. Therefore `#tree`, `(#tree)`, `#tree,`, and `see #git-status now` match; `abc#tree`, `#treehouse`, `#git-status-old`, bare `#`, `#40`, and unknown hash tokens do not match. Markdown headings such as `# Heading` remain ordinary text; a line containing standalone `#tree` is an intentional tag.
- Provider prompt format: choose stable deterministic context block format, based on PRD suggested XML-like block, then test exact rendering and document it.
- Prompt/session representation: prefer persisting effective provider prompt through existing `UserInput` path for replay truth. If implementation preserves raw display separately, prove provider-truthful replay with tests and do not add schema/persistence architecture without PRD/ADR update.
- Expansion scope: expand only top-level user-submitted prompts from print mode, classic interactive shell, and Mission Control. Do not expand subagent prompts, internal/tool-generated prompts, system/developer/instruction prompts, session title prompts, hook payloads, or provider continuation/tool-call text.
- Output sizing: rely on existing shell output bounds for v1. Do not add tag-specific size config unless PRD scope changes.
- Documentation placement: README and Mission Control docs are required; update commands/tools safety docs only if final code/docs surface needs cross-reference.

## Tasks

### Task 1 — Preflight repo/GitHub state and activate PRD-0054 before code

- What: Capture repository/GitHub starting state, confirm issue context, then change PRD-0054 from `Draft` to `Active` and update `docs/prd/README.md` index status before implementation begins.
- References:
  - `docs/prd/0054-hash-context-injection-tags.md`
  - `docs/prd/README.md`
  - GitHub issue #40
- Acceptance criteria:
  - Preflight evidence recorded in execution notes or PR prep: `git status --short --branch`, `git remote -v`, `gh auth status`, and `gh issue view 40 --json number,title,state,url`.
  - Worktree starts clean or unrelated existing changes are explicitly identified and left untouched.
  - Issue #40 is reachable and open before implementation work.
  - PRD-0054 status is `Active` before production/test code changes.
  - README index row for PRD-0054 says `Active`.
  - PRD still states ADR not needed unless new config/persistence/dependency/runtime architecture change appears.
- Guardrails:
  - Do not mark PRD `Completed` before implementation and verification pass.
  - Do not start code work while PRD/index disagree.
  - Do not overwrite unrelated uncommitted user changes.
  - Do not continue GitHub workflow if `gh auth status` fails; report blocker.
- Verification:
  - Re-read PRD-0054 header and README index row.
  - Save or quote command evidence from `git status --short --branch`, `git remote -v`, `gh auth status`, and `gh issue view 40 --json number,title,state,url`.

### Task 2 — Add private context injection registry and expander

- What: Add crate-private registry, parser, command definitions, command runner seam, and effective prompt renderer for predefined hash tags.
- References:
  - `src/lib.rs`
  - `src/prompt_injections.rs` (new or equivalent private module)
  - `src/tools/bash.rs`
  - `src/shell/runtime.rs`
  - `src/tools/args.rs`
- Acceptance criteria:
  - Registry contains `tree` -> `tree` and `git-status` -> `git status`, plus metadata usable by TUI without public crate exports.
  - Parser recognizes only standalone `#tree` and `#git-status` per exact token-boundary rule in this plan.
  - Unknown hash tokens, bare `#`, Markdown headings such as `# Heading`, `#40`, suffix/prefix forms like `abc#tree`, `#treehouse`, and `#git-status-old` do not execute commands.
  - Duplicate recognized tags execute once in first-seen order.
  - Expander appends no context section when prompt has no recognized tags.
  - Context block includes command name, bounded stdout/stderr, and bounded failure/status details when command fails.
- Guardrails:
  - No external dependency.
  - No public crate export unless external-use evidence and focused test coverage exist.
  - No config/settings/persistence schema.
  - Do not bypass cwd preflight, timeout cleanup, process-tree termination, bounded output, or redaction/sanitization paths.
- Verification:
  - Add focused unit tests for exact matches, boundary non-matches, unknown tags, duplicate suppression, no-tag unchanged prompts, prompt formatting, command failure rendering, and bounded-output behavior using fake runner or safe temp cwd commands.

### Task 3 — Apply expansion in shared top-level provider path

- What: Expand recognized hash tags after top-level user submission and before provider request construction, session replay input, and context budget accounting.
- References:
  - `src/agent/runner.rs`
  - `src/agent/mod.rs`
  - `src/cli/print.rs`
  - `src/cli/interactive.rs`
  - `src/tui/mod.rs`
  - `src/context/` if budget estimation lives there
  - `src/sessions/` if replay evidence/tests need direct coverage
- Acceptance criteria:
  - Print mode, classic interactive shell, and Mission Control use one shared expansion path for top-level user-submitted prompts.
  - Subagent delegated prompts, internal/tool-generated prompts, system/developer/instruction prompts, session title prompts, hook payloads, and provider continuation/tool-call text are not expanded.
  - Prompt editor/user input is not mutated before submit.
  - Provider receives original user prompt plus appended context blocks for recognized tags.
  - No-tag prompts are unchanged.
  - Session replay remains truthful to exact provider input.
  - Context budget estimation sees injected output before request creation and uses existing budget error behavior when too large.
- Guardrails:
  - Preserve blocking/synchronous runtime.
  - Preserve provider stream ordering, tool continuation ordering, cancellation, and duplicate tool-call suppression.
  - Do not emit hook diagnostics or raw hook payloads into provider-visible text.
  - Do not create generic middleware that changes subagent or internal prompt behavior.
- Verification:
  - Add unit/integration coverage proving fake provider or runner seam receives expanded prompt for print/classic/TUI top-level submissions where feasible.
  - Add test proving subagent/internal prompt paths remain unexpanded, or document exact code-path proof if no suitable test seam exists.
  - Add test proving no-tag prompt remains unchanged.
  - Add test proving budget/check path sees expanded prompt.

### Task 4 — Extend Mission Control autocomplete for `#` tags

- What: Add context-injection autocomplete kind/source and display labels using existing popup behavior.
- References:
  - `src/tui/input/autocomplete.rs`
  - `src/tui/input/autocomplete_sources.rs`
  - `src/tui/input/mod.rs`
  - `src/tui/render/prompt.rs`
  - `src/tui/input/keybindings.rs`
  - `src/tui/state/mod.rs`
- Acceptance criteria:
  - Typing `#` or partial tags such as `#git` shows deterministic `#tree` and/or `#git-status` candidates.
  - Accepting with `Tab`/`Enter` replaces only the active hash token, preserves surrounding text, positions cursor after inserted tag, and does not submit prompt.
  - Autocomplete never executes `tree` or `git status`.
  - Existing `/`, `@`, and `$` autocomplete behavior remains unchanged.
  - Popup labels distinguish context injections from slash commands, files, and skills.
- Guardrails:
  - Keep autocomplete display/input-only.
  - Do not serialize autocomplete state into sessions or provider payloads.
  - Do not bypass `CommandRegistry` for slash commands.
- Verification:
  - Add/extend TUI autocomplete tests for hash token detection anywhere, accept behavior, no-submit behavior, coexistence with `/`, `@`, `$`, dismissal, and unknown/no-match behavior.

### Task 5 — Document feature, changelog, and PRD completion

- What: Document supported hash tags, execution timing, active cwd, output bounds, command failures, and update release/governance artifacts.
- References:
  - `README.md`
  - `docs/features/mission-control-tui.md`
  - `docs/features/commands-and-interfaces.md` if shared prompt behavior is documented there
  - `docs/features/tools-and-safety.md` if shell safety wording needs cross-reference
  - `CHANGELOG.md`
  - `docs/prd/0054-hash-context-injection-tags.md`
  - `docs/prd/README.md`
- Acceptance criteria:
  - User docs mention `#tree` and `#git-status`.
  - Docs state autocomplete inserts literal tags and commands run only after prompt submission.
  - Docs state expansion applies to top-level user-submitted print, classic shell, and Mission Control prompts only.
  - Docs state commands run in active cwd under existing bounded shell execution and failures appear as bounded context.
  - Changelog `[Unreleased]` references issue #40 and PRD-0054.
  - After implementation and verification pass, PRD-0054 status and README index change to `Completed` with completion notes/revision history.
- Guardrails:
  - Do not document `mc` as an in-repo binary.
  - Do not expose credentials, secret paths, tokens, or local private data in examples.
  - Do not mark PRD complete before tests/docs pass.
- Verification:
  - Re-read touched docs, changelog, PRD, and README index row.

### Task 6 — Full verification, cleanup, commit, push, PR

- What: Run focused and repository verification, remove dead code/imports, confirm final repo/GitHub state, then complete issue-fix git workflow.
- References:
  - All changed source/test/docs files
  - `CHANGELOG.md`
  - `docs/prd/0054-hash-context-injection-tags.md`
  - `docs/prd/README.md`
- Acceptance criteria:
  - New and existing relevant tests pass.
  - No unused imports, dead exports, unused helpers, or unreferenced files remain.
  - Worktree contains only intended implementation, tests, docs, changelog, and PRD/index changes.
  - Commit message follows repo style and mentions issue #40.
  - Branch is pushed.
  - PR body includes checklist: `Closes #40`; summary of parser/expander, top-level provider path, TUI autocomplete, docs/governance changes; verification commands with outcomes; manual real-TTY caveat if not run; PRD-0054 completion status; statement that no subagent/internal prompt expansion was added.
- Guardrails:
  - Do not add another Cargo binary target.
  - Do not commit before verification evidence exists.
  - Do not push/open PR with unrelated changes or secrets.
  - Do not omit failed/skipped verification from PR body.
- Verification:
  - `git status --short --branch`
  - `git diff --stat`
  - `git diff --check`
  - `cargo fmt --check`
  - `cargo check`
  - `cargo test autocomplete -- --nocapture`
  - `cargo test prompt_injections -- --nocapture` or exact module test name chosen during implementation
  - `cargo test --quiet`
  - `cargo clippy -- -D warnings`
  - `cargo run --bin magi-code -- --help`
  - Manual controlled prompt/path smoke for `#git-status` via fake provider/runner seam if available.
  - Manual real-TTY Mission Control smoke remains recommended for popup placement and terminal key delivery if harness cannot exercise it.
  - Before PR: `gh auth status`, `gh issue view 40 --json number,title,state,url`, and final `git status --short --branch`.

## Risks / Unknowns

- `tree` may be absent; this must produce bounded failure context, not fatal prompt failure.
- `tree` output can be large; existing bounds should cap output, and existing budget errors may reject oversized effective prompts.
- Raw transcript display versus effective persisted prompt needs implementation evidence; provider-truthful replay is required.
- Token-boundary rules are now pinned in this plan, but implementation must prove they avoid accidental prefix/suffix matches and issue-reference execution.
- Expansion scope must stay limited to top-level user-submitted print/classic/TUI prompts; subagent/internal prompt expansion would be scope drift.
- Manual real-TTY validation may remain unverified in API harness; PR must state that caveat if not run.
