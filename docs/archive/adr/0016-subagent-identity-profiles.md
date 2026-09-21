# ADR-0016: Subagent Identity Profiles

- **Status:** Accepted
- **Date:** 2026-05-19
- **Decision Maker:** Magi Metal
- **Related:** ADR-0002, ADR-0005, ADR-0013
- **Supersedes:** None

## Context

Parallel subagents currently run as first-class child sessions with inherited provider, tool, skill, AGENTS.md, context/cache, cwd-safety, and model behavior. The current `parallel_subagents` task shape includes an optional `agent` label, but that label is only included in the delegated task prompt and does not discover or load a reusable identity, persona, or role-specific system prompt.

The requested change adds discoverable subagent identity profiles under the user configuration directory, for example `~/.mc/subagents/frontend-dev.md` (or `$MC_HOME/subagents/frontend-dev.md` when `MC_HOME` is set). Each profile uses Markdown with YAML frontmatter containing `name` and `description`, followed by the profile-specific system prompt body. The filename stem is the stable identity id; the frontmatter `name` is required for format compatibility but normalized to that id for storage and display. When a parent assistant delegates work, it may optionally select a profile identity for each subagent task. If a profile is selected, the subagent session should receive the normal parent/system prompt plus the profile prompt body. If no identity is selected, existing subagent behavior must remain unchanged.

This warrants an ADR because it introduces a new user config file format and changes subagent prompt composition at runtime.

## Decision Drivers

- Preserve existing subagent parity and safety boundaries from ADR-0005.
- Make reusable subagent identities discoverable without adding a plugin system or executable extension surface.
- Keep user-authored prompt customization in the existing `~/.mc` configuration model from ADR-0002.
- Keep prompt assembly predictable and auditable alongside runtime Markdown prompt templates from ADR-0013.
- Avoid breaking existing `parallel_subagents` calls that omit an identity.
- Keep the file format simple enough to author by hand.

## Options Considered

### Option A: Markdown profile files with YAML frontmatter under `~/.mc/subagents/*.md`

- Pros: Human-readable; consistent with skills and prompt-template authoring style; body can be used directly as prompt text; frontmatter cleanly exposes discovery metadata; per-file names map naturally to identity ids.
- Cons: Requires frontmatter parsing and validation; malformed profile files need diagnostics and skip/fail behavior.

### Option B: JSON settings entries inside `~/.mc/settings.json`

- Pros: Reuses existing settings file; easy to deserialize with existing settings infrastructure.
- Cons: Poor fit for long prompt bodies; increases risk of syntax errors in central settings; mixes structured runtime settings with prose prompt content.

### Option C: Treat subagent identities as skills

- Pros: Reuses skill discovery, Markdown frontmatter, and loading mechanics.
- Cons: Blurs separate concepts: skills are on-demand capabilities available to assistants, while subagent identities are prompt composition inputs for child sessions; creates confusing enable/disable and inheritance semantics.

## Decision

Chosen: **Markdown profile files with YAML frontmatter under `~/.mc/subagents/*.md`**.

Magi-code will support optional subagent identity profiles discovered from the active config home:

- Default root: `~/.mc/subagents/`.
- Test/isolated root: `$MC_HOME/subagents/` when `MC_HOME` is set.
- Profile path pattern: `<identity-id>.md`, where the filename stem is the stable identity id used by tool invocation, such as `frontend-dev` for `frontend-dev.md`.
- File format: UTF-8 Markdown with YAML frontmatter containing required `name` and `description` string fields, followed by the custom system prompt body. The loaded `SubagentProfile.name` is normalized to the filename-stem identity id, not the frontmatter display string.

Example:

```md
---
name: frontend-dev
description: Implements browser-facing UI changes with accessibility and state-management discipline.
---
You are a frontend implementation subagent. Prioritize accessible UI behavior, minimal DOM churn,
and verification in a real browser when relevant.
```

The parent assistant may optionally assign an identity id to a subagent task through the subagent tool schema. If an identity id is supplied, the runtime loads the matching profile and composes the child session system prompt as:

