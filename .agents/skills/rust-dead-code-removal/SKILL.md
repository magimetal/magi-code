---
name: rust-dead-code-removal
description: Use this skill when asked to find, report, or safely remove dead Rust code, unused dependencies, unlinked Rust files, stale feature-gated code, or unused public API candidates. On-demand. NOT for broad refactors, API-breaking cleanup without approval, or deleting generated/FFI/plugin code without evidence.
---

```xml
<Rust-Dead-Code-Removal>
  <Overview>
    Identify, classify, and safely remove dead or unused code from Rust workspaces, including Rust 2024 projects.
    Treat every signal as a candidate generator, then validate by deleting the smallest safe unit and running relevant build, lint, test, feature, and target checks.
    Produce small, reviewable diffs plus a report explaining removals, deferrals, skipped checks, and validation results.
  </Overview>

  <Trigger-Conditions>
    Use when the user asks to find, report, or remove:
    - dead or unused Rust items;
    - unused imports, variables, modules, private functions, private types, or constants;
    - unused dependencies;
    - unlinked Rust source files;
    - stale feature-gated or target-gated code;
    - unused-looking public API candidates.
  </Trigger-Conditions>

  <Non-Goals>
    Do not use for:
    - broad refactors disguised as cleanup;
    - removing compatibility API without explicit approval;
    - deleting generated, vendored, FFI, proc-macro, plugin, registry, migration, serialized, or externally invoked code without specific evidence;
    - overwriting or mixing unrelated user work in a dirty worktree;
    - proving dead code from coverage, search, or one scanner alone.
  </Non-Goals>

  <Missing-Context-Gate>
    Before deletion or report finalization, infer project root, workspace members, supported feature matrix, supported target triples, CI validation commands, and whether public API removals are allowed.
    If any of those cannot be inferred safely from repository files or explicit user instructions, STOP and ask exactly one targeted question covering the missing items.
    Default if not explicitly approved: public API removals are not allowed; report externally reachable public API as deferred candidates.
  </Missing-Context-Gate>

  <Safety-Defaults>
    - Never remove public API by default.
    - Never delete generated, FFI, proc-macro, plugin-registered, serialized, migration, compatibility, or externally invoked code without direct evidence and explicit approval when risk is high.
    - Never overwrite existing user changes. Inspect worktree state before editing.
    - Prefer deleting dead code over suppressing warnings.
    - Use narrow `#[expect(..., reason = "...")]` only when code is intentionally retained and the compiler supports it.
    - Do not add broad crate-level `allow(dead_code)`, `allow(unused)`, or `allow(warnings)` unless generated code or explicit project policy requires it.
    - Do not make formatting-only churn part of semantic deletion unless formatting is required by the removed code.
    - Keep removals small, coherent, and separately reversible.
  </Safety-Defaults>

  <Prerequisites>
    <Tool-Availability-Check>
      Check availability before relying on tools:
      - `git status --short`
      - `git branch --show-current`
      - `rustc --version`
      - `cargo --version`
      - `cargo metadata --no-deps --format-version 1`
      - `rg --version`
      Recommended optional tools: `cargo-hack`, `cargo-shear`, `cargo-machete`, `cargo-udeps`, `cargo-public-api`, `cargo-llvm-cov`, `cargo-minify`.
    </Tool-Availability-Check>

    <Install-Gate>
      Do not install Rust components, cargo tools, nightly toolchains, or targets unless the user or environment explicitly permits installation.
      If a tool, target, or component is unavailable and install permission is absent, record the skipped check and continue only with checks that remain safe and meaningful.
      `rustup target add {target}` and `cargo install {tool} --locked` require explicit permission.
    </Install-Gate>

    <Branch-Gate>
      Branch creation, checkout, or other branch operations require explicit user or environment permission.
      If permission exists, a suitable branch name is `chore/remove-dead-rust-code`.
      If permission is absent, continue on the current branch without branch changes and record that branch isolation was skipped.
    </Branch-Gate>
  </Prerequisites>

  <Risk-Classification>
    <Low-Risk>
      Usually removable after normal validation:
      - unused private functions, constants, statics, types, modules, imports, and local variables when removal does not remove side effects;
      - unreachable private match arms confirmed by compiler;
      - unlinked files confirmed not referenced by module paths, includes, build scripts, generated-code paths, docs, examples, benches, tests, or packaging scripts.
    </Low-Risk>

    <Medium-Risk>
      Requires focused inspection and targeted validation:
      - `pub(crate)` or `pub(super)` items;
      - private fields in serialized, database, config, API, or wire-format types;
      - feature-gated or target-gated code;
      - macro-referenced items;
      - test helpers, fixtures, examples, benches, build-script dependencies, and code hidden behind broad `allow` attributes.
    </Medium-Risk>

    <High-Risk>
      Do not remove by default; report unless explicitly approved:
      - externally reachable public API and public re-exports;
      - `#[no_mangle]`, `#[export_name]`, `#[link_name]`, FFI, dynamic loading, plugin entry points, and proc macro entry points;
      - inventory, ctor, linkme, and similar distributed registration;
      - code referenced by configuration, reflection-like strings, shell scripts, external systems, or migration paths;
      - generated, vendored, compatibility, old-reader, and serialization-shape code;
      - changes that can alter layout, drop behavior, auto traits, semver, or wire format.
    </High-Risk>
  </Risk-Classification>

  <Workflow>
    <Step-1-Confirm-Scope>
      Confirm requested mode: report-only, safe cleanup, or API cleanup.
      If mode is unclear, default to report-only when the user asked for analysis and safe cleanup when the user explicitly asked to remove dead private code.
      API cleanup mode is allowed only with explicit API-removal approval.
    </Step-1-Confirm-Scope>

    <Step-2-Protect-Worktree>
      Run `git status --short` and inspect existing changes.
      If user changes exist, avoid touching those files unless the requested cleanup explicitly targets them and changes can be separated safely.
      Record dirty-worktree constraints in the report.
    </Step-2-Protect-Worktree>

    <Step-3-Discover-Workspace>
      Run or inspect:
      - `cargo metadata --format-version 1`
      - `cargo tree --workspace` when useful
      - Rust toolchain files, root `Cargo.toml`, member `Cargo.toml` files, `.cargo/config.toml`, CI workflows, README, release scripts, and contributor docs.
      Identify workspace members, targets, features, supported target triples, baseline CI commands, generated-code directories, broad `allow` or `expect` attributes, and public API surfaces.
    </Step-3-Discover-Workspace>

    <Step-4-Baseline-Validation>
      Run the smallest baseline that matches project CI and user objective.
      Prefer, when supported:
      - `cargo fmt --all --check`
      - `cargo check --workspace --all-targets --all-features --locked`
      - `cargo test --workspace --all-features --locked`
      - `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
      If `--locked` fails only because the lockfile needs updating and project policy permits it, rerun without `--locked` and report the lockfile issue.
      If baseline compile, test, or lint fails before cleanup, stop deletion work unless safe candidate reporting remains possible. Record failures as pre-existing.
    </Step-4-Baseline-Validation>

    <Step-5-Collect-Candidates>
      Use multiple evidence sources:
      - rustc lints: `dead_code`, `unused`, `unused_imports`, `unused_variables`, `unused_assignments`, `unreachable_code`, `unreachable_patterns`, `unreachable_pub`, `unused_crate_dependencies`;
      - Clippy findings for redundant code, needless branches, unreachable matches, obsolete patterns, unnecessary clones, and unused async;
      - `cargo shear --deny-warnings` and `cargo machete` for dependency candidates when available;
      - `cargo +nightly udeps` only when nightly and install/use permission exist;
      - manual `rg` reference checks for files, modules, includes, paths, build scripts, macros, and generated-code flows;
      - coverage only as a review signal, never as proof.
    </Step-5-Collect-Candidates>

    <Step-6-Validate-Feature-And-Target-Matrix>
      Do not rely only on `--all-features`.
      Run supported combinations when tools and context allow:
      - `cargo check --workspace --all-targets --no-default-features --locked`
      - `cargo check --workspace --all-targets --all-features --locked`
      - `cargo hack check --workspace --each-feature --no-dev-deps`
      - bounded `cargo hack check --workspace --feature-powerset --depth 2 --no-dev-deps` for important interactions.
      Run supported target checks such as `cargo check --workspace --all-targets --target {target-triple} --locked` only for targets known to be supported and installed or explicitly permitted to install.
      Record skipped features, targets, and reasons.
    </Step-6-Validate-Feature-And-Target-Matrix>

    <Step-7-Classify-And-Choose-Batches>
      Classify each candidate as low, medium, or high risk.
      Select the smallest coherent deletion batch.
      Defer high-risk candidates unless explicit approval and evidence permit removal.
      For accidental public reachability, prefer narrowing visibility before deletion when lint evidence supports it and semver impact is acceptable.
    </Step-7-Classify-And-Choose-Batches>

    <Step-8-Remove-Or-Defer>
      For each selected batch:
      - check references with `rg` and rust-analyzer or IDE evidence when available;
      - delete code rather than masking warnings;
      - for unlinked files, verify no references through `mod`, `include!`, `include_str!`, `include_bytes!`, `concat!`, `OUT_DIR`, `#[path]`, `build.rs`, generated-copy steps, docs, examples, benches, tests, or packaging scripts;
      - after edits, run `cargo fmt` and targeted validation for affected crates;
      - if validation fails, revert that batch and record it as deferred with failure evidence.
    </Step-8-Remove-Or-Defer>

    <Step-9-Dependency-Removal-Rules>
      Remove dependencies only when scanner evidence and validation agree.
      Before removing, check use from build scripts, proc macros, tests, examples, benches, docs, generated code, feature gates, target-specific dependency tables, and macro expansion risk.
      After removing, run affected `cargo check`, `cargo test`, and relevant feature or target checks.
    </Step-9-Dependency-Removal-Rules>

    <Step-10-Public-API-Handling>
      Public API is not dead merely because it is unused inside the workspace.
      In default or safe cleanup mode, report public API candidates as deferred.
      In API cleanup mode, compare public API before and after when tooling is available, classify semver impact, and clearly mark breaking changes in the report.
    </Step-10-Public-API-Handling>

    <Step-11-Final-Validation>
      Re-read changed files and inspect `git diff`.
      Run workspace validation appropriate to changed surface, preferably:
      - `cargo fmt --all --check`
      - `cargo check --workspace --all-targets --all-features --locked`
      - `cargo test --workspace --all-features --locked`
      - `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
      - relevant feature and target checks.
      If any verification cannot run, state exactly why and what risk remains.
    </Step-11-Final-Validation>
  </Workflow>

  <Run-Modes>
    <Report-Only>
      Use for scheduled CI, first pass on unknown repositories, failing baselines, unclear API permission, or dirty worktrees that cannot be safely isolated.
      Produce findings only. Do not modify source code.
      Outputs: `dead-code-report.md` and `dead-code-candidates.json` when practical.
    </Report-Only>

    <Safe-Cleanup>
      Use for routine maintenance PRs when deletion is explicitly requested and validation baseline is sufficient.
      Allowed: remove unused private items, imports, variables, dependencies, and confirmed unlinked files; narrow accidental internal visibility; add narrow `#[expect]` only for intentional retained unused code.
      Not allowed: public API deletion by default.
    </Safe-Cleanup>

    <API-Cleanup>
      Use only with explicit API-breaking cleanup approval.
      Compare public API before and after when possible, classify semver impact, and report each public removal, signature change, re-export removal, and feature-gated API change.
    </API-Cleanup>
  </Run-Modes>

  <Output-Report-Contract>
    Always report:
    - mode: report-only, safe cleanup, or API cleanup;
    - workspace root and Rust toolchain;
    - assumptions about public API, features, targets, generated code, and dirty worktree state;
    - changed files and diff summary when source changes were made;
    - removed items with kind, crate, file, evidence, risk, and validation;
    - removed dependencies with crate, dependency section, evidence, and validation;
    - deferred candidates with reason and next step;
    - existing baseline issues;
    - validation commands with pass, fail, or skipped status;
    - skipped checks and why they were skipped;
    - explicit statement that coverage, search, or one scanner alone did not prove dead code.
  </Output-Report-Contract>

  <Candidate-Json-Contract>
    When machine-readable output is useful, write `dead-code-candidates.json` with:
    - `mode`
    - `workspace_root`
    - `toolchain`
    - `candidates`, each containing `item`, `kind`, `crate`, `file`, `line`, `evidence`, `risk`, `action`, `status`, and `defer_reason`.
  </Candidate-Json-Contract>

  <Anti-Patterns-Never-Do>
    - Do not delete code from a failing baseline unless the failure is understood and the deletion is independently safe.
    - Do not remove public API, generated code, FFI, plugin entries, proc macros, migration code, or serialized fields by default.
    - Do not infer unsupported platforms or features are dead because local checks did not build them.
    - Do not install tools, targets, or nightly without explicit permission.
    - Do not perform branch operations without explicit permission.
    - Do not hide unrelated failures or skipped checks.
    - Do not replace deletion work with broad warning suppression.
    - Do not claim proof from one command, coverage, or text search alone.
  </Anti-Patterns-Never-Do>

  <Final-Response-Requirements>
    When reporting to the user, state:
    - whether code was changed or only analyzed;
    - highest-confidence removals or candidates;
    - deferred risky candidates;
    - validation commands and actual results;
    - skipped checks and remaining risk;
    - whether public API removal was allowed or deferred.
  </Final-Response-Requirements>
</Rust-Dead-Code-Removal>
```
