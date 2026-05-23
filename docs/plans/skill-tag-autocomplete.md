# Plan: Skill Tag Autocomplete in Mission Control

## Objective
Add Mission Control prompt autocomplete for `$skill-name` references anywhere in the prompt. The implementation must reuse the existing autocomplete popup and file-token editing model, fuzzy-match enabled discovered skills deterministically, and avoid changing skill discovery, provider payload semantics, sessions, or slash/file autocomplete behavior.

## Context and Constraints
- PRD: `docs/prd/0039-skill-tag-autocomplete.md`.
- TUI architecture is blocking/synchronous and display-state only; render must remain deterministic and must not mutate business state.
- Existing autocomplete surface lives in `src/tui/autocomplete.rs`, `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/render_prompt.rs`, and candidate assembly in `src/tui/mod.rs`.
- Existing file autocomplete already provides token detection, replacement, bounded fuzzy ranking, and candidate assembly patterns.
- Skill source must be the already-filtered enabled skill set (`self.skills`) in Mission Control, not a new discovery pass during prompt editing.
- Prefer no new dependency; reuse/refactor local fuzzy scoring unless implementation proves it insufficient.

## Implementation Tasks

### 1. Extend autocomplete data model for skill candidates
- **What:** Add `AutocompleteKind::SkillTag`, `AutocompleteCandidate::skill_tag(name)`, `$` insertion/display behavior, and `description` text that clearly identifies skills.
- **References:** `src/tui/autocomplete.rs`, `src/tui/state.rs`.
- **Acceptance criteria:**
  - Skill candidates render insertion text as `$<skill-name>`.
  - Existing slash command and file tag insertions remain unchanged.
  - Candidate kind comparisons still preserve selected item when recomputing.
- **Guardrails:**
  - Do not add execution behavior to autocomplete candidates.
  - Do not serialize autocomplete state or add public crate exports.
- **Verification:** Unit tests in `src/tui/autocomplete.rs` or existing TUI test modules covering `insertion()`/`display()` for all three kinds.

### 2. Add active `$` token detection using the file-token model
- **What:** Extend `active_token_range` to detect a skill token starting at `$` anywhere before the cursor, using the same cursor-clamping and active-token replacement range approach as `@` file tags.
- **References:** `src/tui/autocomplete.rs`, existing `active_file_token_range`, `is_file_token_terminator`.
- **Acceptance criteria:**
  - `$` tokens trigger at beginning, middle, and end of prompt.
  - Detection works after whitespace and punctuation.
  - Cursor movement into/out of a `$` token shows/hides suggestions correctly.
  - Slash command tokens retain highest priority at prompt start; file tags and skill tags coexist without cross-triggering.
- **Guardrails:**
  - Do not change slash command semantics: `/` autocomplete remains first-token-only.
  - Do not treat submitted `$skill-name` as structured metadata.
  - Keep token operations byte-safe with `prompt::clamp_char_boundary`.
- **Verification:** Unit tests for active token range or state recompute covering `$rust`, `please use $rust`, punctuation boundaries, cursor inside/outside token, `/n`, and `@src` coexistence.

### 3. Reuse deterministic fuzzy matching for skills
- **What:** Refactor or reuse the existing local `fuzzy_score` to score `SkillTag` candidates. Rank exact matches, prefix matches, contiguous substring matches, then broader fuzzy matches; tie-break by skill name for determinism. Keep candidate count bounded by `MAX_AUTOCOMPLETE_MATCHES`.
- **References:** `src/tui/autocomplete.rs` (`file_matches`, `fuzzy_score`, `MAX_AUTOCOMPLETE_MATCHES`).
- **Acceptance criteria:**
  - Partial non-prefix queries can match relevant skill names.
  - Empty `$` query returns bounded deterministic enabled-skill suggestions.
  - Ranking is deterministic and test-covered.
- **Guardrails:**
  - Do not add a fuzzy-match dependency unless local logic cannot satisfy tests, and document justification before adding one.
  - Do not scan skill files or read skill bodies during recompute.
- **Verification:** Unit tests for exact/prefix/substr/fuzzy ranking and candidate cap behavior.

### 4. Source skill autocomplete candidates from enabled skills
- **What:** Add candidate assembly for enabled skills in Mission Control startup and update it when `/skills` toggles change enabled state. Build from `self.skills.skills.keys()` so disabled skills are excluded by existing filtering.
- **References:** `src/tui/mod.rs` (`MissionControlApp::run`, `tui_autocomplete_candidates`, `tui_file_autocomplete_candidates`, `set_skill_enabled`), `src/skills/mod.rs` (`filter_enabled_skills`).
- **Acceptance criteria:**
  - Startup autocomplete candidates include slash commands, file tags, and enabled skill tags.
  - Disabled skills are absent from suggestions.
  - Toggling skills via `/skills` updates future `$` suggestions without a restart.
- **Guardrails:**
  - Do not change discovery root priority, diagnostics, or disabled-skill settings semantics.
  - Do not perform discovery on each keypress; candidate list should be prebuilt/updated only when skill availability changes.
  - Do not alter file autocomplete walking bounds.
- **Verification:** Unit tests for a helper such as `tui_skill_autocomplete_candidates(&SkillDiscovery)` and for disabled-skill filtering behavior; integration with `set_skill_enabled` can be covered by a focused helper test if direct app testing is too heavy.

