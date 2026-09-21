# PRD-0023: Built-in Skill Tool

- **Status:** Completed
- **Date:** 2026-05-19
- **Author:** Magi Metal
- **Related:** N/A
- **Supersedes:** N/A

## Problem Statement

Magi-code currently discovers configured skills and lists their names in the assistant system prompt, but the full skill body is not automatically included. That keeps the base prompt small, but it leaves the assistant without a first-class, safe way to load a selected skill on demand when a task requires the detailed instructions.

Users and maintainers need a built-in `skill` tool that lets the assistant request the full content of a known skill by name, and optionally request a skill-local reference file mentioned by that skill. The tool must be constrained to the already-discovered skill set and to files under the selected skill directory so it cannot become an arbitrary file-read surface.

## User Stories

- As a user, I want Magi-code to expose a tool for loading a named skill so that the assistant can use detailed skill instructions without bloating every system prompt.
- As an assistant operating inside Magi-code, I want to request a skill by the same name shown in the system prompt so that tool calls are predictable and aligned with available skills.
- As a skill author, I want skill-local reference files to be loadable by relative path so that large or specialized guidance can stay outside `SKILL.md` until needed.
- As a maintainer, I want the skill-loading tool to enforce path safety so that it cannot read secrets or arbitrary files outside the selected skill directory.

## Scope

### In Scope

- Add a built-in tool named `skill` (user-facing label: Skill Tool) to the provider tool definitions and runtime dispatch.
- The tool accepts a required skill name parameter that must match an already-discovered skill from the list rendered into the system prompt.
- The tool accepts an optional reference-file path parameter, interpreted relative to the selected skill directory.
- When only the skill name is provided, the tool returns the complete contents of that skill's `SKILL.md` file to the assistant.
- When a reference-file path is provided, the tool returns the complete contents of that skill-local reference file instead of `SKILL.md`.
- Reference-file loading is limited to regular files under the selected skill directory after path normalization/canonicalization.
- Preserve deterministic skill collision behavior from current discovery: the selected skill is the same discovered entry represented in the prompt skill list.
- Return clear errors for unknown skill names, missing reference files, directory targets, invalid paths, symlink/path traversal escapes, unreadable non-UTF-8 files, and oversized content if implementation uses an existing output cap.
- Add focused automated tests for successful skill body loading, successful reference loading, unknown skills, missing references, traversal attempts, absolute-path attempts if disallowed, and symlink escape attempts where supported.
- Update user-facing documentation so users and skill authors know the tool name, parameters, expected reference path format, and safety boundary.

### Out of Scope

- Creating, editing, installing, deleting, or discovering skills beyond the existing discovery mechanism.
- Automatically loading full skill bodies into the system prompt by default.
- Searching reference files, listing all files in a skill directory, or recursively loading reference directories.
- Loading files outside the selected skill directory, including repository files, home-directory files, environment files, credentials, or other skills' files via traversal.
- Supporting remote skill URLs or network-backed references.
- Changing skill discovery precedence, skill naming rules, or system-prompt skill-list rendering except where needed to document/use the new tool.
- Adding a UI for skill management.

## Acceptance Criteria

- [x] Provider tool definitions include a built-in `skill` tool with parameters `name` (required string) and `reference` (optional string), with no additional properties accepted.
- [x] Calling `skill` with `{ "name": "<known-skill>" }` returns the full UTF-8 contents of that discovered skill's `SKILL.md` file to the assistant.
- [x] The required `name` value is resolved only against the current `SkillDiscovery.skills` map used to render the system prompt skill list.
- [x] Calling `skill` with an unknown skill name fails with a clear diagnostic and does not fall back to filesystem path lookup.
- [x] Calling `skill` with `{ "name": "<known-skill>", "reference": "references/example.md" }` returns the full UTF-8 contents of that file when it exists under the selected skill directory.
- [x] Reference paths are resolved relative to the selected skill directory, not the process cwd, repository root, or user home directory.
- [x] Reference loading rejects `..` traversal, absolute paths, empty paths, directory targets, and any normalized/canonicalized path that escapes the selected skill directory.
- [x] Reference loading rejects symlinks or final canonical paths that escape the selected skill directory, with automated coverage on platforms that support symlinks.
- [x] The tool never returns content from outside the selected skill directory, including other skills, repository files, config files, auth files, environment files, or arbitrary absolute paths.
- [x] The tool returns bounded output consistent with existing tool-output limits, or documents and tests an explicit skill-content size limit.
- [x] Tool result metadata identifies the loaded skill name, whether `SKILL.md` or a reference was loaded, and the relative reference path when provided, without exposing unrelated absolute paths or secrets.
- [x] The system prompt/tool guidance tells the assistant to use the `skill` tool to load detailed skill instructions before following a listed skill when the full body is needed.
- [x] README or equivalent user-facing documentation describes Skill Tool behavior, parameters, examples, and path-safety constraints.
- [x] Automated tests cover success and safety cases for skill body loading, reference loading, unknown names, missing files, traversal, absolute path rejection, directory rejection, and symlink escape rejection where supported.

