# #865 live-to-reopen observations

## Provenance and limits

Observed 2026-10-07 on macOS 27.0.1, arm64, Rust `1.98.1 (48a229cea 2026-09-01)`. Executable: worktree `target/debug/magi-code`, built with `cargo build --locked --bin magi-code`.

Final captures used branch `issue-865`, base `dc05efa8dd5e82a967d00eb888dc261f578b5d8d`, plus uncommitted Rust changes. They are not clean-commit captures. Reconstruct source against this base with `git diff --binary dc05efa8 <delivery-commit> -- '*.rs' | shasum -a 256`:

```text
Rust patch SHA-256: 965c18060712db85a644d88fe004619b65d12e6481998736ce5a257aa5fdc5fa
Executable SHA-256: 9871f89d85584a6181ac45b70a0504d5d9c459318cc82c4cc036104350ef1904
```

[Selected actual edit cards and terminal records](../features/local-agent-traces/tool-card-history.json) retain original card objects and wire sequence numbers inside a reduced observation document. This is not a complete protocol stream or a decoder fixture. Parent cards are outside this selected artifact; the collector observed their explicit identities.

Disposable cwd and `MC_HOME` were under `/tmp/magi-865-observation`. A fixed synthetic OpenAI-compatible provider served loopback only. External proxy settings pointed at closed loopback port 9; Jev was disabled. No user settings, real credentials, remote provider workflow, native frontend or Ma-gi working tree were used.

Actual `serve --stdio` ran through Unix pipes: `cat | magi-code serve --stdio | cat`. Disposable Node plumbing queued fixed provider replies and sent explicit protocol commands. It contained no assertions, pass/fail checks or reusable correctness scenarios. Bounds: 20 minutes/relay, 20,000 frames/20 MiB, 64 provider requests, 8 MiB/request, 128 KiB partial frame, 15-second response waits and 30-second terminal collection. Saved paging stopped after 200 pages. Helpers were removed after collection.

## Actual effects and reopened cards

Final active instance `476a884d-1c1a-460c-966f-5dbf800edb0d`, session `45e52cf1-5eee-4623-850e-3b0f495ea650`, observed 12 identities and 76 rich snapshots across four admitted turns. Eight synthetic provider requests were collected.

| Scenario | Live final and exact reopen |
| --- | --- |
| Successful edit | `success` / `applied`; removed `let value = 1;`, added `let value = 2;`. Same selected blocks, public facts and Code Mode parent relationship after reopen. Stored preview: 325 serialized bytes, six lines. |
| Real partial edit | Two source files were read in one Code Mode execution; second file had macOS `uchg`. First commit succeeded; second atomic rename failed. `failure` / `partial`; preview contained only first file's removed `before` and added `after`. Stored preview: 304 bytes, six lines. First file remained changed; second remained unchanged. Immutable flag was removed afterward. |
| 160-line replacement | `success` / `applied`; stored preview stopped at 128 lines, 1792 serialized bytes, `truncated=true`. Both projections selected the same first ten removed lines and `diff_lines:size_limit`; neither implied the preview described every change. |
| Synthetic multiline private key | `success` / `applied`; both projections showed removed `public` and added `<redacted>`, with `text:redacted`. Stored preview: 313 bytes, six lines. Synthetic private-key body did not enter persisted preview or rich cards. Redaction occurred before line truncation could cut delimiters. |

All four run terminals reported completed/durable. Final reopen revision `af9c7060-ce04-4085-b85f-972442a9efd7` had 20 entries and a 15,452-byte result. Repeating that page returned identical selected content. An older revision returned `stale_revision` without changing attachment. Live and saved IDs differed as specified; comparison used retained facts and explicit remapped relationships, not titles.

An independent child reopened this exact session without executing tools or requesting provider generation. A separate final-binary turn, instance `f4c2f649-56ec-411c-85db-9a4684aadc31`, replaced one line with twelve long quote/backslash/Greek-letter lines. Stored preview: 7993 serialized UTF-8 bytes, ten lines, longest line 1023 bytes, `truncated=true`. Live and reopened cards retained identical semantic lines and omissions. Card sizes were 3624/3625 bytes; the difference was the live/saved origin string, not lost content.

## Display append failure after effects

Final fault session `30e83aaa-fd77-44cf-ac25-2d675b23662c`, run `6a91c9db-c48f-4079-ac66-2d8f0dcbbba3`, used an isolated configured `before_tool` hook restricted to `hash_edit`. After required call persistence, the hook appended one synthetic unknown padding record to leave 128 bytes below the existing 64 MiB session ceiling. No production fault hook was added.

Hash Edit changed `failure.rs` and durably recorded its successful result before attempting the preview. Existing preview append budget rejected the 633-byte event with zero remaining bytes. Exactly one `fault-edit` call/result was recorded; no preview record existed. No tool was resent and no edit was rolled back.

Live final card retained `success` / `applied`, the updated-file row and `diff_lines:not_recorded`; it did not advertise the unpersisted diff. Persistence warning preceded terminal sequence 23: completed/degraded, null history revision. Oversized snapshot produced `history_limit` and required explicit reopen.

