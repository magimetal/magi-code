# #870 live acceptance observations

## Provenance and scope

Observed 8 October 2026 UTC on macOS 27.0.1 (26A434), arm64, Rust `1.98.1 (48a229cea 2026-09-01)`. All backend/native captures used clean committed Rust source `fd5a587edb1057db6de895aa77fc9a9541fc140e` on `issue-870`, built with `cargo build --locked --bin magi-code`.

```text
Executable SHA-256: 1334aa87f0186daa64af1a1f663e5979d74169e0dff1dc0467962765d6fe3f2f
Rust patch against c959e834 SHA-256: 6674c870fd03e2f7d1f6d6723bf3ac4983a63e5a5591d76bc3aff4ec24287768
```

Package version remains 0.96.5 with unreleased #870 changes. This is a source/binary delivery, not evidence that published or installed 0.96.5 includes notices.

[Selected original live/independent-history/native captures](bash-notices-870-live-observations.json) include actual `tool.card` snapshots, mapped identities/revisions, owning approval/terminal frames and independently reopened `history.page` responses. Native rows are selected from exact Cua Driver window captures; PNG hashes below identify inspected local screenshots. No live frame was constructed from frontend scenes or manually projected DTOs.

## Isolation and permitted process plumbing

Separate homes/workspaces under `/tmp/magi-870-live/<scenario>`. Child environments cleared personal credentials/settings and used only synthetic readiness values. Home directories were 0700; settings/risk-cache records were 0600. Provider served fixed, bounded OpenAI-compatible responses on `127.0.0.1:18970`; no external network forwarding. Jev background inference and uncached assessments pointed through a local non-forwarding proxy at `127.0.0.1:18971`. It held CONNECT until timeout, never completed TLS or forwarded a TypeSafe request. Other native/reopen children used closed-loopback proxies at port 9. No real provider credentials or remote provider requests were used.

Three isolated synthetic Jev risk-cache responses exercised existing assessment lookup: low risk for `cat public.txt`; approval-required risk for `printf approved` in denied/allowed scenarios. Cache keys used normal serialized evidence with canonical working-directory/workspace paths. This establishes actual approval flow given supplied assessment facts, not remote assessment accuracy. Bash tracking for the completed read used its existing local shell selector; it did not require TypeSafe inference. Humanize protection is not reported by these actual Bash calls and correctly remains unavailable.

Disposable Node plumbing served local responses and relayed requests through Unix pipes (`cat | magi-code serve --stdio | cat`). Each live collection admitted one prompt, one supplied Bash call, at most four provider replies, 200 frames, 1 MiB output, 128 KiB partial line, 8 MiB provider body and a 45-second deadline. Independent reopen capped at 50 frames/200,000 bytes/15 seconds and submitted no turn. Native provider capped at two generation replies/8 MiB request body and a five-minute lifetime, with model-list requests handled separately. These were collection adapters without assertions or pass/fail cases, not a reusable correctness suite. Helpers were removed after collection.

## Actual live and independent exact reopen

| Scenario | Execution and selected facts | Live snapshots / revisions | Local generation requests |
| --- | --- | --- | --- |
| Completed | `cat public.txt`, exit 0; Bash `allowed automatically`, tracking `completed`; one inferred supported file, R 1 / W 0 / E 0, first 1 of 1, complete selection, not verified effects. | 5 / 0–4 | 2 |
| Skipped tracking | `printf skipped` with a 17,000-character inert comment, exit 0; tracking `skipped (command limit)`; aggregate unavailable. Oversized command preview omitted on wire with `text:size_limit`, not represented as a complete command. | 4 / 0–3 | 2 |
| Tracking timeout | `printf tracked > public.txt`, exit 0; tracking `timed out`; aggregate unavailable. Direct file observation afterward was `tracked`; effects were not undone. Rich `changes` remains unknown, not a verified write derived from tracking. | 4 / 0–3 | 2 |
| Approval denied | Pending Bash `approval required` before `approval.requested`; explicit `approval.answer allow:false` recorded; final `denied by user`, outcome failure, no exit code. Command never dispatched. | 5 / 0–4 | 1 |
| Approval allowed | Pending `approval required`; explicit `allow:true` recorded; command `printf approved`, exit 0, final `allowed by user`. Tracking timed out through non-forwarding proxy; aggregate unavailable. | 5 / 0–4 | 2 |
| Active cancellation | `sleep 10`; owning `turn.cancel` acknowledged; final `cancelled`, all notices unavailable, changes unknown; no success, zero-file or rollback inference. | 4 / 0–3 | 1 |
| Absent metadata | Jev disabled, `printf legacy`, exit 0; four null notices; no fabricated completed tracking or zero aggregate. | 4 / 0–3 | 2 |
| Base-only client | Same normal runner with `printf legacy`, exit 0; unchanged sixteen capabilities and base activity/history shapes; no rich events, descriptor or history fields. | 0 | 2 |

