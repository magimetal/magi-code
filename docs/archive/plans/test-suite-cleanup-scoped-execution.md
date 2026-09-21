# Test-suite cleanup and scoped execution plan

## Objective
Remove demonstrably redundant or no-value tests without reducing meaningful coverage, then make local and CI test execution faster through measured scope separation. Preserve security, persistence, cancellation, concurrency, redaction, trust-boundary, CLI, replay, provider-routing, cwd/root, hooks, MCP, and regression coverage.

## Evidence baseline

- **Observed:** `/Users/magimetal/.herdr/worktrees/magi-code/worktree-silver-stone-1937/Cargo.toml` is one Rust 2024 application package with one library target and one binary target. It has no `[features]` section; default capabilities are intentionally unconditional (lines 20-23).
- **Observed:** `/Users/magimetal/.herdr/worktrees/magi-code/worktree-silver-stone-1937/.github/workflows/ci.yml` runs one root `cargo test --locked` command, then eval tests in the same Rust job (lines 19-26). No scoped test jobs exist.
- **Observed:** source test inventory contains 2,877 `#[test]` attributes across `src`, `tests`, and `evals`; `cargo test --quiet -- --list` reported 2,782 root-package test entries, including 17 ignored tests. Counts differ because attribute counting includes nested/target-specific inventory and eval tests are separate.
- **Observed:** root `time cargo test --quiet` took 48.46 seconds wall time and failed 2 of 2,771 executed library tests (2,752 passed, 17 ignored): `mcp::http::tests::oauth_http_proactively_refreshes_expired_token` at `src/mcp/http.rs:1793-1816`, and `model_catalog::tests::aggregated_catalog_preserves_order_with_mixed_custom_success_and_failure` at `src/model_catalog_tests.rs:536-538`.
- **Observed:** `cargo test --quiet --test foundation` passed 2 tests in effectively 0 seconds. `cargo test --quiet --test cli_smoke` took 3.06 seconds wall time and failed `print_mode_streams_and_persists_session_with_local_provider`; its local fixture read at `tests/cli_smoke.rs:478-490` received `WouldBlock` and the server join failed at line 331.
- **Observed:** focused timings on this worktree: `agent::tests` 6.11s wall/138 tests, `providers` 1.51s/299 tests, `tools` 31.23s/417 tests, `tui` 9.56s/790 tests, `mcp` 1.84s/135 tests, `config` 1.49s/195 tests, `sessions` 15.01s/156 tests, and `context` 31.63s/192 tests. These timings show useful local scopes and identify `tools`, `context`, and `sessions` as expensive partitions; they do not prove CI wall-time impact.
- **Observed:** eval crate listing reports 91 non-ignored test entries. `time cargo test --manifest-path evals/magi-code-evals/Cargo.toml --quiet -- --list` took 21.55s wall time because it builds a separate crate. Root CI invokes eval tests separately, but does not expose narrower eval test commands.
- **Observed:** ignored tests are explicitly diagnostic/profiling or live-credential tests in `src/context/tests/cache.rs`, `src/tui/render/activity.rs`, `src/providers/openai/tests.rs`, `src/test_support/profile_harness.rs`, and `evals/magi-code-evals/tests/live_anthropic.rs` plus the ignored Codex smoke. They are not default-suite waste and must remain opt-in unless a separate policy says otherwise.

## Value rules

Classify each test before editing:

1. **Retain:** protects a listed safety, persistence, concurrency, cancellation, provider, protocol, CLI, session, hook, MCP, or regression contract; exercises a distinct boundary; or is the only external/public API evidence.
2. **Merge:** assertions overlap, but one test has a unique contract assertion worth preserving. Move unique assertion into retained test, then delete duplicate.
3. **Delete:** exact duplicate, obsolete contract proven absent from current source/docs, test-only count/assertion with no behavior value after replacement, or test that cannot fail for a meaningful behavior. Deletion requires replacement test/path evidence or explicit proof no contract remains.
4. **Split/relocate only for execution scope:** do not move tests merely to reduce file size. Preserve module paths or use explicit `#[path]` wiring when filters or private access depend on current topology.
5. **Never delete based on low line count, simple fixture, coverage percentage, or current pass status alone. Coverage is supporting evidence, not proof.

## Ordered implementation tasks

### 1. Repair and stabilize baseline failures before deletion

