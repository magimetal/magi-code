# PRD-0026: Discoverable Subagent Identity Profiles

- **Status:** Completed
- **Date:** 2026-05-20
- **Author:** Magi Metal
- **Related:** PRD-0001, ADR-0005, ADR-0016
- **Supersedes:** None

## Problem Statement

Parallel subagents currently behave as generic child sessions with an optional free-form `agent` label, but no discoverable identity profile, description, or identity-specific system prompt. Users who want repeatable specialist subagents must restate the desired persona and operating constraints in each invocation context, which is tedious and inconsistent.

This PRD defines user-facing scope for discoverable subagent identity profiles stored under the Magi-code config directory. A profile provides a stable filename-stem identity id, short description, and additional system prompt body that can be attached to a child subagent session when the assistant chooses that identity at invocation time. Identity selection is optional; existing no-identity subagent behavior remains valid.

## User Stories

- As a Magi-code user, I want to define named subagent profiles in my config directory so that the assistant can reuse specialist identities across sessions.
- As an assistant operating Magi-code, I want to discover available subagent identities and their descriptions so that I can choose an appropriate identity for a delegated task.
- As a Magi-code user, I want subagent identity prompts to be additive to the normal parent system prompt so that specialist instructions do not replace core safety, tool, skill, and project instructions.
- As a Magi-code user, I want identity assignment to be optional so that existing generic subagent delegation continues to work unchanged.

## Scope

### In Scope

- Discover markdown subagent identity profile files from the Magi-code config directory under `subagents/*.md`, for example `~/.mc/subagents/frontend-dev.md` or `$MC_HOME/subagents/frontend-dev.md` when `MC_HOME` is set.
- Require each profile file to include YAML frontmatter with:
  - `name`: required compatibility field normalized to the filename-stem identity id for storage and display.
  - `description`: concise assistant-visible summary of when to use the identity.
- Treat the markdown body after frontmatter as the additional system prompt for that identity.
- Expose discovered identity ids and descriptions to the parent assistant in the `parallel_subagents` tool affordance or adjacent prompt/tool instructions so the assistant can select an identity intentionally.
- Allow each subagent task to optionally specify an identity id at invocation time.
- When an identity is specified, construct the child subagent system prompt as the normal parent-derived subagent system prompt plus the selected identity prompt body.
- When no identity is specified, preserve the current generic subagent behavior with no additional identity prompt attached.
- Surface actionable diagnostics for malformed, unreadable, or unknown identity profiles without crashing startup or unrelated subagent use.
- Preserve existing subagent limits and behavior unless directly related to identity selection: max tasks, concurrency, nesting limit, cwd safety, inherited tools, inherited skills, AGENTS.md discovery, context/cache behavior, session persistence, and result shape.
- Include tests or verification coverage for discovery, frontmatter parsing, optional identity assignment, no-identity fallback, unknown identity handling, and prompt composition order.

### Out of Scope

- Built-in bundled subagent profiles; v1 only covers user-authored config profiles.
- Editing, creating, enabling, disabling, or deleting subagent profiles through a TUI modal or slash command.
- Per-identity provider, model, tool permission, skill, cwd, concurrency, or sandbox overrides.
- Nested subagent identity behavior beyond the existing nesting limit of one child level.
- Remote or repository-local subagent profile registries.
- Hot reload during an already-running provider request; discovery timing can follow existing runtime startup/request assembly patterns.
- Replacing `AGENTS.md`, runtime prompt templates, or skills. Identity prompts are an additive subagent-only prompt layer.

## Acceptance Criteria

