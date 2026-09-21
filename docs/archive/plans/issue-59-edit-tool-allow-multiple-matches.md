# Issue 59 Edit Tool `allow_multiple_matches` Implementation Plan

## Objective

Add optional `allow_multiple_matches` to the built-in `edit` tool. Default stays safe: omitted or `false` keeps current ambiguous-match error and performs no write. `true` replaces every non-overlapping occurrence of each `oldText` in one bounded, atomic edit call.

## Evidence Read During Planning

- `docs/prd/0056-edit-tool-multiple-match-replacement.md` defines scope, acceptance criteria, and open questions.
- `docs/prd/README.md` defines PRD lifecycle: `Draft` before implementation, `Active` when implementation begins, `Completed` after shipped criteria are met; body and index must stay aligned.
- `src/tools/args.rs` has `EditArgs { path, edits }` with `#[serde(deny_unknown_fields)]`.
- `src/tools/fs.rs` currently collects `original.match_indices(&edit.old_text)`, rejects `matches.len() > 1`, validates overlap, builds `next`, writes atomically, and returns `metadata.edits`.
- `src/tools/capability.rs` defines provider-visible `edit` schema and description.
- `src/providers/openai.rs` has existing provider tool schema coverage in `chat_completion_tools_cache_matches_uncached_transform_and_preserves_order`.
- `src/tools/mod.rs` has focused edit runtime tests, including ambiguous/missing/overlap rejection.
- `docs/features/tools-and-safety.md` documents `edit` contract and visible metadata.
- `CHANGELOG.md` has `[Unreleased]` sections for user-visible changes.

## Key Assumptions

- Use Rust `str::match_indices`, preserving non-overlapping literal match semantics.
- Scan all edit ranges against the original file content once; replacements do not recursively match newly inserted text.
- Use `#[serde(default)] allow_multiple_matches: bool` on `EditArgs`, not `Option<bool>`, because omitted deserializes directly to safe `false` while schema remains optional.
- Add occurrence/replacement count to success text and metadata. This is the smallest auditable output change for true multi-match edits.
- No ADR needed; change stays inside existing tool argument/schema/runtime/docs boundaries.
- PRD-0056 starts this work as `Draft`; implementation should move it to `Active`, then to `Completed` only after acceptance criteria and verification pass.

## Ordered Implementation Tasks

### 1. Add argument and schema surface

- **What**
  - Add `allow_multiple_matches` to `EditArgs` as `#[serde(default)] pub(crate) allow_multiple_matches: bool`.
  - Add `ALLOW_MULTIPLE_MATCHES` to `src/tools/contract.rs::arg_key`.
  - Add optional boolean `allow_multiple_matches` to `ToolCapability::Edit` schema properties.
  - Do not add it to the schema `required` list.
  - Update `ToolCapability::Edit` description to mention safe default plus explicit broad replacement.
  - Add focused schema test `edit_tool_schema_exposes_optional_allow_multiple_matches` in `src/providers/openai.rs` near `chat_completion_tools_cache_matches_uncached_transform_and_preserves_order`.
- **References**
  - `src/tools/args.rs`
  - `src/tools/contract.rs`
  - `src/tools/capability.rs`
  - `src/providers/openai.rs`
- **Acceptance criteria**
  - Omitted field deserializes as `false`.
  - Explicit `false` and `true` deserialize.
  - Provider schema exposes boolean property and still requires only `path` and `edits`.
  - Existing chat-completions cached-vs-rebuilt schema parity test still passes after schema update.
- **Guardrails**
  - Keep `#[serde(deny_unknown_fields)]`.
  - Do not alter `path`, `edits`, `oldText`, or `newText` names.
  - Do not add regex/case/glob/range semantics.
  - Do not rely on nonexistent provider test names.
- **Verification**
  - Add/adjust assertions in actual provider schema tests:
    - New focused test in `src/providers/openai.rs`: `edit_tool_schema_exposes_optional_allow_multiple_matches`.
    - Existing parity test remains `chat_completion_tools_cache_matches_uncached_transform_and_preserves_order`.
  - Assert:
    - `properties.allow_multiple_matches.type == "boolean"`
    - `required == ["path", "edits"]`
    - `edits.items.required == ["oldText", "newText"]`
    - `additionalProperties == false` at top level and edit item level.

### 2. Implement matching behavior in edit runtime

