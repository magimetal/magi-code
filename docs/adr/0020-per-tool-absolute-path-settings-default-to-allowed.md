# ADR-0020: Per-Tool Absolute Path Settings Default to Allowed

- **Status:** Accepted
- **Date:** 2026-05-20
- **Decision Maker:** Magi Metal
- **Related:** PRD-0029; [ADR-0005](0005-subagent-parity-and-tool-safety-boundaries.md); [ADR-0008](0008-settings-json-covers-non-secret-environment-configuration.md); [`src/tools/`](../../src/tools/); [`src/subagents/`](../../src/subagents/); [Runtime files and configuration](../../README.md#runtime-files-and-configuration)
- **Supersedes:** None

## Context

`magi-code` tool execution is cwd-scoped by default for file mutation, search, shell execution, and parallel subagent child cwd selection. The `read` tool already has a durable non-secret setting, `tools.read.absolute_paths`, which defaults to `true` and lets users read absolute paths outside the runtime cwd unless they opt out in `~/.mc/settings.json`.

That creates an inconsistent configuration surface. A user can explicitly choose absolute-path behavior for `read`, but cannot make the same durable choice for `edit`, `write`, `ffgrep`, `bash`, or parallel subagent cwd selection. The inconsistency is visible in tool schemas, settings documentation, and the runtime safety model: read has an opt-out absolute path setting while adjacent capabilities are hard-coded to cwd containment.

The requested product direction is to normalize the settings surface across the built-in cwd-sensitive tools and flip the default policy to allow absolute paths for every covered tool, including the existing `read` tool. Users who prefer stricter cwd-bounded behavior must be able to set the corresponding setting to `false` in JSON settings.

This is a safety-relevant architecture decision because it changes the default trust boundary for local filesystem and process interactions. It also extends the durable non-secret settings schema covered by ADR-0008 and must preserve the subagent parity model from ADR-0005.

## Decision Drivers

- Provide one consistent settings model for cwd-sensitive built-in tools.
- Make absolute-path support explicit and typed instead of relying on tool-specific hard-coded behavior.
- Preserve durable user opt-out through `~/.mc/settings.json` for users who want cwd-bounded operation.
- Keep tool behavior understandable in schemas, README examples, tests, and diagnostics.
- Preserve existing safety controls unrelated to path relativity: bounded file sizes, canonicalization, non-interactive shell execution, timeouts, mutation locking, subagent depth/concurrency limits, and transcripted execution.
- Avoid storing secrets or credential-like material in settings.

## Options Considered

### Option A: Keep only `tools.read.absolute_paths`

- Pros: Smallest implementation; preserves current cwd containment for mutation, search, shell, and subagent cwd selection.
- Cons: Leaves a surprising one-off setting; prevents users from choosing consistent absolute-path behavior; keeps tool schemas and documentation asymmetric.

### Option B: Add per-tool absolute-path settings, defaulting to `false`

- Pros: Gives users explicit control while preserving the strictest default containment boundary.
- Cons: Does not satisfy the requested default behavior; keeps read as the only tool whose current default differs unless migrated; makes absolute-path workflows require settings edits before use.

### Option C: Add per-tool absolute-path settings, defaulting to `true`

- Pros: Matches requested behavior; normalizes settings across read, edit, write, ffgrep, bash, and parallel subagents; gives users durable opt-out; keeps the decision visible in typed config and docs.
- Cons: Broadens the default filesystem/process reach of tools when prompts provide absolute paths; requires stronger documentation and regression tests to prevent accidental widening beyond the configured tools.

## Decision

Chosen: **Add per-tool absolute-path settings, defaulting to `true`**.

Rationale: The built-in tools should expose a consistent, durable, non-secret setting for whether absolute paths are allowed. The setting remains per-tool rather than a single global switch so users can choose different risk profiles for read-only inspection, mutation, search, shell working directories, and parallel subagent cwd selection.

The normalized settings shape should include typed fields equivalent to:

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

Defaults for absent fields are `true` to preserve the requested default. Setting any field to `false` restores cwd-bounded behavior for that tool's absolute-path inputs. Relative paths remain resolved from the runtime cwd or task cwd and must not escape by traversal or symlink canonicalization when the tool's cwd boundary applies.

The setting controls path acceptance, not all other safety rules. Implementations must continue to enforce bounded file sizes, exact edit semantics, atomic/guarded writes where applicable, non-interactive bash execution, conservative cwd preflight, timeouts, stdout/stderr capture bounds, mutation coordination, subagent nesting/concurrency limits, and transcripted tool execution.

## Consequences

- **Positive:** The settings schema becomes consistent across cwd-sensitive tools.
- **Positive:** Users can persist a strict cwd-only posture per tool by setting the relevant `absolute_paths` value to `false`.
- **Positive:** Subagent cwd behavior stays aligned with the main-agent tool safety model instead of being a separate hard-coded exception.
- **Negative:** The default local reach of mutation, search, shell, and subagent cwd operations expands when an agent supplies absolute paths.
- **Negative:** Documentation, tool schemas, and tests must be precise so users understand that `true` allows absolute paths and `false` rejects absolute paths outside the cwd policy.
- **Follow-on constraints:** Do not replace per-tool settings with an unqualified global setting unless a later ADR revisits the risk model. Do not weaken independent tool safety bounds while adding absolute-path support.

## Implementation Impact

- **Config:** Extend `ToolSettings` with typed per-tool nested settings for `edit`, `write`, `ffgrep`, `bash`, and `parallel_subagents`, using default `absolute_paths: true` and preserving `tools.read.absolute_paths` compatibility.
- **Tools:** Thread the effective settings into `ToolRuntime`; apply the matching setting in read, edit, write, ffgrep, and bash path/cwd resolution. Error messages should identify the specific setting that rejects absolute paths.
- **Subagents:** Apply `tools.parallel_subagents.absolute_paths` to task `cwd` resolution while preserving subagent depth, concurrency, isolated session, transcript, and result aggregation behavior from ADR-0005.
- **Documentation:** Update README settings examples and notes to list all per-tool absolute-path settings, defaults, and false opt-out behavior.
- **Migration/ops:** Existing settings files continue to deserialize because new fields are optional and default to `true`. Users who want the previous stricter mutation/search/bash/subagent behavior must add explicit `false` values.

## Verification

- **Automated:** Add config deserialization/default tests proving each new tool setting defaults to `true`, accepts explicit `false`, and preserves existing `tools.read.absolute_paths` behavior.
- **Automated:** Add tool tests proving absolute paths are accepted by default for edit, write, ffgrep, bash cwd handling, and parallel subagent cwd selection where the path otherwise passes existing safety checks.
- **Automated:** Add opt-out tests proving each `absolute_paths: false` setting rejects absolute path inputs for its tool while relative in-cwd inputs still work.
- **Automated:** Add regression tests proving independent safety limits remain enforced: file size bounds, exact edit validation, write bounds, bash timeout/output bounds, subagent depth/concurrency limits, and mutation coordination.
- **Manual:** In an isolated `MC_HOME`, run representative read/edit/write/ffgrep/bash/parallel-subagent operations with defaults and then with selected settings set to `false`; confirm behavior and error messages match README documentation.

## Notes

This ADR does not authorize storing credentials, bearer headers, OAuth values, account ids, or secret path contents in settings. It only records a non-secret runtime behavior choice about accepting absolute path arguments.

If future tools accept filesystem paths or working directories, classify whether they are cwd-sensitive and either add an equivalent per-tool setting or document why the absolute-path policy does not apply. Small omission; large future bug. Best not to feed it.

## Status History

- 2026-05-20: Accepted
