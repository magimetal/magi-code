# Bash notice observations for #870

## Source and executable

Observed 8 October 2026 UTC on macOS 27.0.1 (26A434), arm64, Rust `1.98.1 (48a229cea 2026-09-01)`. Debug executable built with `cargo build --locked --bin magi-code` from branch `issue-870`, base `c959e83496bca167eb1b83689697e586cb48ecde`, plus the delivered Rust changes. Captures preceded commit; reconstruct their source patch with `git diff --binary c959e834 <delivery-commit> -- '*.rs' | shasum -a 256`.

```text
Rust patch SHA-256: 6674c870fd03e2f7d1f6d6723bf3ac4983a63e5a5591d76bc3aff4ec24287768
Executable SHA-256: 1334aa87f0186daa64af1a1f663e5979d74169e0dff1dc0467962765d6fe3f2f
```

The binary reports package version 0.96.5 with unreleased source changes. This report does not identify a published release or establish support in an installed 0.96.5 package. Consumer delivery must pin source revision and executable hash, not infer support from version.

[Selected actual captures and synthetic source records](bash-notices-870-observations.json) retain original `history.page` envelopes, sequence numbers, immutable revisions, cards and selected native terminal rows. They are process output from synthetic persisted inputs, not invented wire examples or evidence that those commands executed.

## Isolation and collection

Disposable workspace and `MC_HOME`: `/tmp/magi-870-observation/cwd` and `/tmp/magi-870-observation/home`. Session files were 0600; home/session directories were 0700. CLI children used cleared environments, an isolated home, Jev disabled, no personal agent settings/history/auth, a synthetic custom-provider readiness value and provider/proxy endpoints at closed loopback port 9. No `turn.start`, model refresh, provider request or tool execution was submitted.

The final stdio child ran through Unix pipes, `cat | magi-code serve --stdio | cat`. Temporary Node plumbing sent initialization, nine exact opens, one page per open, and shutdown. It correlated responses only; no assertions, pass/fail scenarios or reusable correctness checks. Limits: 30 seconds, 100 frames, 200,000 output bytes. All nine opens/pages returned without error; pages were complete. Final child instance: `b1fcf906-071e-4184-b616-c0c8d2a31cc6`; page sequences 3, 5, 7, 9, 11, 13, 15, 17 and 19. An earlier pass used the same synthetic sources; published captures were repeated after final review repairs.

Cua Driver 0.34.0 launched separate Apple Terminal instances in background and captured each exact replay window's accessibility text and PNG. Mission Control resumed each same isolated saved source without a provider prompt. Viewport: 120 by 30 cells. Selected artifact rows exclude shell startup, personal window title and menu data; screenshots remain local, not committed. Every screenshot was inspected. All four labels and values were visible, separate from intent and command. Completed and limited aggregates wrapped without losing their selection/uncertainty/effects caveats; the limited frame wrapped `first` mid-word.

## Observed saved/native information

| Source | Actual saved card and corresponding Mission Control replay |
| --- | --- |
| Completed | Humanize `no added prose`, Bash `allowed automatically`, tracking `completed`; two deduplicated supported files, R 1 / W 1 / E 1 from three entries; complete selection, not verified effects. Saved detail complete. |
| Command limit | Tracking `skipped (command limit)`; three other values unavailable. |
| Canceled tracking | Tracking `skipped (canceled)`; no inferred zero or rollback claim. |
| Timed-out tracking | Tracking `timed out`; other values unavailable. This source records a tracking timeout, not command cancellation. |
| Denied | Separate Bash `denied by user`; combined decision `denied`; saved observed outcome failure, effects unknown. |
| Approval required | Separate Bash `approval required`; combined decision `approval_required`; notice does not answer an approval. |
| Legacy metadata absent | All four values null with `rows:not_recorded`, count 4; Mission Control says `not reported`, not completed or zero. |
| Limited and unsupported entries | Select first 32 of 35; 31 supported files, R 31 / W 31 / E 0; one unsupported selected entry; full totals unknown, not verified effects. Saved `rows:unsupported_source`, count null after merging overlapping losses. |
| Unknown tracking status | Tracking/activity values unavailable despite an activity array; unknown status not exported. Saved row omission reason `not_recorded`, count null after absence/unsupported losses merge by priority. |

