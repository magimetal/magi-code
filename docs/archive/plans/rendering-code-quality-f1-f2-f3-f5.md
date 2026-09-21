# Rendering Code-Quality Findings F1 F2 F3 F5 Implementation Plan

## Objective

Fix four verified `src/rendering/` Rust code-quality findings while preserving existing rendering behavior outside targeted output-format repairs.

- F1 medium correctness: markdown links currently drop URL destinations.
- F2 low correctness: unclosed-fence detection only counts backticks and does not follow CommonMark fence matching.
- F3 low correctness/documentation: context-diff `!` lines should stay `DiffChanged`; add regression coverage.
- F5 low performance: blank-line checks allocate through `DisplayLine::plain_text()` only to test emptiness.

## Evidence Snapshot

- **Observed:** `src/rendering/markup.rs::render_with_pulldown` has catch-all `_ => {}` after text/code/break/rule handlers, so `Tag::Link` and `Tag::Image` metadata is ignored while label/alt `Event::Text` survives.
- **Observed:** `src/rendering/markup.rs::input_has_unclosed_fence` counts lines where `trim_start().starts_with("```")`, so it misses `~~~`, ignores opener/closer marker length, and accepts 4+ leading spaces as fences.
- **Observed:** `src/rendering/markup.rs::render_unclosed_fence_fallback` only recognizes backtick fences; tilde fallback and multi-fence inputs must be updated with detector or F2 fallback stays inconsistent.
- **Observed:** `src/rendering/diff.rs::classify_diff_line` maps `!` to `DisplayRole::DiffChanged`; context diff format uses `!`, unified diff does not.
- **Observed:** `src/rendering/mod.rs::DisplayLine::plain_text()` allocates a `String`; `markup.rs::push_blank_if_needed` and `trim_trailing_blank` use it only for `.is_empty()`.
- **Observed:** Required repo guidance read: `AGENTS_CUSTOM.MD`, `src/AGENTS.md`, `docs/AGENTS.md`, and root generated `AGENTS.md` already injected.

## Documentation Decisions

- PRD: skipped. Work repairs existing renderer correctness/performance; no new product surface or scope boundary.
- RFC: skipped. One obvious implementation path inside existing private renderer modules.
- ADR: skipped. No public API, dependency, persistence format, runtime architecture, or cross-package contract change.

## Ordered Implementation Tasks

### Task 1 — Preflight current rendering API and test surface

- **What:** Re-read current rendering code and `pulldown-cmark` tag shapes before editing.
- **Where:**
  - `src/rendering/markup.rs`
  - `src/rendering/diff.rs`
  - `src/rendering/mod.rs`
  - `Cargo.toml` for `pulldown-cmark` version if needed
- **Why:** F1 depends on exact `Tag::Link` / `Tag::Image` variant fields and `TagEnd` names in installed crate version.
- **Acceptance criteria:**
  - Implementer identifies link field name for destination URL, likely `dest_url`.
  - Implementer identifies matching end event for link/image, likely `TagEnd::Link` / `TagEnd::Image`.
  - No source edit before this read.
- **Guardrails:**
  - Do not edit generated `AGENTS.md` files.
  - Do not add dependency or public renderer API.
  - Keep changes inside `src/rendering/` tests and code.
- **Verification:**
  - Search/read evidence for `pulldown_cmark::{..., Tag, TagEnd}` and existing rendering tests.

### Task 2 — F5 zero-allocation blank-line predicate

- **What:** Add `DisplayLine::is_blank()` and replace blank-trim call sites that only need emptiness.
- **Where:**
  - Add method in `src/rendering/mod.rs::impl DisplayLine`.
  - Replace `line.plain_text().is_empty()` in `src/rendering/markup.rs::push_blank_if_needed`.
  - Replace `line.plain_text().is_empty()` in `src/rendering/markup.rs::trim_trailing_blank`.
- **Why:** Avoid allocating a `String` during internal blank-line checks.
- **Implementation shape:**
  - `pub(crate) fn is_blank(&self) -> bool { self.spans.iter().all(|span| span.text.is_empty()) }`
  - Keep `plain_text()` unchanged for projection/assertions.
- **Acceptance criteria:**
  - `DisplayLine::is_blank()` exists with `pub(crate)` visibility.
  - Two `markup.rs` blank checks call `line.is_blank()`.
  - `plain_text()` remains available and behavior unchanged.
- **Guardrails:**
  - Do not redefine blank as whitespace-only; finding requests empty-text spans only.
  - Do not remove `plain_text()` or change `plain_projection()`.
