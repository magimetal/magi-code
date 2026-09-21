# Tool Output Compression Option C Implementation Plan

> **Historical plan — feature removed.** Production curated compression and its setting have been removed. The plan below is preserved as history, not current guidance. The separate [offline tool-output measurement prototype](../features/tool-output-measurement.md) still ships.

## Objective
Expand curated provider-visible `bash` output compression coverage in 3 phases:
1. Fix existing git classifier gaps and add `bash.git_log`.
2. Allow safe stderr/stdout fd redirects (`2>&1`, `1>&2`).
3. Allow safe pipe filters while classifying only base command before first pipe.

## Scope
Observed files:
- `src/agent/tool_output_compression.rs`: classifier, rule enum, summarizers, unit tests.
- `src/agent/tool_lifecycle.rs`: raw result recorded before `provider_visible_tool_output` builds provider payload.
- `src/tools/mod.rs`: re-exports `ToolOutputCompressionSettings`; no settings shape change expected.
- `docs/features/tool-output-compression.md`: supported rules, operator policy, examples, limitations.
- `README.md`: feature docs link already exists; update only if supported command summary text changes.
- `src/agent/tests/tools_continuation.rs`: existing raw-preservation/provider-only integration test location.
- `src/providers/openai/tests.rs`: provider body tests already assert compressed output passes through unchanged.

Documentation decisions:
- PRD skipped: scoped expansion of existing opt-in feature, no new product surface or settings shape.
- RFC skipped: approach and pipe whitelist already decided; no open proposal remains.
- ADR skipped: no new subsystem, dependency, persistence model, config format, or runtime architecture change.

## Global Guardrails
- Compression remains disabled by default behind `tools.output_compression.enabled`.
- Preserve raw `ToolResult.content`, `ToolResult.success`, `ToolResult.metadata`, terminal/TUI display, JSONL/session artifacts.
- Never re-run a command. Summaries use existing `ToolResult.metadata` / `ToolResult.content` only.
- Compression changes provider continuation payload only.
- Pass through unchanged when setting disabled, tool is non-`bash`, command is unrecognized, command is unsafe, or parsing is uncertain.
- Keep deterministic output: stable header field order, fixed caps, no generated timestamps.
- No new dependency. No shell proxy. No arbitrary shell-output compression. No user-editable caps.
- Keep classifier conservative; do not implement full shell parser.

## Phase 1 — Existing classifier gaps and `git log`

### Task 1.1 — Normalize `git --no-pager` before classification
- What: make classifier treat `git --no-pager diff ...` and `git --no-pager status ...` like existing `git diff ...` and `git status ...`.
- Where: `src/agent/tool_output_compression.rs`: `classify_bash_command`, helper near token classification, tests.
- Why: current match arms only recognize `['git', 'diff', ..]` and `['git', 'status', ..]`; `--no-pager` is common and currently loses compression despite same output semantics.
- Acceptance criteria:
  - `git --no-pager diff` emits `rule: bash.git_diff`.
  - `git --no-pager status --short` emits `rule: bash.git_status`.
  - `git --no-pager status --bad` passes through.
  - Existing `git diff` and `git status --short --branch` tests still pass.
- Guardrails:
  - Only allow `--no-pager` as prefix immediately after `git`.
  - Do not accept arbitrary global git options.
  - Preserve original `command:` header text, including `--no-pager`.
- Verification: `cargo test tool_output_compression --quiet`.

### Task 1.2 — Add `bash.git_log` rule for oneline log output
- What: add `BashCompressionRule::GitLog`, `id()` mapping `bash.git_log`, classifier branch, and pure summarizer for oneline commit logs.
- Where: `src/agent/tool_output_compression.rs`: enum, `id`, `classify_bash_command`, new `compress_git_log`, tests.
- Why: session analysis identified git log as high-value safe output; oneline format has stable one-commit-per-line structure.
- Repair direction:
  - Recognize `git log` and `git --no-pager log` only when args include exact `--oneline`.
  - Pass through `git log -5`, `git log --pretty=oneline`, and other non-`--oneline` forms unless implementation adds explicit tests and docs for each extra accepted form; default plan chooses passthrough for non-oneline to avoid parsing full commit bodies.
  - Summary fields: `commits: <non-empty line count>`, `subjects:` with first capped lines (`~15`, define `GIT_LOG_LINE_CAP: usize = 15`).
  - Strip neither hashes nor subjects unless existing raw line already includes both; provider benefits from exact oneline entries.