All seven rich scenarios had one stable mapped card ID, increasing revisions, one durable `run.finished`, no later card, and no protocol error. Largest escaped UTF-8 card: 1364 bytes. These measurements do not establish maximum-capacity exhaustion.

Each run first reopened its exact session after terminal cleanup. A second independent backend process then opened the same durable ID and obtained a new immutable history revision without replay. Notice rows, combined protection decision/summary, outcome and changes matched selected live final facts for all seven sources. Missing rows changed from live `missing_source` to saved `not_recorded`; no source facts were recovered by scanning current files. The comparison deliberately excludes scope-specific card/message IDs, revision, origin and omission reason.

Completed run ID `17cbeb07-c7e9-462b-92f6-0ae5c5f8ea37`, activity `3cd569f4-b6ff-4cc0-882f-f2e15d093d84`, durable session `70b67f5c-575d-4524-84ce-9d4a5d238da4`; other exact IDs and original envelopes are in the capture artifact.

Cancellation did not produce a `bash_file_tracking.status:canceled` source record in this actual run; its notice remains unavailable. [Earlier synthetic persisted-source observations](bash-notices-870-observations.md) establish selected `canceled` tracking notice parity separately. They also cover individually reported humanize decisions, 35-entry limited/unsupported activity, unknown status and legacy records. Those selection observations are not relabeled as actual assessment execution.

## Mission Control

Cua Driver 0.34.0 launched owned Apple Terminal instances and captured exact PID/window state at 120 by 30 cells. Native live completed-read observation showed the same four notice values as rich stdio, independently from intent, literal command and output count. A separate live approval observation displayed the owning Bash Protection modal; it obscured underlying notice values, so pending values were not claimed from covered pixels. Scoped Escape denied that approval. Fresh screenshot then showed `Bash protection • denied by user`, other notices `not reported`, separate intent/command and denial explanation; no approval dialog remained.

Mission Control independently resumed each of the seven exact durable live sessions without a new prompt/provider request. All four selected notice values matched rich live and saved projections. The command-limit source initially scrolled to its long command, hiding notices; one targeted background transcript scroll revealed them. Completed inference selection and effects caveats wrapped without clipping. Canceled card said canceled, not effects undone. Missing values said `not reported`, never zero/success.

Local screenshots under `/tmp/magi-870-live`:

| File | SHA-256 |
| --- | --- |
| `native-live-final.png` | `4696bacb507b257939c9346b439a7cdc9fbf5da5941d01286a7d97427469da6e` |
| `native-approval-pending.png` | `2d23412d72cc69e09692a6abc957e6609fc8006c46321db586fdd369b0945719` |
| `native-denied-final.png` | `27d0538d7ee72f7274d1c7d014cefd757b605d22591e61bf00b07ba3052086f6` |
| `replay-completed.png` | `a2f43e47d6d0883bda2a54b074025e9a0a092954e8d85ac9132784493a92c13e` |
| `replay-skipped-scrolled.png` | `363b38ee40ba6f801090172f064b035ec9cc94547972b38bb02e266886269241` |
| `replay-tracking-timeout.png` | `6b3f22a2a0be0dcd5c76d4fe52e65c1eed6db61fe6004f83c21adf3667921bc3` |
| `replay-approval-denied.png` | `9d1f9c29434ee4c0fa9adb5e79569aa40e078587fcaf35e4cc73a3dbaa8c29ff` |
| `replay-allowed-by-user.png` | `7ce999345311e3f2022eabc9631c3edfd71684be9b4a4ade8718544a5808761f` |
| `replay-cancel.png` | `9b27e302cb106e49ceb628ff7899766e61f4de07909d249eaf77efe86163265d` |
| `replay-legacy.png` | `727c8d17c2f34a090056b424e96e2cf1e8320f4e88e96a553475688ea0de470d` |

