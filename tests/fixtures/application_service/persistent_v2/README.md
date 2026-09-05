# Persistent v2 design vectors

These invented vectors specify [RFC-0002](../../../../docs/rfc/0002-persistent-service-protocol.md). They are **not traces from an implemented service** and are not consumed by the existing v1 Rust runner. They do not establish backend, Swift, socket or platform compatibility. No credentials or private stores are used.

## Fixture schema 2: bounded trace segments

Wire version 2, fixture schema 2 and package version are independent. Schema 2 reuses schema 1's `traces.jsonl` (`id`, `records`) and `cases.jsonl` (`id`, `trace`, ordered `edits`, `outcome`) layout and exact record-relative edit rules: clone per case, slash-separated key/index paths, replace/add with `value`, delete with `remove:true`, no implicit parents. It adds a trace `setup` string naming a precondition below and case `expect` assertions. Segments begin **after successful complete-event/bound preflight**, with the named requests registered as pending; they need not repeat the full handshake or show every prior event. They end when their stated assertions are decidable, not necessarily when all running work ends. Do not apply schema-1 end-of-trace terminal completeness to these segments.

All response/event envelopes are complete wire records. Request IDs name pending requests on connection-B; replies must match that connection, instance, session, operation and method. IDs are literal invented symbols for consumer tests. Runtime adapters bind IDs only from successful initialization/claim/start, never rejected messages; substitute consistently without parsing names. Numeric generations/cursors are values, not parts of opaque IDs. The deliberately stale cases must retain the *old* binding, not get substituted to the new one.

`outcome` is a consumer result, not a wire error: `accept` means the expected projection/error is safely consumed; `identity` rejects mismatched instance/connection/session/grant/turn before applying state; `sequence` rejects a non-increasing live boundary; `error_shape` rejects a missing required terminal error. Stop at the first rejection. `expect` asserts `assistant_text` (authoritative projection), `operation_state`, `error_code`, `automatic_mutations` (always zero), or `terminal_notifications` (new live notifications; a terminal snapshot is reconciliation, not a new notification).

### Preconditions and driver ordering

- `claim_before_terminal`: connection-A disconnected after starting operation-A/turn-A. Session is uncontrolled running, lease held. Connection-B sends claim request `claim-1`, operation `claim-operation`, session-A, empty payload, null control. Claim admission captures live boundary 7 and allocates generation 3. Terminal is published next, after persistence/cleanup. The trace MUST contain both the claim snapshot and subsequent terminal. No original start response is needed on B.
- `terminal_before_claim`: same setup, but terminal publication/cleanup wins before claim admission. The unowned actor releases its lease. Claim reacquires it and returns the retained terminal in its idle snapshot at boundary 8; no live terminal is owed. This is the other legal race ordering.
- `lost_acceptance`: A sent turn.start operation-A with invented prompt `Invented question`; admission happened but its response was lost at disconnect. B sends `lookup-1`, null envelope session/operation/control, `operation.lookup` payload `{"target_instance_id":"daemon-A","operation_id":"operation-A"}`. The accepted result is evidence to discover/claim, never to resend. State edits represent independent backend schedules: reservation pending; rejected; settled; retention at 600 seconds (`expired`); no evidence (`unknown`). Fresh-daemon case initializes B against daemon-B but still targets daemon-A.
- `stale_stop`: B currently owns session-A generation 3 and turn-A remains running. Pending `stop-1` attempted a new operation `stop-operation` using grant-A generation 1 on B. Server rejects at admission, without signalling cancellation. A delayed queued Stop still on disconnected A is discarded/fails connection fencing and cannot affect B either. A backend adapter must assert no cancellation callback was invoked; consumer-only consumption cannot prove that.
- `duplicate_intent`: pending `start-2`, session-A, operation-A, turn.start, same original prompt, current grant-B generation 3. Original operation-A is retained accepted. Same intent gets `operation_already_known`; the mismatch case changes the attempted prompt to `Different invented question` and expects `operation_identity_mismatch`. No second execution or new turn is permitted. The expired duplicate represents its tombstone period and never executes either payload.
- `login_disconnect`: B looks up login-operation started by disconnected A. Base schedule cancellation won the provider lock before protected exchange commit; cleanup completed, status cancelled. Edited schedule credential commit won first, cleanup completed, status completed. Only auth.status may establish current readiness. No callback, URL, credential or account data is needed in this segment.
- `settings_disconnect`: A's config-operation was accepted then A disconnected. Worker committed and cleaned up. B looks up that operation. After terminal lookup, B must issue `config.get` and use its full v1 effective/saved projection before displaying current settings. Lookup is not a substitute for readback and must not trigger config.set. Backend adapter must separately schedule disconnect while the shared settings lock is held.

The stale-grant cases test two different boundaries: a well-correlated **server rejection** of a stale mutation is accepted by the consumer; an old-generation **event** is rejected without changing display text. Auth/config ordering assertions require a future server adapter, not merely JSON validation.

## Reproducible checks

From the repository root, validate JSON, IDs, edit paths and expanded wire envelopes:

```sh
python3 tests/fixtures/application_service/persistent_v2/check_vectors.py
cargo test --quiet --test service_conformance
git diff --check
```

The Python check validates fixture structure and runs a deliberately narrow consumer projection for these segments (claim/terminal/lookup/error), not a full protocol decoder or server model. `automatic_mutations` is a required zero-valued obligation for future stateful adapters, not a behavior proved by this read-only checker. The Cargo command checks the **unchanged v1 baseline only**. Future backend and Swift adapters must implement all v2 advertised event semantics and the preconditions above, including no-effect assertions, shared writer exclusion, atomic attachment, capacity/deadline boundaries, LOGIN cleanup and settings readback. Passing these design checks does not satisfy those implementation gates.
