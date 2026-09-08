# Application-service wire-v2 consumer conformance

```sh
cargo test --quiet --test service_conformance
cargo test --quiet --test unix_daemon_process
python3 tests/fixtures/application_service/persistent_v2/check_vectors.py
```

## Provenance and scope

These are invented **Unix wire-v2 consumer fixtures**, not recordings, a server implementation, or Swift compatibility evidence. They use no credentials or user stores. Shared assertions were migrated for backend #556 from the old wire-v1 consumer suite; Companion #11's upstream schema-1 fixtures at `a6c4422253914a1228a2b9cf9a1149828d7f3e3c` remain historical v1 evidence. Coordinate the Swift migration through [Companion #25](https://github.com/magimetal/magi-companion/issues/25); do not ship a v1-removing helper pin before both sides are verified.

The new envelopes have explicit instance, connection, operation and control identities. Events correlate through operation IDs, not v1 request IDs. Turn terminals include persistence and error fields. Initialize explicitly validates wire 2, Unix, all advertised events and the shared plus persistent limits.

`traces.jsonl` deliberately combines initialize preflight with a later bounded conversation segment. Its `trusted_claim` declares an **omitted successful session.claim between initialize and turn.start**, on the initialized connection, for an existing idle session. The runner seeds that grant and live boundary; it does not prove claim admission. Actual claim/lease behavior is separately exercised by `unix_daemon_process`; reconnect/lookup schedules also have [`persistent_v2`](persistent_v2/README.md) synthetic vectors.

## Fixture schema 1

Fixture schema 1 is the file format, **not wire version 1** or a package version.

- `traces.jsonl`: `fixture_schema`, unique `id`, provenance, `trusted_claim`, and ordered wire-v2 `records` for the segments above.
- `cases.jsonl`: `fixture_schema`, unique `id`, `trace`, ordered `edits`, and expected first-rejection `outcome`.
- Edit `path` is relative to the records array. `value` replaces a value or adds an object member; `remove:true` deletes it. Array deletion shifts later indices. No implicit parents or array insertion.
- Clone per case, apply edits in order, consume until the first rejection, then require all pending replies and accepted turn/login terminals at end-of-trace.
- Optional assertions: `mutations_sent`, authoritative `assistant_text`, and consumed error count `errors`. Preflight rejection must prevent all mutations.

Outcomes name consumer rejection categories, not wire error codes. Unknown error codes remain errors without retry; unknown kinds and unknown/unadvertised events invalidate the stream. Duplicate-request errors do not release accepted work reservations. Operation IDs remain reserved independently of request-ID reuse.

## Preserved checks

The interleaved trace covers cancellation acknowledgment, authoritative completed/cancelled/failed text, status interleaving, activity drops, login cleanup, late/duplicate/missing terminals, request reservations, operation/session/turn/login correlation, and instance/connection/grant/live-sequence fencing. Requests use strict method-specific fields. Output extensions are accepted only within independent local allocation bounds and advertised payload bounds; recognized fields retain required types and meaning.

Required limits must be positive integers and agree in both maps. Added limits may appear in either map, but must agree when present in both. All advertised events are checked before mutations. Generated tests additionally cover excessive strings, object keys, arrays, object fields, nesting and combined payload size without large fixture files.

This is a focused behavioral reference, not a complete SDK decoder. The activity projection implements lifecycle records; other activity kinds and catalog/session DTOs need their own domain tests. IDs are opaque invented symbols, compared only by exact equality. Never bind identities from rejected responses.

## Actual-process coverage

`tests/support/baseline_v2_process.rs` migrates shared stdio smoke assertions to the shipped Unix daemon: local synthetic provider execution, tool dispatch, provider failure after partial output, durable terminal text, history replay and configured skill visibility. Existing Unix tests retain claim/lease/process lifecycle coverage. Callback-profile process tests are separate; baseline tests request no callback profile.

Consumer fixtures do not establish server side effects, Linux platform behavior when run on macOS, signed artifacts, live OAuth or Companion integration. Those remain separate gates. The normative DTO/error/limit contract is in [application-service.md](../../../docs/features/application-service.md).
