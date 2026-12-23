# ADR-0054: Apache 2.0 with Commons Clause for magi-code

- **Status:** Superseded by ADR-0064
- **Date:** 2026-07-18
- **Decision Maker:** Magi Metal
- **Related:** [`LICENSE`](../../LICENSE); [ADR-0053](0053-crates-io-distribution-and-custom-source-available-license.md)
- **Supersedes:** ADR-0053

## Context

The project is replacing its custom source-available license policy. The required policy permits modification, derivative works, redistribution, and internal commercial use, while restricting sale of magi-code itself as a paid product or service. This is a material reversal of ADR-0053 and requires a superseding decision.

The license must preserve Apache License 2.0 permissions while adding a narrow Commons Clause restriction. The combined terms must be presented as source-available, not open source, because Commons Clause is not OSI-approved. No safe standard SPDX expression represents the combined terms.

## Decision Drivers

- Preserve tried-and-true Apache 2.0 copyright, patent, attribution, and redistribution permissions.
- Permit internal use for profit-generating work, including commercial use of products and services that add substantial value.
- Permit free modification, redistribution, and sublicensing with required attribution, license, modification, and Commons Clause notices; prohibit selling or providing magi-code itself as a paid product or service when its value derives entirely or substantially from magi-code functionality.
- State combined-license precedence and avoid open-source or plain Apache-2.0 labeling.
- Keep publication and metadata follow-up outside this documentation-only change.

## Options Considered

### Option A: Retain the custom owner-retained recipient-use license

- Pros: Matches prior restriction policy.
- Cons: Prohibits modification and redistribution; does not match the confirmed policy.

### Option B: Use plain Apache License 2.0

- Pros: Standard, permissive, and widely recognized.
- Cons: Does not restrict selling magi-code itself as a paid product or service.

### Option C: Combine Apache License 2.0 with Commons Clause

- Pros: Retains Apache 2.0 permissions while adding the required narrow sale restriction.
- Cons: Combined terms are source-available and non-OSI; no safe standard SPDX expression exists.

## Decision

Chosen: **Apply the Commons Clause License Condition v1.0 to Apache License 2.0 for magi-code**.

`LICENSE` contains the verbatim Apache License 2.0 text followed by the Commons Clause condition, with software name `magi-code`, license `Apache 2.0`, and licensor `magimetal`. Apache 2.0 permissions apply subject to the Commons Clause condition. The combined terms permit modification, free redistribution, and free sublicensing when recipients receive the license and required notices, including notices of modifications and the Commons Clause condition. Internal commercial use remains allowed. They prohibit selling magi-code itself or providing a paid product or service whose value derives entirely or substantially from magi-code functionality, as defined by Commons Clause.

The combined terms are source-available and not an OSI-approved open-source license. They are not plain Apache-2.0 terms. Because no safe standard SPDX expression represents this combination, future package metadata must use a license-file reference rather than an SPDX identifier for the combined terms.

## Consequences

- **Positive:** Internal commercial use and ordinary Apache-style modification and redistribution are permitted.
- **Positive:** A focused restriction prevents selling magi-code itself or offering its functionality as a paid service when the value derives substantially from it.
- **Negative:** The combined license is not OSI-approved and may be rejected by tooling or ecosystems requiring an SPDX identifier.
- **Negative:** The Commons Clause boundary can require interpretation; this record makes no claim about legal enforceability.
- **Follow-on constraints:** User-facing and package metadata must describe the terms as Apache 2.0 plus Commons Clause, source-available, and not plain Apache-2.0 or open source.

## Implementation Impact

- **Repository metadata:** Cargo uses `license-file = "LICENSE"`; no plain `Apache-2.0` SPDX declaration represents the combined terms.
- **Documentation:** `LICENSE`, README, changelog, and release guidance identify Apache License 2.0 plus Commons Clause and its source-available, non-OSI status.
- **Migration/ops:** Package checks and publication dry-run are allowed; no publication occurs during implementation.

## Verification

- **Automated:** Compare Apache portion of `LICENSE` with the official Apache License 2.0 text; scan ADR index and status references for 0053/0054 consistency.
- **Manual:** Confirm Commons Clause software name, combined-license precedence, internal-use permission, sale restriction, source-available classification, and absence of open-source or plain Apache-2.0 claims.

## Notes

This ADR records repository licensing policy, not legal advice. Obtain qualified legal review before relying on or publishing under the combined terms. The Commons Clause source text is available at <https://commonsclause.com/> and Apache License 2.0 at <https://www.apache.org/licenses/LICENSE-2.0.txt>.

## Status History

- 2026-07-18: Accepted; supersedes ADR-0053 and adopts Apache License 2.0 with Commons Clause for magi-code.
- 2026-12-22: Superseded by ADR-0064; magi-code moves to AGPL-3.0-or-later.
