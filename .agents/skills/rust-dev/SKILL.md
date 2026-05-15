---
name: rust-dev
description: Use whenever developing, modifying, debugging, reviewing, or verifying Rust code. Provides Rust-first engineering practices for high-performance, reliable, maintainable applications across design, implementation, testing, async/concurrency, unsafe, Cargo, and release readiness.
---

```xml
<Rust-Development-Skill>
  <Overview>
    Apply Rust-first development discipline for production-quality code.
    Optimize in this order unless the user says otherwise: correctness, safety, clarity, maintainability, measured performance.
  </Overview>

  <Evidence-Sources>
    - Rust Book: language fundamentals, ownership, error handling, testing, smart pointers, concurrency: https://doc.rust-lang.org/book/
    - Rust Standard Library documentation: core APIs and platform behavior: https://doc.rust-lang.org/std/
    - Cargo Book: packages, workspaces, features, profiles, tests, build scripts: https://doc.rust-lang.org/cargo/
    - Rust API Guidelines: public API design, naming, errors, traits, future-proofing: https://rust-lang.github.io/api-guidelines/
    - Rust Reference: normative language behavior when precision is required: https://doc.rust-lang.org/reference/
    - Clippy documentation: lint-driven correctness, complexity, performance, and style checks: https://doc.rust-lang.org/clippy/
    - Rust Performance Book: practical optimization and profiling guidance: https://nnethercote.github.io/perf-book/
    - Rustonomicon: unsafe Rust rules and invariants: https://doc.rust-lang.org/nomicon/
    - Error Handling Project Group guidance: error design concepts and tradeoffs: https://rust-lang.github.io/project-error-handling/
  </Evidence-Sources>

  <Trigger-Conditions>
    - Use for any Rust implementation, bug fix, refactor, test work, API design, performance work, or verification task.
    - Use when editing `*.rs`, `Cargo.toml`, `Cargo.lock`, Rust build scripts, Rust CI commands, or Rust-facing FFI.
    - Use before introducing dependencies, unsafe code, public APIs, async runtimes, threading, or feature flags.
    - Pair with rust-code-quality when the main task is an audit with prioritized quality findings.
  </Trigger-Conditions>

  <Core-Rules>
    - Read existing code and nearby patterns before adding abstractions, dependencies, traits, or helpers.
    - Prefer explicit, boring Rust over clever type gymnastics unless the abstraction pays rent at call sites.
    - Make invalid states unrepresentable when practical; otherwise centralize validation and document invariants.
    - Treat compiler errors, clippy warnings, test failures, and Miri/loom findings as evidence, not obstacles to suppress.
    - Do not use `unsafe` unless necessary; when necessary, keep it small, wrapped, documented, and tested.
    - Do not optimize without a plausible hot path and preferably measurement. Clarity survives first contact with maintenance. Cleverness usually does not.
  </Core-Rules>

  <Implementation-Checklist>
    <Design-And-API>
      - Define ownership at boundaries: borrowed inputs when possible, owned values when storage or transfer is required.
      - Use domain types/newtypes/enums to encode invariants and avoid stringly typed or boolean-heavy APIs.
      - Follow Rust API Guidelines for naming, trait implementations, builders, feature flags, error types, and documentation.
      - Keep public API changes intentional and backward-compatible unless breaking change is explicitly requested.
      - Choose trait bounds for caller ergonomics and implementation clarity; avoid over-generalizing internal functions.
    </Design-And-API>

    <Error-Handling>
      - Return `Result` for recoverable failures and reserve panic for bugs, impossible states, or explicit crash-fast boundaries.
      - Preserve error sources and context. Avoid converting errors to plain strings until presentation boundaries.
      - Use `Option` only when absence is the whole story; use typed errors when the caller must react differently.
      - In CLIs, separate diagnostic detail from user-facing output when project conventions support it.
    </Error-Handling>

    <Ownership-Lifetimes-And-Data>
      - Prefer borrowing over cloning; clone deliberately when it simplifies ownership or avoids unsafe/shared mutable complexity.
      - Avoid self-referential structures unless pinned/unsafe invariants are truly required and documented.
      - Use `Cow`, `Arc`, `Rc`, `RefCell`, `Mutex`, or `RwLock` only when their ownership/concurrency tradeoff is justified.
      - Be explicit about UTF-8, path, platform, endian, and time assumptions.
    </Ownership-Lifetimes-And-Data>

    <Async-Concurrency>
      - Do not block async executors with CPU-heavy work, synchronous I/O, or long-held locks.
      - Do not hold mutex guards across `.await` unless the mutex/runtime and critical section are deliberately designed for it.
      - Bound channels, queues, retries, and spawned tasks where feasible; define cancellation and shutdown behavior.
      - Keep runtime-specific choices local and documented; avoid mixing runtimes casually.
      - For threaded code, define lock ordering and shared-state ownership. Prefer message passing when it makes failure modes simpler.
    </Async-Concurrency>

    <Unsafe-And-FFI>
      - Before writing unsafe, attempt a safe design or proven crate.
      - Every unsafe block requires a nearby `SAFETY:` explanation covering aliasing, lifetimes, initialization, alignment, thread-safety, and panic assumptions as applicable.
      - Put unsafe behind a safe API that enforces preconditions.
      - For FFI, document ownership transfer, allocation/deallocation side, nullability, encoding, panic boundaries, and thread affinity.
    </Unsafe-And-FFI>

    <Performance>
      - Start with appropriate algorithms and data structures before micro-optimizing.
      - Watch for repeated allocation, unnecessary `String`/`Vec` creation, needless clones, quadratic scans, excessive formatting/logging, and lock contention.
      - Use iterators or loops based on readability and generated behavior; either can be correct.
      - Use release-mode benchmarks/profiling for non-trivial performance claims.
      - Consider cargo profiles, LTO, codegen units, and panic strategy only with project-level tradeoff awareness.
    </Performance>

    <Cargo-Dependencies-And-Features>
      - Check existing dependencies before adding new ones.
      - Prefer small, maintained crates with compatible licenses, clear MSRV posture, and limited default features.
      - Keep feature flags additive where possible. Avoid feature combinations that silently change semantics.
      - Keep `Cargo.lock` behavior consistent with application vs library conventions.
    </Cargo-Dependencies-And-Features>

    <Testing>
      - Add regression tests for bug fixes before or with the fix; first confirm failure when feasible.
      - Cover success, error, boundary, and platform-sensitive cases.
      - Use unit tests for local logic, integration tests for crate behavior, doc tests for public examples, and property tests/fuzzing where input space warrants it.
      - For concurrency primitives, consider deterministic models such as loom when practical; for unsafe, consider Miri.
    </Testing>

    <Verification>
      - Prefer targeted commands first, then broader checks: `cargo test -p <crate> <test>`, `cargo test`, `cargo clippy --all-targets --all-features`, `cargo fmt --check`.
      - For workspaces, verify relevant feature combinations when features affect behavior.
      - If verification cannot run, state exactly why and what remains unverified.
    </Verification>
  </Implementation-Checklist>

  <Workflow>
    <Step-1-Understand-Context>
      - Inspect `Cargo.toml`, workspace/crate structure, relevant modules, tests, and existing conventions.
      - Identify whether the crate is an application, library, CLI, service, proc macro, embedded target, or FFI boundary.
      - Confirm constraints: MSRV, no_std, async runtime, performance target, platform support, public API stability, and dependency policy when relevant.
    </Step-1-Understand-Context>

    <Step-2-Design-Minimal-Change>
      - Choose the smallest design that satisfies the objective and fits local patterns.
      - Plan error types, ownership, trait boundaries, feature flags, and tests before editing.
      - Avoid broad refactors unless they are necessary for correctness or explicitly requested.
    </Step-2-Design-Minimal-Change>

    <Step-3-Implement>
      - Edit narrowly and keep names idiomatic.
      - Prefer standard library facilities and existing project helpers before adding crates.
      - Add documentation for public APIs, unsafe invariants, and non-obvious concurrency/performance tradeoffs.
    </Step-3-Implement>

    <Step-4-Verify>
      - Re-read modified files.
      - Run targeted tests/checks, then broader Rust verification appropriate to scope.
      - Address failures rather than suppressing them. If blocked, report exact command output and next action.
    </Step-4-Verify>

    <Step-5-Report>
      - Summarize changed behavior, files changed, tests/checks run, results, and remaining risk.
      - Call out any added dependencies, feature flags, unsafe code, public API changes, or performance assumptions.
    </Step-5-Report>
  </Workflow>

  <Output-Contract>
    - Objective and Rust scope confirmed.
    - Design choices stated briefly when non-obvious.
    - Files changed and behavior changed listed.
    - Verification commands and actual results included.
    - Remaining unverified areas, risks, or follow-up work explicitly named.
  </Output-Contract>

  <Completion-Criteria>
    - Code is idiomatic, maintainable, and consistent with local Rust conventions.
    - Correctness, error handling, ownership, async/concurrency, unsafe, performance, dependencies, and tests were considered as applicable.
    - Relevant Rust verification was run or explicitly reported as blocked/unverified.
    - No compiler/clippy/test failures are hidden or hand-waved.
  </Completion-Criteria>
</Rust-Development-Skill>
```
