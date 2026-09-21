# PRD-0060: Additional Configured Markdown Prompt Files

- **Status:** Completed
- **Date:** 2026-06-11
- **Author:** Magi Metal
- **Related:** [PRD-0010](0010-settings-json-parity-for-environment-configuration.md), [PRD-0018](0018-runtime-prompt-template-files.md), [PRD-0026](0026-discoverable-subagent-identity-profiles.md), [PRD-0027](0027-primary-agents.md), [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0013](../adr/0013-runtime-markdown-prompt-templates.md)
- **Supersedes:** N/A

## Completion Evidence

Implemented 2026-06-11. Execution review verdict: PASS. Verification run:

- `cargo fmt --check`: passed.
- `cargo test config::settings -- --nocapture`: passed, 6 focused settings tests.
- `cargo test instructions -- --nocapture`: passed, 6 focused instruction-discovery tests.
- `cargo test system_prompt_includes_agents_tools_subagents_and_skill_names_in_order -- --nocapture`: passed.
- `cargo test child_agent_inherits_configured_markdown_before_identity_prompt -- --nocapture`: passed.
- `cargo check`: passed.
- `python3 -m json.tool config/example.settings.json >/dev/null`: passed.
- `cargo test subagent -- --nocapture`: failed in activity preview tests unrelated to configured markdown inheritance; new subagent inheritance test passed independently.

## Problem Statement

Magi-code already loads user-level and active-working-directory `AGENTS.md` instruction files, but users who maintain reusable instruction packs outside those two fixed locations must copy content into `~/.mc/AGENTS.md`, project `AGENTS.md`, primary-agent profiles, or subagent task prompts. That creates duplicate local policy text and makes shared personal/team instructions harder to reuse across unrelated working directories.

Users need a small settings-backed instruction extension point: an ordered list of absolute markdown files whose contents are appended after discovered `AGENTS.md` files during prompt assembly. The behavior should apply to the primary assistant and inherited subagent prompts through the shared prompt assembly path, without changing runtime prompt templates, primary-agent profile selection, or subagent identity profile semantics.

## User Stories

- As a Magi-code user, I want to configure additional markdown instruction files in `settings.json` so that reusable prompt guidance can live outside a single `AGENTS.md` file.
- As a user with shared team or personal instruction packs, I want the files to be appended in configured order so that precedence is predictable.
- As a user who delegates to subagents, I want configured additional instruction files inherited by child sessions so subagents follow the same shared guidance as the primary assistant.
- As a maintainer, I want this setting to be absolute-path and markdown-only so prompt assembly stays explicit, local, and easy to audit.

## Scope

### In Scope

- Add a non-secret `settings.json` field named `instructions.additional_markdown_paths`.
- Interpret `instructions.additional_markdown_paths` as an ordered array of absolute filesystem paths.
- Accept only UTF-8 markdown files with a `.md` extension.
- Append the contents of configured files after discovered `~/.mc/AGENTS.md` and active-working-directory `AGENTS.md` instruction content.
- Preserve the configured array order when multiple files are present.
- Use the shared prompt assembly path so primary assistant requests and inherited subagent prompts receive the same additional instruction content.
- Keep main-assistant-only primary-agent profile bodies and subagent identity profile bodies isolated to their existing scopes.
- Fail fast with sanitized actionable local errors for missing, relative, non-markdown, unreadable, or invalid UTF-8 entries without printing full file contents.
- Update user-facing configuration and instruction documentation when implemented.
- Add focused automated coverage for settings parsing, path validation, prompt ordering, primary assistant inclusion, subagent inheritance, and diagnostics.

### Out of Scope

- Creating a new prompt-template fragment system or adding arbitrary template includes.
- Changing existing `~/.mc/prompts/*.md` runtime prompt template override behavior.
- Changing `AGENTS.md` discovery locations or moving configured files before `AGENTS.md` content.
- Repository-local config files, glob expansion, directory recursion, URL loading, symlink policy changes, or remote prompt registries.
- TUI or slash-command UI for editing, browsing, enabling, or disabling configured instruction files.
- Per-agent, per-provider, per-model, per-skill, or per-subagent override lists.
- Storing API keys, OAuth tokens, bearer headers, account ids, or other secrets in settings examples or diagnostics.

## Acceptance Criteria

