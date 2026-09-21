# Additional Configured Markdown Prompt Files Implementation Plan

## Status update — 2026-06-11

Implemented. Settings schema, configured markdown loading, CLI/startup wiring, prompt-order tests, subagent inheritance test, docs, example settings, and PRD completion updated. Verification evidence lives in PRD-0060 completion evidence and final implementation report.

## Objective

Add `settings.json` support for ordered absolute markdown instruction files that append after discovered `AGENTS.md` files and apply to both primary assistant prompts and inherited subagent prompts.

## Evidence Snapshot

- **Observed:** `src/config/settings.rs` owns typed `Settings`, `SettingsWire`, defaults, serde omission, and unknown-field-preserving writes.
- **Observed:** `src/cli/mod.rs::run` loads settings before `instructions::discover_agents(&paths.user_agents, &cwd)` and passes the same instruction vector into print, shell, and TUI paths.
- **Observed:** `src/instructions/mod.rs::discover_agents` currently loads only `~/.mc/AGENTS.md` then active cwd `AGENTS.md`.
- **Observed:** `src/agent/prompt.rs::render_dynamic_instructions` renders instruction files in vector order inside `<Additional-Context-Files>`.
- **Observed:** `src/agent/runner.rs::run_provider_once_streaming` builds both `parent_agent_for_provider` and subagent `parent_agent` from the same `instructions` slice before primary-agent or subagent-identity prompt appends.
- **Observed:** `src/subagents/mod.rs::child_agent_for_task` clones inherited `parent_agent` for normal child tasks and appends identity profile bodies only for selected child identities.
- **Observed:** `src/test_support/profile_harness.rs::startup_discovery_once` has a separate startup-discovery path using `read_settings` plus `discover_agents`; implementation must keep it aligned.
- **Observed:** User-facing settings docs live in `docs/features/configuration.md`, instruction docs in `docs/features/instructions-prompts-skills-and-agents.md`, example JSON in `config/example.settings.json`, and README links customization docs.
- **Observed:** PRD created by document-authoring subagent: `docs/prd/0060-additional-configured-markdown-prompt-files.md` with index row in `docs/prd/README.md`.
- **Inferred:** Smallest code path is append configured files to the existing instruction vector before any `AgentSession` construction; no provider, tool, session replay, or subagent scheduler changes required.

## Proposed Setting Schema

```json
{
  "instructions": {
    "additional_markdown_paths": [
      "/Users/example/.mc/prompt-packs/team-rules.md",
      "/Users/example/Dev/shared-instructions/review-checklist.md"
    ]
  }
}
```

- Field: `instructions.additional_markdown_paths`
- Type: ordered array of absolute filesystem paths
- Validation: each entry must be absolute, have exact `.md` extension, refer to a readable UTF-8 file
- Invalid-entry behavior: fail locally before provider run with sanitized actionable error naming setting key, index, and path; do not print file contents
- Ordering: `~/.mc/AGENTS.md`, active cwd `AGENTS.md`, then configured paths in array order
- Scope: shared instruction content applies to primary assistant and inherited subagents; primary-agent and subagent-identity profile scoping stays unchanged

## Documentation Decisions

- PRD: `docs/prd/0060-additional-configured-markdown-prompt-files.md` is Completed, and the README index row is Completed. Invalid-entry behavior is resolved to fail-fast local errors.
- ADR: skipped. Existing settings and runtime prompt-template architecture covers this; no new subsystem or persistence/config architecture reversal.
- RFC: skipped. One direct path; no unresolved technical proposal needing review.

## Implementation Tasks

### 1. Extend settings schema

- **What:** Add `InstructionsSettings` with `additional_markdown_paths: Vec<PathBuf>` and `extra: BTreeMap<String, serde_json::Value>`; add `Settings.instructions` with default/serde omission; wire through `SettingsWire`, `Default`, `Deserialize`, and `update_settings_preserving_unknown_top_level_fields`.
- **Where:** `src/config/settings.rs`, `src/config/mod.rs`, `tests/foundation.rs` if public import coverage needs new type.
- **Why:** Stores user-configured prompt files in canonical non-secret settings model without losing unknown nested fields.
- **Acceptance criteria:**
  - `{}` deserializes with empty `instructions.additional_markdown_paths`.
  - `{"instructions":{"additional_markdown_paths":["/tmp/a.md"]}}` deserializes to `PathBuf` list.
  - default serialization omits empty `instructions`.
  - settings update preserves `instructions.future` unknown nested field and canonical configured paths.
- **Guardrails:**
  - Do not add credentials or file contents to settings.
  - Do not add legacy flat aliases.
  - Do not change existing settings defaults or precedence.
- **Verification:** `cargo test config::settings` or focused settings test names.

### 2. Add configured markdown instruction loading

- **What:** Keep `discover_agents` public and unchanged for compatibility; add `discover_agents_with_additional_markdown(user_agents, project_root, additional_paths)` that calls `discover_agents`, validates/loads configured files, and appends them in array order with `InstructionSourceKind::Configured`.
- **Where:** `src/instructions/mod.rs`, `tests/foundation.rs` if public API coverage should mention the new kind.
- **Why:** Centralizes prompt-file ordering and validation at the instruction boundary used by every runtime mode.
- **Acceptance criteria:**
  - user and repo `AGENTS.md` still load in existing order.
  - configured markdown files append after both AGENTS entries.
  - configured files use `InstructionSourceKind::Configured`; no configured file is mislabeled as `User` or `Repository`.
  - duplicate configured paths load twice in exact configured order.
  - no configured paths preserves current output exactly.
  - relative path, non-`.md` extension, missing path, directory path, unreadable file, or invalid UTF-8 returns error containing `instructions.additional_markdown_paths[index]` and path, not contents.
