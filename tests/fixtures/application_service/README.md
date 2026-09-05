# Application-service consumer conformance

Run from the repository root:

```sh
cargo test --quiet --test service_conformance
```

No credentials, network, user stores, binary subprocess, or private Rust APIs are used. These are **synthetic consumer tests**, not recordings or server tests. Existing service/CLI tests separately exercise server negotiation, strict request decoding, persistence, and cleanup. A simulated rejection here verifies the consumer's reaction, not that the server emits that rejection.

## Fixture schema 1

Fixture schema, wire protocol version, and package version are independent.

- `traces.jsonl`: one object per line: `fixture_schema:1`, unique `id`, and ordered `records` containing ordinary wire-shaped request/response/event objects.
- `cases.jsonl`: one object per line: `fixture_schema:1`, unique scenario `id`, `trace` ID, ordered `edits`, and `outcome`.
- Each edit has `path` relative to the trace's **records array**, plus either `value` (replace an existing value or add an object member) or `remove:true`. Paths use slash-separated object keys/zero-based array indices; these fixtures do not need escaped keys. Apply edits in order; array deletion shifts subsequent indices. No array insertion or implicit parent creation.
- Clone the trace for each case. Feed records in order to the consumer, treating requests as attempted outbound actions. Stop at the first rejection. At end-of-trace, require all responses and accepted turn/login terminals to have arrived.
- `outcome:"accept"` means complete, valid consumption. Other outcomes identify the first rejection category, **not wire error codes**: `type`, `bounds`, `identity`, `version`, `limits`, `local_limit`, `unsupported_event`, `unexpected_event`, `enum`, `correlation`, `reserved_request`, `sequence`, `drops`, `late_event`, `duplicate_event`, `cleanup`, `error_shape`, `not_ready`, or `incomplete`.
- Optional assertions: `mutations_sent` counts admitted outbound mutations; `assistant_text` is final display text for the trace's turn; `errors` counts consumed error responses. Local preflight failures must leave `mutations_sent:0`.

Preflight also rejects `unsupported_transport` unless stdio is advertised and `unsupported_operation` unless every operation used by the trace is advertised, before sending mutations.

The scenario IDs and outcomes live alongside their edits in `cases.jsonl`; no separate snapshot manifest is needed. An adapter can expand a case into conventional one-wire-record-per-line JSONL by serializing the edited `records` array.

## Consumer behavior covered

The base trace interleaves status with a turn, includes activity gaps before progress and terminal, requests cancellation, settles authoritative text, and reuses the released start ID for login and then status. Cases test completed/cancelled/failed terminal text, required fields, absent versus null optional fields, extensions, event preflight, local limit refusal, identity mismatches, request reservations, shared sequences, drops, late/duplicate/missing terminals, login cleanup, and error routing. Unknown error codes remain errors rather than successes; an uncorrelated error never guesses which request failed. Duplicate-ID errors do not release the original reservation.

Cancellation acknowledgements must identify the requested, accepted turn and its session; missing, null, unknown, and mismatched identities are rejected.

The initialize operation list deliberately has more than eight entries: the eight-item *requested* list bound is not the advertised-list bound. All advertised events are checked before a mutation; no event is treated as safely ignorable. Optional output members are accepted, but known fields retain type/meaning checks. Advertised `turn.activity` requires the activity capability object with `events:true`; required sequence and terminal fields are not retroactively optional. Old/new optional forms are illustrated by omitted/present parent IDs and unknown output metadata, not by removing required semantics. Unknown limits must still be positive integers within the reference client's signed 64-bit range.

`optional_extensions_remain_bounded` additionally generates oversized UTF-8 strings, arrays, objects, and deep nesting in memory, avoiding large fixture files. Object keys obey the advertised string-byte bound. A separate payload overflow uses individually valid strings and stays below the record bound. Local defensive bounds are independent of service limits; advertised payload bounds also apply after initialize. The synthetic limits are valid example values, not snapshots of current server constants.

This is a focused behavioral reference, **not a complete SDK/schema decoder**: it implements only operations present in these traces and the lifecycle activity projection. Catalog/session paging and other activity-kind payloads remain covered by their domain tests. A production adapter must implement all advertised event semantics, including the other documented activity kinds, before declaring support. Do not copy the test helper as a production decoder.

## Opaque IDs and Swift handoff

All IDs and text are invented. Compare identities by exact equality only; never infer paths, timestamps, or sequence from an ID. In a runtime adapter, bind `session-A`, `turn-A`, and `login-A` to IDs returned by their successful acceptance responses, then consistently substitute those bindings in requests/assertions. Bind event IDs independently, test uniqueness, and order turn events by `sequence`, not event ID. Never bind IDs from rejected responses or reuse a binding for another entity. Request IDs are client-owned and remain reserved through a turn/login terminal, not merely its acceptance response.

The consumer-only runner uses the symbolic IDs literally. Runtime bindings would use isolated temporary state and local fake providers; do not record live auth/provider output to create fixtures. Login cancellation here is a synthetic event stream, not a live OAuth attempt.

Companion integration follows [Companion #9](https://github.com/magimetal/magi-companion/issues/9): port the fixture expansion and behavioral assertions to Swift, coordinate the pinned helper version with that adapter, and use the [application-service contract](../../../docs/features/application-service.md) for full DTO rules. These files do not implement Swift changes or promise compatibility with every historical client.
