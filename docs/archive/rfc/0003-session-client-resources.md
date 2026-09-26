# RFC-0003: Session-scoped application tools and skills

Status: **Retired.** The application service and daemon have been removed. This record preserves former decisions and delivery requirements, not a supported feature or active delivery plan. Removed evidence is available in the [pre-removal repository snapshot](https://github.com/magimetal/magi-code/tree/27b29677a026eb64463b85b076dba4cf48eb9342).

Tracks [#539](https://github.com/magimetal/magi-code/issues/539) and [#540](https://github.com/magimetal/magi-code/issues/540), under [#538](https://github.com/magimetal/magi-code/issues/538), and Companion #19/#20.

## Contract authority

The former `docs/features/application-resources.md` guide defined the `application_resources_v1` contract: methods, payloads, events, limits, retention and recovery.
This RFC records decisions and delivery obligations, not a second wire specification.
The former proposed protocol sections are superseded by that guide.

## Approved intent and scope

The application executes its tools; the backend validates captured contracts, authorizes and dispatches callbacks, validates results, and owns turn persistence.
There is no backend interpreter, supplied program, subprocess executor or fallback execution path.
Skills are captured instructions, not executable packages.

User approval replaced the backend-interpreter scope in both issue pairs with application-executed callbacks.
The subsequent user approvals resolved timeout, reconnect-authority and scope questions raised in [PR #554's bounded-wait comment](https://github.com/magimetal/magi-code/pull/554#issuecomment-5563172145); the comment is question context, not itself the approval.
Approval and backend completion do not close the cross-application delivery requirements.
[V1 removal #556](https://github.com/magimetal/magi-code/issues/556) is a separate, already approved effort, not part of this consolidation.

[RFC-0002](0002-persistent-service-protocol.md) supplies persistent-service envelopes, control fencing, persistence and reconciliation.
This decision extends its original no-injected-tools boundary only through the negotiated Unix v2 profile.
Forward update (#556): stdio wire v1 is retired; RFC-0002 and its v2 domain guide are self-contained. The profile suffix `_v1` still identifies the optional resources profile, not the retired wire version. Companion #25's helper-pin gate remains separate from callback delivery verification.
It adds no remote transport, installation, settings mutation or restored execution permission.

## Adopted implementation decisions

- **One profile:** source-only registration and callbacks use `application_resources_v1`. Retired experimental tokens and inline turn contracts reject; inline content remains a registration source.
- **Existing turn selection:** use `application`, with explicit executor generation and exact revision authorizations, rather than a parallel selection shape. A nonempty registry cannot be silently omitted.
- **Separate authority:** session control and executor authority are distinct. A scoped reconnect secret proves executor continuity; registration, claim and model output do not grant execution rights.
- **Immutable capture:** accepted contracts, skill instructions and attribution remain pinned despite replacement or unregister. Bodies are memory-only; durable hashes and conversation data follow the guide's disclosure rules.
- **Manifest projection:** acceptance, durable user metadata, selected claim active/terminal snapshots, live terminals and accepted/terminal lookup carry the immutable manifest. Ordinary v2 omits profile output members.
- **Separate call evidence:** call arrays stay on the separately budgeted `turn.application_evidence` read, not assistant-bearing claim/terminal envelopes. Executor resume returns bounded, body-free pending evidence; operation lookup is not current executor authority.
- **Real encoded bounds:** admission charges complete encoded manifests and evidence, including escaping. Rejection replaces truncation or eviction of accepted data.

These choices preserve the approved authorization and retention intent while avoiding oversized assistant-bearing responses.
Exact fields and limits belong only in the normative guide; these are the adopted bounds most relevant to that tradeoff:

| Boundary | Adopted limit |
| --- | --- |
| Encoded manifest field / shared encoded assistant budget | 18,000 / 20,000 bytes; manifest consumes assistant capacity |
| Claim snapshot / payload / record | 24 / 32 / 64 KiB |
| Evidence payload / calls per turn / retained turns | 30 KiB / 32 / 256 |
| Tools / skills / complete registry accounting | 16 / 16 / 32 KiB |
| Retained snapshots / resource entries / resource bytes per daemon | 256 / 1,024 / 8 MiB |
| Per-tool execution timeout | 1,000–600,000 ms; default 120,000 ms, from dispatch |
| Unavailable executor wait | 60 seconds from callback need, not disconnect |
| Settled evidence / unclaimed idle registry retention | 600 / 900 seconds; independent lifetimes |

Lower encoded budgets may reject before count limits. Resource accounting is not a total process-memory guarantee.

## Recovery and safety boundaries

Resume fences the old attachment without transferring calls, redispatching actions or resetting deadlines.
Backend-only work may continue while the executor is absent; callback work has the bounded availability or execution wait above.
Results settle durably before provider continuation; Stop remains available during waits.
Cancellation is advisory: timeout, disconnect or missing evidence cannot prove that an external action stopped or rolled back.
Expired evidence, lost secrets and restart never restore permission or authorize automatic retries.

Same-user transport is not a malware sandbox. The application enforces permissions before external actions.
Descriptions and skills are untrusted provider guidance; existing backend tool containment remains in force.
Independent security review is a delivery requirement, not a mathematical guarantee of security or exactly-once external effects.

## Implementation evidence and remaining delivery

Backend consolidation is complete, including source capture, exact authorization, rotation, attribution, bounded manifests and separate reconnect evidence.
Evidence locations:

- `src/service/protocol.rs`: encoded manifest admission and assistant budget.
- `src/service/persistent/manifest_tests.rs`: selected claim, terminal and lookup projection.
- `src/service/application_evidence.rs`: independent evidence storage and encoded reservation.
- `docs/features/application-resources.md`, Verification: focused unit and real-service process commands, immutable capture and expiry scenarios.

The guide records macOS execution; Linux and a separate Companion application remain unverified.
Delivery still requires independent consumer preflight, real-service application execution and captured-skill proof on macOS/Linux, and Companion waiting/reconnecting/expired states with responsive Stop and no automatic rerun.
Exercise reconnect fencing, original-result recovery, unchanged deadlines, uncertain external effects and secret exclusion in independent security review.
Publish commands, immutable source/executable/fixture hashes, selected protocol/profile, bounded transcripts and exit status for each platform.
Use synthetic fixtures and temporary state, never live credentials or user-file mutations.
Negotiation and backend tests alone do not establish full delivery. This documentation cleanup changes no runtime behavior.