- **Verification:**
  - Add `src/rendering/mod.rs` unit test covering empty span text and non-empty text.
  - Existing rendering tests still compile.

### Task 3 — F1 preserve markdown link destinations

- **What:** Track markdown link destinations during pulldown rendering and emit visible URL text when link closes.
- **Where:**
  - `src/rendering/markup.rs::render_with_pulldown`
  - Existing `#[cfg(test)] mod tests` in `src/rendering/markup.rs`
- **Why:** PRD-0011 says rendering must not remove user-visible text; markdown link URL is user-visible source content even when label text survives.
- **Implementation shape:**
  - Add `let mut link_url_stack = Vec::<String>::new();` near other parser state.
  - On `Event::Start(Tag::Link { dest_url, .. })`, push `dest_url.to_string()`.
  - On `Event::End(TagEnd::Link)`, pop URL and append `DisplaySpan::new(format!(" ({url})"), DisplayRole::Plain)` when URL is non-empty.
  - Let nested text handling continue unchanged so link label remains in current spans.
  - For `Tag::Image`, keep existing alt text behavior from `Event::Text`; do not render image bytes or fetch URLs because HTML/images remain out of scope. Add a small image-alt regression only if current output is ambiguous.
- **Acceptance criteria:**
  - `[label](https://example.test/path)` projection contains both `label` and `https://example.test/path`.
  - Link URL span uses `DisplayRole::Plain`; no new role needed.
  - Empty destinations do not add dangling ` ()`.
  - Image alt text remains visible; no image fetch/render path added.
- **Guardrails:**
  - Do not fetch URLs.
  - Do not parse raw HTML links.
  - Do not add public `DisplayRole` variant unless tests prove plain role insufficient.
  - Keep all rendering types `pub(crate)`.
- **Verification:**
  - Add `renders_markdown_link_destination` test in `src/rendering/markup.rs` asserting `plain_projection(&lines)` contains URL.
  - Optional: add `markdown_image_keeps_alt_text_without_fetching` if current behavior needs pinning.

### Task 4 — F2 CommonMark-like unclosed fence detection

- **What:** Replace parity count with small fence scanner that handles backtick and tilde fences, marker length, and allowed indentation.
- **Where:**
  - `src/rendering/markup.rs::input_has_unclosed_fence`
  - New private helper(s) in `src/rendering/markup.rs`, e.g. `parse_fence_marker(line: &str) -> Option<(char, usize)>` and `is_closing_fence(line, opener_char, opener_len)`.
  - `src/rendering/markup.rs::render_unclosed_fence_fallback`
- **Why:** Streaming fallback should activate only for truly unclosed CommonMark fenced code blocks and should support `~~~`.
- **Implementation shape:**
  - Recognize opener when line has 0..=3 leading spaces, marker char is backtick or tilde, marker run length is at least 3, and backtick opener info does not contain backticks.
  - Track active opener `(marker_char, marker_len)` instead of counting total fence-looking lines.
  - Close only on same marker char with 0..=3 leading spaces, run length `>= opener_len`, and no non-space text after marker run.
  - Ignore opener or closer lines with 4+ leading spaces as indented code, not fences.
  - Update fallback rendering to use the same scanner state: pass through already-closed fences normally, and only switch to code fallback at the actual unmatched opener discovered by `input_has_unclosed_fence`. Avoid starting fallback at an earlier closed fence when input contains both closed and later unclosed blocks.
  - Update fallback opening detection to support `~~~rust` unclosed blocks consistently.
