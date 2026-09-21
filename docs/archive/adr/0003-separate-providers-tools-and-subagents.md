# ADR-0003: Separate Providers, Tools, and Subagents

- **Status:** Superseded by ADR-0005
- **Date:** 2026-05-13
- **Decision Maker:** Magi Metal
- **Related:** Initial MVP direction: provider/tool/subagent architecture; omit extensions/plugin system
- **Supersedes:** None

## Context

`magi-code` is expected to behave like an agentic coding assistant. Even in an MVP, the runtime needs to distinguish model providers, executable tools, and subagent-style task units. The caller specifically identified provider/tool/subagent architecture as a foundational decision and also constrained the MVP to omit an extensions/plugin system.

No implementation exists yet, so this ADR defines architectural boundaries rather than concrete module names.

## Decision Drivers

- Keep model-provider concerns separate from local tool execution.
- Keep subagent orchestration explicit rather than hidden inside provider clients or tool calls.
- Support a small, testable MVP without a plugin/extension marketplace or dynamic third-party loading.
- Preserve clear policy boundaries for filesystem/process/network tool access.
- Allow future additions without making all subsystems depend on each other directly.

## Options Considered

### Option A: Separate providers, tools, and subagents as first-class runtime boundaries

- Pros: Clear responsibilities, easier testing, safer permission boundaries, better traceability of agent behavior.
- Cons: More interfaces and orchestration code than a monolithic loop.

### Option B: Monolithic agent loop with embedded provider and tool logic

- Pros: Fastest initial prototype.
- Cons: Harder to test, audit, and evolve; provider behavior can leak into tool and subagent behavior.

### Option C: General plugin system for providers, tools, and subagents

- Pros: Maximum extensibility.
- Cons: Out of scope for the MVP; adds loading, compatibility, security, and versioning complexity before core behavior is proven.

## Decision

Chosen: **Separate providers, tools, and subagents as first-class runtime boundaries, without an MVP plugin system**.

Rationale: The MVP needs explicit architecture for core agent behavior, but not third-party extension mechanics. Static, built-in registries or configuration-driven selection are enough until actual extension requirements exist.

## Consequences

- **Positive:** Cleaner contracts for provider calls, tool execution, and delegated task behavior.
- **Negative:** More up-front structure than the smallest possible prototype.
- **Follow-on constraints:** Provider code must not directly perform local tool effects; tools must not own model-provider policy; subagents should be orchestrated by runtime code rather than discovered through a plugin loader.

## Implementation Impact

- **Providers:** Define a provider boundary for model requests, streaming responses, and provider-specific configuration.
- **Tools:** Define a tool boundary for local capabilities such as file reads/writes, shell execution, search, and future browser/runtime inspection if needed.
- **Subagents:** Define subagent/task-unit metadata and execution contracts separately from providers and tools.
- **Registries:** Use built-in or configuration-backed registries for MVP; do not implement dynamic plugin loading.
- **Migration/ops:** No migration exists; repository is empty.

## Verification

- **Automated:** Once implementation exists, add tests proving provider calls can be mocked independently from tool execution and subagent orchestration.
- **Manual:** Exercise a representative flow where a subagent uses provider output to request tool actions through the runtime boundary, not by direct coupling.

## Notes

This ADR does not define a public extension API. If plugin support becomes necessary, create a later ADR and include security, compatibility, and versioning constraints.

## Status History

- 2026-05-13: Accepted
- 2026-05-13: Superseded by ADR-0005 after user correction clarified that subagents have full main-agent functional parity and safety is enforced through scoped, transcripted, coordinated execution rather than read-only limits.