- [x] Given a valid profile at `$MC_HOME/subagents/frontend-dev.md` with frontmatter `name: frontend-dev` and `description: ...`, Magi-code discovers the identity id and description without requiring repository files.
- [x] Given discovered identities, the parent assistant receives enough identity metadata to know that `frontend-dev` is available and when it should be used.
- [x] Given a `parallel_subagents` task that specifies `frontend-dev`, the child session system prompt includes the normal parent-derived subagent system prompt followed by the `frontend-dev` profile body.
- [x] Given a `parallel_subagents` task with no identity specified, the child session uses the same system prompt behavior as current generic subagents and does not append any profile body.
- [x] Given an unknown identity id in a subagent task, the tool returns an actionable error for that task or invocation and does not silently fall back to a generic subagent.
- [x] Given a profile missing required frontmatter fields, with malformed YAML, or with an empty prompt body, Magi-code reports or skips it with a clear diagnostic and does not expose a broken identity as selectable. Duplicate frontmatter `name` values are harmless because stored/rendered names are normalized to filename-stem identity ids.
- [x] Existing calls that use the current optional `agent` field as a display label either remain compatible or are migrated with a documented compatibility path; no existing valid generic task schema regresses unintentionally.
- [x] Subagent result/session metadata clearly records the selected identity when one is used, while no-identity tasks remain distinguishable from identity-backed tasks.
- [x] Tests cover valid discovery, malformed profile handling, frontmatter name normalization, identity prompt composition, unknown identity rejection, and no-identity preservation.

## Technical Surface

- **Rust CLI crate:** subagent dispatch and child session construction in `src/subagents/`; tool argument schema and provider-visible tool definition in `src/tools/args.rs` and `src/tools/capability.rs`.
- **Config/state:** new user-authored profile root under `$MC_HOME/subagents/*.md`, defaulting to `~/.mc/subagents/*.md`.
- **Prompt/context assembly:** child subagent system prompt composition must append the identity prompt after the normal parent-derived subagent prompt without replacing core instructions.
- **Session/output metadata:** selected identity should be represented in subagent results/session artifacts where appropriate.
- **Documentation:** README/runtime configuration and subagent sections should document profile file format, path, optional identity invocation behavior, and no-identity fallback.
- **Related ADRs:** ADR-0005 (Subagent parity and tool safety boundaries); ADR-0016 (Subagent identity profiles).

## UX Notes

Example profile file:

```md
---
name: frontend-dev
description: Use for focused frontend UI implementation, DOM behavior, accessibility, and visual validation.
---

You are a frontend development specialist. Prioritize user-visible behavior, accessibility, small components, and browser validation when UI behavior changes.
```

Expected assistant-facing behavior:

- The assistant can see that `frontend-dev` exists with its description.
- The assistant may select it for a subagent task when it is relevant.
- The assistant may omit identity selection for generic research, review, or implementation tasks.

Expected user-facing diagnostics should be plain and actionable, for example:

- `subagent identity 'frontend-dev' is unavailable: no matching profile found under $MC_HOME/subagents`
- `skipping subagent profile frontend-dev.md: missing required frontmatter field 'description'`

## Open Questions

Resolved by implementation and ADR-0016:

- The invocation schema supports an optional `identity` field while preserving no-identity behavior.
- Profile discovery is config-root scoped under `$MC_HOME/subagents` or the default Magi-code config home.
- Malformed, unknown, invalid, and oversized profile diagnostics are sanitized and actionable.

## Implementation Summary

Completed after implementation review PASS. The shipped implementation adds `src/subagents/profiles.rs`, config path support, optional `identity` in `parallel_subagents` schema and args, child prompt composition that appends the selected profile body, preserved no-identity child prompt behavior, parent-visible metadata without prompt-body exposure, filename-stem identity-id normalization for stored/rendered profile names, sanitized diagnostics for malformed/unknown/invalid/oversized profiles, and README/test coverage.

Verification reported by execution: `cargo fmt --check` pass, `cargo check` pass, and `cargo test` pass (565 unit tests, 1 integration test, 0 doctests). `cargo clippy` had unrelated pre-existing TUI test field-reassign warnings and was not part of required completion verification.

## Revision History

- 2026-05-20: Completed after implementation review PASS; all acceptance criteria marked met
- 2026-05-20: Moved to Active after implementation plan approval; implementation planned to start
- 2026-05-20: Draft created
