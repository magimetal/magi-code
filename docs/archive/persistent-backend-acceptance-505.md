# Persistent backend acceptance record: #505

Historical evidence for [#505](https://github.com/magimetal/magi-code/issues/505),
under [parent #500](https://github.com/magimetal/magi-code/issues/500).
This preserves the prior acceptance report, not a fresh verification or current
issue/CI status. Use the [release evidence guide](../features/persistent-backend-readiness.md)
for candidate-specific requirements.

**Forward update (#556):** stdio wire v1 has been retired by owner decision. Historical tests/results below do not define the current contract or prove retirement readiness. Use the [v2 contract](../features/application-service.md), [RFC-0002](../rfc/0002-persistent-service-protocol.md) and Companion #25's coordinated artifact gate; frontend verification is not inferred from this archive.

## Recorded results and limits

The report recorded local macOS passes for `cargo test --quiet`,
`cargo check --quiet`, `cargo fmt --check`, and
`cargo clippy --all-targets --all-features -- -D warnings`, including the local
process/coordinator acceptance tests. It did not establish release readiness:
coordinator, Unix adapter and writer exclusion implementation, plus CI setup,
were not proof of a macOS/Linux release pass or frontend completion.

[CI run 34008178878](https://github.com/magimetal/magi-code/actions/runs/34008178878)
was reported blocked before jobs started by a billing/spending limit, yielding
no CI pass or OS artifacts for that acceptance. Linux execution was excluded
from that local acceptance scope by the user, not waived as a requirement for
Linux readiness. Local results did not establish Linux or packaged-launch support.

The report left candidate CI artifacts, privileged distinct-user security tests,
and supported-launch/resource evidence outstanding. These are historical gaps,
not findings about today's candidate. No live CI or issue status was fetched
when separating this record; the reported passes were not rerun.

## Historical fixture baselines

Wire, fixture schema and package versions were distinct. The recorded baselines
were:

- V1/schema 1: commit `066483319b762e166a8e4defced56650e9186ef3`.
- V2/schema 2: commit `62577fdacc91b6d52be4ef447ed8ef0ef16d67ea`.

These revisions are not candidate artifact identities or proof that the reported
checks tested a later release. Record exact candidate and fixture identities as
required by the release evidence guide.

## Issue context

The report tracked production Companion v2 decoding, complete-event/bound
preflight, reconnect/Stop/uncertainty UX and helper integration through
[Companion #12](https://github.com/magimetal/magi-companion/issues/12) and
[#13](https://github.com/magimetal/magi-companion/issues/13). It described parent
#500 as remaining open until backend and Companion gates were complete. This
preserves that historical scope, not the current status of those issues.

Backend lifecycle, security and supported-launch evidence was required for
backend readiness. Companion integration and signed/live frontend checks were
separate gates, not blockers for backend API publication or a tested backend-ready
milestone. Synthetic tests and Rust vectors did not establish physical terminal,
GUI, Swift integration, or signed-package readiness. Logout, reboot, execution
continuation after crash or forced session/cgroup kill, and live writer takeover
were outside the supported contract; disconnect was not Stop and uncertain
acceptance did not authorize automatic prompt replay. The reusable guide retains
these safety boundaries and the launch/upgrade/rollback requirements.
