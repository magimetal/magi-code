# Resource-operation facts: #875 observations

## Source and executable

[Contract](../features/resource-operation-card-facts.md). [Sanitized wire envelopes and native excerpts](../features/local-agent-traces/resource-facts-875.json). Installed version alone does not identify this implementation.

| Stage | Source commit | Debug executable SHA-256 | Published observations |
| --- | --- | --- | --- |
| Initial implementation | `4ac75fc4bc2f7a80f43cdb837359d798fcca701c` | `fff3012048afc5ddc1d576be9732504dd0e48c9dfb57409aaa82526acfc099bc` | Fourteen unchanged non-Read scenarios; legacy-search native replay. |
| Final Read guard | `fe2f3ee5b4bf28b8a367f401505e802627cc5862` | `cd2e899b25f66a6d1fc3c431fa6e27e1bf630ee594b7a3c379ae8ea42c286cff` | Five fresh Read runs; two independent legacy reopens; final legacy-Read native replay. |

Environment: unreleased magi-code 0.96.5, Rust 1.98.1, macOS 27.0.1 arm64. Final executable hash checked again before publication. Later evidence-only commits leave executable source unchanged. Earlier non-Read observations retain their original build association.

## Method

Normal runs used isolated settings, session storage and disposable corpus. A synthetic loopback SSE provider drove existing `serve --stdio` runner through Unix pipes. A fresh independent backend supplied each saved observation through exact `session.open` and `history.page`. Neither reopen nor native replay reran tools or reconstructed facts from current files. Captures contain original final `tool.card`, service `run.finished` and saved response envelopes.

Collector bounds: 75 seconds/child, 1 MiB stdout, 200 frames, 128 KiB partial line, 8 MiB provider body. Provider served at most two generations, then HTTP 429. Ordinary successful runs made two local requests. Final aggregate Read made one request; its durable tool result preceded continuation failure at context threshold. No remote provider workflow or live provider credentials used.

Publication replaces identifiers with consistent aliases and isolated paths with `/observation` or `/legacy` roots. Counts, nulls, outcomes, flags, sequence numbers and card blocks remain unchanged. Native excerpts exclude process/window identifiers, personal titles/menus, timestamps and trailing accessibility borders. Raw screenshots and original captures remain outside repository. Native accessibility text records rendering; it does not establish Ma-gi accessibility acceptance.

All nineteen published normal scenarios had identical live/saved blocks, outcome and changes before sanitization. Origin, identity, revision and missing-source/not-recorded provenance differ by design. Observations cover final frames, not every intermediate frame, maximum-budget behavior or all corruption/race combinations.

## Recorded results

| Scenario | Facts |
| --- | --- |
| Mixed Read | Three requested, two succeeded, one failed. Selected two-line resource partial; missing file unavailable; empty successful resource supplied zero lines. Tool success coexists with resource failure. |
| Limited Read | 400 supplied source lines, 401 retained output lines from a 401-line file; partial. |
| Skill selector | Full skill supplied five lines; second skill target with selector failed with explicit selector rejection. |
| Permission Read | Real EACCES; failed resource/tool, supplied lines unknown, retained output zero. Run completed durably. |
| Aggregate Read | Three requested, two succeeded, one omitted. Aggregate limiting true; supplied source counts unknown; retained output lines 1/1/0. Tool succeeded; run failed durably during continuation. |
| Limited/context Grep | Three primary matching lines, two context lines, six output lines including header; exact total ten. Scan complete; results/per-file limited; next offset three. |
| Zero Grep / AST / Find | Complete scans, known zero, explicit no matches. |
| AST outline | One returned entry; partial/workset limited. Search output-line count null. |
| Filtered outline | One complete entry; name `second`, symbol type `function`, exports/digest/public-member filters preserved. |
| Rewrite preview | Explicit read-only operation, six output lines. Count does not mean six AST matches; no applied edit. |
| Partial AST | Oversized file skipped; zero output, partial scan. Not no matches. |
| Deadline AST | Timed out and partial; scan incomplete, zero output, failed tool. Run completed durably. |
| Limited Find | One returned, exact total two, next offset one. |
| Mixed listing | Seven files, five directories, twelve entries; complete. |
| Capped listing | 1,000 returned files, zero directories; incomplete. No full directory total. |
| Files-only empty listing | Zero eligible files, complete; directory contains excluded directories. No claim of unrestricted directory emptiness. |
| Failed listing | Missing directory; failure, counts/completeness unknown. |

Deadline intervention: process-group SIGSTOP shortly after running card, then SIGCONT after roughly 31 seconds. Producer's real 30-second timeout fired. This records timeout projection/persistence under controlled suspension, not natural workload timing or performance.