- **What:** Reproduce each root failure independently, determine whether it is a test fixture race, shared-state leak, timeout/transport issue, or production regression, and repair only the relevant test seam/fixture or production behavior. Repeat `cli_smoke` enough times to establish whether its `WouldBlock` failure is flaky.
- **Where:** `src/mcp/http.rs::tests::oauth_http_proactively_refreshes_expired_token`; `src/model_catalog_tests.rs::aggregated_catalog_preserves_order_with_mixed_custom_success_and_failure`; `tests/cli_smoke.rs::start_local_sse_server`, `read_http_request`, and `print_mode_streams_and_persists_session_with_local_provider`.
- **Why:** A cleanup baseline must be green and deterministic. Deleting tests while failures exist could hide regressions or misclassify fixture failures as worthless coverage.
- **Acceptance criteria:** Each failure has a recorded cause. Root `cargo test --quiet` passes with no unexpected ignored-test count change. `cargo test --quiet --test cli_smoke` passes repeatedly (minimum 10 consecutive runs) without credential or network dependence. MCP/model catalog tests remain meaningful and assert their existing contracts.
- **Guardrails:** Do not weaken assertions, increase timeouts blindly, add `#[ignore]`, remove the expired-token/catalog error-path tests, or replace local protocol fixtures with live services. Keep secrets redacted.
- **Verification:** `cargo test --quiet mcp::http::tests::oauth_http_proactively_refreshes_expired_token`; `cargo test --quiet model_catalog::tests::aggregated_catalog_preserves_order_with_mixed_custom_success_and_failure`; `for i in $(seq 1 10); do cargo test --quiet --test cli_smoke || exit 1; done`; `cargo test --quiet`.

### 2. Remove two high-confidence redundant test cases

- **What:** Merge `supported_session_api_inventory_is_explicit` into `public_api_exposes_runtime_entrypoint_and_kept_data_contracts` by retaining its `Session::id()` assertion in the first test, then delete the second test. In evals, delete `synthetic_artifacts_pass_all_remaining_tool_cases`; retain `all_tool_case_dirs_parse_and_score_with_synthetic_artifacts`, which covers all 16 tool directories including the 13 `NEW_TOOL_DIRS` cases used by the deleted test.
- **Where:** `tests/foundation.rs:8-47`; `evals/magi-code-evals/tests/all_tool_cases.rs:29-104,138-165`.
- **Why:** The foundation tests open the same session contract twice; the second adds only an ID assertion. The eval positive test iterates the exact same 13 directories and same `SyntheticAllToolAgent` as the all-tool positive test, while the retained test additionally covers `bash`, `read`, and `web_search`. Removing duplicates cuts execution and maintenance without removing a unique behavior assertion.
- **Acceptance criteria:** Foundation has one test covering entrypoint/data contracts and session ID/title behavior. Eval positive synthetic scoring has one all-tool test with assertions for all 16 directories and total 75 cases. Negative scoring (`wrong_tool_artifacts_fail_remaining_tool_scoring`) and case-count/schema guard (`remaining_tool_case_dirs_parse`) remain. No retained test references deleted-only helpers.
- **Guardrails:** Do not remove `supported_session_api_inventory`'s ID assertion without moving it. Do not remove the negative scorer, case-count guard, or any tool case fixture. Do not infer duplication from names alone for other tests.
- **Verification:** `cargo test --quiet --test foundation`; `cargo test --manifest-path evals/magi-code-evals/Cargo.toml --quiet --test all_tool_cases`; `cargo test --manifest-path evals/magi-code-evals/Cargo.toml --quiet`; compare pre/post `cargo test -- --list` counts and confirm only intended tests disappear.

### 3. Complete evidence-backed candidate audit for remaining tests

- **What:** Build a machine-readable inventory of test names, owning file/module, ignored status, fixture dependencies, external process/network use, and assertion categories. For each candidate, map implementation branches and replacement tests. Review duplicate candidates in the largest test-bearing files first, then all remaining modules. Record decisions in the plan implementation PR or a concise test inventory artifact only if needed by the implementer.
- **Where:** all `#[cfg(test)]` modules under `src/`, `src/test_support/`; `tests/foundation.rs`; `tests/cli_smoke.rs`; `evals/magi-code-evals/src/**`; `evals/magi-code-evals/tests/**`; fixtures under `evals/magi-code-evals/cases/**`; scripts and CI test commands.
- **Why:** Current inventory shows large inline test sections, but size is not evidence of low value. A branch/assertion map prevents accidental deletion of security and lifecycle coverage.
- **Acceptance criteria:** Every proposed deletion has exact path, test name, reason, replacement path or obsolete-contract proof, risk, and focused verification. Candidate list explicitly marks no-delete protected domains: auth/secret handling, path/root/symlink safety, persistence/replay, cancellation/concurrency, redaction, provider routing/body shape/stream parsing, hooks, MCP validation, CLI exit/output contracts, and regression tests. Tests with external network/credentials are separated from deterministic tests.
- **Guardrails:** Do not use coverage percentage as deletion proof. Do not delete tests only because assertions are repetitive when they cover distinct boundary values. Do not remove ignored profiling/live tests as part of default-suite cleanup. Do not modify production code during audit.
- **Verification:** Use read-only discovery and `cargo test -- --list`; inspect `cargo test --doc -- --list` if doctests exist; run `cargo test --locked --no-run` and targeted filters while collecting names/timings. Use existing duplicate configs (`dupes.toml`, `.jscpd.json`) only as leads, not deletion proof.

