# #864 bounded process observations

## Provenance and bounds

Observed 2026-10-07 on macOS 27.0.1, arm64, Rust `1.98.1 (48a229cea 2026-09-01)`. Build command: `cargo build --locked --bin magi-code`; executable: worktree `target/debug/magi-code`.

All builds used branch `issue-864`, HEAD `0a1854f477e007fbabf8749b94e4a92c40a40f0d`, with additional uncommitted implementation changes. These are **not clean-commit captures**. Final reviewed Rust patch SHA-256, including new files staged before publication:

```text
88aa3418d827c9b24cc6a8256d923898962b31da5f60057269677882a962be6e
```

Computed with `git diff --cached --binary -- '*.rs' | shasum -a 256`; reconstruct against the delivery commit using the same base and pathspec. Final source is published in [PR #868](https://github.com/magimetal/magi-code/pull/868). Intermediate builds have binary provenance and recorded edit chronology, not separate committed source revisions.

| Build | Executable SHA-256 | Observation scope |
| --- | --- | --- |
| A | `796e7f8626c19a8ee766620ce0bb343c63c91da7d1bdf5094553ace8e1d3b6a3` | Adapter families, successful anchored edit, timeout, control, saved applied preview; before delegated-progress repair. |
| B | `c52c4bbec3834af06becd0ff33088e3c35254f3c8eced561725564bfc4652fd4` | Repaired delegated progress, real MCP, partial edit, cancellation, draining/stopped-consumer floods, legacy lifecycle and disconnect. |
| C | `6cf2e9cc6a17dba0346ac8713c01d823bfc784946f4d5c9e7e8b8d508167ae4b` | Exact saved-entry sizing/retention and active shutdown. |
| D | `9ccf4507154d07e85d7dbf9e4571d21af9e65b8ceba379a096f0115b3686c653` | Final reviewed source: nested delegated tool, complete saved paging, repeated/stale pages and base-only capability/history shapes. |

B supplies the flood and lifecycle observations below; D recaptured representative nested dispatch and saved behavior after final source review. Intermediate binary captures do not independently prove source equivalence between builds.

Disposable `MC_HOME` and cwd were under `/tmp/magi-864-observation`. A fixed synthetic provider ran on loopback; external HTTP proxies pointed at a closed loopback port. Only synthetic credentials, existing isolated files and bounded queued responses were used. Jev was disabled. A fixed local MCP peer was explicitly approved in disposable global configuration through normal approval lookup; it exposed one read-only fixed-output tool. No user configuration, live provider credentials, remote provider workflow or native frontend was used.

Actual `serve --stdio` inherited Unix pipes via `cat | magi-code serve --stdio | cat`; Node's socket stdio was rejected. Relay collection capped at 20,000 frames/20 MiB, replies at 64, provider request bodies at 8 MiB, partial lines at 128 KiB and relay lifetime at 20 minutes. Two bounded relay lifetimes were used. HTTP/pipe plumbing contained no assertions or pass/fail scenarios; collection/paging summaries were disposable, not a retained correctness suite.

## Live adapters and identity

A corrected bounded Code Mode turn dispatched Read, Grep, AST Grep, Find, List Files, Write, Bash, Web and View Image. Web used a closed loopback endpoint; View Image used a missing isolated image. Both produced observed failure, not successful network/image acceptance. Each tool emitted start/detail/result/final replacements on one mapped UUID under its Code Mode parent. Write reported `success`/`applied`; Code Mode retained `partial` tracked-change evidence despite script success and failed inner calls. Separate turns observed Hash Edit, standalone Magi Control, delegated tasks and unknown/custom detail.

B dispatched actual `mcp__observation__echo`: terminal `success`, change state `unknown`, detail `unsupported_source`; its arbitrary returned text/metadata did not become rich detail. Two delegated tasks produced one success and one missing-profile failure, with source-backed parent progress `0/2 -> 1/2 -> 2/2`, mapped task IDs and separately positioned activities.

D run `595cb979-f90b-41ce-a142-95dba6983dff`, instance `877d0ee5-5fea-4c93-9935-a55cc012ac00`, observed seven identities and 42 rich snapshots. Fourteen base activity frames represented seven starts and seven observed finishes. Selected lineage:

```text
Code Mode 4ec38bcd-385d-4808-98e3-38dce581751c
  subagents 1fba373f-6831-42ba-a697-b9df4d2f6ea3
    task 4ded56af-b8a3-4523-a419-e2fbaa07104a
      read a2246574-ffcb-4a70-96e0-824cd2377efb
```

Child Read inherited the mapped task ID, never an internal slash path. All seven finished successfully. Last card revision was at sequence 66; assistant reconciliation followed; one durable `run.finished` appeared at sequence 72. No card followed run terminal. Additional final snapshots of finished task parents updated navigation detail, not duplicate terminal identities or reversed outcomes.

## Outcome and effect observations

| Scenario | Observed facts |
| --- | --- |
| Successful anchored edit, A | Read and Hash Edit in the same admitted run changed `let value = 1;` to `let value = 2;`. Live and saved cards retained `success`/`applied` and selected removed/added diff lines. |
| Timeout, A | `sleep 3`, timeout 1 second: command title indicated timeout, rich outcome `failure`; no success inferred from output. |
| Real partial edit, B | Two isolated source files were read through runtime; second file deliberately marked immutable with macOS `uchg`. Hash Edit committed first section, failed atomic rename on second, and reported `failure`/`partial`, one changed file and `not_recorded` applied-preview omission. Direct observation showed first file `after`, second `before`. Immutable flag was removed afterward; first committed edit was not reverted. |
| Active cancellation, B | Write completed with `success`/`applied`, then `sleep 30` awaited Stop. Cancellation acknowledgement at `1791336710883`; concurrent status response at `1791336710890`; coarse base failure preceded final `cancelled` card at `1791336710912`; one durable cancelled run terminal at `1791336710953`. Written marker survived; isolated sleep process no longer appeared. |
| Lost connection, B | After a successful applied write and pending sleep card, both client pipe ends were closed. No final delivery was claimed. Wrapper exited 141 from pipe failure; scoped backend/MCP/sleep processes no longer appeared. Durable cancellation accounting and written marker survived; no accepted turn was replayed. This does not isolate output-only loss from input EOF. |
| Active shutdown, C | Shutdown acknowledgement sequence 16; pending command result detail sequence 17; coarse failure sequence 18; final `cancelled` card sequence 19; durable cancelled `run.finished` sequence 20. Acknowledgement at `1791337103778`, terminal at `1791337103988`, wrapper exit 0 at `1791337104015`. Previously written marker remained. |

Required execution records preceded display. Provider request collection reported no `tool_applied_preview` marker in subsequent requests; replay exclusion was also reviewed in event classification and provider result projection. Marker absence alone is not proof against every possible data leak.

## Flood and stopped consumer

B draining flood: 128 Read calls -> 128 opaque identities, 128 initial cards, 128 final cards, 512 snapshots, 256 base frames and one completed durable run terminal. Serialized card bytes totaled 328,576; largest card 663 bytes. Trace spanned `1791336731206..1791336735140` (3934 ms). Concurrent status returned while run was active. Resident-memory samples: 47,696 KiB during execution, 51,264 KiB after completion; earlier scoped idle/cancellation sample 45,792 KiB.

Stopped consumer: queued one marker Write plus 512 bounded Read calls, paused stdout before `turn.start`, and submitted concurrent status. Resident memory sample at two seconds: 53,440 KiB. Existing bounded output saturated; durable turn status recorded `failed`/`output_unavailable` at `2026-10-07T01:32:34.121535Z`, about 3426 ms after request submission and about 2029 ms after the last persisted call. Only Read calls 0..50 had durable results; call 51 had no result. Later calls were not replayed.

Resuming collection recovered 252 complete frames: 42 visible identities, 41 final cards and one unfinished visible card. No run terminal reached the client; wrapper exit 1 retained 967 partial output bytes. Collector dropped count remained zero. Client must retain uncertainty for unfinished/undelivered work, not invent a final revision. Marker Write survived. Queue bounds (32 events/32 frames), 2000 ms deadlines, reserved card budgets and absence of an additional queue were separately reviewed in source. RSS samples are not exhaustive heap instrumentation or proof of maximum-capacity behavior.

## Legacy and saved output

B base-only client received original ordered sixteen capabilities; read/command turn emitted only response, input persistence, diagnostic, message delta/reconciliation, four base activities and one run terminal. Activity shapes remained `activity_id,kind,name,run_id,session_id,state,summary`; no rich event appeared.

D independent base-only process confirmed initialization result keys exactly `capabilities,limits,status`, original sixteen names and no descriptor. Exact reopen succeeded; first history page contained 100 entries and 15,502 serialized result bytes. Every entry shape was `kind,last_part,message_id,part,partial,text`; no `tool_card`. Shutdown used normal admission and exited cleanly.

D rich saved revision `c6957d73-23c5-46c4-b102-433571340746` produced seven pages:

| Page | Entries | Nonnull cards | Serialized result bytes | Complete |
| --- | ---: | ---: | ---: | --- |
| 0 | 47 | 29 | 32231 | false |
| 1 | 41 | 37 | 32050 | false |
| 2 | 39 | 39 | 32284 | false |
| 3 | 39 | 39 | 32284 | false |
| 4 | 40 | 38 | 31947 | false |
| 5 | 44 | 36 | 31572 | false |
| 6 | 12 | 8 | 9299 | true |

Saved cards retained successful applied edit, failed partial edit with unavailable preview, cancelled commands and interrupted Read lacking terminal result. Delegated success/failure outcomes and parent relationships agreed with retained live facts; absent child-session detail stayed `not_recorded`. Saved IDs were remapped, not matched by title or appended as live duplicates.

Repeated first-page result SHA-256 was identical:

```text
4ff93c9ef52f17f5708d70397c0eeafd54ea20ed9352dbfc193ad49689f3db44
```

Requesting prior revision `56890221-2821-4b59-8566-c1e7952599b1` returned `stale_revision`, without switching attachment.

## Incidents, cleanup and limits

Recorded source mutations occurred before and after initial commit. A clean checkpoint does not mean no edits occurred or restore shell effects. No full restoration of historical shell side effects is claimed. Rejected anchored patches were inspected/re-read before correction; one syntactically accepted mistaken replacement was repaired during review before compilation/publication. No repository-wide reset was used in this continuation.

Observation setup failures stayed distinct from acceptance: Node socket transport rejection; invalid fixture settings corrected before admission; malformed synthetic JavaScript produced zero actions; mixed Magi Control batch was rejected before tool execution; a cross-turn Hash Edit failed its read-registration guard before a successful same-run read/edit; early final reopen returned `not_initialized`, followed by unadmitted `session_missing`. Fresh IDs were used only after correlated refusal; no uncertain accepted work was replayed.

Only disposable fixture paths were edited. Applied edits/markers were intentionally not equated with rollback. Temporary relay/MCP processes were stopped through normal shutdown/pipe closure and scoped process inspection; helper scripts were removed after capture. Other user's backend processes were neither stopped nor included in cleanup claims. No correctness tests, test CI or retained executable observation harness were added.

These observations cover #864's four backend acceptance scenarios within the stated bounds. They do not establish native rendering/input/accessibility, Linux execution, live remote-provider/image behavior, every event permutation, maximum retained-card/snapshot exhaustion, every cancellation race, injected display-append failure or all #865 historical-corruption cases. Static repository verification and final review are reported in PR #868 separately.
