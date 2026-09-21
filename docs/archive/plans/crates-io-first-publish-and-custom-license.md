# Plan: Apache-2.0 Plus Commons Clause License Migration

## Objective

Replace current custom no-modification/no-redistribution terms with Apache License 2.0 plus Commons Clause restriction. Permit modification, identified modifications, attribution/license retention, free redistribution, free sublicensing, and internal commercial use when required notices are retained. Prohibit selling or offering `magi-code` itself as a paid product/service whose value derives entirely or substantially from its functionality. Do not publish during implementation.

## Status and evidence

- **Implemented:** `LICENSE` now contains official Apache License 2.0 text followed by the Commons Clause condition, with project attribution fields populated for `magi-code`.
- **Implemented:** `ADR-0054` supersedes `ADR-0053`; the ADR index records both statuses.
- **Implemented:** `Cargo.toml` retains `license-file = "LICENSE"` and has no combined SPDX `license` field or `publish = false`.
- **Implemented:** README, changelog, release guidance, and active package references describe Apache License 2.0 plus Commons Clause as source-available and non-OSI.
- **Observed:** Current crates.io preparation is uncommitted and touches package metadata, README, release docs, changelog, updater removal, and generated/documentation files.
- **Observed:** Cargo package/archive gates remain non-publishing checks; no `cargo publish` is permitted during implementation.
- **Unknown:** crates.io's final registry presentation of a combined Apache text plus Commons Clause addendum must be confirmed by a later operator after legal/business approval; no SPDX expression is invented.

## Documentation decisions

- **PRD:** Skip. This is licensing, packaging, and governance correction, not a new product surface.
- **ADR:** Required. Create a new accepted ADR through the ADR workflow, superseding ADR-0053; preserve ADR-0053 and update `docs/adr/README.md`.
- **RFC:** Skip. Owner confirmed policy and selected established Apache-2.0 plus Commons Clause formulation. Stop for an RFC only if legal/package research reveals competing viable formulations requiring approval.
- **Legal posture:** Include no legal advice claim. State that adoption requires owner/legal approval of exact combined text and that Commons Clause means resulting license is not OSI open source.

## Execution sequence

### 1. Confirm and source exact license text

- **What:** Replace custom text with the unmodified official Apache License 2.0 text from `https://www.apache.org/licenses/LICENSE-2.0.txt`, followed by the official Commons Clause addendum from `https://commonsclause.com/`; add copyright/attribution notice and a short clear combination label.
- **Where:** `LICENSE`.
- **Why:** Established text reduces custom wording risk while Commons Clause supplies requested commercial-product restriction.
- **Acceptance:** Apache text matches official version 2.0 source; Commons Clause text matches official source; attribution, license, modification, and Commons Clause notices remain; text permits modification, free redistribution, and free sublicensing, plus internal commercial use, while restricting paid sale or paid offering of magi-code itself or a product/service whose value derives entirely or substantially from its functionality.
- **Guardrails:** Do not call result plain Apache-2.0, OSI open source, or legal advice. Do not alter official license wording to add project-specific restrictions inside Apache terms. Do not claim Commons Clause permits restrictions beyond its exact text.
- **Verification:** Compare `LICENSE` against both official source URLs; manually review clause interaction and record owner/legal approval as an implementation prerequisite.

### 2. Supersede conflicting governance record

- **What:** Create next sequential ADR, expected `docs/adr/0054-apache-2-0-plus-commons-clause-license.md`, and mark ADR-0053 `Superseded by ADR-0054` with status history. Update index.
- **Where:** `docs/adr/0053-crates-io-distribution-and-custom-source-available-license.md`, new ADR, `docs/adr/README.md`.
- **Why:** Durable license and distribution policy changed materially; stale ADR would misstate rights.
- **Acceptance:** New ADR records policy boundaries, Apache/Commons sources, non-OSI status, Cargo metadata choice, crates.io distribution implications, alternatives, consequences, and no-publish boundary. Old ADR remains intact except lifecycle status/history; index has both records and correct statuses.
- **Guardrails:** Do not delete ADR-0053 or rewrite its historical decision. Do not create a PRD or RFC unless unresolved options emerge.
- **Verification:** Read new ADR against `docs/adr/0000-template.md` and rubric; scan repository for active references presenting ADR-0053 policy as current.

### 3. Align Cargo package metadata and dependency-license policy

- **What:** Keep `license-file = "LICENSE"` unless `cargo metadata`/package checks require a supported alternative. Do not set `license = "Apache-2.0"` for combined terms. Review `deny.toml` comments/private-package handling and dependency license allowlist without weakening third-party checks.
- **Where:** `Cargo.toml`, `deny.toml`.
- **Why:** Cargo metadata must not falsely represent the package as Apache-only, while dependency audits must remain accurate.
- **Acceptance:** Metadata points to included `LICENSE`; no inaccurate SPDX expression or `publish = false`; `cargo metadata --format-version 1` reports expected license-file metadata; cargo-deny continues checking dependency licenses and any changed `LicenseRef` treatment is explicit.
- **Guardrails:** No dependency, lockfile, runtime, or source changes. Do not add a fake SPDX identifier for Apache-plus-Commons. Do not hide dependency findings with broad `ignore` changes.
- **Verification:** `cargo metadata --format-version 1`; `cargo package --list`; `cargo package --locked`; `cargo deny check licenses` if configured/available.