### 5. Wire accept/dismiss/navigation through existing input flow
- **What:** Let existing Tab/Enter accept, Up/Down navigation, and Esc dismissal handle skill tags via the extended shared autocomplete state. Decide and document spacing behavior: recommended v1 is append a trailing space when accepting at prompt end, matching file tags; otherwise replace only the token and preserve following text.
- **References:** `src/tui/autocomplete.rs` (`accept`, `dismiss_for_current_token`), `src/tui/input.rs`, `src/tui/state.rs`.
- **Acceptance criteria:**
  - Accepting `$ru` replaces only `$ru` with `$rust-dev`.
  - Text before and after the active token is preserved.
  - Cursor lands immediately after inserted tag plus any documented trailing space.
  - Dismissal suppresses the same active token until text/cursor context changes, matching existing behavior.
- **Guardrails:**
  - Do not submit a prompt when accepting a visible autocomplete candidate with Enter.
  - Do not auto-load skills, call tools, open modals, or emit transcript/session events on autocomplete accept.
- **Verification:** Existing `src/tui/input.rs` tests extended for Tab/Enter accept, Esc dismiss, Up/Down selection, cursor placement, and no submit on accept.

### 6. Render skill suggestions with the reused popup
- **What:** Update popup title/label logic so skill candidates are visually identified as skills while reusing the existing autocomplete popup layout, bounded rows, selection styling, and deterministic rendering.
- **References:** `src/tui/render_prompt.rs`, `src/tui/render.rs` tests.
- **Acceptance criteria:**
  - Popup title reads `Skill tags` (or equivalent) for skill candidates.
  - Rows show `$skill-name` and a clear skill description.
  - Slash commands still render as slash commands; file tags still render as file tags.
- **Guardrails:**
  - Render code must not mutate state or compute expensive discovery results.
  - Keep popup height bounded by `MAX_AUTOCOMPLETE_VISIBLE_ROWS`.
- **Verification:** Ratatui `TestBackend` render test for a skill autocomplete popup containing title and `$skill-name`, plus regression expectations for existing slash/file titles if already covered or easy to add.

### 7. Document user-visible behavior
- **What:** Update Mission Control documentation/help text for `$skillname` autocomplete, controls, insertion format, disabled-skill filtering, and limitations.
- **References:** `README.md`, `src/tui/keybindings.rs` or wherever `help_text()` content is generated, PRD `docs/prd/0039-skill-tag-autocomplete.md` for wording.
- **Acceptance criteria:**
  - README documents typing `$` plus part of a skill name anywhere in the prompt.
  - Help text mentions `$ anywhere tags enabled skills with fuzzy matching` or equivalent.
  - Existing `/skills`, slash command, and `@` file autocomplete documentation remains accurate.
- **Guardrails:**
  - Do not describe `$skill-name` as automatically loading a skill or changing provider metadata.
  - Do not mention an in-repo `mc` binary; use `magi-code --tui` for command examples.
- **Verification:** Existing help text tests updated to assert the new `$` line and preserve the `@` file line.

### 8. Regression and non-persistence coverage
- **What:** Add focused tests to prove autocomplete remains TUI-local and does not regress prompt submission/session behavior.
- **References:** `src/tui/state.rs`, `src/tui/input.rs`, `src/tui/mod.rs`, `tests/foundation.rs` only if a public/user-visible integration regression needs coverage.
- **Acceptance criteria:**
  - Submitting text containing `$rust-dev` submits literal prompt text.
  - `take_prompt_for_submit` clears autocomplete state as today.
  - Session/provider code receives no new structured skill-tag field.
  - Slash command handling for `/new`, `/quit`, and `/skills` remains unchanged.
- **Guardrails:**
  - Avoid broad integration-test topology unless a unit/module test cannot cover the regression.
  - Do not persist TUI focus/layout/render/autocomplete state into JSONL.
- **Verification:** Focused unit tests in existing TUI modules; use `tests/foundation.rs` only if implementation changes public behavior outside module seams.

## Verification Plan
- Targeted during implementation:
  - `cargo test tui::autocomplete`
  - `cargo test tui::input`
  - `cargo test tui::render`
  - `cargo test tui::mod` or specific generated test names for candidate assembly/helpers
- Final required checks:
  - `cargo fmt --check`
  - `cargo test`
- Manual smoke after automated checks:
  - Run `cargo run --bin magi-code -- --tui` in a repo with multiple skills.
  - Type prose containing `$ru`, navigate suggestions, accept with Tab and Enter, dismiss with Esc, verify replacement/cursor/spacing.
  - Confirm `/n` slash autocomplete and `@src` file autocomplete still work.
  - Toggle a skill off via `/skills`, confirm it disappears from `$` suggestions; toggle back on, confirm it returns.

## Open Decisions / Risks
- **Token terminators:** Recommended v1: reuse file tag terminators for `$` (`whitespace`, quotes, brackets/braces/angles, comma, semicolon, colon). Consider adding `.` if tests reveal prose with sentence punctuation should terminate before periods.
- **Trailing space:** Recommended v1: append a trailing space only when accepting a skill tag at prompt end, matching file-tag behavior and preserving following text otherwise.
- **Candidate metadata:** Recommended v1: show only skill name and `skill` description. Source/root metadata can wait unless UX feedback demands it.
- **Candidate refresh:** Existing startup-built autocomplete vector will need a small rebuild path after `/skills` toggles; keep it local to `MissionControlApp` to avoid render/input ownership leaks.
- **Performance:** Skill names are normally small in count, but matching should remain bounded and avoid per-key filesystem work.