- **Guardrails:**
  - Do not scan ancestors, directories, globs, URLs, or `CLAUDE.md`.
  - Do not reuse `User` or `Repository` kind for configured paths.
  - Do not reorder or deduplicate configured paths.
  - Do not log file contents in errors.
- **Verification:** add unit tests in `src/instructions/mod.rs` for valid order and invalid diagnostics.

### 3. Wire startup discovery through settings

- **What:** Replace CLI startup `discover_agents(&paths.user_agents, &cwd)` with the new helper and `settings.instructions.additional_markdown_paths`.
- **Where:** `src/cli/mod.rs`, `src/test_support/profile_harness.rs::startup_discovery_once`.
- **Why:** Ensures print, shell, Mission Control, and profiling/startup harnesses use the same configured instruction set.
- **Acceptance criteria:**
  - `magi-code --print`, classic shell, and TUI receive the augmented instruction vector.
  - existing public `discover_agents` callers/tests still compile.
  - startup profiling harness includes configured files when settings specify them.
- **Guardrails:**
  - Do not move settings loading earlier than `MC_HOME` resolution.
  - Do not add extra `read_settings` calls in hot paths when settings are already loaded.
  - Do not alter auth/model/provider resolution.
- **Verification:** focused CLI/startup tests if existing harness exposes one; otherwise `cargo check` plus instruction/prompt/subagent tests.

### 4. Prove prompt ordering and primary inclusion

- **What:** Add prompt-level test with user AGENTS, repo AGENTS, and configured markdown instruction files, then assert final system prompt order.
- **Where:** `src/agent/prompt.rs` tests, or `src/agent/tests.rs` if existing provider-request capture is easier.
- **Why:** Verifies provider-visible system prompt places configured content after AGENTS and before profile-specific appends.
- **Acceptance criteria:**
  - rendered prompt contains all AGENTS and configured file paths/content.
  - index order is user AGENTS < repo AGENTS < configured file 1 < configured file 2.
  - no configured files keeps existing `missing_instructions_are_non_fatal` behavior.
- **Guardrails:**
  - Do not snapshot full bundled prompt.
  - Do not assert brittle unrelated tool/skill text.
- **Verification:** `cargo test system_prompt_includes_agents` or new focused prompt test name.

### 5. Prove subagent inheritance

- **What:** Add a subagent test using a capturing provider request to assert child system prompt contains configured markdown content inherited from parent agent.
- **Where:** `src/subagents/mod.rs` tests.
- **Why:** User explicitly requires setting to apply to subagents; current design should satisfy this through parent `AgentSession` cloning.
- **Acceptance criteria:**
  - child request system message contains configured file content.
  - configured content appears before any subagent identity profile prompt append when identity is used.
  - selected primary-agent body remains absent from child prompt unless existing tests already prove this and can be referenced.
- **Guardrails:**
  - Do not change scheduler/concurrency behavior.
  - Do not persist configured file contents into subagent result JSON.
  - Do not expose primary-agent profile body to subagents.
- **Verification:** `cargo test subagent` filtered to new test plus nearby prompt-inheritance tests.

### 6. Update user-facing docs and examples

- **What:** Document schema, order, validation, subagent inheritance, and secret warning.
- **Where:** `README.md`, `docs/features/configuration.md`, `docs/features/instructions-prompts-skills-and-agents.md`, `config/example.settings.json`.
- **Why:** New setting changes user-facing configuration and provider-visible prompt behavior.
- **Acceptance criteria:**
  - configuration example includes `instructions.additional_markdown_paths` with placeholder absolute `.md` paths.
  - config notes and settings matrix list the field as non-secret prompt instruction configuration.
  - instruction docs update precedence text to include configured markdown files after AGENTS.
  - README customization summary mentions additional configured markdown instruction files or links remain accurate.
  - `config/example.settings.json` remains valid JSON.
- **Guardrails:**
  - Do not include real secrets, private local paths, or prompt file contents.
  - Do not imply remote URLs, globs, directories, or relative paths are supported.
- **Verification:** `python3 -m json.tool config/example.settings.json >/dev/null` and manual doc readback.

### 7. Update PRD lifecycle at implementation finish

- **What:** After code/docs/tests pass and implementation review accepts, mark PRD-0060 Completed with evidence and update README index row to Completed.
- **Where:** `docs/prd/0060-additional-configured-markdown-prompt-files.md`, `docs/prd/README.md`.
- **Why:** Governance status must match shipped scope.
- **Acceptance criteria:**
  - PRD body status and README index status match.
  - Revision history records activation and completion separately.
  - Completion evidence lists actual verification commands.
- **Guardrails:**
  - Do not mark Completed during implementation planning.
  - Do not create ADR unless implementation changes architecture beyond this plan.
- **Verification:** read PRD and index row after edits.

## Final Verification Commands

Run after implementation:

```sh
cargo fmt --check
cargo test instructions
cargo test config::settings
cargo test system_prompt
cargo test subagent
cargo check
python3 -m json.tool config/example.settings.json >/dev/null
```

If focused test filters miss renamed tests, run:

```sh
cargo test --quiet
```

## Risks / Unknowns

- **Risk:** Invalid configured file behavior must be explicit. Plan chooses fail-fast local error because these files directly affect provider-visible system prompt; silent skip could make users believe policy loaded when it did not.
- **Risk:** `InstructionSourceKind` is public. Plan intentionally adds `Configured` because configured files otherwise cannot be represented honestly; update public API coverage and avoid mislabeling.
- **Unknown:** Existing provider-request capture tests may be easier in `src/agent/tests.rs` than new subagent provider scaffolding. Implementer should use smallest existing test harness.

## Ready For Implementation

YES