After terminal collection, the collector removed only its own synthetic padding record from this disposable session. It retained every execution/display/terminal record; this was fault-fixture cleanup, not personal-history repair. Exact reopen then retained the same successful applied facts and missing-preview omission. File contents remained `let value = 2;`. Three synthetic provider requests were collected, including continuation after the successful tool result.

A preliminary capture on an intermediate build inserted padding during provider response handling, before tool admission. Replay size checks stopped that run before the edit; it is a setup observation, not final acceptance evidence. The final hook capture above supplies display failure after effects. Final-binary read-ceiling refusal is recorded separately below.

## Saved-source and paging observations

Static sanitized source histories exercised the actual final-binary session reader and projector, without filesystem reconstruction or provider calls. Rich instance `491c71e8-a192-41a7-9ad3-1d497b57e13c` opened `history865` at revision `5e24454e-0503-40f9-9f33-f4ff1fd160f1`.

| Source | Observed saved representation |
| --- | --- |
| Legacy result without preview | Successful applied outcome retained; `diff_lines:not_recorded`; attempted arguments were not an applied diff. |
| Unique valid preview | Applied diff restored after its execution result. |
| Newer preview schema, duplicate previews, early preview, wrong parent or sequence | Execution facts retained; applied preview unavailable. |
| Duplicate call/result IDs in one scope/turn | Base summaries retained with null rich attachments, including duplicates after a completed result. |
| Reused display ID on distinct results | Both applied previews unavailable; no last-writer-wins detail. |
| Same call ID at top level and beneath Code Mode | Two distinct cards, correct result attachments, only the nested card attached to the recorded Code Mode parent. |
| Child points at ordinary Read | Missing ancestry, not an invented Code Mode parent. |
| Result without recorded call | Result-backed outcome retained; ancestry/metadata unavailable. |
| Missing terminal result | `interrupted`, not failed/successful; history completeness remained false. |
| Call/result tool-name mismatch | Exact open returned `session_invalid`; previous attachment and page stayed unchanged. |
| Session exceeds existing read ceiling | Final instance `c06ea043-a92c-494e-b2e4-124f19c08e11` returned `history_limit` opening padded `history865`; status and pages retained previously attached good session `45e52cf1-5eee-4623-850e-3b0f495ea650`. Padding was removed afterward from the disposable source. |

Seven saved pages contained 207 parts and 193,198 total serialized entry bytes:

| Page | Entries | Serialized UTF-8 result bytes |
| --- | ---: | ---: |
| 0 | 37 | 30022 |
| 1 | 2 | 24411 |
| 2 | 2 | 24409 |
| 3 | 17 | 32356 |
| 4 | 57 | 31562 |
| 5 | 56 | 31437 |
| 6 | 36 | 20091 |

A 60,000-byte assistant message containing quotes, backslashes and Chinese characters crossed pages as eight contiguous parts. First seven text parts were 8570/8571 bytes; final part was eight bytes. Only the final part had `last_part=true`. Pre-tool assistant boundary remained separate. Activity cards attached only at part 0.

Repeated page 0 and page 0 after failed malformed open were byte-equivalent JSON results. Invalid cursor returned `stale_revision`. Appending an unmatched display record invalidated the revision; two requests remained stale until exact reopen produced a new revision. Reusing a protocol request ID returned `duplicate_id`; status still reported `history865` attached. These read-only captures made zero provider requests.

Independent base instance `a53b641a-5126-427c-8755-05a4cad6fcb7` received the original sixteen ordered capabilities and initialization keys `capabilities,limits,status`. Five reopened pages used only `kind,last_part,message_id,part,partial,text`, without cards or rich events. Largest result: 29,424 bytes. Provider requests: zero.

## Review, setup incidents and remaining gaps

Required execution records, preview identity/scope checks, owned append ceilings, escaped whole-entry measurement and failure-before-attachment replacement were reviewed in source. `ToolResult.display` remains skipped during serialization/deserialization. `tool_applied_preview` remains local-only; provider replay ignores it. Collected continuation requests contained no preview-event marker. That absence supports the reviewed projection boundary; it is not proof against every possible leak.

Setup incidents stayed separate from acceptance: background relays ended with their shell lifetime; a `turn.start` request incorrectly supplied a revision and was refused before execution; initial static files lacked required private permissions; base initialization omitted required capability array. Corrected observations used fresh admitted children/requests. No uncertain accepted turn was retried. Source fixture permissions were set to 0600 before accepted opens.

These observations cover the five backend acceptance criteria in #865 within stated bounds. Pinned #864 observations supply delegated-task/live adapter evidence; this work did not repeat every adapter. Compilation and bounded process observations do not establish exhaustive races, all corruption permutations, maximum 8 MiB/10,000-part exhaustion, uncertain filesystem append outcomes, Linux execution, live remote providers, native rendering/input/accessibility or cross-repository parity. Ma-gi's uncommitted concurrency work was untouched. No correctness tests, test CI or retained executable observation scripts were added.