```text
<parent session system prompt>

<subagent profile system prompt body>
```

The profile prompt applies only to that subagent session. It must not mutate the parent session prompt, global runtime prompt templates, AGENTS.md files, skills, provider settings, or other subagent tasks. If no identity id is supplied, no profile prompt is appended and existing behavior remains unchanged.

The existing informal `agent` field/label should not be treated as executable configuration unless implementation deliberately migrates or aliases it through the same validated identity-id path. The architecture-level requirement is that identity selection is optional, explicit, and resolved against discovered profile ids rather than arbitrary filesystem paths.

## Consequences

- **Positive:** Subagents can have reusable, discoverable role prompts without creating a plugin or extension system.
- **Positive:** Existing subagent calls continue to work when no identity is selected.
- **Positive:** Profile metadata can be listed in assistant-visible tool guidance so the parent can choose an appropriate identity.
- **Negative:** Prompt assembly now has another failure mode: unknown, malformed, unreadable, oversized, or non-UTF-8 profile files.
- **Negative:** Profile prompt bodies can change model behavior in child sessions, so bad local configuration can degrade delegated work.
- **Follow-on constraints:** Profile discovery must be bounded, deterministic, and config-root scoped. Profile bodies are prompt text only; they must not register tools, alter provider credentials, bypass cwd safety, override tool limits, or enable recursive subagents.

## Implementation Impact

- **Config:** Add a `subagents/` directory under the existing config home (`~/.mc` or `$MC_HOME`). Each profile is a Markdown file named by identity id and containing YAML frontmatter with required `name` and `description` fields plus a non-empty body.
- **Subagents:** Extend subagent task handling so a task can optionally reference a discovered identity id. When present, resolve that id to one profile and append the profile body to the child session's system prompt only.
- **Prompt assembly:** Preserve the parent session's normal system prompt composition order, then append the profile body as an additional child-only system-prompt segment. Do not append profile content to the user task prompt.
- **Tools:** Update `parallel_subagents` schema/tool guidance to expose optional identity selection and the discovered profile ids/descriptions. Unknown ids should fail clearly rather than falling back to path reads or silent omission.
- **Skills:** Keep subagent profiles separate from skills. The `skill` tool must not load profile files by name, and profile discovery must not affect skill enable/disable behavior.
- **Sessions/cache:** Child session transcripts and provider/cache inputs should reflect the effective child prompt so runs are auditable and cache keys remain sensitive to profile prompt changes.
- **Migration/ops:** No migration is required. Absence of `~/.mc/subagents/` is valid and means no additional profiles are available.

## Verification

- **Automated:** Add tests for discovery from `$MC_HOME/subagents/*.md`; parsing required `name` and `description`; deriving identity id and normalized name from filename; rejecting unknown/malformed/non-UTF-8/oversized profiles; child prompt composition as parent system prompt plus selected profile body; unchanged prompt behavior when identity is omitted; and profile isolation across sibling subagents and parent sessions.
- **Automated:** Add schema/tool-definition tests proving the optional identity field is documented and cannot be used as an arbitrary filesystem path.
- **Manual:** Create a temporary `$MC_HOME/subagents/frontend-dev.md`, run a delegated task selecting `frontend-dev`, and inspect the child session/provider request or `/system-prompt`-equivalent debug surface to confirm the profile body appears only in the child session.
- **Manual:** Run an existing `parallel_subagents` delegation with no identity and confirm behavior and prompt content match the previous flow.

## Notes

This decision records prompt composition and config format only. It does not introduce third-party plugins, executable subagent packages, remote profile fetching, per-profile provider selection, or per-profile tool permission changes. Any future change that makes profiles alter capabilities, provider/model selection, or tool policy should receive a separate ADR.

Security posture: profile files are local prompt input. Users should not store secrets in profile prompts because prompts can appear in provider requests, sessions, debug views, and cache inputs.

## Status History

- 2026-05-19: Accepted