### 4. Align user-facing and release documentation

- **What:** Replace custom-license summaries, badges, install rights, and release guidance with precise combined-license language. Explain allowed modification, free redistribution, free sublicensing, and internal commercial use with required notices; explain prohibited paid sale or paid offering of magi-code itself or a product/service whose value derives entirely or substantially from its functionality. Preserve crates.io-first preparation and manual no-publish boundary.
- **Where:** `README.md`, `CHANGELOG.md`, `docs/release.md`, `docs/features/installation-and-updates.md`, `docs/features/security.md`, `docs/features/troubleshooting.md`, and any active license references found by scan.
- **Why:** Current docs promise the opposite rights and call the project custom proprietary; users and registry metadata must receive one consistent policy.
- **Acceptance:** No active doc calls result plain Apache-2.0 or OSI open source; no active doc says modification/redistribution is forbidden; badge/title and links identify Apache 2.0 plus Commons Clause; changelog records migration and ADR; release checklist says `cargo publish` remains later operator action only.
- **Guardrails:** Do not describe internal commercial use as prohibited. Do not imply publication occurred. Do not alter unrelated historical release entries except correcting clearly active/stale policy text.
- **Verification:** Case-insensitive scans for `custom`, `proprietary`, `source-available`, `not open source`, `modify`, `redistribut`, `sublicens`, `Apache-2.0`, `Commons Clause`; reconcile every active occurrence.

### 5. Audit package contents and preserve current unrelated work

- **What:** Inspect crate archive and current diff; ensure `LICENSE`, README, source, prompts, and required runtime assets remain included, with no credentials/private fixtures. Separate license migration edits from existing crates.io/updater work.
- **Where:** `Cargo.toml` include list, generated `target/package/*.crate`, repository root, current working tree.
- **Why:** License migration must not break packaged runtime or overwrite unrelated uncommitted changes.
- **Acceptance:** Package contains complete license text and required assets; archive has no secrets; diff contains only requested license/documentation/metadata/governance changes plus already-present unrelated work preserved.
- **Guardrails:** No `cargo publish`; no credential reads; no reset, stash, checkout, or destructive cleanup; do not remove unrelated uncommitted files.
- **Verification:** `cargo package --list`; `cargo package --locked`; inspect archive in temporary location; `git diff --check`; `git status --short`.

### 6. Final non-publishing gate

- **What:** Run metadata, package, reference, and normal Rust checks after implementation. Use dry-run publication only for validation.
- **Where:** Repository root and temporary package-install directory.
- **Why:** Proves license metadata, package contents, documentation, and existing application behavior remain coherent.
- **Acceptance:** All applicable checks pass; package license is inspectable; no stale contradictory policy remains; no publish occurred.
- **Guardrails:** `cargo publish` forbidden. `cargo publish --dry-run --locked` allowed only as non-publishing verification; never pass token flags or inspect Cargo credentials.
- **Verification:** `cargo fmt --check`; `cargo check --locked`; `cargo test --quiet --locked`; `cargo clippy --locked -- -D warnings`; `cargo metadata --format-version 1`; `cargo package --list`; `cargo package --locked`; `cargo publish --dry-run --locked`; license/reference scans; packaged `magi-code --help` and `--version` smoke check.

## Risks and controls

- **High — license interaction:** Apache permissions and Commons Clause restriction can be misdescribed or internally contradicted. Use exact official texts, owner/legal review, and clause-level acceptance review.
- **High — non-OSI metadata:** Combined result is not OSI open source and may not have an SPDX expression. Use `license-file`; never label it Apache-only or fabricate SPDX.
- **Medium — crates.io tooling:** Cargo/crates.io may display or validate custom addenda differently. Confirm through package metadata and dry-run output; do not publish to test.
- **Medium — stale documentation:** Existing ADR, README, badges, release docs, and feature docs conflict. Complete repository-wide reference reconciliation.
- **Medium — dirty tree:** Existing migration work is broad and uncommitted. Preserve all unrelated changes and review path-level diff before handoff.
- **Boundary:** No publication, credentials, legal advice, or production code changes in planning phase.

## Merge-ready definition

Implementation is ready only when exact official texts and owner/legal approval are recorded, ADR-0054 supersedes ADR-0053, Cargo metadata uses no false SPDX expression, docs consistently describe Apache-2.0 plus Commons Clause as non-OSI, package archive checks pass, existing crates.io preparation remains intact, all non-publishing checks pass, and no `cargo publish` was executed.
