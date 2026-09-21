# ADR-0001: Use Rust for the MVP Runtime

- **Status:** Accepted
- **Date:** 2026-05-13
- **Decision Maker:** Magi Metal
- **Related:** Initial MVP direction: create an exact clone using Zig or Rust, whichever makes most sense
- **Supersedes:** None

## Context

`magi-code` is an empty target repository for an MVP of an agentic coding assistant clone. The first implementation decision is the runtime language because it affects dependency selection, async execution, terminal interaction, process management, distribution, and contributor ergonomics.

The caller explicitly narrowed the decision to Zig or Rust and asked for early ADRs. No product requirements document or implementation exists yet.

## Decision Drivers

- Build a native CLI/runtime suitable for tool execution, subprocess management, file I/O, and streaming model responses.
- Prefer mature async, HTTP, JSON, terminal, and testing ecosystems for MVP speed.
- Keep distribution feasible as a single native binary target where practical.
- Avoid experimental architecture choices that would slow the MVP.
- Preserve room for low-level performance work later without starting from a scripting runtime.

## Options Considered

### Option A: Rust

- Pros: Mature ecosystem for async networking, CLI applications, structured error handling, serialization, testing, and cross-platform native binaries.
- Cons: Compile times and ownership/lifetime complexity can slow early iteration.

### Option B: Zig

- Pros: Small language surface, strong systems-programming fit, explicit control over memory and build behavior.
- Cons: Smaller ecosystem for AI-provider clients, async orchestration, terminal UX, and common application plumbing.

### Option C: Delay the language decision

- Pros: Allows more research before committing.
- Cons: Blocks repository structure, dependency decisions, and implementation planning.

## Decision

Chosen: **Rust**.

Rationale: For the MVP, ecosystem maturity and application-level library availability matter more than lower-level control. Rust is the safer default for a native CLI that needs HTTP streaming, process orchestration, terminal UX, config parsing, and reliable testing. Zig remains a possible future choice for isolated low-level components only if a concrete need appears.

## Consequences

- **Positive:** Faster MVP path for networking, CLI, serialization, testing, and cross-platform binary delivery.
- **Negative:** The project accepts Rust compile-time and learning-curve costs.
- **Follow-on constraints:** Core runtime crates, package layout, and test strategy should be Rust-first unless a later ADR supersedes this decision.

## Implementation Impact

- **Runtime:** Implement the MVP as a Rust CLI/runtime.
- **Configuration:** Use Rust-compatible serialization and filesystem conventions.
- **Provider clients:** Select Rust HTTP/streaming primitives during implementation.
- **Testing:** Use Rust test tooling for unit and integration coverage.
- **Migration/ops:** No migration exists; repository is empty.

## Verification

- **Automated:** Once implementation exists, run the Rust test suite and compile checks selected by the project.
- **Manual:** Confirm the generated CLI can run locally and execute representative provider, tool, and context flows.

## Notes

This ADR does not select specific Rust crates. Crate choices should be made during implementation or captured in later ADRs if they materially shape architecture.

## Status History

- 2026-05-13: Accepted
