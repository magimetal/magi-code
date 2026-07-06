# Duplicate Code Cleanup + Duplicate Detection Tooling Plan

## Objective
Eliminate P1-P5 duplicate code findings, capture before/after duplicate metrics, and add permanent duplicate detection tooling with `cargo-dupes` and `jscpd`.

## Observed Context
- `src/tools/process.rs` already owns subprocess cleanup, bounded pipe readers, and cleanup warning merge primitives.
- `src/tools/bash.rs`, `src/tools/grep.rs`, `src/tools/ast_grep.rs`, and `src/tools/browser.rs` each duplicate child-process wait/truncate/timeout/cancel/pipe-drain logic.
- `src/providers/openai/bodies.rs` duplicates response input append logic for Codex vs custom OpenAI-compatible responses.
- `src/providers/openai/codex.rs`, `src/providers/openai/compatible.rs`, `src/providers/anthropic.rs`, and `src/providers/claude_code/mod.rs` duplicate `stream` delegation and semantic timeout extraction.
- `src/providers/openai/bodies.rs` and `src/providers/anthropic.rs` duplicate replay-drop counter/debug logging.
- TUI render tests duplicate buffer text search helpers across `src/tui/render/tests/mod.rs` and `src/tui/render/primary_agent_render_tests.rs`; render modules also have local production-only text scans.
- Root repo currently has no root `package.json` or duplicate-detection config found by path scan.

## Documentation Decision
- PRD: skipped. Work is internal code-quality/tooling cleanup, no new user-facing product behavior.
- RFC: skipped. Approach is bounded refactor using existing internal seams; no public API/CLI/provider contract change intended.
- ADR: skipped. No final architecture change; tooling config is maintainer workflow, not runtime architecture.

## Baseline Measurement

### Task B1 — Install/confirm tools
- What: Install or confirm `cargo-dupes` and `jscpd` are runnable before source edits.
- Where: developer environment; no repo source edits yet.
- Commands:
  - `cargo install cargo-dupes --locked` if `cargo dupes --help` is missing.
  - `cargo install jscpd --locked` or `npm install --global jscpd` if `jscpd --help` is missing.
- Why: baseline and post-fix metrics must use same tools.
- Acceptance criteria: `cargo dupes --help` and `jscpd --help` both exit 0.
- Guardrails: do not commit generated tool caches or reports unless explicitly selected below.
- Verification: record command versions/help output in implementation notes.

### Task B2 — Run baseline scans
- What: Capture pre-fix duplicate metrics and detailed findings.
- Where: repo root `/Users/magimetal/Dev/magi-code`.
- Commands:
  - `cargo dupes --format json stats > /tmp/magi-code-cargo-dupes-before.json`
  - `cargo dupes report > /tmp/magi-code-cargo-dupes-before.txt`
  - `jscpd --config .jscpd.json .` after config exists, or first run provisional equivalent: `jscpd . --format rust,typescript,javascript,json,markdown --ignore "target/**,repos/**,docs/plans/**" --reporters console,json --output /tmp/magi-code-jscpd-before`
- Why: proves improvement and prevents subjective duplicate cleanup claims.
- Acceptance criteria: baseline exact/near duplicate counts and jscpd duplicate percentage are saved.
- Guardrails: if tools report unrelated legacy duplicates, do not expand implementation scope beyond P1-P5; record as follow-up.
- Verification: before/after metrics table can be produced from saved outputs.

## Implementation Sequence

### Task 1 — P1 subprocess execution helper, highest priority
- What: Extract one reusable child-process runner that owns spawn-created child lifecycle, bounded stdout/stderr readers, truncation flags, cancellation, timeout, process-tree cleanup, reader warning merge, exit status, and success-neutral output fields.
- Where:
  - Add helper types/functions in `src/tools/process.rs`:
    - `BoundedChildProcessLimits { stdout_max_bytes, stderr_max_bytes, timeout, poll_interval }`
    - `BoundedChildProcessOutput { stdout, stderr, stdout_truncated, stderr_truncated, timed_out, status, cleanup_warning }`
    - `run_bounded_child_process(child: Child, limits: BoundedChildProcessLimits, cancellation: &AgentCancellation) -> anyhow::Result<BoundedChildProcessOutput>`
  - Update callers in `src/tools/bash.rs`, `src/tools/grep.rs`, `src/tools/ast_grep.rs`, `src/tools/browser.rs`.
