# PRD-0029: Normalize Tool Absolute-Path Settings

- **Status:** Completed
- **Date:** 2026-05-20
- **Author:** magimetal
- **Related:** PRD-0010; ADR-0020; README.md tool safety model; src/config/mod.rs; src/tools/; src/subagents/
- **Supersedes:** —

## Problem Statement

The built-in `read` tool has a durable `settings.json` option, `tools.read.absolute_paths`, that controls whether absolute paths may target files outside the active working directory. Other built-in tools still hard-code their absolute-path posture: mutation tools and `ffgrep` remain cwd-scoped, `bash` rejects absolute-path shell constructs in its cwd-scope preflight, and `parallel_subagents` task cwd handling has no matching user-facing option.

This creates an inconsistent configuration model for users who intentionally work across absolute paths, wrapper scripts, mounted worktrees, or delegated subagent tasks. The product requirement is to normalize the tool settings surface so all applicable built-in tools expose an `absolute_paths` option, default it to allowed, and let security-conscious users opt back into cwd-bounded behavior by setting `false` in `settings.json`.

## User Stories

- As a CLI user, I want one consistent `tools.<tool>.absolute_paths` setting for path-capable built-in tools so that I do not need to memorize per-tool exceptions.
- As a user working with absolute file paths, I want `edit`, `write`, `ffgrep`, `bash`, and subagent task cwd handling to allow absolute paths by default so legitimate absolute-path workflows do not fail unexpectedly.
- As a security-conscious user, I want to set any tool's `absolute_paths` value to `false` in `settings.json` so that tool is constrained to cwd-relative behavior.
- As a maintainer, I want the defaults, schema, docs, and tests to define one policy for absolute-path settings instead of tool-specific implicit behavior.

## Scope

### In Scope

- Preserve `tools.read.absolute_paths` and its effective default of `true`.
- Add settings-file support for:
  - `tools.edit.absolute_paths`
  - `tools.write.absolute_paths`
  - `tools.ffgrep.absolute_paths`
  - `tools.bash.absolute_paths`
  - `tools.parallel_subagents.absolute_paths`
- Default every listed `absolute_paths` field to `true` when omitted from `settings.json`.
- Honor `false` as an explicit opt-out that restores cwd-bounded absolute-path rejection for that tool.
- Keep relative paths resolved from the active runtime cwd and keep relative traversal escapes rejected.
- Define `parallel_subagents.absolute_paths` as applying to child task `cwd` values and any parent-to-child cwd validation; child sessions inherit the same effective tool settings unless an existing runtime setting already narrows them.
- Update user-facing documentation and example settings JSON to show the normalized tool settings surface and default/opt-out behavior.
- Add focused regression tests for default-allowed and explicit-false behavior for each newly covered tool.

### Out of Scope

- Changing the `skill` tool path policy. Skill references remain relative to discovered skill directories and must not become arbitrary absolute filesystem reads.
- Removing existing size, count, timeout, concurrency, output, symlink, mutation-lock, or subagent nesting limits.
- Treating tool path settings as credentials or storing secrets in `settings.json`.
- Adding CLI flags or environment variables for per-tool absolute-path behavior.
- Introducing project-local settings files or changing the existing settings precedence model.
- Making `bash` an OS sandbox. It remains a host-shell execution tool with preflight guardrails only.

## Acceptance Criteria