- Acceptance criteria:
  - `git log --oneline -20` emits `rule: bash.git_log`.
  - Summary includes commit count and first capped commit lines.
  - More than cap lines emits only first cap lines; deterministic order preserved.
  - `git log -5` passes through unchanged.
- Guardrails:
  - Do not parse arbitrary pretty formats.
  - Do not infer commits from stderr.
  - Return original content when summary would be empty.
- Verification: `cargo test tool_output_compression --quiet`.

## Phase 2 — Safe fd redirects

### Task 2.1 — Replace broad operator rejection with unsafe-operator classifier
- What: split `contains_shell_operator` into safe/unsafe logic that permits only standalone fd redirects `2>&1` and `1>&2` while still rejecting unsafe shell constructs.
- Where: `src/agent/tool_output_compression.rs`: replace `contains_shell_operator`, add helper(s) used by `classify_bash_command`, tests.
- Why: current `>` rejection blocks common `cargo test --lib 2>&1` summaries even though command semantics stay same and output is already captured.
- Repair direction:
  - Reject always: `&&`, `||`, `;`, `$(`, backticks, newline, carriage return, background `&` not part of allowed redirect, `<`, `>>`, file redirects such as `>file`, `1>file`, `2>file`.
  - Permit only exact redirect tokens `2>&1` and `1>&2`.
  - Remove allowed redirect tokens before base classifier match so `cargo test 2>&1` still classifies as `bash.cargo_test`.
  - If tokenizer cannot distinguish safely, pass through.
- Acceptance criteria:
  - `cargo test --lib 2>&1` emits `rule: bash.cargo_test`.
  - `cargo check 1>&2` emits `rule: bash.cargo_check`.
  - `cargo test > out.log`, `cargo test 2>err.log`, `cargo test >>out.log`, `cargo test < input` pass through.
  - `cargo fmt --check && cargo test` still passes through.
  - Newline and carriage-return rejection tests still pass.
- Guardrails:
  - Do not treat `2>&1foo`, `2 > &1`, or quoted redirect-looking text as safe.
  - Do not mutate provider header `command:`; keep original trimmed command.
- Verification: `cargo test tool_output_compression --quiet`.

## Phase 3 — Safe pipe whitelist

### Task 3.1 — Add safe pipe segment classifier
- What: support pipes only when every segment after the first starts with whitelisted safe filter command.
- Where: `src/agent/tool_output_compression.rs`: command analysis helper, constants, tests.
- Why: session analysis shows Tier 2 safe filters add ~590,917 bytes and 240 calls; summarizing already-piped output is acceptable if base command remains curated.
- Repair direction:
  - Split command by literal `|` after unsafe operator checks for `&&`, `||`, `;`, `$()`, backticks, newline, carriage return, disallowed redirects.
  - Treat segment 0 as base command; classify it after removing safe fd redirects.
  - For each subsequent segment, trim, tokenize by whitespace, require first token in whitelist: `grep`, `rg`, `tail`, `head`, `sed`, `cat`, `wc`, `sort`, `uniq`, `cut`, `tr`.
  - All pipe stages must be whitelisted; empty segment fails closed.
  - Summarize existing `ToolResult` stdout/stderr after shell pipeline has run; do not inspect or re-run base command.
- Acceptance criteria:
  - `cargo test --lib 2>&1 | tail -25` emits `rule: bash.cargo_test`.
  - `cargo test 2>&1 | grep -E "FAILED" | head -10` emits `rule: bash.cargo_test`.
  - `git diff | cat` emits `rule: bash.git_diff`.
  - `git diff | xargs rm` passes through.
  - `git diff | awk '{print $1}'` passes through.
  - `git diff |` and `git diff || true` pass through.
- Guardrails:
  - Exclude `awk` from whitelist.
  - Do not allow `tee`, `xargs`, shells, process substitution, command substitution, or redirection inside pipe segments.
  - Do not classify pipe when base command is unknown.
  - Keep `raw_stdout_bytes` / `raw_stderr_bytes` reporting actual already-piped captured streams.
- Verification: `cargo test tool_output_compression --quiet`.

### Task 3.2 — Keep unsafe command tests explicit
- What: expand regression tests for compound/unsafe forms so future whitelist changes do not widen behavior silently.
- Where: `src/agent/tool_output_compression.rs` tests.
- Why: this feature is security/safety-sensitive; passthrough is correctness for unsafe or uncertain commands.
- Acceptance criteria:
  - Tests assert exact raw passthrough for `&&`, `||`, `;`, newline, carriage return, single `&`, unsafe file redirects, unsafe pipe targets `xargs`, `awk`, `tee`.
  - Tests include disabled setting passthrough for a newly compressible piped command.