- Why: removes largest duplicated block while preserving safety-critical cleanup behavior in one owner module.
- Implementation notes:
  - Keep command construction and `CommandExt::process_group(0)` at call sites; helper starts after successful `spawn()` so missing-binary behavior stays local.
  - Preserve current cancellation semantics: after cleanup, call `cancellation.check()?` so canceled tool returns prompt-canceled error path.
  - Preserve each tool's content/metadata/success policy outside helper; helper only returns raw process facts.
  - Keep existing `combine_cleanup_warning`, `spawn_bounded_pipe_reader`, and `terminate_child_tree_and_wait` behavior.
- Acceptance criteria:
  - P1 loop removed from all four tools.
  - Existing metadata keys and success semantics unchanged for bash, grep rg, ast-grep, browser.
  - Existing process tests pass; add focused process helper tests for timeout/truncation/cancellation if current tool tests do not cover helper behavior.
- Guardrails:
  - Do not widen cwd/root access.
  - Do not change shell preflight.
  - Do not weaken process group cleanup or pipe truncation limits.
  - No async runtime.
- Verification:
  - `cargo test tools::process`
  - Existing bash/grep/ast-grep/browser tool tests.
  - Full verification suite at end.
- Rollback: revert call-site replacements and helper addition together; no data migration.

### Task 2 — P2 OpenAI response item append dedupe
- What: Replace `append_codex_conversation_item` and `append_custom_conversation_item` duplicated match arms with one generic append method parameterized by replay sanitizer.
- Where: `src/providers/openai/bodies.rs`.
- Suggested shape:
  - `fn append_response_conversation_item(&mut self, item: &ProviderConversationItem, sanitize: fn(&Value) -> Value)`
  - Keep thin wrappers only if call sites read better: `append_codex_conversation_item` and `append_custom_conversation_item` delegate one line each.
- Why: removes duplicate state mutation while keeping provider-specific sanitization explicit.
- Acceptance criteria:
  - System messages still excluded from response input.
  - `function_call_output` replay still dedupes by `call_id`.
  - Codex sanitizer still replaces null content and removes `tool_calls`.
  - Custom sanitizer still strips `id`/`status` only for `reasoning` and `function_call`.
- Guardrails:
  - Do not alter provider request JSON shape except removing duplicate implementation.
  - Do not reorder conversation items.
- Verification:
  - Existing provider body tests.
  - Add/update tests only if no existing test covers duplicate tool-result replay for both Codex and custom response bodies.
- Rollback: restore two methods from diff; no cross-file dependency.

### Task 3 — P4 shared replay-drop trace helper
- What: Centralize replay-drop count/debug logging in a small helper.
- Where:
  - Prefer `src/providers/replay_trace.rs` or `src/providers/body_trace.rs` as crate-private module.
  - Wire from `src/providers/mod.rs` as `mod replay_trace;`.
  - Use in `src/providers/openai/bodies.rs` `ChatBodyBuildState` and `src/providers/anthropic.rs` `AnthropicBodyBuildState`.
- Suggested shape:
  - `ReplayDropTrace { provider: &'static str, dropped: usize }`
  - `fn drop_item(&mut self, reason: &str)` handles `MC_PROVIDER_REPLAY_DEBUG`, per-item limit 8, and provider label.
  - `fn trace_summary(&self)` emits summary when dropped > 0 and debug env set.
- Why: one implementation for replay diagnostics, lower risk than changing body conversion logic.
- Acceptance criteria:
  - Debug lines keep same text shape: `provider_replay_drop provider=<label> reason=<reason> count=<n>` and summary line.
  - OpenAI chat-completions label remains `openai_chat_completions`; Anthropic label remains `anthropic`.
  - Drop counts stay per body build state.
- Guardrails:
  - Do not expose helper publicly.
  - Do not emit logs unless `MC_PROVIDER_REPLAY_DEBUG` is set.
- Verification:
  - Existing body builder tests.
  - Add focused unit test if feasible by exercising helper count without relying on stderr capture; otherwise verify with existing behavior and manual debug command only if needed.
- Rollback: inline helper back into two states.

### Task 4 — P5 TUI render test helper centralization
- What: Move duplicated test-only buffer search helper to one test support module and replace local copies.
- Where:
  - Add helper under `src/tui/render/test_support.rs` gated with `#[cfg(test)]`, or keep in `src/tui/render/tests/mod.rs` and expose to sibling test modules only if module topology permits.
  - Update `src/tui/render/tests/mod.rs` and `src/tui/render/primary_agent_render_tests.rs` imports.
  - Review local helpers in `src/tui/render/activity.rs` and `src/tui/render/transcript.rs`; only centralize if they are under `#[cfg(test)]` or test modules. Leave production helpers alone if used by runtime rendering.