- [x] `ToolSettings` deserializes all six path-capable tool settings (`read`, `edit`, `write`, `ffgrep`, `bash`, `parallel_subagents`) with `absolute_paths: true` as the default for omitted objects and omitted fields.
- [x] `read` keeps current default-allowed behavior and still rejects absolute path access outside cwd when `tools.read.absolute_paths` is `false`.
- [x] `edit` allows absolute target paths by default while preserving edit-count/text-size limits, exact replacement semantics, symlink rejection, and mutation locking; `tools.edit.absolute_paths: false` rejects absolute targets outside cwd.
- [x] `write` allows absolute target paths by default while preserving content-size limits, parent creation behavior, symlink/parent escape safeguards, and mutation locking; `tools.write.absolute_paths: false` rejects absolute targets outside cwd.
- [x] `ffgrep` allows absolute search roots by default for both ripgrep and Rust fallback paths, keeps match/context/output bounds, and rejects absolute roots outside cwd when `tools.ffgrep.absolute_paths` is `false`.
- [x] `bash` allows absolute path constructs by default where the existing preflight can classify them, keeps timeout/output bounds and cwd preflight for relative traversal escapes, and rejects absolute path constructs outside cwd when `tools.bash.absolute_paths` is `false`.
- [x] `parallel_subagents` accepts absolute task `cwd` values by default, keeps task/concurrency/nesting/identity bounds, and rejects absolute task `cwd` values outside the parent cwd when `tools.parallel_subagents.absolute_paths` is `false`.
- [x] Child subagent runtimes inherit the effective normalized tool settings so delegated `read`, `edit`, `write`, `ffgrep`, `bash`, and nested-disabled subagent behavior matches the parent settings.
- [x] README configuration examples and tool safety documentation describe the normalized defaults, the `false` opt-out, and the remaining non-sandbox caveat for `bash`.
- [x] Automated tests cover settings deserialization defaults, explicit false values, and effective behavior for each newly added tool setting without using real credentials or external network access.

## Technical Surface

- **src/tools/mod.rs:** Expand `ToolSettings`, store effective per-tool `absolute_paths` booleans in `ToolRuntime`, propagate them through cloned child runtimes, and add module tests.
- **src/tools/fs.rs:** Generalize path resolution so read/edit/write can share default-allowed absolute-path behavior while preserving mutation safety and symlink rejection.
- **src/tools/grep.rs:** Apply the `ffgrep` absolute-path setting to search root resolution for both `rg` and fallback search.
- **src/tools/bash.rs:** Gate absolute-path preflight rejection behind `tools.bash.absolute_paths` while preserving relative escape detection, timeout handling, and bounded output.
- **src/tools/args.rs:** Keep provider argument schemas stable unless implementation discovers a narrowly required validation change for subagent task cwd handling.
- **src/subagents/:** Apply `tools.parallel_subagents.absolute_paths` when validating task cwd and ensure child sessions inherit effective tool settings.
- **src/config/mod.rs:** Ensure settings schema defaults serialize/deserialize consistently and unknown/invalid settings continue to fail safely.
- **README.md:** Update example `settings.json`, configuration notes, tool safety model, and parallel subagent description.
- **tests/foundation.rs and/or focused module tests:** Add user-visible regression coverage for settings defaults and opt-out behavior.
- **Related ADRs:** ADR-0020 (per-tool absolute-path settings default to allowed).

## UX Notes

The settings shape should be repetitive and predictable:

```json
{
  "tools": {
    "read": { "absolute_paths": true },
    "edit": { "absolute_paths": true },
    "write": { "absolute_paths": true },
    "ffgrep": { "absolute_paths": true },
    "bash": { "absolute_paths": true },
    "parallel_subagents": { "absolute_paths": true }
  }
}
```

Documentation should state that `true` is the default and that users only need to write these fields when they want a visible preference or when setting a tool to `false`. The `false` setting should be described as cwd-bounded behavior, not as a complete sandbox. `bash` must continue to be documented as not an OS sandbox.

## Open Questions

- Should `tools.parallel_subagents.absolute_paths: false` reject all absolute child `cwd` values, or allow absolute child `cwd` values that canonicalize inside the parent cwd?
- For `bash.absolute_paths: true`, should preflight permit all absolute path tokens it can identify, or only absolute paths that exist at preflight time and can be canonicalized?
- Should the default example settings show every tool setting for discoverability, or keep only a minimal `read` example plus a separate full matrix?

## Revision History

- 2026-05-20: Completed after implementation and execution review PASS; acceptance criteria shipped with README/config updates and automated regression coverage.
- 2026-05-20: Activated for implementation after plan approval; linked ADR-0020.
- 2026-05-20: Draft created.