Screenshots were inspected locally, not committed; selected artifact rows exclude shell startup, personal window title and unrelated menus.

## Backend acceptance mapping

- [x] Equivalent public protection/tracking information: actual completed/skipped/timed-out/denied/approval and absent reports, canceled source selection, live/replayed Mission Control.
- [x] Separate labels: one supported `results` block with fixed labels; consumers need neither prose parsing nor raw metadata. Native notices remain separate from intent, command and output.
- [x] Truthful totals: actual one-file inferred read; explicit unavailable timeout/cancellation; earlier first-32-of-35 and unsupported-entry captures state full totals unknown, not verified effects.
- [x] Live final/exact saved agreement: seven actual runs, same-child and independent reopen, scope-specific omissions preserved.
- [x] Actual backend/native evidence and provenance: revision-pinned live `tool.card`, independently reopened `history.page`, native screenshots/selected rows and exact executable hash published.
- [x] Compatibility and ownership: base-only client unchanged; actual pending approval/explicit answer/cancel/terminal flow, one admitted turn/call per live source, no replay on reopen. Source review retains existing 32-event/32-frame queues, deadlines, admission and authoritative core budgets without another execution path.

This closes #870's backend evidence gap within its permitted bounded observation scope. It does not close Ma-gi #35/PR #46 frontend acceptance or #871 outcome-warning work. Consumer handoff must use the pinned contract/source/binary, not installed package version.

## Incidents, review and cleanup

The first isolated risk-cache key used `/tmp` instead of runtime's canonical `/private/tmp`. Cache lookup missed; non-forwarding proxy timed out and configured auto-deny prevented command dispatch. That completed durable failed turn remains recorded locally, not reported as completed tracking. Cache keys were corrected before a fresh admitted session/turn; the failed accepted turn was not replayed. Its original capture remains `/tmp/magi-870-live/completed/capture.json`.

The first native provider counted model-list GET as a generation response, so the live UI showed only final assistant text, not Bash. That completed observation remains local, not acceptance evidence. Model-list handling was separated before a new read-only native run. Later cleanup found that earlier helper already expired; attempted PID-specific termination reported no such process, with no broad process-name kill. Accepted shell/file effects were not reverted.

Background click on native approval close control returned unverifiable and did not change the modal. After fresh verification, exact-window foreground Escape denied it; fresh state confirmed public denial. Driver reported a frontmost-app transition; no input was sent to another app, no allow key or global quit was used. Command-limit background transcript scroll was separately verified.

After exact process inspection, only ten owned idle CLI children were sent SIGTERM. Scoped process inspection found no matching children, helper processes or isolated sleep. Terminal apps/windows were left intact. Cua session ended; disposable relay/provider/launcher scripts were removed. Isolated data/captures remain local. No repository restore/revert occurred in this continuation; historical edits and incidents remain documented.

Additional review covered captured allowlisted values, null semantics, persisted versus ephemeral facts, decision priority, scope identities, selection bounds, escaped byte measurements, and no-replay behavior. Formatting, locked compilation, all-target/all-feature Clippy with warnings denied, diff checks and generated-site refresh were repeated. No correctness tests, test CI or retained replacement scripts were added/run.

Unobserved: remote assessment quality, every late-event race, maximum-capacity exhaustion, uncertain append outcomes, Linux, and frontend consumer rendering. These are not claims made by the bounded backend observations.