### 4. Add scoped local test commands and CI partitions

- **What:** Replace monolithic test invocation with explicit deterministic partitions: root library tests, root integration test `foundation`, root integration test `cli_smoke`, and eval crate tests. Add documented focused commands for ownership domains (`agent`, `providers`, `tools`, `tui`, `mcp`, `config`, `sessions`, `context`) using Cargo filters. Measure serial versus parallel CI job wall time before choosing parallelism.
- **Where:** `.github/workflows/ci.yml`; root `README.md` maintainer/test guidance or a focused maintainer document if an existing location is preferred; no new dependency or Cargo feature.
- **Why:** `cargo test --lib <filter>` gives fast local feedback, while integration tests and evals are separate executable targets/crates. CI currently hides this topology behind one root command and one eval command, making scoped reruns harder and allowing a flaky integration fixture to obscure unit results.
- **Acceptance criteria:** CI still runs complete root tests, complete eval tests, clippy all targets/features, format, check, deny, and dependency inventory. CI exposes separate logs/status for library, `foundation`, `cli_smoke`, and eval tests. Local documentation lists exact commands and explains that `--lib` excludes integration tests. Any parallel matrix is adopted only if measured wall time improves without exceeding repository runner/resource limits.
- **Guardrails:** Do not add `cargo-nextest`, custom test framework, feature matrix, or new binary target without separate necessity evidence. Do not omit doctests, integration tests, ignored-test accounting, or eval tests. Do not run credentialed/live tests in default CI. Preserve `--locked` and Rust 1.88.0 compatibility.
- **Verification:** `cargo fmt --check`; `cargo check --locked`; `cargo test --locked --lib`; `cargo test --locked --test foundation`; `cargo test --locked --test cli_smoke`; `cargo test --manifest-path evals/magi-code-evals/Cargo.toml --locked`; `cargo clippy --locked --all-targets --all-features -- -D warnings`; `cargo deny check --hide-inclusion-graph`; compare timed pre/post CI-equivalent commands.

### 5. Validate cleanup impact and rollback

- **What:** Compare pre/post test names, pass/fail/ignored counts, elapsed times, and focused-domain coverage. Review the final diff for deleted fixtures/helpers and unintended production changes. If a retained contract loses unique assertion coverage, restore the test or assertion before merge.
- **Where:** changed test files, `.github/workflows/ci.yml`, documentation, and any test inventory artifact.
- **Why:** The objective is faster scoped execution without meaningful coverage loss; validation must prove both halves.
- **Acceptance criteria:** Full deterministic suites pass; only approved redundant tests are deleted; protected-domain tests remain present and green; default test command does not execute live credentials/network tests; measured scoped commands are documented; rollback is a single revert of the cleanup/CI/documentation commit with no data migration or production-state impact.
- **Guardrails:** No broad test renaming that destroys useful Cargo filters. No assertion weakening to make baseline green. No secret output in logs or fixtures.
- **Verification:** `git diff --check`; `cargo test --locked -- --list`; `cargo test --locked --lib`; both root integration targets; eval test command; CI-equivalent clippy/check/deny commands; repeat `cli_smoke` 10 times after final changes.

## Expected optimization strategy

1. Immediate local path: use `cargo test --lib <module>::` for implementation work; run only affected integration target when CLI behavior changes.
2. Root CI separation: compile/run library, `foundation`, and `cli_smoke` as named targets so failures and timings are isolated. Keep complete coverage.
3. Eval separation: retain eval crate as its own command/job; expose per-test-target commands for tool-case, provider-adapter, and fixture-loader work. Do not run live tests by default.
4. Avoid speculative profile/feature changes. The package has no features and explicitly documents unconditional capabilities; compile-time optimization needs separate measurement.
5. Use measured parallelism only after baseline and post-change timings. Cargo's default test threading is retained unless a specific serialized fixture is proven responsible for flakes.

## Risks and controls

