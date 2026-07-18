# ADR-0053: Crates.io Distribution and Custom Source-Available License

- **Status:** Superseded by ADR-0054
- **Date:** 2026-07-11
- **Decision Maker:** Magi Metal
- **Related:** [`LICENSE`](../../LICENSE); [ADR-0001](0001-use-rust-for-the-mvp-runtime.md)
- **Supersedes:** None

## Context

The project is preparing for its first manual crates.io publication. The existing `LICENSE` allowed modification and derivative works, which conflicts with the owner's intended policy: broad lawful use of unmodified software without ownership claims, modification, extension, derivative-work, or downstream-distribution rights.

Publication also creates a distribution contract. crates.io and Cargo infrastructure must be allowed to host and transmit package copies, while recipients must not receive a general redistribution right from that operational exception. The first publication is a later manual action; this decision does not claim that publication has occurred.

The existing `--update` / self-update path is not part of the crates.io distribution model. Cargo installation and reinstall are the update path. GitHub tags and releases remain available as source and release references.

## Decision Drivers

- Permit broad lawful personal, internal, research, production, commercial, and hosted-service use.
- Prohibit ownership claims, misattribution, modification, extensions, derivative works, and redistribution.
- Keep the license explicitly source-available and proprietary, not OSI open source.
- Make crates.io publication technically compatible without granting downstream redistribution rights.
- Use Cargo reinstall as update path and remove `--update` / self-update behavior during implementation.
- Preserve GitHub tags and releases as release references.

## Options Considered

### Option A: Use an OSI-approved open-source license

- Pros: Standard terms and broad ecosystem compatibility.
- Cons: Does not satisfy prohibition on modification, derivative works, and redistribution.

### Option B: Keep current custom license

- Pros: No documentation migration.
- Cons: Explicitly permits modification and derivative works, contrary to intended policy.

### Option C: Adopt a custom owner-retained recipient-use license

- Pros: Matches intended use and restriction boundaries; expressly authorizes crates.io operational distribution.
- Cons: Custom terms require legal review and may limit ecosystem compatibility or enforceability.

## Decision

Chosen: **Adopt the custom owner-retained recipient-use license and use crates.io as the normal package distribution channel**.

`LICENSE` grants use of unmodified software for any lawful purpose, including hosted-service use, while permitting only technically necessary installation/build/runtime copies and reasonable backups. It prohibits ownership claims, misattribution, source or binary modification, extensions, derivative works, republishing, redistribution, sublicensing, assignment, and transfer. Copyright and license notices must remain present.

The license expressly authorizes crates.io, Cargo infrastructure, CDNs, caches, mirrors, and other services acting for crates.io to host, reproduce, cache, transmit, and provide unmodified package copies needed for publication and installation. This is a service authorization only; it grants recipients no right to redistribute, sublicense, transfer, or provide copies to others.

Implementation will remove `--update` and self-update behavior. Users update through Cargo reinstall. GitHub tags and releases remain release references. First crates.io publication remains a later manual operation and must not be represented as completed by this ADR.

## Consequences

- **Positive:** License policy and package distribution behavior are internally consistent.
- **Positive:** Lawful hosted-service use remains available without granting package distribution rights.
- **Positive:** crates.io and its infrastructure have explicit permission to perform required package operations.
- **Negative:** Custom proprietary terms may reduce compatibility with tools, contributors, and downstream packaging expectations.
- **Negative:** Legal enforceability, jurisdictional effects, and interpretation require qualified legal review.
- **Follow-on constraints:** Implementation must keep package contents unmodified, preserve notices, remove `--update` / self-update, and avoid claiming publication before manual release completion.

## Implementation Impact

- **Repository metadata:** Set package license metadata and documentation references to the finalized custom license during implementation; do not label project open source.
- **CLI:** Remove `--update` and self-update code paths. Cargo reinstall is supported update path.
- **Release:** Retain GitHub tags and releases. Perform first crates.io publication manually later; never publish as part of this documentation change.
- **Migration/ops:** No migration or credential access. Verify crates.io package contents and license presentation before manual publication.

## Verification

- **Automated:** Not run in document-authoring mode. Implementation phase must run focused consistency checks and repository validation after code and metadata changes.
- **Manual:** Read `LICENSE` clause by clause; confirm crates.io authorization does not grant recipient redistribution; confirm ADR index status and number; confirm no document states that publication already occurred.

## Notes

This ADR records policy and distribution architecture, not legal advice. Obtain qualified legal review before relying on custom terms or publishing. Any future change to modification, redistribution, ownership, or package-channel rights requires a new ADR or superseding decision.

- 2026-07-11: Accepted; establishes custom source-available licensing and crates.io distribution policy for later manual first publication.
- 2026-07-18: Superseded by ADR-0054; the custom license policy is replaced by Apache License 2.0 with Commons Clause.