- Why: removes low-risk test duplication without affecting runtime TUI rendering.
- Acceptance criteria:
  - One shared `find_text` / `find_text_in_area` implementation for render tests.
  - TUI render tests still compile and pass.
- Guardrails:
  - Do not move production render logic into test helper.
  - Do not change visual output.
- Verification:
  - `cargo test tui::render`
- Rollback: restore local helper copies.

### Task 5 — P3 provider stream default method, conditional/lower priority
- What: Reduce duplicated `stream` default delegation and timeout extraction where safe.
- Where:
  - Provider trait likely in `src/providers/openai/mod.rs` or related provider module defining `Provider`.
  - Implement default `fn stream(...)` on trait to call `self.stream_cancellable(request, &AgentCancellation::default(), on_event)` only if `stream_cancellable` is required by the trait or every provider impl keeps an explicit `stream_cancellable` override; avoid default-method recursion.
  - Remove identical `stream` methods from `src/providers/openai/codex.rs`, `src/providers/openai/compatible.rs`, `src/providers/anthropic.rs`, and `src/providers/claude_code/mod.rs`.
  - Optional helper: `ProviderRequest::semantic_progress_timeout_or_default()` or crate-private provider helper if it reduces repeated `.unwrap_or(PROVIDER_STREAM_NO_SEMANTIC_PROGRESS_TIMEOUT)` without increasing coupling.
- Why: removes safe boilerplate while avoiding risky stream architecture changes.
- Acceptance criteria:
  - Provider trait object usage still compiles.
  - All providers still support cancellable streaming.
  - No auth-refresh behavior change in Codex or Claude Code.
- Guardrails:
  - Do P3 after P1/P2/P4/P5 because provider trait changes have broader blast radius.
  - If default trait method causes object-safety, lifetime, recursion-risk, or test fixture churn, skip P3 and document as deferred with reason.
  - Do not add both `stream` and `stream_cancellable` defaults unless one required method remains; compile success alone is insufficient if default recursion remains possible.
  - Do not change stream parser selection, retry semantics, or semantic progress timeout value.
- Verification:
  - Provider tests.
  - `cargo check` before proceeding to tooling docs.
- Rollback: restore explicit `stream` methods.

## Tooling Configuration + Documentation

### Task 6 — Add `cargo-dupes` config
- What: Add repo-root duplicate config.
- Where: `dupes.toml` at repo root.
- Proposed initial content:
  - `min_nodes = 15`
  - `min_lines = 8`
  - `similarity_threshold = 0.85`
  - `exclude = ["target", "repos", "docs/plans"]`
  - `exclude_tests = false` initially, because P5 targets test duplication; switch to true only if permanent gate should ignore tests after P5 is fixed.
  - Thresholds: set explicit `max_exact_duplicates`, `max_near_duplicates`, `max_exact_percent`, and/or `max_near_percent` after baseline/post-fix data; do not leave `cargo dupes check` unenforced.
- Why: stable maintainer command independent of shell flags.
- Acceptance criteria: `cargo dupes stats` reads config from repo root, and `cargo dupes check` enforces at least one explicit `max_*` threshold derived from post-fix metrics with small headroom.
- Guardrails: do not add ignores for P1-P5; fix code instead.
- Verification: `cargo dupes --format json stats`.
- Rollback: delete `dupes.toml`.

### Task 7 — Add `jscpd` config
- What: Add repo-root jscpd config for token-level duplicate detection.
- Where: `.jscpd.json` at repo root.
- Proposed initial content:
  - paths: scan `src`, `tests`, `docs/features`, `README.md`, `prompts`, `config`, `evals` if useful.
  - format: include `rust`, `markdown`, `json`, `toml`, `typescript`, `javascript` if supported by installed jscpd.
  - ignore: `target/**`, `repos/**`, `docs/plans/**`, `Cargo.lock`, generated reports, and other generated/vendor paths.
  - ignorePattern: use only for source-block regex ignores, not file globs.
  - reporters: `console`, `json`.
  - output: `target/duplicate-reports/jscpd` or `/tmp` for ad hoc runs; prefer `target/` so reports stay untracked.
  - threshold: set after post-fix baseline, with small headroom.
- Why: token copy-paste detector complements Rust AST detector and can scan docs/config/prompts.
- Acceptance criteria: `jscpd --config .jscpd.json .` runs from repo root and generated JSON report contains no `target/` or `repos/` sources.
- Guardrails: avoid committing generated reports; keep output under ignored directory.
- Verification: `jscpd --config .jscpd.json .`.
- Rollback: delete `.jscpd.json`.