- [x] Given `settings.json` contains `instructions.additional_markdown_paths` with absolute `.md` files, magi-code loads those files during system prompt assembly.
- [x] Given both `~/.mc/AGENTS.md` and active-working-directory `AGENTS.md` exist, configured additional markdown content appears after both discovered `AGENTS.md` blocks.
- [x] Given multiple configured files, their contents appear in the exact array order from `settings.json`.
- [x] Given no configured files, existing prompt assembly output remains unchanged.
- [x] Given a primary assistant provider request, the assembled system prompt includes valid configured additional markdown content after `AGENTS.md` content.
- [x] Given a `parallel_subagents` child session, the inherited child system prompt includes the same valid configured additional markdown content through shared prompt assembly.
- [x] Given a selected primary-agent profile, its body remains main-assistant-only and does not become part of inherited subagent prompts because of this setting.
- [x] Given a selected subagent identity profile, its body remains subagent-only and does not alter primary assistant prompt assembly because of this setting.
- [x] Relative paths, non-`.md` paths, missing files, unreadable files, and invalid UTF-8 files fail locally before provider execution and are not silently ignored or treated as loaded instruction content.
- [x] Invalid-entry errors name the setting and affected path but do not dump file contents or credential-like values.
- [x] README or feature docs document the setting shape, absolute-path requirement, `.md` requirement, append order, subagent inheritance, and secret-handling warning.
- [x] Automated tests cover settings deserialization, valid append order, missing/invalid entry diagnostics, primary prompt inclusion, and subagent inheritance.

## Technical Surface

- **Settings schema (`src/config/settings.rs` and adjacent config modules):** add `instructions.additional_markdown_paths` as optional non-secret settings data while preserving existing settings precedence and serialization style.
- **Prompt assembly (`src/agent/prompt.rs` and shared prompt construction call sites):** load configured markdown instruction files after dynamic `AGENTS.md` content and before profile-specific prompt layers.
- **Subagent prompt inheritance (`src/subagents/` and shared agent runtime wiring):** ensure child sessions receive the configured additional instruction content through existing parent/shared prompt assembly rather than a separate subagent-only loader.
- **Diagnostics/output:** fail fast on invalid configured paths with local, sanitized errors in the same style used by other config-backed prompt/profile discovery diagnostics.
- **Documentation (`docs/features/configuration.md`, `docs/features/instructions-prompts-skills-and-agents.md`, README where applicable):** document field name, example JSON, ordering, validation, and scope.
- **Tests:** focused Rust tests for config parsing, prompt ordering, invalid-path diagnostics, and subagent prompt inheritance.
- **Related ADRs:** no new ADR expected. Existing settings and runtime prompt-template decisions cover the architecture unless implementation changes prompt assembly boundaries, persistence format semantics, or profile isolation rules.

## UX Notes

Example `settings.json` shape:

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

Configured files are instruction files, not credentials. Users should not place API keys, OAuth tokens, bearer headers, account ids, or private auth output in them.

Effective instruction order for v1:

```text
runtime prompt templates
~/.mc/AGENTS.md
active-working-directory AGENTS.md
settings.instructions.additional_markdown_paths[] in configured order
main-assistant primary-agent profile body OR subagent identity body where that existing scope applies
current user prompt
```

Invalid-entry errors should be precise and boring, for example:

- `instructions.additional_markdown_paths[0] error: path must be absolute`
- `instructions.additional_markdown_paths[1] error: expected .md file`
- `instructions.additional_markdown_paths[2] error: file is unreadable`

## Resolved Decisions

- Invalid configured entries fail locally before provider execution because these files directly affect provider-visible system prompts; blocking is safer than running with missing policy text.

## Resolved Questions

- Duplicate file paths are loaded each time they appear in `instructions.additional_markdown_paths`, preserving exact configured order. This matches the implemented `discover_agents_with_additional_markdown` append behavior and focused instruction coverage.

## Revision History

- 2026-06-11: Documentation closeout checked off completed acceptance criteria, recorded execution-review PASS evidence, and resolved duplicate-path behavior.
- 2026-06-11: Completed implementation with settings schema, configured markdown loading, CLI/startup wiring, prompt/subagent inheritance tests, and user docs.
- 2026-06-11: Activated for implementation handoff; aligned invalid configured entry behavior with fail-fast local errors from the implementation plan.
- 2026-06-11: Draft created for settings-backed additional absolute markdown instruction files appended after `AGENTS.md` and inherited by subagents.
