# Bash execution notice observations for #871

## Source and executable

Observed on macOS 27.0.1, arm64, Rust `1.98.1 (48a229cea 2026-09-01)`, with Cua Driver 0.34.0. Final captures use committed backend source `e83205661be851610e9ff249566fac95d113f20f`, built with `cargo build --locked --bin magi-code`.

```text
Executable SHA-256: b02727ee6520ce82e503c962954597f7df744bc732fdc3e0e88fb0165aea32c2
```

Package version remains 0.96.5 with unreleased source changes. Installed/published version alone does not establish this behavior. [Contract](../features/local-agent-tool-cards.md#bash-execution-notices). [Selected backend-produced wire envelopes and native display rows](bash-execution-871-observations.json).

## Isolation and bounds

Disposable home/workspace: `/tmp/magi-871-observation/{home,cwd}`. Home/workspace permissions 0700; settings 0600. Backend children used cleared environments, synthetic readiness value, disabled Jev/tracking/summarizer, no personal history/settings/credentials, loopback HTTP endpoint `127.0.0.1:18981` and closed-loopback proxies. Fixed local OpenAI-compatible responses supplied one Bash call followed by one final assistant response per admitted turn. No remote provider, TypeSafe request, model refresh or external forwarding occurred. Supplied local usage values are synthetic, not billing evidence.

Five independent fresh live sessions used normal backend runner, persistence and negotiated `tool.cards`, not synthetic transport or another execution path. Each collection allowed at most two local generation responses, 8 MiB request body, 200 frames, 1 MiB wire output, 128 KiB partial line and 30 seconds per child. A separate backend child then initialized, opened exact durable ID, requested `history.page`, and shut down without a turn. Original selected wire envelopes retain sequence numbers; skipped frames are not reconstructed.

Controlled Python commands forked one child, separated its process group, attempted one 65,537-byte stdout write and wrote one fixed stderr line, then exited after about 4.2 seconds of configured sleeps at most. Parent lifetime bounded by supplied Bash timeout (1 or 5 seconds; parent sleep 10 seconds cannot extend runner deadline). This creates actual incomplete-pipe cleanup facts without an unbounded escaped child. Collection waited 4.5 seconds between scenarios. Observed flags establish truncation, not an exact full-output byte total. Stdout contents never enter published artifact.

## Actual live final and exact independent reopen

| Scenario | Authoritative facts retained in live and saved cards | Native replay |
| --- | --- | --- |
| Timeout + cleanup + truncation | Failure, exit unavailable; timeout after configured 1s; stdout truncated, stderr not truncated; `stderr reader stopped before pipe EOF after cleanup`; `controlled child explanation`; 2 retained sanitized lines, full total unknown. | Failure mark, timeout title, all five rows readable. |
| Non-timeout cleanup + truncation | Failure, exit unavailable; not timed out; same truncation, cleanup, explanation and retained count. | Failure mark and all five rows readable. |
| Exit-zero limited result | **Failure with exit 0**; not timed out; same truncation/cleanup/explanation/count. Exit code never upgrades outcome. | Red failure mark beside `Bash • exit 0`; all notices readable. |
| Empty success | Success, exit 0; neither stream truncated; cleanup/explanation unavailable; **0 retained sanitized lines**, full total unknown. | Success mark beside exit 0; zero and `not reported` rows readable. |
| Nonzero | Failure, exit 7; neither stream truncated; `controlled failure`; cleanup unavailable; 1 retained sanitized line, full total unknown. | Failure mark beside exit 7, explanation/count readable. |

All five runs emitted revisions 0, 1, 2, 3 for one mapped card. Selected blocks, authoritative outcome and effects (`unknown`) agree exactly with independent saved cards. Scope IDs, revision and origin differ by design. Missing protection/tracking/optional execution rows use `missing_source` live and `not_recorded` saved; overlapping missing-row counts remain unknown rather than summed. Run outcome was completed/durable after final assistant response even when Bash outcome was failure; these outcomes remain independent.

Largest escaped selected live card: 1,894 bytes. Largest escaped history result: 2,824 bytes. These observations do not exercise maximum card/run/history pressure. Calls and results were actually persisted in isolated backend sessions; independent `history.page` rebuilt recorded values. No frontend JSONL access, current-file reconstruction or replay supplied saved facts.

## Mission Control replay

Cua Driver launched owned Apple Terminal instances in background. Launch reports preserved foreground app. Exact windows independently resumed same durable sessions with no prompt/provider request. Final screenshots at 120 columns and 43/44 rows were inspected; each execution notice and full-count caveat was readable without horizontal clipping. Native failure/success marks agreed with wire outcomes, including failed exit 0. Intent and command remained separate. Some earlier transcript text was outside viewport; this is not a claim of full-transcript visibility.

Screenshot files remain local under `/tmp/magi-871-observation`; artifact includes selected display rows, exact window IDs and SHA-256 values. Shell startup, personal window title and menus are excluded from published selections. Screenshot hashes:

| Screenshot | SHA-256 |
| --- | --- |
| `native-combined-final.png` | `e24a7d2f5cd6150e8fc82472ebcfbce273f9c41ae64f02558c1ef55898ffa83a` |
| `native-non-timeout-final.png` | `66d5a1c4ad2f36ca0481d01cc9f42f9af3a814bc8bac49359098b45e9bee1e7f` |
| `native-exit-zero-final.png` | `f39c96ba538c0eaf479a91cf93160431cc3cc520a979a5339f1900673f6f68b8` |
| `native-empty-final.png` | `23cd17ee6041ce86df6bfe073c8bf09442c9edfeb8279f98374ed653372a671f` |
| `native-nonzero-final.png` | `5ecf5e489960116cd30289f0a8db781748bbac5a46859627ffded95290d3aff9` |

## No-provider consumer handoff

Consumers can use published sanitized backend-produced final frames and independently reopened pages as artifacts without executing a command or reading JSONL. To inspect retained isolated sessions locally through supported transport:

1. Launch pinned executable with isolated `MC_HOME`/cwd and Unix pipes (`cat | magi-code serve --stdio | cat`), not Node socket pairs.
2. Send ordinary version-1 request envelope with fresh IDs: `initialize` params `{"required_capabilities":["tool.cards"]}`.
3. `session.open` with an exact `session_id` from capture artifact; retain returned revision.
4. `history.page` with that ID, returned revision and null cursor. No `turn.start` or implicit replay. Shut down afterward.

This path needs admitted local readiness but sends no generation request; backend retains exact attachment/history ownership. Published artifacts are portable; isolated local session files are not a frontend dependency.

Ma-gi [#35](https://github.com/magimetal/ma-gi/issues/35) / [PR #46](https://github.com/magimetal/ma-gi/pull/46) still own consumer integration and command/outcome/notice/omission agreement at 320/default/larger native widths. Backend Mission Control screenshots and source/build evidence do not establish that frontend rendering. No Ma-gi code or session-concurrency work changed.

## Review, incidents and cleanup

Initial collector used Node socket pairs, not supported Unix pipes; it reached its deadline with no created session observed. Scoped process inspection found no remaining child. Collection changed to `cat` relays before new admitted work. Initial successful captures found saved optional-row omissions incorrectly labeled `missing_source`; source was repaired, verified and committed before final captures in fresh sessions. Earlier accepted sessions were not replayed or rewritten. A summary-only Code Mode call used unavailable `Buffer` after capture/write completed; retained artifact was read directly, with no command rerun.

Initial native geometry used `stty` rows beyond actual window height; execution notices were visible but status area overlapped. Exact background resize corrected viewport before final captures. Terminal restored an old shell window alongside empty-output replay; title inspection identified mismatch, then correct exact replay window was captured. No input was sent to restored shell and its rows are excluded from evidence.

After exact process inspection, five owned idle CLI replay children received SIGTERM. Scoped inspection found no matching collector, CLI or controlled child. Terminal apps/windows remain intact; Cua session ended. Disposable collection/launcher helpers were removed; isolated durable records/captures remain local. No effects rollback or completed-cleanup claim is inferred from cancellation.

Additional review covered independent selection, deduplication, nullable source/count provenance, saved omissions, UTF-8/escaping, exit/safety retention under detail reduction, authoritative-delivery classification, and unchanged provider/persistence boundaries. Formatting, locked compilation/build, all-target/all-feature Clippy with warnings denied, diff checks and generated-site refresh passed. No correctness tests, test CI or retained replacement scripts were added/run.

Unobserved in this collection: denied/canceled/disconnected runs against this revision, legacy absent streams, redacted/multiline/oversized warning combinations, maximum-budget exhaustion, every late-event race, Linux and Ma-gi width acceptance. Their source rules are reviewed; earlier #870/#864 observations are separate evidence, not new runtime claims.