Except completed and limited sources, missing values use known `rows:not_recorded` counts of 3 or 4; mixed loss uses unknown count. Native unavailable values consistently say `not reported`. Tracking statuses remain independent of card outcome and changes.

## Screenshot provenance

Local PNGs under `/tmp/magi-870-observation`:

| File | SHA-256 |
| --- | --- |
| `final-completed.png` | `96a8d5170596aec515fd5dbdbd18db653759a8c680835d1f56b38434e9ba6236` |
| `final-skipped.png` | `0fc51f44bbd89582e6161aaeecba7c4334d3e1ab87822942f09a2821fc4b6deb` |
| `final-canceled.png` | `2da2066b569d1bda60b34d111462402185ce7d7a7514f88823bd571507e9c786` |
| `final-timed-out.png` | `d6c6771c198e34da3b33850ec150e0c3fc081ba3f71bb706690899a706ead102` |
| `final-denied.png` | `560b93773ad129f608578b99a411aa58d87bd74167a92ba41d95041fc4459327` |
| `final-approval.png` | `d9f09b092f14990fc80774c23c1bf4aeb7194683a7e3f4110375fe7298dd47a3` |
| `final-legacy.png` | `4c1e72aa13188c1c0a1b0c15851f6ac36a0c6d0f4612cdf07122acd11b138ecd` |
| `final-limited.png` | `f345f18ca8426667ceee9707a7c726294bd3fd3ccd349d90cefb13c3dbc87e1a` |
| `final-unsupported.png` | `13980232890cb418661b0a56b946b8a77bf781c6cd836a01a69e98ad316d2df7` |

## Review, incidents and outstanding acceptance

Additional source review covered allowlists, first-32 selection, null semantics, late notice merging, preservation of output blocks/outcome/effects, independent protection labels across core reduction, aggregate loss retention and existing escaped card/run/history budgets. Final review aligned enum ordering with protection priority and recombined retained notice decisions on quarantine-only metadata updates; all published captures were repeated against the rebuilt binary. These repairs were source-reviewed, not exercised as live event races. A preliminary anchored edit accidentally removed a declaration and failed formatting; it was repaired before successful compilation. Recorded source edits occurred; no repository restore/revert was performed or claimed.

Preliminary native cleanup exited the first idle Mission Control child with Ctrl-C. The next background key action was refused with `same_pid_keyboard_ambiguity`; it was not replayed or escalated to foreground. After inspecting exact owned CLI command lines, the remaining eight preliminary and nine final idle CLI replay children received SIGTERM. Process inspection found none remaining after each pass. Terminal applications/windows were left intact; no user's app was killed. Both Cua sessions ended. Temporary relay/launcher files were removed; isolated evidence/source files remain local.

Formatting, locked compilation, all-target/all-feature Clippy with warnings denied, diff whitespace checks and site generation passed. No correctness tests, test CI or replacement scripts were added or run.

Actual live `tool.card` captures and live-final-to-exact-reopen comparison remain unavailable: rich stdio execution uses the provider runner, and this task did not authorize provider requests. No alternate runner or synthetic live wire was introduced to fill that gap. Late-event races, maximum-capacity exhaustion, old-client runtime compatibility, live assessment/tracking execution, Linux and Ma-gi #35/PR #46 acceptance remain unverified. Saved/native observations and compilation do not close those acceptance criteria.

## Later acceptance continuation

The limitation above describes this report's original collection, not current delivery status. [Subsequent live acceptance observations](bash-notices-870-live-observations.md) collect actual normal-runner `tool.card`, independent exact reopened `history.page`, live/replayed Mission Control and base-only compatibility at source `fd5a587edb1057db6de895aa77fc9a9541fc140e`. They use bounded local provider responses and isolated synthetic risk-cache records; no remote provider request or alternate execution path. Historical unavailable-evidence statements and incidents are retained rather than rewritten.