- Guardrails:
  - Avoid fixture frameworks; keep inline unit tests with existing `bash_call` / `bash_result` helpers.
- Verification: `cargo test tool_output_compression --quiet`.

## Lifecycle / Provider Preservation Checks

### Task 4.1 — Verify provider-only compression boundary still holds
- What: ensure widened classifier does not alter local/session raw result behavior.
- Where: `src/agent/tests/tools_continuation.rs`: update existing `tool_output_compression_changes_provider_output_only` if needed to use new piped/redirected command, or add one focused case.
- Why: widened rules must still only affect `ProviderToolResult.output`; raw terminal/session output remains original.
- Acceptance criteria:
  - Provider continuation contains `[tool_output_compression]` for a representative new command, e.g. `cargo test --lib 2>&1 | tail -25` or `git --no-pager status --short`.
  - `output.tool_results` and session `tool_result` event still contain raw stdout/stderr content, not compressed summary.
- Guardrails:
  - Do not change `src/agent/tool_lifecycle.rs` unless test reveals boundary regression.
  - Do not serialize compressed summaries into JSONL session tool results.
- Verification: `cargo test tool_output_compression_changes_provider_output_only --quiet`.

### Task 4.2 — Provider request body tests remain shape-only
- What: inspect provider body tests only if provider payload shape changes; otherwise no edit needed.
- Where: `src/providers/openai/tests.rs`.
- Why: compression format header remains same; provider transport should accept whatever `ProviderToolResult.output` already contains.
- Acceptance criteria:
  - Existing `responses_body_uses_curated_provider_tool_result_output` and `chat_body_uses_curated_provider_tool_result_output` still pass.
  - No new provider body test unless header/output serialization shape changes.
- Guardrails:
  - Do not duplicate rule-specific classifier tests in provider layer.
- Verification: covered by `cargo test --quiet` and focused provider tests if touched.

## Documentation Updates

### Task 5.1 — Update feature docs
- What: update supported rules and operator policy.
- Where: `docs/features/tool-output-compression.md`.
- Why: user/developer docs currently say all pipes and redirects are compound shell operators and only list 4 rules.
- Acceptance criteria:
  - Rule table lists `bash.git_log` with oneline-only command shape and summary fields.
  - `git --no-pager diff/status/log` support documented.
  - Scope/limitations say safe fd redirects `2>&1` / `1>&2` and safe filter pipes are allowed; unsafe operators/targets pass through.
  - Pipe whitelist listed exactly: `grep`, `rg`, `tail`, `head`, `sed`, `cat`, `wc`, `sort`, `uniq`, `cut`, `tr`; `awk`, `xargs`, `tee` examples pass through.
  - Raw preservation and provider-only behavior remain prominent.
- Guardrails:
  - Do not claim arbitrary shell parsing or arbitrary compression.
  - Do not add config knobs that do not exist.
- Verification: read rendered markdown diff; no command required.

### Task 5.2 — README/config check
- What: update only if supported command list or configuration semantics in README/config become stale.
- Where: `README.md`, `config/example.settings.json`.
- Why: config shape remains unchanged; README currently links feature docs but does not enumerate rules in visible excerpt.
- Acceptance criteria:
  - `config/example.settings.json` unchanged unless settings shape changes.
  - README unchanged if it only links docs; otherwise update terse note to mention expanded curated bash rules.
- Guardrails:
  - Keep feature disabled-by-default statement accurate.
- Verification: `git diff -- README.md config/example.settings.json` after implementation.

## Final Verification
Run in order:
```bash
cargo test tool_output_compression --quiet
cargo test tool_output_compression_changes_provider_output_only --quiet
cargo fmt --check
cargo clippy -- -D warnings
cargo test --quiet
```

If output volume or environment prevents a command, report exact failure and leave risk marked unverified.

## Risks / Unknowns
- Observed: current classifier uses whitespace splitting plus substring operator rejection; safe pipes/redirects need slightly richer command analysis but not full shell parsing.
- Observed: lifecycle already records raw `ToolResult` before provider compression in `src/agent/tool_lifecycle.rs`.
- Inferred: non-oneline `git log` should pass through to avoid brittle parsing of multi-line commit bodies.
- Inferred: literal `|` splitting is acceptable only after rejecting command substitution/newlines/unsafe operators; quoted pipe characters remain an uncertainty and should fail closed if practical.
- Unknown: exact existing integration test name/body for provider-only compression beyond file path; implementation should inspect before editing.

## Ready For Implementation
YES
