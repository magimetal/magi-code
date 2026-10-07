# Tool-card projection observations for #863

Recorded 6 October 2026. These are executed Apple Terminal observations, not a correctness suite or live-provider acceptance. [Captured text and synthetic inputs](tool-card-projection-863-observations.json) contain eight pairs (sixteen frames); outer blank rows, wide tool-box edges and right-side panels are excluded and repeated spacing collapsed. Inner task/feed box rows remain.

## Provenance and bounds

| Build | Source revision | Executable SHA-256 |
| --- | --- | --- |
| Before | `e006ba700a4fd9c4260e15ecb4a480cf1af9fade` | `a7474ff17023709789348da8bce2861c1f2c42f7e723da62d4da329bfba2bff1` |
| After | `fd48176cb48b57f3a6a5ef31501c6f05545e123e` | `8db905723c3993d441b2e1a49abd7f4ae433c3ef7f533130d907610a9030cd0e` |

Both snapshots came from `cargo build --locked --bin magi-code`, debug profile, Rust 1.98.1, on macOS 27.0.1 (26A434). Baseline used a disposable detached worktree. Binary snapshots were copied before another build could replace shared Cargo output.

Apple Terminal viewport: 211 × 67 cells; window: 1497 × 1054 desktop units. Cua Driver 0.34.0 captured each exact window's accessibility text and PNG, without foreground activation. All selected card bodies fit within the viewport. PNG hashes are recorded in the appendix; PNGs remain local under `/tmp/magi-card-863-observations`, not in this repository.

Separate synthetic `MC_HOME` directories and disposable cwd; child environment cleared with `env -i`. No auth file or credential variables. Jev disabled; selected custom provider and HTTP proxies pointed at closed loopback port 9. Seven histories per binary were resumed without submitting a provider prompt. Only direct Bash-mode observation executed commands: three literal six-line `printf` runs total, on baseline, intermediate `aedf9b18` and final `fd48176c`. The retained pair uses baseline/final. Timeout, denial and mutation results in replay histories are synthetic evidence inputs, not executions of those operations.

## Observed adapter comparison

| Adapter / scenario | Before → after |
| --- | --- |
| Bash timeout, known output and cancellation | Timeout title, `timed out after 1s`, explicit exit 0, one output line, intents, commands and cancellation preserved. Fixed public `allowed automatically` remains; risk/confidence removed. |
| Bash missing stream/exit metadata | No exit code in either build; fabricated `0 lines` removed. |
| Grep bounded incomplete results | Eleven-match count, ten preview rows, per-file limit, deadline and 65,536-byte messages preserved. |
| AST Grep timeout | Pattern, scope, Rust language, failed timeout title and explanation preserved. |
| Find / List Files omitted previews | Known counts, four paths/entries, preview-limit notices, incomplete range/index and output-cap messages preserved. |
| Read mixed results | Known 1/3 resource count, three observed lines and permission failure preserved. Missing third result changed from failure to `result unavailable`; absent single-resource line count no longer inferred from output text. |
| Hash Edit stale tag and partial commit | Expected/current tags and reread instruction preserved. Committed and failed resource rows plus retained-on-disk explanation preserved. |
| Write denied attempted preview / successful write | Public denial, resource, four attempted lines and explicit limit preserved without private prose probability. Explicit six-byte successful write preserved. |
| Hash Edit missing saved diff | Known +2/−1 change counts and updated resource preserved; neither build invents missing saved diff text. |
| Web / View Image | Query/path, selected result/provider/model/image facts, four literal response rows and truncation notices preserved. |
| Magi Control | Returned 20% usage snapshot preserved, distinct from UI's current 0%. Compact handoff bounded to four source lines plus explicit omission notice; persisted/provider context unchanged. |
| Code Mode unknown child / partial effects | Two calls, elapsed time, failed/unknown counts, token estimate, attributed rows, tracked-change uncertainty and no-rollback explanation preserved. Script exception and custom child result marker excluded. |
| Code Mode missing counts | Invented zero-call title and success count replaced with `call counts unavailable`; empty feed no longer asserts `No tool calls yet`. |
| Custom / MCP-shaped tool | Observed failed status retained; explicit `Detail unavailable for this tool`, no private argument/result/assessment/protection metadata. No external MCP server started. |
| Subagents | Two settled tasks, one failure, selected reviewer identity/intent and attributed synthetic failure summary preserved. Unknown model/usage not invented. Only selected task g1 expanded. |
| Direct Bash mode | Command and `bash • exit 0 • 9 lines` response summary preserved after restoring empty-activity-preview fallback. Native baseline already displays summary rather than six raw stdout lines. |

## Findings repaired during observation

Initial PR binary `4fd6491b` exposed two presentation regressions: an empty Code Mode feed inferred no calls, and an empty Bash-mode activity preview lost its transcript fallback. Commits `aedf9b18` and `fd48176c` repaired them. All after frames were recaptured against `fd48176c`; static checks passed after each repair and code was reviewed again.

Observer's first `/quit` input accepted slash completion without quitting; subsequent launcher text became an unknown-command diagnostic in disposable histories. State was inspected before recovery, autocomplete dismissed, and process exit verified before further launches. Observer diagnostics were removed only from disposable shell fixtures and clean frames recaptured. No repository changes were restored/reverted; no provider prompt executed. Temporary launcher and histories are transport/input data, not retained test scripts.

## Remaining limits

Replay does not exercise actual stale-tag rejection, permission enforcement, filesystem mutation, cancellation races, dropped-preview reconciliation or live applied-diff rendering. Applied diff is deliberately absent from legacy serialized tool results; this run observes honest absence, not a live diff. Native frontend layout/input/accessibility, Linux, escaped wire budgets, negotiated live/history delivery and cross-repository parity remain unverified and belong to subsequent delivery/acceptance work. No rich capability is advertised.

Passed: `cargo fmt --check`, `cargo check --locked`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `git diff --check`, executable build and site generation. No correctness tests or replacement test scripts were added or run.
