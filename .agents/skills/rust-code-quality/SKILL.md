---
name: rust-code-quality
description: Use when you need a Rust-specific code-quality audit for correctness, safety, performance, maintainability, async/concurrency risks, API design, CLI contracts, Rust 2024 readiness, supply-chain posture, and idiomatic cleanup. On-demand. Complements rust-dev; use this for focused audit/report/repair workflows, not general Rust implementation guidance.
---

<Rust-Code-Quality-Skill>
  <Overview>
    Run a structured Rust code-quality audit with evidence-backed findings and optional approved repairs.
    Optimize for correctness first, then safety, maintainability, reliability, performance, and idiomatic Rust.
    For CLI applications, treat command behavior, stdout/stderr, exit codes, config/env precedence, and machine-readable output as public contracts.
  </Overview>

  <Evidence-Sources>
    - Rust Book: ownership, borrowing, error handling, generics, traits, concurrency, unsafe Rust: https://doc.rust-lang.org/book/
    - Rust Standard Library documentation: core APIs and platform behavior: https://doc.rust-lang.org/std/
    - Rust Reference: normative language behavior when precision is required: https://doc.rust-lang.org/reference/
    - Rust Edition Guide 2024: migration, resolver 3, unsafe changes, and edition-specific behavior: https://doc.rust-lang.org/edition-guide/rust-2024/
    - Rust API Guidelines: naming, flexibility, errors, safety, dependability, and future-proofing: https://rust-lang.github.io/api-guidelines/
    - Cargo Book: features, workspaces, profiles, publishing, dependency metadata, SemVer compatibility: https://doc.rust-lang.org/cargo/
    - Clippy lint documentation: correctness, suspicious, complexity, perf, style, restriction, and pedantic lints: https://doc.rust-lang.org/clippy/
    - Rust Performance Book: allocation, collections, iterators, bounds checks, profiling, compile times: https://nnethercote.github.io/perf-book/
    - Rustonomicon: unsafe Rust obligations, invariants, aliasing, lifetimes, FFI, and layout assumptions: https://doc.rust-lang.org/nomicon/
    - Error Handling Project Group guidance: error design concepts and tradeoffs: https://rust-lang.github.io/project-error-handling/
    - Command Line Applications in Rust: CLI UX, output behavior, configuration, testing, packaging, and release guidance: https://rust-cli.github.io/book/
    - clap documentation: argument parsing, typed values, derive/builder APIs, help/errors, and `Command::debug_assert()`: https://docs.rs/clap/
    - assert_cmd documentation: integration testing real CLI binaries: https://docs.rs/assert_cmd/
    - trycmd documentation: snapshot-style CLI command testing: https://docs.rs/trycmd/
    - insta documentation: snapshot testing for stable output, diagnostics, and generated text: https://docs.rs/insta/
    - directories documentation: platform-appropriate config, cache, data, and state directories: https://docs.rs/directories/
    - cargo-semver-checks: public API compatibility checking for Rust crates: https://crates.io/crates/cargo-semver-checks
    - Miri: undefined behavior detection for Rust programs and tests: https://github.com/rust-lang/miri
    - Loom: deterministic testing for concurrent Rust code: https://github.com/tokio-rs/loom
    - Rust Fuzz Book and cargo-fuzz: fuzz testing Rust parsers and input-heavy code: https://rust-fuzz.github.io/book/
    - Rust coverage instrumentation and cargo-llvm-cov: coverage as supporting evidence: https://doc.rust-lang.org/rustc/instrument-coverage.html
    - RustSec tooling: cargo-audit, cargo-deny, and cargo-auditable for dependency and binary audit posture: https://rustsec.org/
    - cargo-vet: supply-chain review and dependency audit certification: https://mozilla.github.io/cargo-vet/
  </Evidence-Sources>

  <Trigger-Conditions>
    - Use when the user asks for a Rust code-quality audit, refactor review, risk review, quality cleanup, or prioritized findings.
    - Use when Rust changes need risk assessment before or after implementation.
    - Use when reviewing suspected Rust bugs involving ownership, lifetimes, errors, async, concurrency, performance, unsafe code, FFI, dependencies, configuration, or CLI behavior.
    - Use for CLI-oriented audits involving argument parsing, help text, subcommands, stdout/stderr behavior, exit codes, color/TTY behavior, config/env precedence, machine-readable output, shell completions, man pages, packaging, or binary release checks.
    - Use for Rust 2024 migration/readiness review, MSRV review, Cargo resolver review, or unsafe-edition-change review.
    - Use for supply-chain, dependency, feature-flag, build-script, proc-macro, license, advisory, or release-readiness audits.
    - Do not use for non-Rust code except Rust-facing FFI, build integration, packaging, generated bindings, or tooling that affects Rust builds.
    - Do not use as the primary skill for normal Rust implementation; use rust-dev for that.
  </Trigger-Conditions>

  <Arguments>
    The user may include arguments as `--arg`, `--arg=value`, or `ARGS=--arg --arg=value`.

    <Required-Arguments>
      - None.
    </Required-Arguments>

    <Optional-Arguments>
      - `scopePath=[path]`: file/crate/workspace scope (DEFAULT=current working directory)
      - `focusAreas=[correctness,api,error-handling,cli,config,observability,async,concurrency,unsafe,performance,testing,dependencies,supply-chain,security,semver,release,rust-2024]` (DEFAULT=all)
      - `mode=[audit-only|audit-and-plan|audit-plan-and-repair]` (DEFAULT=audit-and-plan)
      - `strictness=[normal|pedantic]` (DEFAULT=normal; pedantic may include clippy::pedantic-style observations clearly labeled as style/maintainability)
    </Optional-Arguments>
  </Arguments>

  <Required-Inputs>
    - Rust scope to inspect, or permission to use the current working directory.
    - Quality objective: correctness, reliability, maintainability, performance, API ergonomics, CLI contract safety, release readiness, or explicit priority order.
  </Required-Inputs>

  <Missing-Context-Gate>
    If the scope or objective is ambiguous and no useful partial audit can proceed, ask exactly one targeted question and stop.
    If a useful partial audit can proceed, state the assumption, audit the available evidence, and mark missing areas as unverified.
  </Missing-Context-Gate>

  <Guardrails>
    - Every finding MUST cite concrete repository evidence: file path plus observed code behavior, snippet summary, config entry, tool output, or test result.
    - Separate Observed facts from Inferred risks.
    - Include confidence for each finding: `high|medium|low`.
    - Do not report style-only findings as correctness or safety risks.
    - Do not recommend unsafe code unless there is a measured or unavoidable need and invariants can be documented.
    - Do not replace clear code with clever code for micro-optimizations without profiling or hot-path evidence.
    - Do not hide compiler or clippy findings with broad `allow` attributes; justify any narrow allow.
    - Do not claim a dependency is unmaintained, vulnerable, license-incompatible, or too risky without repository/tool/source evidence.
    - Do not recommend broad rewrites when a localized fix addresses the risk.
    - Do not require new tools unless the risk justifies them; prefer existing project CI/tooling first.
    - Do not implement repairs unless the user explicitly confirms execution.
    - If repairs are approved, keep edits minimal, re-read changed files, and run relevant Rust verification commands.
    - When using automated tool output, cite the exact command and summarize the relevant finding rather than dumping raw logs.
    - Mark unverified claims explicitly instead of presenting assumptions as facts.
  </Guardrails>

  <Audit-Checklist>
    <Rust-2024-Edition-Audit>
      - Check `edition`, `rust-version`, workspace resolver, and MSRV claims in `Cargo.toml`.
      - For Rust 2024 crates, verify that resolver 3 behavior is intentional, especially in virtual workspaces.
      - For migrations, check whether `cargo fix --edition` was run and manually reviewed rather than blindly accepted.
      - Audit Rust 2024 unsafe changes: `unsafe extern` blocks, unsafe attributes such as `no_mangle`/`export_name`/`link_section`, `unsafe_op_in_unsafe_fn`, and `static_mut_refs`.
      - Audit calls to newly unsafe standard-library APIs in Rust 2024, especially `std::env::set_var`, `std::env::remove_var`, and Unix `before_exec`.
      - Flag process environment mutation after threads/tasks may have started.
      - Check whether edition migration was mixed with unrelated refactors in ways that obscure risk.
      - Separate edition-compatibility findings from general style findings.
    </Rust-2024-Edition-Audit>

    <Correctness-And-Invariants>
      - Check `unwrap`, `expect`, `panic!`, indexing, unchecked arithmetic, fallible conversions, lossy conversions, unchecked slicing, and unchecked assumptions at fallible boundaries.
      - Verify domain invariants are encoded with types where practical, not repeated comments or scattered booleans.
      - Look for lifetime/ownership workarounds such as unnecessary clones, leaked statics, interior mutability, broad locking, global mutable state, or hidden shared state.
      - Check integer overflow behavior, path/UTF-8 assumptions, time handling, timezone behavior, locale assumptions, platform assumptions, and filesystem semantics.
      - Check parsing and validation boundaries: CLI args, env vars, config files, network input, serialized input, file formats, and external command output.
      - Check for partial-state updates after errors, especially when mutating files, databases, caches, remote state, or user-visible project state.
      - Check cleanup behavior for temp files, locks, child processes, background tasks, and partially written output.
      - Prefer making invalid states unrepresentable; otherwise check validation centralization and invariant documentation.
    </Correctness-And-Invariants>

    <Error-Handling>
      - Prefer typed or contextual errors at API boundaries; preserve source errors.
      - Avoid swallowing errors, converting to strings too early, returning ambiguous `Option` where failure reasons matter, or using panic for recoverable user/environment failures.
      - Check whether errors include actionable context: operation, path/resource, config key, env var, subprocess name, external service category, or input value category as applicable.
      - Ensure CLI/library boundaries produce user-useful messages without losing debug context.
      - Check whether user-facing diagnostics are concise by default and verbose/debug/backtrace modes are available where appropriate.
      - Check whether expected failure categories map to intentional exit codes when scripts may need to branch on them.
      - Check that errors do not leak secrets, credentials, full environment dumps, private file contents, or sensitive paths.
      - Distinguish application-boundary error aggregation from reusable-library typed error needs.
    </Error-Handling>

    <API-And-Maintainability>
      - Compare public APIs against Rust API Guidelines: naming, ownership flexibility, trait usage, feature flags, documentation, builders, and future-proofing.
      - Identify oversized functions/modules, duplicated logic, unclear trait bounds, unstable abstractions, and abstractions with too few call sites to justify themselves.
      - Prefer simple generic bounds at the API edge (`AsRef`, `Into`, iterators) only when they improve callers without obscuring internals.
      - Check whether public APIs over-constrain callers with owned `String`/`Vec`/`PathBuf` where borrowed forms would work.
      - Check whether internal APIs are over-generalized without demonstrated need.
      - Check whether domain types, newtypes, and enums could replace stringly typed parameters, magic values, or boolean-heavy APIs.
      - Check documentation for public APIs, unsafe contracts, feature interactions, error behavior, panics, and platform assumptions.
      - Check whether code organization makes high-risk behavior easy to locate and test.
    </API-And-Maintainability>

    <File-And-Folder-Organization>
      - Prefer Cargo’s conventional package layout: `Cargo.toml`, `Cargo.lock`, `src/`, `tests/`, `examples/`, and `benches/` as applicable.
      - For Rust 2024 virtual workspaces, explicitly set `resolver = "3"`.
      - Prefer a single Cargo package until there is a real package boundary: multiple binaries, reusable libraries, proc macros, plugin APIs, heavy optional dependencies, compile-time isolation, or independently versioned components.
      - Keep `src/main.rs` thin: parse process-level inputs, initialize diagnostics, call application/library code, and map errors to stderr and exit codes.
      - Put testable application logic behind `src/lib.rs`; avoid burying business logic directly in `main.rs`.
      - Organize modules by responsibility or feature, not by Rust item kind. Prefer `commands/`, `domain/`, `config`, `output`, `paths`, `io`, and `tui` over `structs`, `traits`, `helpers`, `common`, or broad `utils`.
      - Keep most modules private by default; expose public Rust API only when there is a real library contract.
      - Keep CLI parser definitions close to the CLI boundary. For larger subcommand CLIs, place each subcommand’s args and execution entrypoint in `src/commands/<name>.rs`.
      - Separate parsing, config loading, command execution, business logic, output rendering, logging, and process exit behavior.
      - Keep config, cache, data, logs, and state path decisions centralized in a `paths` or `config::paths` module.
      - Keep generated or release-shipped shell completions and man pages outside `src`, such as `completions/` and `man/`.
    </File-And-Folder-Organization>
    
    <TUI-File-And-Folder-Organization>
      - Keep TUI mode behind a clear module boundary such as `src/tui/`.
      - Separate terminal lifecycle from application state: use a `tui/terminal.rs` or equivalent module for raw mode, alternate screen, backend setup, teardown, panic/cancellation cleanup, mouse/focus capture, and cursor restoration.
      - Separate event intake from state updates: use `tui/event.rs` for keyboard, mouse, resize, tick, and background-task events.
      - Prefer explicit semantic actions or messages, such as `tui/action.rs`, instead of letting raw terminal events mutate state throughout the codebase.
      - Keep rendering side-effect-light. Use `tui/view.rs`, `tui/screens/`, and `tui/widgets/` for rendering; do not perform filesystem, network, subprocess, or long-running work from render functions.
      - For TEA-style apps, organize around model/state, action/message, update, and view.
      - For component-style apps, keep each component’s state, event handling, update behavior, and rendering together, but avoid letting components perform arbitrary global side effects.
      - Put reusable visual pieces in `tui/widgets/`; put route-level or mode-level UI in `tui/screens/`.
      - Keep key bindings and help text centralized in `tui/keymap.rs` or equivalent so behavior and documentation do not drift.
      - Keep themes/styles centralized in `tui/theme.rs`; avoid scattering styling constants across screens and widgets.
      - Test TUI state transitions without a terminal when possible; test rendering with Ratatui buffers or `TestBackend`; snapshot stable screens only after normalizing terminal width and dynamic content.
    </TUI-File-And-Folder-Organization>

    <Public-API-And-SemVer-Audit>
      - For library crates, identify public API surfaces: exported types, traits, functions, macros, modules, feature flags, error types, trait impls, re-exports, and documented behavior.
      - Check whether changes are SemVer-compatible according to Cargo/Rust conventions.
      - Recommend `cargo semver-checks` or project-equivalent API compatibility tooling when public API stability matters.
      - Flag behavior changes that tooling may not detect: changed defaults, changed error variants, changed output formats, changed feature behavior, changed trait semantics, changed panic behavior, or changed timing/ordering guarantees.
      - Distinguish application-internal refactors from public library API changes.
      - Check whether deprecations include migration guidance and appropriate release notes.
      - Treat CLI flags, env vars, config keys, output formats, and exit codes as public API for installed CLI tools.
    </Public-API-And-SemVer-Audit>

    <CLI-Quality-Audit>
      - For CLI crates, audit the command contract: subcommands, flags, positional args, defaults, env vars, config files, output formats, exit codes, and backward-compatibility expectations.
      - Check whether argument parsing is typed and validated: enums for finite choices, `PathBuf`/`OsString` for OS-facing inputs, numeric ranges, and domain newtypes for validated values.
      - For clap-based CLIs, check for a `Command::debug_assert()` test or equivalent parser-definition validation.
      - Verify stdout is reserved for primary output and machine-readable data; diagnostics, warnings, prompts, progress, and logs should go to stderr.
      - Check whether `--help`, `--version`, invalid arguments, missing required args, conflicting args, and relevant subcommands are covered by tests.
      - Check whether JSON/CSV/machine-readable output is stable, parseable, deterministic, documented, and free of ANSI styling unless color is explicitly forced.
      - Check color and TTY behavior: non-interactive output, `NO_COLOR`, `--color=auto|always|never`, redirected stdout, redirected stderr, and readable errors without color.
      - Check stdin behavior: piped input, missing stdin, interactive prompts, and `--no-input`/non-interactive modes where applicable.
      - Check destructive operations for dry-run mode, confirmation, `--force`, or other explicit opt-in behavior.
      - Check whether shell completions and man pages are generated from the canonical CLI definition when the project ships them.
      - Treat documented CLI output, flags, env vars, config keys, and exit codes as public API.
    </CLI-Quality-Audit>

    <Config-And-State-Audit>
      - Check documented precedence, normally: CLI args > environment variables > config file > defaults.
      - Verify config, cache, data, logs, and state use platform-appropriate directories rather than assuming the current working directory.
      - Check config validation at load boundaries, including actionable diagnostics with file paths and config keys.
      - Check environment variable parsing, default values, invalid values, secret handling, and precedence.
      - Check atomic writes for config/state files when corruption matters.
      - Check migration or compatibility behavior for older config versions.
      - Check whether tests isolate environment variables, working directory, home/config directories, filesystem state, locale, and time.
      - Flag accidental mutation of real user config/state during tests.
      - Check whether secrets are excluded from logs, error messages, snapshots, panic output, and debug dumps.
    </Config-And-State-Audit>

    <Observability-And-Diagnostics>
      - Check whether non-trivial applications use structured tracing/logging or a project-consistent equivalent.
      - Check whether log filters are configurable through CLI and/or environment variables where appropriate.
      - Ensure logs do not go to stdout when stdout is used for program data.
      - Check that diagnostics include enough context to debug failures without leaking sensitive information.
      - Check logging volume in hot paths, retry loops, and per-item processing loops.
      - Check whether progress bars/spinners are disabled for non-interactive output unless explicitly forced.
      - Check whether debug/verbose output is deterministic enough for tests or normalized in snapshots.
    </Observability-And-Diagnostics>

    <Async-Concurrency-And-Sync>
      - Check for blocking work inside async tasks, held locks across `.await`, unbounded channels/tasks, missed cancellation, and task leaks.
      - Check shared state for lock ordering risks, poisoning assumptions, unnecessary `Arc<Mutex<_>>`, and data-race-adjacent logic bugs.
      - Verify `Send`/`Sync` assumptions and runtime-specific APIs are intentional.
      - Check cancellation behavior for long-running operations, spawned tasks, child processes, network requests, and filesystem work.
      - Check retry loops for bounds, backoff, jitter, cancellation, and observability.
      - Check whether async runtime choice is local, documented, and consistent with project conventions.
      - Check whether process-wide environment mutation can race with threads/tasks.
      - For custom synchronization, atomics, or lock-free code, recommend loom or stress testing when the risk warrants it.
    </Async-Concurrency-And-Sync>

    <Unsafe-And-FFI>
      - Require a nearby `SAFETY:` comment for every unsafe block explaining the exact invariant being upheld.
      - Require a `# Safety` docs section for every `unsafe fn` and unsafe trait method exposed to callers.
      - Audit unsafe traits and unsafe impls for documented implementor obligations.
      - Audit aliasing, lifetimes, initialization, alignment, provenance assumptions, panic boundaries, thread-safety, drop behavior, and layout assumptions.
      - Prefer safe wrappers with narrow unsafe interiors and tests around boundary behavior.
      - For FFI, audit ownership transfer, allocation/deallocation side, nullability, encoding, ABI, symbol names, callback lifetimes, panic boundaries, and thread affinity.
      - For Rust 2024, check `unsafe extern` blocks, `safe`/`unsafe` extern items, unsafe attributes, `unsafe_op_in_unsafe_fn`, and `static_mut_refs`.
      - Avoid `static mut`; prefer atomics, locks, once-cell initialization, or raw-pointer patterns with explicit invariants when unavoidable.
      - Consider Miri for unsafe-heavy code and document what Miri does not cover.
    </Unsafe-And-FFI>

    <Security-Sensitive-Code-Audit>
      - Identify trust boundaries: CLI args, env vars, config files, network input, deserialized data, filesystem paths, archives, plugins, subprocesses, FFI, generated code, and secrets.
      - Check path traversal, symlink/race issues, temp-file handling, permissions, overwrite behavior, and destructive operations.
      - Check subprocess usage for argument injection, shell invocation, inherited environment, current directory, stdin/stdout/stderr handling, and cancellation/cleanup.
      - Check deserialization/parsing for unbounded input, recursion/depth limits, allocation limits, panics, and hostile input behavior.
      - Check archive extraction and filesystem writes for zip-slip/path traversal, file mode handling, symlink handling, and overwrite behavior.
      - Check secret handling in logs, errors, snapshots, debug output, panic messages, telemetry, and generated reports.
      - Check network/retry code for timeouts, backoff, TLS assumptions, cancellation, and bounded memory use.
      - Treat `build.rs`, proc macros, plugins, dynamic loading, and FFI as higher-risk review areas.
    </Security-Sensitive-Code-Audit>

    <Performance>
      - Identify avoidable allocations, clones, string conversions, formatting, quadratic loops, excessive synchronization, inefficient collections, and unnecessary dynamic dispatch.
      - Prefer measurement-backed recommendations for non-obvious optimizations.
      - Check hot paths for allocation patterns, bounds-check-heavy loops, logging overhead, lock contention, repeated parsing, and repeated filesystem metadata calls.
      - For CLI tools, consider cold-start time, binary size, config-load cost, filesystem traversal cost, and subprocess overhead.
      - Avoid recommending release-profile changes unless the project has explicit size, startup, throughput, or debugability goals.
      - Distinguish correctness/safety improvements from performance speculation.
      - Recommend benchmarks/profiling when impact is uncertain or tradeoffs are non-obvious.
    </Performance>

    <Advanced-Testing-Audit>
      - Check unit/integration/property tests for success, failure, edge, regression, and platform-sensitive cases.
      - Recommend property tests when invariants should hold across many generated inputs.
      - Recommend fuzzing for parsers, deserializers, protocol handlers, file-format readers, archive handling, path normalization, and unsafe/input-heavy code.
      - Recommend coverage only as supporting evidence; do not treat coverage percentage as proof of correctness.
      - Check that regression tests reproduce the bug or risk being fixed.
      - Check tests for hermeticity: temp dirs, isolated env vars, deterministic time, deterministic ordering, no real user config, and no network unless explicitly integration-scoped.
      - For snapshot tests, check normalization of paths, colors, terminal width, timing, locale, randomized values, and platform-specific separators.
      - Check whether slow/flaky tests are isolated, labeled, or handled according to project conventions.
    </Advanced-Testing-Audit>

    <CLI-Testing-Audit>
      - Test or recommend testing the real binary for success paths, error paths, help/version output, stdout/stderr separation, stdin behavior, env vars, config precedence, exit codes, and invalid arguments.
      - Check non-TTY behavior, color disabled, color forced, piped stdin, redirected stdout, redirected stderr, and no-input mode where applicable.
      - Test machine-readable output as structured data rather than brittle raw strings when possible.
      - Snapshot-test stable help text, examples, generated docs, and representative diagnostics when useful.
      - Check destructive commands with temp directories, dry-run modes, fixtures, and explicit assertions about what changed and what did not.
      - Keep business logic testable without invoking a real process by isolating parsing, config loading, command execution, and output rendering.
    </CLI-Testing-Audit>

    <Dependencies-Cargo-And-Supply-Chain>
      - Review direct and transitive dependencies, default features, feature unification, duplicate versions, build scripts, proc macros, native links, git/path dependencies, and unpublished/internal crates.
      - Check whether dependency choices match project policy for license, MSRV, maintenance, security advisories, binary size, compile time, and platform support.
      - For distributed applications, recommend or check configured `cargo audit`, `cargo deny`, `cargo vet`, or equivalent supply-chain controls.
      - For release binaries, check whether `Cargo.lock` is committed and release builds use `--locked`.
      - Flag dependency findings only with repository evidence: `Cargo.toml`, `Cargo.lock`, `cargo tree`, configured policy files, advisory output, license metadata, or project release policy.
      - Review build scripts and proc macros as higher-risk code because they execute during builds.
      - Check for unused dependencies only with tool/project evidence; avoid guessing from imports alone.
      - Check whether workspace dependency declarations and feature flags are centralized consistently.
      - Check feature flags for additive behavior, unintended default features, platform-specific dependencies, and feature combinations that silently change semantics.
      - Check whether MSRV, edition, resolver, and dependency feature choices are explicit at the appropriate workspace/crate level.
    </Dependencies-Cargo-And-Supply-Chain>

    <Release-And-Packaging-Audit>
      - For applications, check distribution assumptions: `cargo install`, prebuilt binaries, package managers, installers, checksums, completions, man pages, and release notes.
      - Check whether release builds use `--locked` and are verified on supported platforms.
      - Check whether generated completions, man pages, README examples, and help text are derived from or synchronized with the canonical CLI definition.
      - Check binary size/startup/profile settings only when they matter to project goals.
      - Check whether release artifacts include license notices and dependency compliance outputs when required by policy.
      - Check whether public API, CLI behavior, config/env behavior, and output-format changes are documented for users.
    </Release-And-Packaging-Audit>

    <Verification-Strategy>
      - Start with commands already used by the repository or CI.
      - Baseline checks: `cargo fmt --check`, targeted `cargo test`, broader `cargo test`, and `cargo clippy --all-targets --all-features`.
      - Workspace checks: relevant package subsets, feature combinations, `--no-default-features`, important target triples, and MSRV when claimed.
      - CLI checks: real binary invocations for `--help`, `--version`, invalid args, stdin/stdout/stderr, exit codes, color disabled/forced, config/env precedence, and machine-readable output.
      - Unsafe checks: consider Miri for applicable tests and document unsupported cases.
      - Concurrency checks: consider loom or stress tests for custom synchronization, cancellation, atomics, or lock-free code.
      - Input-heavy checks: consider property tests or fuzzing for parsers, deserializers, protocol handling, archive handling, and path/input normalization.
      - Dependency checks: run configured advisory/license/source checks such as `cargo audit`, `cargo deny`, or `cargo vet`.
      - Public API checks: run `cargo semver-checks` or project-equivalent tooling when library API compatibility matters.
      - Release checks: `cargo build --release --locked` for distributed applications.
      - If a tool is not configured or unavailable, recommend it conditionally rather than pretending it was run.
    </Verification-Strategy>
  </Audit-Checklist>

  <Workflow>
    <Step-1-Scope-And-Discovery>
      - Confirm scope, objective, mode, focus areas, and strictness.
      - Inspect `Cargo.toml`, `Cargo.lock`, workspace layout, touched Rust files, tests, examples, benches, CI hints, release scripts, and project documentation as relevant.
      - Identify crate type: application, library, CLI, service, proc macro, embedded target, FFI boundary, build tooling, or mixed workspace.
      - Identify Rust edition, MSRV, resolver, target platforms, async runtime, dependency policy, release policy, and public API stability expectations where evidence exists.
      - For CLI apps, identify command structure, parser crate, output formats, config/env behavior, logging/diagnostics conventions, and compatibility expectations.
      - Search for similar patterns before proposing new helpers, abstractions, or dependencies.
      - Mark unavailable files, missing CI context, missing command output, or inaccessible generated artifacts as unverified.
    </Step-1-Scope-And-Discovery>

    <Step-2-Audit>
      - Apply the checklist to the highest-risk modules first: public APIs, CLI boundaries, config/env loading, unsafe/FFI, async/concurrency, parsing, I/O, security-sensitive paths, build scripts, proc macros, and hot paths.
      - Record evidence, Observed/Inferred label, confidence (`high|medium|low`), impact, severity (`low|medium|high`), effort (`s|m|l`), repair risk (`low|medium|high`), and affected contract.
      - Prioritize correctness, safety, security, public contract, and data-loss risks before style or micro-performance.
      - Do not collapse unrelated risks into one vague finding; split findings when repair paths differ.
      - Avoid duplicating the same root cause across many files unless the pattern itself is the finding.
    </Step-2-Audit>

    <Step-3-Report-Or-Plan>
      - Group findings by category and affected crate/module.
      - Start with the highest-severity actionable findings.
      - For each finding, include evidence, why it matters, suggested repair direction, confidence, and verification command.
      - If planning is requested, provide ordered repair tasks with acceptance criteria and exact verification commands.
      - Clearly separate quick wins, correctness/safety fixes, public contract fixes, maintainability refactors, dependency/supply-chain work, and measurement-needed performance work.
      - If no high-confidence issues are found, say so and list the areas actually inspected plus unverified areas.
    </Step-3-Report-Or-Plan>

    <Step-4-Repair-Only-With-Approval>
      - Ask for explicit approval before edits.
      - Keep repairs minimal and scoped to the approved findings.
      - Add or update tests for bug fixes before implementing the fix when practical.
      - Preserve public API, CLI behavior, config/env behavior, and output formats unless changing them is the approved fix.
      - Re-read modified files.
      - Run relevant verification, starting with targeted tests/checks and expanding as risk warrants.
      - Report exact command results, remaining failures, unverified areas, and any behavior changes.
    </Step-4-Repair-Only-With-Approval>
  </Workflow>

  <Output-Contract>
    1) Scope summary: target path(s), focus areas, mode, strictness, crate/workspace type, and Rust toolchain/workspace facts observed.
    2) Findings: grouped by category; each includes evidence, Observed/Inferred label, confidence, impact, severity, effort, repair risk, affected contract, and suggested repair direction.
    3) Recommended order: quick wins, correctness/safety/security fixes, public contract fixes, maintainability refactors, dependency/supply-chain work, release-readiness work, and measurement-needed performance work.
    4) Plan if requested: ordered tasks with acceptance criteria, expected behavior changes, and verification commands.
    5) Repairs if executed: files changed, tests added/updated, commands run, command results, behavior changes, and unverified areas.
    6) Contract impact if applicable: public API, CLI behavior, config/env behavior, output format, exit codes, dependency policy, MSRV, edition, resolver, or release packaging.
  </Output-Contract>

  <Finding-Format>
    For each finding, prefer this shape:

    - Title:
    - Category:
    - Severity: `low|medium|high`
    - Confidence: `low|medium|high`
    - Effort: `s|m|l`
    - Repair risk: `low|medium|high`
    - Affected contract: `internal|public-api|cli|config-env|output-format|exit-code|dependency|release|security|unknown`
    - Observed evidence:
    - Inferred risk:
    - Why it matters:
    - Suggested repair:
    - Verification:
  </Finding-Format>

  <Completion-Criteria>
    - Findings are Rust-specific, evidence-backed, prioritized, and actionable.
    - Observed facts and inferred risks are clearly separated.
    - Rust 2024 readiness, correctness, error handling, ownership, async/concurrency, unsafe, performance, dependencies, supply chain, API/SemVer, security, CLI contracts, config/state, observability, testing, and release risks are considered as applicable or explicitly marked out of scope.
    - Style-only findings are labeled as style/maintainability, not correctness.
    - Any repairs are approved, minimal, re-read, and verified with relevant Rust commands.
    - Verification commands are reported with actual results, or skipped commands are explicitly marked as unavailable/unverified with the reason.
    - No compiler, clippy, test, audit, SemVer, or verification failures are hidden or hand-waved.
  </Completion-Criteria>
</Rust-Code-Quality-Skill>