## Implementation Summary

Implemented as a built-in provider-visible `skill` tool with strict `name` and optional `reference` arguments. The tool uses the discovered skill registry already rendered into the system prompt, threads that registry through runtime construction and cloned/subagent runtimes, and rejects unknown names without filesystem fallback.

Skill loading reads the selected skill's `SKILL.md`; reference loading resolves paths relative to the selected skill directory only. The implementation enforces bounded UTF-8 file reads and rejects traversal, absolute paths, empty references, directories, non-regular files, symlinks/path escapes, and unsafe metadata exposure. Prompt guidance, tool display metadata, README documentation, and focused tests were added.

No ADR was created; implementation did not introduce an architecture deviation beyond the planned registry threading and safe loader.

## Verification Evidence

- `cargo fmt --check` — passed during implementation/fix verification.
- `cargo test skill --lib` — passed 19 focused skill/tool tests.
- `cargo check` — passed.
- Provider order test — passed.
- Foundation filtered test run — passed.
- Execution review — PASS after fixing the intermediate symlink metadata leak.

Note: A full unfiltered `cargo test` suite run is not claimed.

## Technical Surface

- **Skill discovery (`src/skills/mod.rs`):** Reuse the existing discovered `Skill` records and their `path` values as the authoritative skill registry for tool resolution. No discovery precedence change is expected.
- **Agent/session wiring (`src/agent/mod.rs`, `src/agent/runner.rs`, `src/tui/mod.rs`, related runtime construction):** Ensure the tool runtime has access to the same `SkillDiscovery` instance used for prompt rendering in CLI and Mission Control TUI flows.
- **Tool runtime (`src/tools/mod.rs`, `src/tools/args.rs`, `src/tools/capability.rs`, possibly a new `src/tools/skill.rs`):** Add capability, JSON schema, argument validation, dispatch handling, content loading, output metadata, and safety checks.
- **Prompt fragments (`prompts/tools.md`, `prompts/skills.md`, or current prompt templates):** Update tool/skill instructions only as needed so assistant behavior is aligned with the new on-demand loading path.
- **Display/docs (`src/tool_display.rs`, `README.md`):** Add concise user-visible tool-call labeling and user-facing documentation for the new tool.
- **Tests (`src/tools` module tests and existing integration/foundation tests as appropriate):** Cover successful loading and path-safety failures without adding new test topology unless necessary.
- **Related ADRs:** None identified for the Draft PRD. Create an ADR only if implementation chooses a materially new architecture for skill registry access, capability exposure, or path-safety policy beyond existing tool-runtime patterns.

## UX Notes

The tool should be boring and explicit. The assistant sees a short list of available skill names in the system prompt, then calls `skill` with exactly one of those names when detailed instructions are needed.

Suggested tool-call examples for documentation:

```json
{ "name": "docs-product-requirement-document" }
```

```json
{ "name": "docs-product-requirement-document", "reference": "references/prd-template.md" }
```

Error messages should identify the bad input and the allowed boundary without revealing sensitive host details. For example: `unknown skill 'x'; use one of the skills listed in the system prompt` or `reference path escapes the selected skill directory`.

## Open Questions

Resolved by implementation:

- Canonical parameter names are `name` and `reference`.
- `SKILL.md` loading returns raw file content, including frontmatter.
- Skill and reference content use the existing bounded file-read behavior documented and covered by tests.

## Revision History

- 2026-05-19: Marked Completed after implementation and execution review PASS; added implementation summary and verification evidence.
- 2026-05-19: Marked Active before implementation; implementation plan `docs/plans/built-in-skill-tool.md` passed review.
- 2026-05-19: Draft created for built-in Skill Tool scope and acceptance criteria before implementation planning.
