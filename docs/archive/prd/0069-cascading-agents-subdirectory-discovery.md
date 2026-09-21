# PRD-0069: Cascading AGENTS.md Subdirectory Discovery

- **Status:** Active
- **Date:** 2026-06-27
- **Author:** Magi Metal
- **Related:** [PRD-0018](0018-runtime-prompt-template-files.md), [PRD-0060](0060-additional-configured-markdown-prompt-files.md), [PRD-0041](0041-full-structured-conversation-history-replay.md), [ADR-0013](../adr/0013-runtime-markdown-prompt-templates.md), [ADR-0005](../adr/0005-subagent-parity-and-tool-safety-boundaries.md)
- **Supersedes:** N/A

## Problem Statement

Magi-code currently loads user-level `AGENTS.md`, active working-directory `AGENTS.md`, and configured absolute markdown instruction files before a turn starts. Repositories with nested packages, examples, or generated-code areas often keep local rules closer to the files they govern. Today those subdirectory rules are invisible unless the user manually opens or references them.

Users need opt-in cascading discovery: when tool actions touch files in subdirectories, magi-code should discover nearby ancestor `AGENTS.md` files, inject only new files into the active session, and make that injection visible so the provider, transcript, and activity tree agree on what changed.

## User Stories

- As a user working in a monorepo, I want subdirectory `AGENTS.md` rules discovered when tools touch that subtree so the assistant follows local package guidance without manual prompting.
- As a user, I want discovery disabled unless I enable `instructions.subdir_discovery` so existing prompt behavior stays unchanged by default.
- As a maintainer, I want discovery bounded by the current cwd/root boundary so path handling does not widen tool access or instruction trust.
- As a TUI user, I want newly injected instruction files visible in transcript and activity tree so I can audit what the model saw.

## Scope

### In Scope

- Add settings key exactly `instructions.subdir_discovery` with default disabled behavior.
- When enabled, inspect path-aware tool actions that touch local subdirectory paths.
- For each touched path, start at the touched path directory and walk ancestors nearest-first up to the current cwd/root boundary.
- Discover `AGENTS.md` files on that walk and inject newly discovered content into the active session before the next provider continuation.
- Skip the active cwd/root `AGENTS.md` because it is already included in the system prompt.
- Never inject the same canonical instruction file twice in one session.
- Display each successful injection in the active transcript and Mission Control activity tree with path/source metadata.
- Persist provider-visible injected instruction content consistently with existing session replay and redaction contracts.
- Apply the same rule inside subagent sessions without leaking child-only injections into the parent session.
- Add focused tests for disabled default, nearest-first ordering, root-boundary stop, root skip, per-session dedupe, transcript/activity visibility, replay, and subagent isolation.

### Out of Scope

- Loading subdirectory instructions when `instructions.subdir_discovery` is absent or false.
- Walking above cwd/root boundary, following repository parents outside the active root, or widening absolute-path tool access.
- Replacing existing startup discovery for user-level/root `AGENTS.md` or `instructions.additional_markdown_paths`.
- Recursive pre-scan of all repository subdirectories before tools touch paths.
- Remote, URL, generated, non-UTF-8, or non-`AGENTS.md` instruction discovery.
- New binaries, background daemons, file watchers, async runtime changes, slash commands, or TUI editors.
- Changing provider schemas, auth storage, credential redaction, or tool permission settings.

## Acceptance Criteria

- [ ] With default settings, tool actions do not trigger subdirectory `AGENTS.md` discovery and existing prompt assembly remains unchanged.
- [ ] With `instructions.subdir_discovery: true`, a tool action touching `packages/api/src/lib.rs` discovers `packages/api/src/AGENTS.md` before `packages/api/AGENTS.md` before any higher ancestor.
- [ ] Discovery stops at the active cwd/root boundary and never reads an `AGENTS.md` above that boundary.
- [ ] The active cwd/root `AGENTS.md` is not injected again because it is already present in the system prompt.
- [ ] If multiple touched paths discover the same file, that file is injected once per session.
- [ ] If a later tool action touches a new subtree, only previously unseen ancestor `AGENTS.md` files are injected.
- [ ] Injected instruction content is provider-visible before the next provider continuation after the triggering tool action.
- [ ] Injected instruction records appear in transcript/session history and Mission Control activity tree with the discovered path and bounded content/status metadata.
- [ ] Session replay reconstructs provider-visible injected instructions without duplicating them or exposing local-only activity metadata.
- [ ] Subagent sessions perform their own bounded discovery inside their cwd/root and do not leak discovered child instructions into parent provider context.
- [ ] Invalid, unreadable, non-UTF-8, or oversized discovered files produce sanitized local diagnostics without dumping file contents or secrets.
- [ ] Automated verification covers settings parsing/schema, discovery order, boundary behavior, dedupe, persistence/replay, display events, and disabled-default regression.

## Technical Surface

- **Settings (`src/config/*`, `config/example.settings.json`, generated settings schema):** add non-secret boolean `instructions.subdir_discovery` defaulting to false.
- **Instruction discovery (`src/instructions/*`, prompt assembly helpers):** add path-triggered ancestor discovery that reuses existing `AGENTS.md` parsing/formatting rules where possible.
- **Tool lifecycle (`src/agent/tool_lifecycle.rs`, tool result metadata):** collect touched local paths from path-aware tool calls/results and trigger discovery after tool completion, before provider continuation while preserving the existing blocking runtime model.
- **Provider conversation/session (`src/agent/*`, `src/sessions/*`):** append injected instructions as provider-visible conversation content and persist replay-safe records using existing redaction/persistence contracts.
- **Mission Control display (`src/tui/*`, activity model):** show injected instruction events in transcript/activity tree without making local-only diagnostics provider-visible.
- **Subagents (`src/subagents/*`):** keep discovered-file dedupe state and injected instruction records session-local.
- **Docs:** update README and feature docs for `instructions.subdir_discovery`, ordering, root-boundary behavior, visibility, and secret-handling warning when implemented.
- **Related ADRs:** existing prompt-template and subagent-boundary ADRs should cover this if implementation stays inside prompt/session/tool-lifecycle boundaries. Create an ADR only if implementation changes root trust boundaries, provider replay architecture, or persistence format semantics materially.

## UX Notes

Example settings shape:

```json
{
  "instructions": {
    "subdir_discovery": true
  }
}
```

Expected injection order for a tool touch under `packages/api/src/lib.rs`:

```text
packages/api/src/AGENTS.md
packages/api/AGENTS.md
```

The active cwd/root `AGENTS.md` remains part of startup system prompt and is not repeated as a runtime injection.

Injected records should be explicit and boring, for example:

- `Loaded subdirectory instructions: packages/api/AGENTS.md`
- `Skipped subdirectory instructions already loaded this session: packages/api/AGENTS.md`

## Open Questions

- Exact touched-path extraction per built-in tool should be finalized during implementation; v1 should start with tools that already expose local affected paths rather than parsing arbitrary shell output.
- Size limits should reuse existing instruction/file-read limits when available; if no shared limit exists, implementation should add one bounded local limit with sanitized diagnostics.

## Revision History

- 2026-06-27: Draft created for opt-in cascading subdirectory `AGENTS.md` discovery gated by `instructions.subdir_discovery`.
- 2026-06-27: Marked Active for implementation start.
