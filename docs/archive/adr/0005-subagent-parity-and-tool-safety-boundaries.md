# ADR-0005: Subagent Parity and Tool Safety Boundaries

- **Status:** Accepted
- **Date:** 2026-05-13
- **Decision Maker:** Magi Metal
- **Related:** PRD-0001 magi-code CLI Coding Agent MVP; user correction that subagents are not read-only and `docs/rfc` is allowed
- **Supersedes:** ADR-0003

## Context

ADR-0003 separated providers, tools, and subagents as first-class runtime boundaries and excluded an MVP plugin system. The user later clarified a material architectural point: parallel subagents are not read-only or reduced-capability workers. They must have the same functional surface as the main agent unless a specific delegated task narrows that surface.

This changes the safety model. The boundary is not "subagents cannot mutate state." The boundary is that subagent execution must be scoped, transcripted, coordinated, and explicitly contextualized while retaining first-class agent capabilities.

The repository documentation surface also includes `docs/rfc`. RFC documents may be read or authored as repository documentation when requested, but they are not a plugin, extension, or runtime-loading mechanism.

## Decision Drivers

- Preserve main-agent/subagent behavioral parity for realistic coding-agent delegation.
- Avoid a misleading read-only subagent model that would block implementation, verification, or documentation tasks delegated to subagents.
- Keep provider, tool, skill, AGENTS.md, configuration, and context mechanics consistent across main and child sessions.
- Maintain safety and auditability through execution boundaries rather than capability removal.
- Keep the MVP free of a third-party plugin or extension system.
- Allow `docs/rfc` as a normal documentation area without treating it as executable extension surface.

## Options Considered

### Option A: Read-only subagents

- Pros: Simple safety story; lower risk of concurrent writes.
- Cons: Incorrect per user correction; prevents delegated implementation, verification, and documentation work; creates a separate capability model that diverges from the main agent.

### Option B: Full-parity subagents with scoped, transcripted, coordinated execution

- Pros: Matches intended behavior; lets subagents use all configured tools, discoverable skills, AGENTS.md instructions, providers, config, and context mechanisms; safety is enforced through cwd scoping, transcripts, mutation coordination, and explicit task context.
- Cons: Requires stronger orchestration and conflict handling than a read-only model.

### Option C: Plugin-style subagent/tool/RFC system

- Pros: Highly extensible if third-party loading becomes a future requirement.
- Cons: Out of MVP scope; adds loading, security, versioning, and compatibility concerns; incorrectly conflates `docs/rfc` documentation with runtime extensions.

## Decision

Chosen: **Full-parity subagents with scoped, transcripted, coordinated execution**.

Rationale: Parallel subagents run as first-class agent sessions. By default, each subagent has the same functional capabilities as the main agent: all configured tools, all discoverable skills, the same AGENTS.md discovery rules, and the same provider/config/context mechanisms. A delegated task may explicitly narrow the available context or operating instructions, but the architecture must not assume subagents are read-only or reduced-capability by default.

Safety boundaries are enforced by runtime controls, not by stripping subagent tools:

- Active working-directory scoping for file and command operations.
- Transcripted tool execution for auditability.
- Per-file mutation queue or equivalent coordination so concurrent writes do not silently overwrite each other.
- Explicit task context passed into each subagent session.
- Isolated message history and session identity per subagent.
- Parent-session result aggregation with clear subagent outputs, failures, and changed-file summaries.

`docs/rfc` is allowed as repository documentation surface. It may contain human-authored proposals or records, but it is not a plugin system and must not be treated as dynamic runtime code or extension metadata.

## Consequences

- **Positive:** Subagents can perform real delegated coding-agent work, including inspection, editing, command execution, skills, documentation, and verification when task policy permits.
- **Positive:** The architecture stays consistent: one agent capability model, multiple isolated sessions.
- **Positive:** Auditability improves through transcripts and explicit result aggregation rather than hidden read/write restrictions.
- **Negative:** Runtime orchestration must handle write contention, session isolation, task scoping, and result merging deliberately.
- **Negative:** Safety depends on correct tool runtime enforcement and mutation coordination, not a blanket read-only limitation.
- **Follow-on constraints:** Implementations must not special-case subagents as read-only workers. Any capability reduction must be explicit in the delegated task or policy context. `docs/rfc` handling must remain documentation-only unless a later ADR introduces a plugin or extension system.

## Implementation Impact

- **Providers:** Subagent sessions use the same provider selection and provider configuration mechanisms as the main agent unless task context explicitly overrides them.
- **Tools:** Subagents may access the same configured tool set as the main agent. Tool execution must remain cwd-scoped, transcripted, and policy-aware.
- **Skills:** Subagents use the same skill discovery and loading rules as the main agent unless explicitly narrowed by task context.
- **Instructions:** Subagents use the same AGENTS.md discovery mechanisms as the main agent, plus explicit delegated task context.
- **Subagents:** Each subagent has isolated message history, session identity, and result collection while preserving functional parity.
- **Concurrency:** File mutations require a per-file mutation queue or equivalent conflict-prevention mechanism before writes are applied.
- **Documentation:** `docs/rfc` is permitted as a documentation area. It does not imply plugin loading, command registration, skill discovery, or extension-package behavior.
- **Migration/ops:** ADR-0003 is superseded because the subagent capability and safety model changed materially.

## Verification

- **Automated:** Once implementation exists, add tests proving a subagent can access the same configured tools, skills, AGENTS.md discovery, provider/config/context mechanisms as the main agent unless explicitly overridden; add tests for isolated message history/session identity/result aggregation; add tests for per-file write coordination.
- **Manual:** Run a representative parallel delegation where one subagent inspects files and another performs an allowed write, then confirm transcripts, cwd scoping, conflict handling, and parent result aggregation are visible and deterministic.

## Notes

This ADR preserves ADR-0003's separation of providers, tools, and subagents, but replaces the implied safety model with an explicit parity-plus-boundaries model. If plugin support or runtime extension loading becomes necessary later, create a separate ADR covering security, compatibility, versioning, and loading semantics.

## Status History

- 2026-05-13: Accepted