- **Flaky local HTTP fixtures:** high risk, evidenced by `WouldBlock` in `cli_smoke`; stabilize before cleanup and repeat 10 times.
- **Inter-test shared state/parallelism:** medium risk, evidenced by full-suite MCP/model failures while focused `mcp` passes; inspect env locks, ports, caches, and test ordering before changing test threads.
- **Over-deletion of security/lifecycle tests:** high impact; require branch/assertion mapping and protected-domain checklist.
- **CI wall-time regression from duplicated compilation:** medium risk; measure serial versus partitioned jobs and keep compilation reuse/cache behavior visible.
- **Eval positive-test consolidation hiding case coverage:** medium risk; retain all-tool total/count assertions and negative scorer.
- **Historical/outdated documentation:** low-to-medium risk; treat source, CI, README, and tests as authoritative over `docs/plans` history.

## Documentation decision

Skipped PRD, RFC, and ADR. This is maintenance cleanup and test-execution organization inside the existing synchronous Rust application. No new user-facing capability, public protocol, persistence format, dependency, or runtime architecture is proposed. Update README/maintainer test guidance only if scoped commands become supported workflow.

## Completion gate

Implementation evidence below records completion of approved deletions, scoped-filter verification, and timing comparison. No additional test deletion is approved without new evidence.

## Implementation evidence

### Candidate audit and decisions

Candidate generation was intentionally narrow: read-only duplicate leads from existing duplicate-detection configuration and the approved cleanup task were cross-checked against test names, source branches, assertions, fixtures, and replacement paths. Manual review then evaluated only candidates with concrete overlap evidence; this record does not claim exhaustive per-test semantic analysis of every retained test.

| Exact candidate path/name | Protected-domain class | Unique branch/assertion | Replacement or overlap evidence | Helper/fixture dependency status | Decision |
| --- | --- | --- | --- | --- | --- |
| `tests/foundation.rs::supported_session_api_inventory_is_explicit` | Public API; session contract | Only unique assertion was `Session::id()` for `safe-session`; title behavior overlapped. | `tests/foundation.rs::public_api_exposes_runtime_entrypoint_and_kept_data_contracts` retains same `SessionManager::open("safe-session")`, `Session::id()`, and title assertions. | No deleted-only helper or fixture; imports remain used by retained test. | Delete after merge. |
| `evals/magi-code-evals/tests/all_tool_cases.rs::synthetic_artifacts_pass_all_remaining_tool_cases` | Eval tool scoring; fixture-driven tool behavior | Iterates `NEW_TOOL_DIRS` (13 directories) and asserts each synthetic summary passes. | `all_tool_case_dirs_parse_and_score_with_synthetic_artifacts` uses same `SyntheticAllToolAgent` and covers those exact 13 directories plus `bash`, `read`, and `web_search`; asserts all pass and total 75. `wrong_tool_artifacts_fail_remaining_tool_scoring` and `remaining_tool_case_dirs_parse` remain. | `SyntheticAllToolAgent` is shared by retained test; no deleted-only helper or fixture. | Delete. |

Remaining tests in protected domains were review scope, not deletion candidates: no exact path/name, unique-branch map, and replacement evidence met deletion threshold. Auth/secret, path/root/symlink, persistence/replay, cancellation/concurrency, redaction, provider routing/body/stream, hooks, MCP validation, CLI output/exit, and regression tests remain retained. Ignored profiling and live-credential tests remain opt-in. External-network and credential boundaries remain protected; deterministic fixture repairs did not remove assertions.

### Filter and timing evidence

Cargo filter matching is substring-based. `cargo test --locked --lib <filter> -- --list` reported: `agent::` 246, `providers::` 295, `tools::` 344, `tui::` 777, `mcp::` 109, `config::` 168, `sessions::` 141, and `context::` 122. These are convenience scopes, not ownership-exact. Known overlaps: `mcp::` includes 3 `cli::mcp` tests; `sessions::` includes 50 `cli`/`tui` tests; `context::` includes 32 `agent` prompt-context tests. Counts identify selected test names, not coverage.

On this warm macOS worktree, root `cargo test --locked --quiet` completed in **66.96 s real time**: 2,754 passed, 0 failed, 17 ignored in the library, then 0, 9, 1, and 0 tests for the remaining root targets. The measured CI-equivalent serial partition (`--lib`, `foundation`, `cli_smoke`, `--doc`) took **95.04 s real time** and passed: library 2,754 passed/17 ignored, then 1, 9, and 0 tests. The binary target is now separately covered; `cargo test --locked --quiet --bin magi-code` passed with 0 tests. A prior aggregate attempt exposed one intermittent `subagents::tests::stalled_child_scheduler_drains_worker_before_returning` timeout; focused rerun and subsequent aggregate passed. This is local macOS evidence, not an Ubuntu CI forecast; serial partitions remain for failure isolation and scoped reruns, not speed claims. Repeated Cargo invocations add process and test-binary startup cost, so parallel CI is not justified by this measurement.
