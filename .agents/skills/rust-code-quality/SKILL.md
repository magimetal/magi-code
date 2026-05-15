---
name: rust-code-quality
description: Use when you need a Rust-specific code-quality audit for correctness, safety, performance, maintainability, async/concurrency risks, API design, and idiomatic cleanup. On-demand. Complements rust-dev; use this for focused audit/report/repair workflows, not general Rust development guidance.
---

```xml
<Rust-Code-Quality-Skill>
  <Overview>
    Run a structured Rust code-quality audit with evidence-backed findings and optional approved repairs.
    Optimize for correctness first, then maintainability, performance, and idiomatic Rust.
  </Overview>

  <Evidence-Sources>
    - Rust Book: ownership, borrowing, error handling, generics, traits, concurrency: https://doc.rust-lang.org/book/
    - Rust API Guidelines: naming, flexibility, errors, safety, dependability: https://rust-lang.github.io/api-guidelines/
    - Rust Performance Book: allocation, collections, iterators, bounds checks, compile times: https://nnethercote.github.io/perf-book/
    - Clippy lint documentation: correctness, suspicious, complexity, perf, style lints: https://doc.rust-lang.org/clippy/
    - Rustonomicon: unsafe Rust obligations and invariants: https://doc.rust-lang.org/nomicon/
    - Cargo Book: features, workspaces, profiles, publishing, dependency metadata: https://doc.rust-lang.org/cargo/
  </Evidence-Sources>

  <Trigger-Conditions>
    - Use when the user asks for a Rust code-quality audit, refactor review, quality cleanup, or prioritized findings.
    - Use when Rust changes need risk assessment before or after implementation.
    - Use when reviewing suspected Rust bugs involving ownership, lifetimes, errors, async, concurrency, performance, or unsafe code.
    - Do not use for non-Rust code except Rust-facing FFI/build integration.
    - Do not use as the primary skill for normal Rust implementation; use rust-dev for that.
  </Trigger-Conditions>

  <Arguments>
    The user may include arguments as `--arg`, `--arg=value`, or `ARGS=--arg --arg=value`.

    <Required-Arguments>
      - None.
    </Required-Arguments>

    <Optional-Arguments>
      - `scopePath=[path]`: file/crate/workspace scope (DEFAULT=current working directory)
      - `focusAreas=[correctness,api,error-handling,async,concurrency,unsafe,performance,testing,dependencies]` (DEFAULT=all)
      - `mode=[audit-only|audit-and-plan|audit-plan-and-repair]` (DEFAULT=audit-and-plan)
      - `strictness=[normal|pedantic]` (DEFAULT=normal; pedantic may include clippy::pedantic-style observations)
    </Optional-Arguments>
  </Arguments>

  <Required-Inputs>
    - Rust scope to inspect, or permission to use the current working directory.
    - Quality objective: correctness, reliability, maintainability, performance, API ergonomics, or explicit priority order.
  </Required-Inputs>

  <Missing-Context-Gate>
    If the scope or objective is ambiguous, ask exactly one targeted question and stop.
  </Missing-Context-Gate>

  <Guardrails>
    - Every finding MUST cite concrete repository evidence: file path plus observed code behavior or snippet summary.
    - Separate Observed facts from Inferred risks.
    - Do not recommend unsafe code unless there is a measured or unavoidable need and invariants can be documented.
    - Do not replace clear code with clever code for micro-optimizations without profiling evidence.
    - Do not hide compiler or clippy findings with broad `allow` attributes; justify any narrow allow.
    - Do not implement repairs unless the user explicitly confirms execution.
    - If repairs are approved, keep edits minimal, re-read changed files, and run relevant Rust verification commands.
  </Guardrails>

  <Audit-Checklist>
    <Correctness-And-Invariants>
      - Check `unwrap`, `expect`, `panic!`, indexing, unchecked arithmetic, and lossy conversions at fallible boundaries.
      - Verify domain invariants are encoded with types where practical, not repeated comments or scattered booleans.
      - Look for lifetime/ownership workarounds such as unnecessary clones, leaked statics, interior mutability, or broad locking.
      - Check integer overflow behavior, path/UTF-8 assumptions, time handling, and platform assumptions.
    </Correctness-And-Invariants>

    <Error-Handling>
      - Prefer typed or contextual errors at API boundaries; preserve source errors.
      - Avoid swallowing errors, converting to strings too early, or returning ambiguous `Option` where failure reasons matter.
      - Ensure CLI/library boundaries produce user-useful messages without losing debug context.
    </Error-Handling>

    <API-And-Maintainability>
      - Compare public APIs against Rust API Guidelines: naming, ownership flexibility, trait usage, feature flags, and documentation.
      - Identify oversized functions/modules, duplicated logic, unclear trait bounds, and unstable abstractions.
      - Prefer simple generic bounds at the API edge (`AsRef`, `Into`, iterators) only when they improve callers without obscuring internals.
    </API-And-Maintainability>

    <Async-Concurrency-And-Sync>
      - Check for blocking work inside async tasks, held locks across `.await`, unbounded channels/tasks, missed cancellation, and task leaks.
      - Check shared state for lock ordering risks, poisoning assumptions, unnecessary `Arc<Mutex<_>>`, and data-race-adjacent logic bugs.
      - Verify `Send`/`Sync` assumptions and runtime-specific APIs are intentional.
    </Async-Concurrency-And-Sync>

    <Unsafe-And-FFI>
      - Require a safety comment for every unsafe block explaining caller obligations and maintained invariants.
      - Audit aliasing, lifetimes, initialization, alignment, panic boundaries, FFI ownership, and thread-safety assumptions.
      - Prefer safe wrappers with narrow unsafe interiors and tests around boundary behavior.
    </Unsafe-And-FFI>

    <Performance>
      - Identify avoidable allocations, clones, string conversions, quadratic loops, excessive synchronization, and inefficient collections.
      - Prefer measurement-backed recommendations for non-obvious optimizations.
      - Check hot paths for allocation patterns, bounds-check-heavy loops, logging overhead, and unnecessary dynamic dispatch.
    </Performance>

    <Testing-And-Verification>
      - Check unit/integration/property tests for success, failure, edge, and regression cases.
      - Recommend `cargo test`, targeted tests, `cargo clippy`, `cargo fmt --check`, and feature-matrix checks when relevant.
      - For unsafe/concurrency-heavy code, consider Miri, loom, sanitizers, or property tests when feasible.
    </Testing-And-Verification>

    <Dependencies-And-Cargo>
      - Review feature flags, default features, duplicate dependencies, MSRV claims, build scripts, and proc macro costs.
      - Flag unmaintained or overbroad dependencies only with evidence from Cargo metadata, lockfile, or project policy.
    </Dependencies-And-Cargo>
  </Audit-Checklist>

  <Workflow>
    <Step-1-Scope-And-Discovery>
      - Confirm scope, objective, mode, and focus areas.
      - Inspect `Cargo.toml`, workspace layout, touched Rust files, tests, and CI hints.
      - Search for similar patterns before proposing new helpers or abstractions.
    </Step-1-Scope-And-Discovery>

    <Step-2-Audit>
      - Apply the checklist to the highest-risk modules first: public APIs, unsafe/FFI, async/concurrency, parsing, I/O, security-sensitive paths, and hot paths.
      - Record evidence, impact, severity (`low|medium|high`), effort (`s|m|l`), and repair risk (`low|medium|high`).
    </Step-2-Audit>

    <Step-3-Report-Or-Plan>
      - Group findings by crate/module and category.
      - Prioritize correctness and safety findings before style or micro-performance.
      - If planning is requested, provide ordered repair tasks with acceptance criteria and exact verification commands.
    </Step-3-Report-Or-Plan>

    <Step-4-Repair-Only-With-Approval>
      - Ask for explicit approval before edits.
      - Add or update tests for bug fixes before implementing the fix when practical.
      - Run relevant verification, re-read modified files, and report exact command results.
    </Step-4-Repair-Only-With-Approval>
  </Workflow>

  <Output-Contract>
    1) Scope summary: target path(s), focus areas, mode, Rust toolchain/workspace facts observed.
    2) Findings: grouped by category; each includes evidence, impact, severity, effort, repair risk, and Observed/Inferred label.
    3) Recommended order: quick wins, correctness/safety fixes, maintainability refactors, measurement-needed performance work.
    4) Plan if requested: tasks with acceptance criteria and verification commands.
    5) Repairs if executed: files changed, tests added/updated, commands run, results, and unverified areas.
  </Output-Contract>

  <Completion-Criteria>
    - Findings are Rust-specific, evidence-backed, prioritized, and actionable.
    - Unsafe, async, error-handling, API, performance, and test risks are considered or explicitly marked out of scope.
    - Any repairs are approved, minimal, re-read, and verified with relevant Rust commands.
  </Completion-Criteria>
</Rust-Code-Quality-Skill>
```
