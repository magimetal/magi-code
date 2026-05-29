---
name: rust-dev
description: Use whenever developing, modifying, debugging, reviewing, or verifying Rust code, especially production applications and CLI tools. Provides Rust-first engineering practices for high-performance, reliable, maintainable Rust 2024 applications across design, implementation, CLI UX, testing, async/concurrency, unsafe, Cargo, packaging, and release readiness.
---

<Rust-Development-Skill>
  <Overview>
    Apply Rust-first development discipline for production-quality code.
    Optimize in this order unless the user says otherwise: correctness, safety, clarity, maintainability, measured performance.
    For CLI applications, treat the command-line interface, stdout/stderr behavior, exit codes, configuration precedence, and machine-readable output as user-facing contracts.
  </Overview>

  <Evidence-Sources>
    - Rust Book: language fundamentals, ownership, error handling, testing, smart pointers, concurrency: https://doc.rust-lang.org/book/
    - Rust Standard Library documentation: core APIs and platform behavior: https://doc.rust-lang.org/std/
    - Cargo Book: packages, workspaces, features, profiles, tests, build scripts: https://doc.rust-lang.org/cargo/
    - Rust Edition Guide 2024: migration, resolver 3, unsafe changes, and edition-specific behavior: https://doc.rust-lang.org/edition-guide/rust-2024/
    - Rust API Guidelines: public API design, naming, errors, traits, future-proofing: https://rust-lang.github.io/api-guidelines/
    - Rust Reference: normative language behavior when precision is required: https://doc.rust-lang.org/reference/
    - Clippy documentation: lint-driven correctness, complexity, performance, and style checks: https://doc.rust-lang.org/clippy/
    - Rust Performance Book: practical optimization and profiling guidance: https://nnethercote.github.io/perf-book/
    - Rustonomicon: unsafe Rust rules and invariants: https://doc.rust-lang.org/nomicon/
    - Error Handling Project Group guidance: error design concepts and tradeoffs: https://rust-lang.github.io/project-error-handling/
    - Command Line Applications in Rust: CLI structure, UX, output, signals, packaging, and release guidance: https://rust-cli.github.io/book/
    - clap documentation: argument parsing, derive/builder APIs, typed values, help/errors, and CLI definition checks: https://docs.rs/clap/
    - clap_complete documentation: shell completion generation from clap commands: https://docs.rs/clap_complete/
    - clap_mangen documentation: man-page generation from clap commands: https://docs.rs/clap_mangen/
    - tracing and tracing-subscriber documentation: structured diagnostics and runtime filtering: https://docs.rs/tracing-subscriber/
    - assert_cmd documentation: integration testing real CLI binaries: https://docs.rs/assert_cmd/
    - trycmd documentation: snapshot-style CLI command testing: https://docs.rs/trycmd/
    - insta documentation: snapshot testing for stable output, diagnostics, and generated text: https://docs.rs/insta/
    - directories documentation: platform-appropriate config, cache, data, and state directories: https://docs.rs/directories/
    - RustSec tooling: cargo-audit, cargo-deny, and cargo-auditable for dependency and binary audit posture: https://rustsec.org/
  </Evidence-Sources>

  <Trigger-Conditions>
    - Use for any Rust implementation, bug fix, refactor, test work, API design, performance work, or verification task.
    - Use when editing `*.rs`, `Cargo.toml`, `Cargo.lock`, Rust build scripts, Rust CI commands, or Rust-facing FFI.
    - Use for CLI-specific Rust work involving argument parsing, help text, subcommands, shell completions, man pages, stdout/stderr behavior, exit codes, TTY/color detection, config files, environment variables, logging, diagnostics, packaging, or binary releases.
    - Use when editing code that depends on clap, tracing, tracing-subscriber, miette, anyhow, eyre, assert_cmd, trycmd, insta, directories, terminal styling/output crates, or Rust CLI packaging/audit tooling.
    - Use before introducing dependencies, unsafe code, public APIs, async runtimes, threading, feature flags, CLI contracts, configuration behavior, or output format changes.
    - Pair with rust-code-quality when the main task is an audit with prioritized quality findings.
  </Trigger-Conditions>

  <Core-Rules>
    - Read existing code and nearby patterns before adding abstractions, dependencies, traits, helpers, or CLI conventions.
    - Prefer explicit, boring Rust over clever type gymnastics unless the abstraction pays rent at call sites.
    - Make invalid states unrepresentable when practical; otherwise centralize validation and document invariants.
    - Treat compiler errors, clippy warnings, test failures, and Miri/loom findings as evidence, not obstacles to suppress.
    - Do not use `unsafe` unless necessary; when necessary, keep it small, wrapped, documented, and tested.
    - Do not optimize without a plausible hot path and preferably measurement. Clarity survives first contact with maintenance. Cleverness usually does not.
    - For CLI apps, treat exit codes, stdout/stderr, config/env precedence, and output formats as public contracts when scripts or users may depend on them.
    - Do not silently break machine-readable output, documented flags, config keys, environment variables, or exit-code semantics.
  </Core-Rules>

  <Implementation-Checklist>
    <Rust-2024-Edition>
      - Prefer `edition = "2024"` for new Rust applications and CLI tools unless MSRV, dependency, or ecosystem constraints require an older edition.
      - For migrations, run `cargo fix --edition`, then manually review semantic changes rather than trusting the rewrite blindly.
      - In virtual workspaces, explicitly set `resolver = "3"` when adopting Rust 2024 resolver behavior.
      - Review Rust 2024 unsafe changes: `unsafe extern` blocks, unsafe attributes such as `no_mangle`/`export_name`/`link_section`, `unsafe_op_in_unsafe_fn`, and `static_mut_refs`.
      - Review newly unsafe standard-library calls in Rust 2024, especially process environment mutation such as `std::env::set_var` and `std::env::remove_var`.
      - Avoid mutating process environment after threads may have started; prefer explicit configuration values passed through application state.
      - Keep `rust-version` intentional and verify MSRV in CI when the project publishes binaries or libraries.
      - Do not mix edition migration with unrelated refactors unless explicitly requested.
    </Rust-2024-Edition>

    <Design-And-API>
      - Define ownership at boundaries: borrowed inputs when possible, owned values when storage or transfer is required.
      - Use domain types/newtypes/enums to encode invariants and avoid stringly typed or boolean-heavy APIs.
      - Follow Rust API Guidelines for naming, trait implementations, builders, feature flags, error types, and documentation.
      - Keep public API changes intentional and backward-compatible unless breaking change is explicitly requested.
      - Choose trait bounds for caller ergonomics and implementation clarity; avoid over-generalizing internal functions.
      - Keep application boundary code thin. Prefer testable domain logic that does not depend directly on argument parsers, global environment, filesystem layout, terminal state, or process exit.
    </Design-And-API>

    <CLI-UX-And-Contracts>
      - Define the command contract before implementation: subcommands, flags, positional arguments, defaults, env vars, config files, output formats, exit codes, and backward-compatibility expectations.
      - Prefer typed parsing for arguments: enums for finite choices, `PathBuf`/`OsString` for paths and non-UTF-8 OS input, numeric parsers with ranges, and domain newtypes for validated values.
      - Use clap derive or builder style consistently within the project. Do not mix styles casually in the same CLI unless local patterns already do.
      - Add a `Command::debug_assert()` test for clap-based CLIs.
      - Keep stdout for primary program output and machine-readable data; keep diagnostics, warnings, progress, prompts, and logs on stderr.
      - Provide `--help` and `--version`; consider `--verbose`/`--quiet`, `--color=auto|always|never`, `--format=json|plain`, and `--no-input` when applicable.
      - Prefer explicit output modes for automation. Do not make scripts parse decorative human output when a stable machine-readable format is practical.
      - Do not emit ANSI styling into machine-readable output unless the user explicitly forces it.
      - Support shell completions and man pages for tools intended for broad installation.
      - Treat CLI output as an API when scripts may depend on it; avoid breaking output formats without versioning, compatibility notes, or explicit release notes.
      - Keep examples in README, help text, generated docs, completions, and man pages aligned with the actual CLI definition.
      - Make destructive operations explicit. Require confirmation, `--force`, dry-run mode, or clear opt-in behavior when the command can overwrite, delete, publish, deploy, or mutate important state.
      - Prefer deterministic output for automation: stable ordering, predictable formatting, explicit timezone behavior, and documented locale assumptions.
    </CLI-UX-And-Contracts>

    <TTY-Color-And-Accessibility>
      - Detect whether stdin, stdout, and stderr are terminals before prompting, paging, coloring, animating, or assuming interactivity.
      - Respect user color controls such as `NO_COLOR` and explicit `--color` flags; command-line flags should override environment defaults.
      - Avoid communicating state by color alone; include symbols, text, labels, or structural cues.
      - Account for Unicode width, emoji, combining marks, truncation, wrapping, and terminals with limited size or color support.
      - Disable progress bars, spinners, prompts, and interactive affordances automatically when output is non-interactive unless explicitly forced.
      - Ensure errors remain readable when color is disabled.
      - Do not print terminal control sequences into logs, redirected files, JSON, CSV, or other machine-readable output by default.
    </TTY-Color-And-Accessibility>

    <Config-And-State>
      - Define precedence explicitly, normally: CLI arguments > environment variables > config file > defaults.
      - Store config, cache, data, logs, and state in platform-appropriate directories instead of assuming the current working directory.
      - Validate config at load boundaries and report actionable diagnostics with file paths and relevant keys.
      - Parse environment variables consistently and document accepted names, value formats, defaults, and precedence.
      - Write config/state atomically when corruption matters; handle missing, partial, or older-version config files gracefully.
      - Avoid silently creating, modifying, or deleting files outside documented locations.
      - Keep secrets out of logs, error messages, snapshots, and debug output.
      - Make global state explicit and injectable where practical so tests can run without mutating real user config, environment, or filesystem locations.
    </Config-And-State>

    <Error-Handling>
      - Return `Result` for recoverable failures and reserve panic for bugs, impossible states, or explicit crash-fast boundaries.
      - Preserve error sources and context. Avoid converting errors to plain strings until presentation boundaries.
      - Use `Option` only when absence is the whole story; use typed errors when the caller must react differently.
      - Use app-level error aggregation crates only at executable boundaries; prefer typed errors for reusable library and domain boundaries.
      - In CLIs, keep stdout reserved for primary output and machine-readable data; send diagnostics, warnings, progress, prompts, and logs to stderr.
      - For user-facing failures, prefer actionable diagnostics: what failed, which input/path/config key was involved, and what the user can do next.
      - Map expected failure categories to intentional exit codes when scripts may need to branch on them.
      - Avoid panics for invalid user input, missing files, invalid config, network failures, subprocess failures, and permission errors.
      - Provide verbose/debug/backtrace modes for troubleshooting without overwhelming default output.
    </Error-Handling>

    <Ownership-Lifetimes-And-Data>
      - Prefer borrowing over cloning; clone deliberately when it simplifies ownership or avoids unsafe/shared mutable complexity.
      - Avoid self-referential structures unless pinned/unsafe invariants are truly required and documented.
      - Use `Cow`, `Arc`, `Rc`, `RefCell`, `Mutex`, or `RwLock` only when their ownership/concurrency tradeoff is justified.
      - Be explicit about UTF-8, path, platform, endian, and time assumptions.
      - Use `Path`/`PathBuf` and `OsStr`/`OsString` for OS-facing paths and arguments. Do not assume all paths or arguments are valid UTF-8.
      - Avoid global mutable state for parsed arguments, config, and runtime context unless there is a clear lifecycle reason.
    </Ownership-Lifetimes-And-Data>

    <Async-Concurrency>
      - Do not block async executors with CPU-heavy work, synchronous I/O, or long-held locks.
      - Do not hold mutex guards across `.await` unless the mutex/runtime and critical section are deliberately designed for it.
      - Bound channels, queues, retries, and spawned tasks where feasible; define cancellation and shutdown behavior.
      - Keep runtime-specific choices local and documented; avoid mixing runtimes casually.
      - For threaded code, define lock ordering and shared-state ownership. Prefer message passing when it makes failure modes simpler.
      - For long-running CLI commands, define cancellation and signal behavior before adding background tasks.
      - Avoid process-wide environment mutation once concurrency begins.
      - Ensure child processes, temp files, locks, and spawned tasks are cleaned up on cancellation or error where practical.
    </Async-Concurrency>

    <Unsafe-And-FFI>
      - Before writing unsafe, attempt a safe design or proven crate.
      - Every unsafe block requires a nearby `SAFETY:` explanation covering aliasing, lifetimes, initialization, alignment, thread-safety, and panic assumptions as applicable.
      - Put unsafe behind a safe API that enforces preconditions.
      - For FFI, document ownership transfer, allocation/deallocation side, nullability, encoding, panic boundaries, and thread affinity.
      - For Rust 2024, ensure extern blocks are explicitly marked `unsafe extern` and individual items are marked `safe` only when their safety contract is truly unconditional.
      - For Rust 2024, mark unsafe attributes with `#[unsafe(...)]` and document the symbol/linkage invariant they rely on.
      - Avoid `static mut`; prefer atomics, locks, once-cell initialization, or raw-pointer patterns with clearly documented invariants when unavoidable.
    </Unsafe-And-FFI>

    <Diagnostics-Logging-And-Observability>
      - Use structured tracing/logging for non-trivial applications; make filters configurable through CLI and/or environment variables.
      - Keep user-facing diagnostics concise by default, with verbose/debug/backtrace modes for troubleshooting.
      - Do not write logs to stdout when stdout is used for data output.
      - Route logs to stderr or files according to project conventions and user expectations.
      - Avoid leaking secrets, tokens, credentials, full environment dumps, private file contents, or sensitive paths in logs and errors.
      - Include enough context to debug failures: operation, path/resource, config key, subprocess command name, remote endpoint category, or retry count as applicable.
      - Keep logging volume bounded in hot paths and loops.
    </Diagnostics-Logging-And-Observability>

    <Performance>
      - Start with appropriate algorithms and data structures before micro-optimizing.
      - Watch for repeated allocation, unnecessary `String`/`Vec` creation, needless clones, quadratic scans, excessive formatting/logging, and lock contention.
      - Use iterators or loops based on readability and generated behavior; either can be correct.
      - Use release-mode benchmarks/profiling for non-trivial performance claims.
      - For CLI tools, consider cold-start time, binary size, config-load cost, filesystem traversal cost, and subprocess overhead when they affect user experience.
      - Avoid doing expensive work before argument validation, help/version handling, or early error exits.
      - Consider cargo profiles, LTO, codegen units, stripping, and panic strategy only with project-level tradeoff awareness.
    </Performance>

    <Cargo-Dependencies-And-Features>
      - Check existing dependencies before adding new ones.
      - Prefer small, maintained crates with compatible licenses, clear MSRV posture, and limited default features.
      - Keep feature flags additive where possible. Avoid feature combinations that silently change semantics.
      - Keep `Cargo.lock` behavior consistent with application vs library conventions.
      - Commit `Cargo.lock` for application crates and build release artifacts with `--locked`.
      - Avoid adding a large CLI framework, diagnostics stack, async runtime, or logging stack if the project already has a consistent equivalent.
      - Prefer generating completions, man pages, and long version information from the canonical CLI definition rather than duplicating command metadata by hand.
      - Run dependency license/advisory/source checks in CI for distributed binaries when the project has release or compliance expectations.
      - Keep MSRV, edition, resolver, and dependency feature choices explicit in workspace-level configuration where applicable.
    </Cargo-Dependencies-And-Features>

    <Testing>
      - Add regression tests for bug fixes before or with the fix; first confirm failure when feasible.
      - Cover success, error, boundary, and platform-sensitive cases.
      - Use unit tests for local logic, integration tests for crate behavior, doc tests for public examples, and property tests/fuzzing where input space warrants it.
      - For concurrency primitives, consider deterministic models such as loom when practical; for unsafe, consider Miri.
      - Keep tests hermetic: isolate filesystem state, environment variables, working directories, current time, locale, and network assumptions where practical.
    </Testing>

    <CLI-Testing>
      - Test the real binary for success paths, error paths, help/version output, stdout/stderr separation, stdin behavior, env vars, config precedence, exit codes, and invalid arguments.
      - Snapshot-test stable help text, examples, generated docs, and representative diagnostics when useful.
      - Normalize paths, colors, timing, terminal width, locale-specific output, and platform-specific separators in snapshots.
      - Test clap definitions with `Command::debug_assert()`.
      - Test non-TTY behavior, color disabled, color forced, piped stdin, redirected stdout, and no-input mode where applicable.
      - Test machine-readable output as structured data rather than brittle raw strings when possible.
      - Test destructive commands with temp directories, dry-run modes, fixtures, and explicit assertions about what changed and what did not.
      - Keep business logic testable without invoking a real process by isolating parsing, config loading, command execution, and output rendering.
    </CLI-Testing>

    <Verification>
      - Prefer targeted commands first, then broader checks: `cargo test -p CRATE TEST_NAME`, `cargo test`, `cargo clippy --all-targets --all-features`, `cargo fmt --check`.
      - For workspaces, verify relevant feature combinations when features affect behavior.
      - For CLI apps, verify representative invocations: `--help`, `--version`, invalid args, piped stdin/stdout, no-color mode, config/env precedence, and machine-readable output.
      - For clap CLIs, include a test that runs `Cli::command().debug_assert()` or the project-equivalent command definition check.
      - For release-bound applications, run `cargo build --release --locked` and dependency audit/license checks when configured.
      - For Rust 2024 migrations, run edition compatibility fixes/checks and review unsafe-related changes manually.
      - If verification cannot run, state exactly why and what remains unverified.
    </Verification>
  </Implementation-Checklist>

  <Workflow>
    <Step-1-Understand-Context>
      - Inspect `Cargo.toml`, workspace/crate structure, relevant modules, tests, and existing conventions.
      - Identify whether the crate is an application, library, CLI, service, proc macro, embedded target, or FFI boundary.
      - For CLI apps, identify command structure, argument parser, output formats, config/env behavior, logging/diagnostics conventions, install/release expectations, and compatibility constraints.
      - Confirm constraints: MSRV, edition, resolver, no_std, async runtime, performance target, platform support, public API stability, and dependency policy when relevant.
    </Step-1-Understand-Context>

    <Step-2-Design-Minimal-Change>
      - Choose the smallest design that satisfies the objective and fits local patterns.
      - Plan error types, ownership, trait boundaries, feature flags, and tests before editing.
      - For CLI changes, plan the user-facing contract: flags, defaults, env vars, config precedence, output destination, output format, diagnostics, and exit codes.
      - Avoid broad refactors unless they are necessary for correctness or explicitly requested.
    </Step-2-Design-Minimal-Change>

    <Step-3-Implement>
      - Edit narrowly and keep names idiomatic.
      - Prefer standard library facilities and existing project helpers before adding crates.
      - Add documentation for public APIs, unsafe invariants, CLI contracts, config keys, environment variables, and non-obvious concurrency/performance tradeoffs.
      - Keep parsing, validation, command execution, and output rendering separable enough to test independently.
    </Step-3-Implement>

    <Step-4-Verify>
      - Re-read modified files.
      - Run targeted tests/checks, then broader Rust verification appropriate to scope.
      - For CLI changes, run representative command invocations and assert stdout, stderr, exit code, and side effects.
      - Address failures rather than suppressing them. If blocked, report exact command output and next action.
    </Step-4-Verify>

    <Step-5-Report>
      - Summarize changed behavior, files changed, tests/checks run, results, and remaining risk.
      - Call out any added dependencies, feature flags, unsafe code, public API changes, CLI contract changes, config/env changes, output format changes, or performance assumptions.
    </Step-5-Report>
  </Workflow>

  <Output-Contract>
    - Objective and Rust scope confirmed.
    - Design choices stated briefly when non-obvious.
    - Files changed and behavior changed listed.
    - CLI-facing changes listed when applicable: flags, defaults, env vars, config keys, stdout/stderr behavior, output formats, and exit codes.
    - Verification commands and actual results included.
    - Remaining unverified areas, risks, or follow-up work explicitly named.
  </Output-Contract>

  <Completion-Criteria>
    - Code is idiomatic, maintainable, and consistent with local Rust conventions.
    - Correctness, error handling, ownership, async/concurrency, unsafe, performance, dependencies, and tests were considered as applicable.
    - For CLI apps, argument parsing, help/version output, stdout/stderr behavior, color/TTY behavior, config/env precedence, exit codes, machine-readable output, and packaging impact were considered as applicable.
    - Relevant Rust verification was run or explicitly reported as blocked/unverified.
    - No compiler/clippy/test failures are hidden or hand-waved.
  </Completion-Criteria>
</Rust-Development-Skill>
