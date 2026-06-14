# ADR-0039: Defer Cargo-Vet Adoption

- **Status:** Accepted
- **Date:** 2026-06-14
- **Decision Maker:** Magi Metal
- **Related:** [Issue #118](https://github.com/magimetal/magi-code/issues/118); [ADR-0036](0036-add-cargo-deny-supply-chain-ci-gate.md); [CI workflow](../../.github/workflows/ci.yml); [cargo-deny policy](../../deny.toml)
- **Supersedes:** None

## Context

Issue #118 requires the repository to either adopt `cargo-vet` provenance/review control or record an explicit tracked decision not to adopt it yet. The current supply-chain hardening work pins `cargo-deny` in CI and changes duplicate dependency policy from warning-only to fail-by-default with exact documented exceptions.

`cargo-vet` would add a separate review/provenance metadata workflow under repository control. That metadata would need initial audits, trusted imports, recurring maintenance when dependencies change, and review expectations that are not yet established for this solo-maintainer CLI project.

## Decision Drivers

- Keep current issue scope focused on reproducible CI supply-chain checks that can pass from the current dependency graph.
- Avoid creating empty or misleading `cargo-vet` metadata that appears adopted without real audits.
- Preserve a durable decision trail so future supply-chain work can revisit provenance review intentionally.
- Keep local and CI verification simple: pinned `cargo-deny` plus root `deny.toml` policy.

## Options Considered

### Option A: Adopt `cargo-vet` immediately

- Pros: Adds explicit third-party audit/provenance workflow; can track reviewed dependency versions.
- Cons: Requires meaningful initial audits/imports and ongoing review maintenance; empty metadata would overstate actual review coverage.

### Option B: Defer `cargo-vet` and track the decision in an ADR

- Pros: Satisfies issue #118 without false adoption claims; leaves current hardening reproducible through pinned `cargo-deny`; creates a clear revisit point.
- Cons: Dependency provenance review remains manual and outside CI until a later adoption decision.

### Option C: Ignore `cargo-vet` for now without a tracked decision

- Pros: No extra documentation work.
- Cons: Leaves issue #118 acceptance incomplete and future maintainers without rationale.

## Decision

Chosen: **Defer `cargo-vet` and track the decision in an ADR**.

Do not add `cargo-vet` metadata, CI steps, or adoption claims in this issue. Use ADR-0036 plus root `deny.toml` for the active automated supply-chain gate, and revisit `cargo-vet` when the project is ready to maintain real audit/provenance metadata.

## Consequences

- **Positive:** CI supply-chain checks remain reproducible and enforceable through pinned `cargo-deny` without adding hollow provenance metadata.
- **Positive:** Future `cargo-vet` adoption has a clear rationale and revisit path instead of an implicit omission.
- **Negative:** `cargo-vet` audit coverage is not available yet.
- **Follow-on constraints:** Do not claim `cargo-vet` adoption until metadata and verification are added. Future dependency review work should either implement real `cargo-vet` metadata or update this ADR with a superseding decision.

## Implementation Impact

- **apps/api:** Not applicable; `magi-code` is a local CLI project, not an API service.
- **apps/web:** Not applicable; no web app is involved.
- **packages/shared:** Not applicable; the relevant contract is repository supply-chain governance.
- **packages/utils:** Not applicable; no runtime utility module is required.
- **Migration/ops:** No `supply-chain/` metadata, `cargo vet` CI step, or lockfile change. Existing CI continues to run pinned `cargo-deny` and `cargo deny check --hide-inclusion-graph`.

## Verification

- **Automated:** `cargo deny check --hide-inclusion-graph` passes with the pinned-policy-compatible `deny.toml`.
- **Automated:** Search confirms no `cargo vet` CI step or cargo-vet metadata was added for this issue.
- **Manual:** Read `docs/adr/README.md` and confirm ADR-0039 is indexed.
- **Manual:** Read ADR-0036 and ADR-0039 to confirm the active cargo-deny gate and deferred cargo-vet decision are cross-linked.

## Notes

Revisit cargo-vet when dependency-review workflow becomes durable enough to keep audit metadata current. A future adoption should include real metadata, clear reviewer expectations, and CI/local verification using `cargo vet`.

## Status History

- 2026-06-14: Accepted
