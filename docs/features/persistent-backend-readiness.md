# Persistent backend release evidence

Scope: [#505](https://github.com/magimetal/magi-code/issues/505), under
[parent #500](https://github.com/magimetal/magi-code/issues/500).
**Release readiness is not established.** The coordinator, Unix adapter and
writer exclusion exist; adding CI is not a macOS/Linux pass or frontend completion.
This supplements, not replaces, the [normal release procedure](../release.md).

## Evidence matrix

The [CI lifecycle-evidence job](../../.github/workflows/ci.yml) runs the same
partitions on `ubuntu-latest` and `macos-latest`, using Rust 1.88.0, isolated test
stores and synthetic workers. No live provider credentials are required.
Local macOS verification passed `cargo test --quiet`, including nine process tests
and the synthetic survival tests. CI run links for this change remain **pending**;
local results do not establish Linux or packaged-launch support.

| Contract / race | Exact suite and evidence boundary |
| --- | --- |
| Frontend death after acceptance; busy stop; reconnect completion | `cargo test --locked --quiet --lib service::` includes [`accepted_synthetic_turn_survives_frontend_process_death_and_rejects_busy_stop`](../../src/service/unix/survival_tests.rs). Real processes, synthetic work; not cgroup teardown evidence. |
| Singleton launch, aliases/root isolation, unsafe/stale endpoints, version refusal, controller disconnect, descriptor exhaustion | `cargo test --locked --quiet --test unix_daemon_process`; [process suite](../../tests/unix_daemon_process.rs), including `aliases_long_paths_roots_and_concurrent_launchers`, `idle_socket_controller_holds_lease_until_disconnect`, and `descriptor_exhaustion_preserves_existing_client_and_recovers_accepts`. |
| Crash recovery, busy reuse, stalled handshakes | The process suite verifies completed session creation survives a crash without duplication, old operation lookup returns unknown, busy reuse retains the instance, and stalled handshakes expire. Active-turn crash interruption remains unverified by these additions. |
| Standalone writer handoff and CLI regressions | `cargo test --locked --quiet --lib sessions::` and `cargo test --locked --quiet --test cli_smoke`, alongside the socket controller lease test. These do not prove physical-terminal behavior. |
| Zero-client execution, cleanup-held lease, late claim, stale Stop, independent sessions, persistence failure, lost acceptance/outcome retention | `service::` includes [persistent tests](../../src/service/persistent/tests.rs): `zero_clients_execute_tools_once_and_hold_lease_through_cleanup_and_late_claim`, `stale_grants_do_not_start_or_cancel_after_disconnect_and_sessions_are_independent`, `bounded_outcomes_expire_without_reexecution_or_secret_retention`, and `persistence_failure_and_cleanup_panic_release_only_after_worker_exit`. Synthetic coordinator schedules do not prove every process race. |
| Disconnect while settings/auth locks are held; preparation fencing; cancellation cleanup | `service::` includes [admission tests](../../src/service/persistent/admission_tests.rs) and [auth tests](../../src/service/persistent/auth_tests.rs). Idle-stop/admission ordering is covered by `queued_stop_rejects_later_admissions` in [entrypoint tests](../../src/service/persistent/entrypoint.rs). |
| Stdio v1 regression and consumer decoding | `service::` plus `cargo test --locked --quiet --test service_conformance`; [v1 fixture contract](../../tests/fixtures/application_service/README.md). The consumer suite is not a v2 adapter test. |
| V2 claim-before/after-terminal, uncertain outcomes, duplicate intent, stale grants, auth/settings expectations | `python3 tests/fixtures/application_service/persistent_v2/check_vectors.py`; [schema-2 vectors](../../tests/fixtures/application_service/persistent_v2/README.md). Structure and narrow consumer projection only; no server execution or Swift compatibility claim. |

### Fixture revision and artifacts

Baseline fixture revisions (wire, fixture schema and package versions are distinct):

- V1/schema 1: commit `066483319b762e166a8e4defced56650e9186ef3`.
- V2/schema 2: commit `62577fdacc91b6d52be4ef447ed8ef0ef16d67ea`.

Each platform uploads `lifecycle-evidence-<runner>-<commit>-<attempt>` for 30 days:
`identity.txt` records the tested commit, runner/kernel, Rust/Cargo versions and
fixture Git blob IDs; `test-health.tsv` records partition outcomes and run identity;
partition logs retain failures and test counts. Upload runs even after failure.
A missing partition, skipped test, timeout, cancelled run or missing artifact is
**unavailable evidence**, never a pass. Review logs, not only the job badge.
Before release, retain both artifacts beyond CI expiry and link their run URLs,
exact commit, fixture IDs and results in the release review. Re-run after changes;
results from another revision are not evidence for the release candidate.

## Launch, upgrade and rollback

Use the [Unix launch contract](unix-daemon.md#commands-and-identity), including
[trusted installation and idle-only activation](unix-daemon.md#trusted-installation-and-activation)
and [environment/lifetime restrictions](unix-daemon.md#process-lifetime-and-environment).
Stage a verified immutable versioned executable; do not overwrite the running
helper or launch through PATH/a mutable symlink. Canonical workspace plus state
root identifies one daemon. Pause client admissions, stop using the old binary,
and confirm idle exit before selecting the new binary. Busy/incompatible means
refuse, not kill or start a parallel version. Rollback uses the same procedure.
Disconnect is not Stop; uncertain acceptance requires lookup/reconciliation,
never automatic prompt replay.

## Unavailable release gates

| Gate | Evidence still required |
| --- | --- |
| macOS and Linux lifecycle results | Successful artifacts for the exact release candidate on both runners; this document does not assert either passed. |
| Cross-UID rejection | Controlled distinct-user test on each platform; same-user socket tests are insufficient. |
| Resource/lifetime deployment checks | Memory/thread/descriptor bounds under sustained reconnect and slow-client load, plus the intended Linux launcher/cgroup policy. Existing queue and descriptor tests are narrower; `setsid()` cannot escape cgroup teardown. |
| Trusted distribution and activation | Actual signed/notarized macOS helper and Linux release digest/installation checks, Finder/GUI environment/auth behavior, and staged upgrade/rollback against the packaged helper. CI test builds are not packaging evidence. |
| Companion v2 integration | [Companion #12](https://github.com/magimetal/magi-companion/issues/12) and [#13](https://github.com/magimetal/magi-companion/issues/13): production decoding, complete-event/bound preflight, reconnect/Stop/uncertainty UX, and helper integration evidence. Rust vectors do not complete these follow-ups. |
| Physical Mission Control / frontend behavior | Actual terminal and GUI handoff validation; synthetic backend tests cannot establish frontend completion. |

Backend readiness requires the backend lifecycle, security and supported-launch
evidence above. Companion integration and signed/live frontend gates are separate:
they do not block backend API publication or a tested backend-ready milestone.
Parent #500 remains open until both backend and Companion gates are complete.
Logout, reboot, execution continuation after crash or forced session/cgroup kill,
and live writer takeover remain outside the supported contract.