- **What**
  - In `ToolRuntime::edit`, branch on `args.allow_multiple_matches` after `matches.is_empty()` check.
  - When `false`, keep current `matches.len() > 1` ambiguous error text and push only the single range.
  - When `true`, push one replacement range for every `match_indices` result for that edit entry.
  - Preserve existing sort-by-start and overlap rejection before building `next`.
  - Track total replacement range count separately from `args.edits.len()`.
- **References**
  - `src/tools/fs.rs`
- **Acceptance criteria**
  - Omitted/false multi-match fails before write with existing ambiguity message.
  - True multi-match replaces all non-overlapping occurrences.
  - Single-match behavior stays unchanged for omitted/false/true.
  - Multiple edit entries remain deterministic and overlap-checked before write.
- **Guardrails**
  - Do not move path resolution, symlink rejection, mutation lock, size limits, atomic write, or parent safety checks.
  - Do not write partial output when any edit fails.
  - Do not perform recursive replacement against generated content.
- **Verification**
  - Add focused tests in `src/tools/mod.rs` for omitted default failure, explicit false failure, true replacement, single-match true compatibility, and true-mode overlap rejection with unchanged file.

### 3. Add auditable replacement count output

- **What**
  - Add metadata key such as `replacements` in `src/tools/contract.rs::metadata_key`.
  - On successful edit, return content like `applied 3 replacements across 1 edits` when occurrence count differs from edit entry count, while keeping singular small cases readable.
  - Include metadata `{ path, edits: args.edits.len(), replacements: total_replacements }`.
  - Add display label `REPLACEMENTS` and show it for edit results only if current display metadata path supports it without exposing payload text.
- **References**
  - `src/tools/fs.rs`
  - `src/tools/contract.rs`
  - `src/tool_display.rs`
  - `src/output.rs` only if existing display/output tests require explicit update
- **Acceptance criteria**
  - Successful true multi-match exposes total occurrence replacements without exposing `oldText`/`newText`.
  - Existing pending/running edit blocks still do not leak replacement payloads.
  - Activity detail diff remains based on actual applied changes.
- **Guardrails**
  - Do not add raw edit payloads to metadata, sessions, hook diagnostics, or display summaries.
  - Do not break existing redaction tests that assert `oldText`, `newText`, and secret values are absent.
- **Verification**
  - Assert runtime result content/metadata includes replacement count for true multi-match.
  - If display label added, update/add `tool_display` test asserting `REPLACEMENTS: N` appears and payload text does not.

### 4. Extend focused runtime tests

- **What**
  - Split or extend `edit_rejects_ambiguous_missing_and_overlap` so failure modes assert exact reason and unchanged file where relevant.
  - Add `edit_allow_multiple_matches_replaces_all_occurrences`.
  - Add `edit_explicit_false_keeps_ambiguous_failure`.
  - Add `edit_allow_multiple_matches_rejects_overlaps_before_write` using multi-edit ranges that overlap after true-mode range expansion.
  - Add `edit_single_match_works_with_allow_multiple_matches_true`.
  - Add deserialization assertions for omitted, explicit false, and explicit true argument values where `EditArgs` tests already fit best.
- **References**
  - `src/tools/mod.rs`
  - `src/tools/fs.rs`
  - `src/tools/args.rs` if argument parsing gets its own focused test
- **Acceptance criteria**
  - Tests cover PRD-0056 default safety, explicit false, true multi-match, single-match compatibility, overlap rejection, and failure-before-write.
  - Tests inspect file contents after failures to prove no write occurred.
  - Argument parsing proves omitted `allow_multiple_matches` defaults to `false`.
- **Guardrails**
  - Keep tests local to existing tools/provider test modules unless existing source layout clearly provides a closer focused module.
  - Do not add slow integration topology for this small feature.
- **Verification**
  - Focused commands after implementation:
    - `cargo test tools::tests::edit_ -- --nocapture`
    - `cargo test edit_tool_schema_exposes_optional_allow_multiple_matches -- --nocapture`
    - `cargo test chat_completion_tools_cache_matches_uncached_transform_and_preserves_order -- --nocapture`

### 5. Update user-facing docs, changelog, and PRD status

- **What**
  - Move PRD-0056 from `Draft` to `Active` when implementation starts; update `docs/prd/README.md` index in the same change.
  - Update `docs/features/tools-and-safety.md` `edit` contract to document safe default ambiguity failure and explicit `allow_multiple_matches: true` for all non-overlapping occurrences.
  - Add one JSON example showing broad replacement opt-in.
  - Update `README.md` only if its quick tool summary needs a matching one-line clarification.
  - Add `[Unreleased]` changelog entry under `### Added` or `### Changed` for Issue #59 / PRD-0056.
  - After implementation and verification pass, move PRD-0056 from `Active` to `Completed`, add a revision-history note, and update `docs/prd/README.md` index consistently.