## Legacy and Mission Control

Synthetic historical Read/search JSONL fixtures came unchanged from earlier #863 observation storage, retaining original working directory. Permissions corrected to 600; no fixture tool execution. Final-build exact reopen selected recorded facts:

- Three-resource Read retains success/failure/count evidence. Missing aggregate-retention flags keep supplied lines unknown despite anchors. Single-resource legacy Read also keeps unrecorded counts/completeness unknown.
- Grep retains eleven returned versus ten preview lines; total/completeness unknown.
- AST retains failed timeout with unknown output count.
- Find retains five returned/nine seen, without claiming exact total.
- Listing retains four files/one directory and recorded truncation.

Exact owned Mission Control replay windows and screenshots covered nineteen initial normal scenarios plus two legacy fixtures. After final guard, five fresh Read replays and legacy Read were recaptured and visually checked. Published excerpts correspond to fourteen initial non-Read scenarios, five final Read scenarios, final legacy Read and initial legacy-search scrolled evidence. Initial mixed-Read screenshot lacks companion text metadata and is excluded from artifact.

Final legacy Read screenshot shows supplied lines/completeness as "not reported," never zero or false. All Read fact lines legible and unclipped. Legacy-search scrolled capture exposes Grep eleven/unknown total and AST timeout; upper/top captures establish no additional visibility. Screenshots cover visible rows in recorded window state, not every offscreen row or Ma-gi portrait/keyboard/clipboard/input/error acceptance.

## Incidents

- Initial retention accounting stripped mixed-Read detail to approximately 2 KiB. First capture retained outside repository. Actual retained-card accounting replaced hypothetical future-core reservation before implementation commit.
- Rejected anchored patches had no partial application. Duplicate tuple and missing equality derives repaired before successful checks.
- Initial full collector output exceeded 65,536-byte tool transport limit; aggregate capture file was not written. Existing sessions inspected/recovered; later captures individually bounded.
- Corpus batch stopped after 34 writes. Completed writes inspected before remaining setup; batch not blindly replayed.
- Initial aggregate run compacted history and made six local HTTP attempts: two generations served, later requests rejected with 429. Its saved capture is excluded from parity evidence. Fresh no-compaction replacement matched. Final Read build repeated aggregate observation and recorded context-threshold continuation failure.
- Legacy reopen first failed permissions, then active session lease. Permissions corrected and owned replay children stopped before independent reopen succeeded.
- Native sibling-window restoration and uncertain resize resolved through exact-window observation. PageUp and screenshot-dependent scrolling refused when targeting ambiguous; no foreground escalation. Later targeted scrolling verified.
- Image-provider overload delayed final legacy screenshot inspection. Only image viewing retried, not backend/tool runs. Final inspection succeeded.
- Latest supplied host execution record at continuation: 1,176 mutation calls, 191 shell calls, complete. Bounded samples include source edits and disposable corpus/evidence. Historical record is neither current diff nor final-session totals. Clean status does not imply no edits. No intentional edit/revert/reset/restore incident recorded; shell side effects and full restoration not independently proven. Later publication/cleanup add mutations/calls.

## Cleanup and checks

Twenty-one earlier owned replay CLI children stopped; absence checked. Six final owned CLI children matched to exact launcher/session arguments, terminated by PID; absence checked. Scoped process inspection found no collector/backend/replay processes. Only Cua session `resource-875` ended (`active:false`); shared daemon and unrelated app owners left running. Twenty-nine owned `.command`/`.mjs` helpers removed through anchored file removal. Captures, screenshots, isolated settings/sessions and corpus retained. No correctness or replacement scripts retained.

Source review, `cargo fmt --check`, `cargo check --locked`, strict all-target/all-feature Clippy, final binary build and `git diff --check` passed. Site documentation regenerated. No correctness tests or test CI added/run. Compilation does not establish runtime correctness; observations provide evidence within recorded bounds.

Schema 1 and `tool.cards` negotiation unchanged. Contract defines fixed labels, nullable strings and count units; external label agreement not claimed. No raw metadata endpoint, provider-output change, frontend tool execution or filesystem reconstruction introduced.

Ma-gi [#37](https://github.com/magimetal/ma-gi/issues/37) retains separate consumer acceptance: keyboard, native clipboard/input, visible errors, long Unicode paths and portrait/default/larger widths remain unverified here. User decision excludes accessibility/VoiceOver from that issue. Ma-gi source and session-concurrency work untouched. Linux, exhaustive saturation/corruption/races and remote-provider behavior outside these observations.