### Task 8 — Document duplicate detection workflow
- What: Add maintainer docs describing install, commands, baseline comparison, and interpretation.
- Where:
  - Preferred: new `docs/features/duplicate-detection.md` plus `docs/features/README.md` index update and README `Feature documentation`/`Project docs` link if maintainers should discover it.
  - Alternative if docs/features feels user-facing: `docs/duplicate-detection.md`; link from README `Project docs`.
- Why: permanent tooling needs repeatable operator instructions.
- Required content:
  - Install: `cargo install cargo-dupes --locked`; `cargo install jscpd --locked` or documented npm alternative.
  - Run: `cargo dupes stats`, `cargo dupes report`, `cargo dupes check`, `jscpd --config .jscpd.json .`.
  - Interpret: cargo-dupes = Rust AST structural clones; jscpd = token/text clones across Rust/docs/config/prompts.
  - Baseline/post-fix metrics table from this cleanup.
  - Policy: fix duplicates over ignore; use ignore lists only with reason and reviewer approval.
- Acceptance criteria: docs include exact commands that work from repo root.
- Guardrails: no credentials, no absolute user-specific paths except examples clearly marked local.
- Verification: manually run documented commands.
- Rollback: remove doc link and doc file.

## Post-Fix Measurement

### Task 9 — Run post-fix scans and compare
- What: Re-run both duplicate tools after source + config/docs changes.
- Where: repo root.
- Commands:
  - `cargo dupes --format json stats > /tmp/magi-code-cargo-dupes-after.json`
  - `cargo dupes report > /tmp/magi-code-cargo-dupes-after.txt`
  - `jscpd --config .jscpd.json .`
- Why: objective proof P1-P5 reduced duplicate groups/percentage.
- Acceptance criteria:
  - P1-P5 no longer appear as actionable duplicate groups.
  - Any remaining duplicate groups are documented as out-of-scope or intentional with evidence.
  - Metrics table added to duplicate detection docs or implementation summary.
- Guardrails: do not tune thresholds to hide failures before fixing P1-P5.
- Verification: saved before/after outputs and final command exit codes.

## Final Verification
- `cargo fmt --check`
- `cargo check`
- `cargo test`
- `cargo clippy -- -D warnings`
- `cargo dupes check` using explicit configured `max_*` thresholds set from post-fix data.
- `jscpd --config .jscpd.json .`

## Risk Assessment
- P1 risk: high. Process cleanup/cancellation safety is critical. Mitigation: helper lives in existing process module; keep tool-specific success/content logic at call sites; run focused cancellation/truncation tests.
- P2 risk: medium. Provider body shape regressions can break API calls. Mitigation: no sanitizer merge; parameterize only duplicated append control flow.
- P3 risk: medium-high. Provider trait changes can affect trait objects and auth retry. Mitigation: do last; skip if compile/test churn appears.
- P4 risk: low-medium. Debug logging behavior can drift. Mitigation: preserve exact log text and env gate.
- P5 risk: low. Test helper only. Mitigation: `#[cfg(test)]` support module and no production render changes.
- Tooling risk: medium. New duplicate gates can be noisy. Mitigation: baseline first, configure ignores/vendor excludes, set thresholds from measured post-fix state.

## Rollback Strategy
- Source refactors are independent; revert by task in reverse order: P3, P5, P4, P2, P1.
- Tooling config rollback: remove `.jscpd.json`, `dupes.toml`, and doc/README links.
- If final verification fails after a risky slice, revert only that slice and re-run focused checks before continuing.
- Keep before/after scan outputs outside repo unless explicitly requested, so rollback does not touch generated artifacts.

## Implementation Handoff Checklist
- [ ] Baseline `cargo-dupes` metrics captured.
- [ ] Baseline `jscpd` metrics captured.
- [ ] P1 helper extracted and tool behavior preserved.
- [ ] P2 OpenAI response append deduped.
- [ ] P4 replay-drop trace helper added.
- [ ] P5 TUI test helpers centralized.
- [ ] P3 default stream method completed or explicitly deferred with compile-based reason.
- [ ] `dupes.toml` added.
- [ ] `.jscpd.json` added.
- [ ] Duplicate detection docs added and linked.
- [ ] Post-fix duplicate metrics captured and compared.
- [ ] Full Rust verification commands pass.
- [ ] Duplicate detection commands pass or remaining findings documented.