- **Acceptance criteria:**
  - Unclosed `~~~rust` triggers fallback and code gutter output.
  - Closed `~~~rust ... ~~~` uses pulldown path and does not trigger fallback.
  - Mixed opener/closer markers such as opening ````` and closing `~~~` remain unclosed.
  - Closing fence shorter than opener length remains unclosed.
  - 4-space-indented fence-looking openers and closers do not trigger or close fallback.
  - Earlier closed fence before later unclosed fence is preserved; fallback starts at later unmatched opener only.
- **Guardrails:**
  - Do not implement full CommonMark parser; only fence detection needed for streaming fallback.
  - Keep helper private to `markup.rs`.
  - Do not change code highlighting path except fallback routing.
- **Verification:**
  - Add tests in `src/rendering/markup.rs`:
    - `unclosed_tilde_fence_uses_streaming_fallback`.
    - `closed_tilde_fence_uses_pulldown_path`.
    - `mixed_fence_markers_do_not_close`.
    - `shorter_closing_fence_does_not_close`.
    - `four_space_indented_fence_is_not_streaming_fallback`.
    - `four_space_indented_closing_fence_does_not_close`.
    - `one_to_three_space_indented_fences_still_match`.
    - `earlier_closed_fence_before_later_unclosed_fence_stays_preserved`.

### Task 5 — F3 document context diff `!` classification with test

- **What:** Add regression test proving context diff changed lines classify as `DisplayRole::DiffChanged`; keep implementation unchanged.
- **Where:**
  - `src/rendering/diff.rs` test module.
- **Why:** `!` is valid context-diff syntax; behavior is intentional even though unified diffs do not use `!`.
- **Acceptance criteria:**
  - New test includes context diff sample with `! old` / `! new` or equivalent changed lines.
  - Returned role for `!` line is `DisplayRole::DiffChanged`.
  - No production behavior change for `classify_diff_line`.
- **Guardrails:**
  - Do not remove `!` classification.
  - Do not rename `DiffChanged`.
  - Do not broaden unified-diff header parsing.
- **Verification:**
  - Run exact new diff test filter, e.g. `cargo test context_diff_changed_lines -- --nocapture`.

### Task 6 — Re-read changed files and remove dead code

- **What:** Re-read touched files after edits and remove unused imports, helpers, or stale branches.
- **Where:**
  - `src/rendering/markup.rs`
  - `src/rendering/diff.rs`
  - `src/rendering/mod.rs`
- **Why:** Project rule requires dead imports/unused code removed before completion.
- **Acceptance criteria:**
  - No unused helper remains.
  - No `#[allow(dead_code)]`, `#[allow(unused)]`, or broad clippy allow added.
  - All helpers stay private unless existing test module can exercise through public-in-module behavior.
- **Guardrails:**
  - Do not chase unrelated cleanup outside `src/rendering/`.
  - Do not change public crate exports.
- **Verification:**
  - `cargo check`
  - `cargo clippy -- -D warnings`

### Task 7 — Full verification

- **What:** Run focused and full repo checks after implementation.
- **Where:** repo root.
- **Why:** Acceptance requires no regression and formatter/lint success.
- **Acceptance criteria:**
  - F1/F2/F3/F5 tests pass.
  - Existing rendering tests pass.
  - Full check/test/lint/format commands pass.
- **Guardrails:**
  - Per `AGENTS_CUSTOM.MD`, prefer `cargo test --quiet` for full suite to avoid bounded-output broken pipe.
  - Do not hide failed commands or skipped checks.
- **Verification commands:**
  - `cargo fmt --check`
  - `cargo clippy -- -D warnings`
  - `cargo test --quiet`
  - `cargo check`

## Acceptance Criteria By Finding

### F1

- `[label](url)` markdown renders output containing URL.
- Link label still visible.
- URL emitted as plain display span.
- Test added in `src/rendering/markup.rs`.

### F2

- `~~~` fences detected for unclosed fallback.
- Matching respects marker char and opener length.
- 4-space-indented fence-looking lines do not trigger fallback.
- Tests added for tilde, mixed markers, shorter closers, and closed fences.

### F3

- Context diff `!` line classification remains `DisplayRole::DiffChanged`.
- Test added in `src/rendering/diff.rs`.
- No production behavior change.

### F5

- `DisplayLine::is_blank()` exists and allocates no `String`.
- `push_blank_if_needed` and `trim_trailing_blank` use `is_blank()`.
- Test added in `src/rendering/mod.rs`.

## Risks / Unknowns

- **Pulldown API shape:** `Tag::Link` / `TagEnd::Link` field names may differ slightly by crate version. Mitigate by reading installed version usage before edit.
- **Fence scanner scope:** Full CommonMark has additional edge cases. Plan intentionally implements only needed streaming fallback: marker char, length, close matching, and 0..=3 indentation.
- **Fallback consistency:** Updating detector without updating fallback would make tilde unclosed fences enter fallback but render as plain text. Task 4 includes fallback update to avoid that split.
- **URL display format:** `label (url)` changes projection for links. This is intended because prior output dropped user-visible URL.

## Key Assumptions

- Existing renderer output projection is acceptable place to verify visible URL and fence behavior.
- No PRD/ADR/RFC update needed because change is a bugfix/internal optimization in existing rendering subsystem.
- `DisplayRole::Plain` is sufficient for link destination text.
- Tests can remain inline under existing `#[cfg(test)]` modules; no integration test topology needed.

## Completion Checklist

- F1 link destination test passes.
- F2 fence detection tests pass.
- F3 context diff test passes.
- F5 `is_blank()` test passes.
- No public API changes.
- No dependency changes.
- No source changes outside `src/rendering/` except this plan file.
- `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test --quiet`, and `cargo check` pass.
