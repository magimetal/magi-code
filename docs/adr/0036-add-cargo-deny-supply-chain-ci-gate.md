# ADR-0036: Add Cargo-Deny Supply-Chain CI Gate

- **Status:** Accepted
- **Date:** 2026-06-13
- **Decision Maker:** Magi Metal
- **Related:** [src audit recommended-order repair plan](../plans/src-audit-recommended-order-repairs.md); [CI workflow](../../.github/workflows/ci.yml); [ADR-0039: Defer Cargo-Vet Adoption](0039-defer-cargo-vet-adoption.md)
- **Supersedes:** None

## Context

`magi-code` CI currently runs Rust formatting, compile checks, tests, clippy, and pull-request SemVer checks. That catches source correctness and public API compatibility regressions, but it does not fail pull requests for RustSec advisories, untrusted dependency sources, license policy drift, or intentionally banned dependency patterns.

The approved `src` audit repair plan includes a supply-chain repair task that will add a root `deny.toml` policy and wire `cargo deny check` into `.github/workflows/ci.yml`. This decision records the CI pipeline change before implementation because it structurally changes build/test/deploy validation and introduces a repository supply-chain policy gate.

This decision is limited to repository supply-chain validation. It does not change runtime behavior, provider transports, auth handling, dependency versions, lockfile contents, release packaging, or source access boundaries.

## Decision Drivers

- Add automated supply-chain coverage for advisories, source trust, licenses, and banned dependency patterns.
- Keep policy minimal and maintainable so CI blocks concrete risks without speculative dependency churn.
- Make gate as strict as the current dependency graph allows.
- Keep implementation compatible with existing GitHub Actions CI and stable Rust toolchain setup.
- Avoid replacing dependencies unless the gate exposes a high-confidence advisory, source, or license issue.
- Preserve local developer flow by using the same command CI runs: `cargo deny check`.

## Options Considered

### Option A: Keep existing CI without supply-chain gate

- Pros: No new CI installation step; no new policy file; zero chance of initial policy tuning failures.
- Cons: Advisories, disallowed sources, license drift, and banned dependency patterns remain invisible until manual review; audit repair plan Task 5 remains unimplemented.

### Option B: Add advisory-only checking with `cargo audit`

- Pros: Smaller tool scope; focused RustSec advisory coverage.
- Cons: Does not cover licenses, sources, or bans; would require separate tooling or manual review for the rest of the supply-chain objective.

### Option C: Add a minimal `cargo-deny` policy and CI gate

- Pros: One established Rust tool covers advisories, sources, licenses, and bans; repository policy is explicit in `deny.toml`; local and CI verification share one command.
- Cons: Adds a CI install step; initial policy may need targeted comments or exceptions for current graph realities.

## Decision

Chosen: **Add a minimal `cargo-deny` policy and CI gate**.

Add root `deny.toml` and run `cargo deny check` from the existing Rust checks job in `.github/workflows/ci.yml` after checkout/toolchain setup. CI installs the tool with `cargo install cargo-deny --locked` so the repository does not need to commit a new binary or change runtime dependencies.

Policy scope must include, at minimum:

- RustSec advisories.
- Allowed registry/source rules.
- License rules as strict as the current dependency graph allows.
- Bans/duplicate-risk rules as strict as the current dependency graph allows.

Do not add broad skip or allow entries without reason comments. Do not replace dependencies during the supply-chain gate task unless `cargo deny check` reports a high-confidence advisory, source, or license issue that must be repaired for the gate to pass.

## Consequences

- **Positive:** Pull requests and pushes fail when dependency advisories, untrusted sources, disallowed licenses, or banned dependency patterns violate repository policy.
- **Positive:** Supply-chain expectations become durable repository policy instead of one-off manual audit notes.
- **Positive:** Local verification and CI use the same command, reducing mismatch between developer and GitHub Actions results.
- **Negative:** CI spends extra time installing and running `cargo-deny`.
- **Negative:** Policy changes become required when the dependency graph changes in ways that affect advisories, licenses, sources, or bans.
- **Follow-on constraints:** Future dependency additions must pass `cargo deny check`; exceptions must be narrow, documented, and tied to current graph evidence.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API service.
- **apps/web:** Not applicable; no web app is involved.
- **packages/shared:** Not applicable as named; the relevant shared contract is repository-wide CI validation.
- **packages/utils:** Not applicable; no runtime utility module is required.
- **Migration/ops:** Add root `deny.toml`. Update `.github/workflows/ci.yml` Rust checks to install `cargo-deny` with `cargo install cargo-deny --locked` and run `cargo deny check`. No runtime migration, config migration, lockfile edit, or release behavior change is implied by this ADR.

Expected source and documentation impact:

- `deny.toml`: define advisory, source, license, and bans policy for current dependency graph.
- `.github/workflows/ci.yml`: add cargo-deny install/check steps to the Rust checks job.
- `docs/plans/src-audit-recommended-order-repairs.md`: Task 5 remains the implementation handoff for this ADR.

## Verification

- **Automated:** `cargo deny check` passes locally after `deny.toml` is added, when `cargo-deny` is installed.
- **Automated:** CI Rust checks install `cargo-deny` with `cargo install cargo-deny --locked` and run `cargo deny check`.
- **Automated:** Existing baseline checks still pass: `cargo fmt --check`, `cargo check`, `cargo test`, and `cargo clippy --all-targets --all-features -- -D warnings`.
- **Manual:** Read `.github/workflows/ci.yml` and confirm the Rust checks job contains the cargo-deny install and check steps.
- **Manual:** Read `deny.toml` and confirm any allow/skip entries have reason comments tied to current dependency graph evidence.

## Notes

This ADR records the policy and CI gate only. The implementation task must keep release build behavior unchanged and must not perform speculative dependency replacement. If `cargo-deny` reports a concrete issue, repair should be narrow and evidence-backed. ADR-0039 records the separate decision to defer `cargo-vet` adoption rather than adding empty provenance metadata.

Native/build-script/proc-macro and pre-release dependency review remains documented policy, not an automated `cargo-deny` lint: observed `cargo-deny 0.19.8` config supports advisories, licenses, bans, and sources but has no dedicated lint for build-script/native-link/proc-macro crates or SemVer pre-release versions. `deny.toml` therefore documents accepted current surfaces and relies on deny-level source/advisory/yanked/license checks plus wildcard denial to catch concrete supply-chain drift.

## Status History

- 2026-06-13: Accepted
