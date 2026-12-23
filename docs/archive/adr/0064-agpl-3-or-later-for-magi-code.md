# ADR-0064: AGPL-3.0-or-later for magi-code

- **Status:** Accepted
- **Date:** 2026-12-22
- **Decision Maker:** Magi Metal
- **Related:** [`LICENSE`](../../../LICENSE); [ADR-0054](0054-apache-2-with-commons-clause-for-magi-code.md)
- **Supersedes:** ADR-0054

## Context

The repository will become public and the project is intended to be open source. ADR-0054 combined Apache License 2.0 with Commons Clause, which bans selling and is not an open source license. The owner does not plan to sell magi-code.

## Decision Drivers

- Use a standard, OSI-approved license with an SPDX identifier.
- Keep distributed or network-hosted modified versions open.
- Allow personal, internal, and commercial use.

## Options Considered

### Option A: Keep Apache License 2.0 plus Commons Clause

- Pros: Restricts resale.
- Cons: Not open source; no standard SPDX expression; crates.io reports `non-standard`.

### Option B: Apache License 2.0

- Pros: Permissive and widely accepted.
- Cons: Permits closed-source forks and hosted versions.

### Option C: AGPL-3.0-or-later

- Pros: OSI-approved; requires source for distributed modified versions and for modified versions offered to users over a network.
- Cons: Some organizations do not allow AGPL software; resale remains permitted.

## Decision

Chosen: **License magi-code under AGPL-3.0-or-later**.

`LICENSE` contains the unmodified GNU AGPL version 3 text. `Cargo.toml` declares `license = "AGPL-3.0-or-later"`. Contributions use the same license.

## Consequences

- **Positive:** The project can be described as open source, and tools can identify its license.
- **Positive:** Distributed and network-hosted modified versions must provide their source under the AGPL.
- **Negative:** Some companies may not use or contribute to the project.
- **Negative:** A later license change needs agreement from each copyright holder.
- **Scope:** Versions published through 0.118.0 keep the terms they were published under. Third-party source copies in Git history keep their own licenses.

## Verification

- `LICENSE` matches <https://www.gnu.org/licenses/agpl-3.0.txt>.
- `cargo deny check licenses` passes with an exception limited to the `magi-code` crate.
- The maintainer reported that the one outside contributor agreed to this license.

## Notes

This ADR records licensing policy, not legal advice.