- **References**
  - `docs/features/tools-and-safety.md`
  - `README.md`
  - `CHANGELOG.md`
  - `docs/prd/0056-edit-tool-multiple-match-replacement.md`
  - `docs/prd/README.md`
- **Acceptance criteria**
  - Docs describe default false behavior and explicit true behavior.
  - No docs imply regex/glob/case-insensitive replacement.
  - PRD body status and `docs/prd/README.md` index status match at each status transition.
  - PRD is not marked `Completed` until implementation verification passes.
- **Guardrails**
  - Do not document `mc` as an in-repo Cargo binary.
  - Do not include secrets or real file content examples that look credential-bearing.
  - Do not change unrelated feature docs.
  - Do not update prompt guidance unless implementation evidence shows existing docs or snapshots require it.
- **Verification**
  - Manually re-read changed docs and confirm wording matches runtime/schema behavior.
  - Confirm PRD-0056 status and `docs/prd/README.md` index row match before PR.
  - `cargo run --bin magi-code -- --help` remains final smoke, because README/root guidance require user-visible CLI smoke for changed tool surface.

### 6. Final verification and PR prep

- **What**
  - Re-read all changed code/docs after edits.
  - Run focused tests first, then full repository checks.
  - Prepare PR body with issue closure and PRD mention.
- **References**
  - All touched files
  - `CHANGELOG.md`
  - `docs/prd/0056-edit-tool-multiple-match-replacement.md`
  - `docs/prd/README.md`
- **Acceptance criteria**
  - Implementation satisfies every checked PRD-0056 acceptance criterion or explicitly notes any unfulfilled item.
  - PRD-0056 is `Completed` in body and README index after verification passes.
  - PR body includes `Closes #59` and references PRD-0056.
  - Changelog entry present before commit/PR.
- **Guardrails**
  - Do not commit, push, or open PR until verification passes.
  - Do not hide baseline failures; record exact command and failure output.
  - Do not run or reference nonexistent verification commands.
- **Verification**
  - Run, in order:
    - `cargo fmt --check`
    - `cargo check`
    - `cargo test tools::tests::edit_ -- --nocapture`
    - `cargo test edit_tool_schema_exposes_optional_allow_multiple_matches -- --nocapture`
    - `cargo test chat_completion_tools_cache_matches_uncached_transform_and_preserves_order -- --nocapture`
    - `cargo test`
    - `cargo clippy -- -D warnings`
    - `cargo run --bin magi-code -- --help`

## Acceptance Criteria Mapping

| PRD-0056 area | Planned task(s) |
| --- | --- |
| Schema exposes optional boolean | Task 1 |
| Omitted defaults to false | Tasks 1, 4 |
| Omitted/false ambiguous behavior unchanged | Tasks 2, 4 |
| True replaces every non-overlapping occurrence | Tasks 2, 4 |
| Single-match compatibility | Tasks 2, 4 |
| Existing safety limits/path/symlink/atomic behavior unchanged | Tasks 2, 4, 6 |
| Multi-edit deterministic overlap rejection | Tasks 2, 4 |
| Auditable result/display metadata | Task 3 |
| Diff behavior remains actual-change based | Tasks 2, 3, 4 |
| Docs updated if relevant | Task 5 |
| PRD status/index consistency | Tasks 5, 6 |
| Full verification commands pass | Task 6 |

## Risks / Unknowns

- **Observed:** Current success text says `applied N edits`; true multi-match can make that misleading when one edit entry applies many occurrences.
- **Recommended decision:** Add `replacements` metadata and concise success text. This resolves PRD auditability with minimal output shape change.
- **Observed:** Duplicate `oldText` entries under true-mode will overlap and fail via existing range overlap validation.
- **Recommended decision:** Keep overlap validation as the rejection path; do not add earlier duplicate detection unless tests show unclear diagnostics.
- **Observed:** Provider schema test surface exists in `src/providers/openai.rs`, not under a generic stable-provider test name.
- **Recommended decision:** Add focused schema assertions beside the existing cache/parity test and run those exact cargo-test filters.
- **Unknown:** Whether maintainers want the PRD `Active` and `Completed` transitions split across separate commits. The plan requires body/index consistency either way.
