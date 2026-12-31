# Host-initiated turn observations

Historical evidence for the [host-initiated turns contract](../features/local-agent-service-turns.md), extension revision 1, prepared for #992.

The first two sections describe implementation commit `3f460d99ac5740f4877b45163f6570e1dc0d9f91`, package 0.121.0, macOS 27.0.1 on arm64, rustc 1.99.0. Debug executable SHA-256 `51066c27f37128c72354cef5826af623e5264fb19921e45f3f233107d56cd30d`. A disposable Python client, separate from the backend code, exchanged frames over real pipes. It used an isolated `HOME`, `MC_HOME` and working directory, a scripted loopback model server, and a fake `agy` program for native permission requests. No live credentials or real model providers were used. The client was not kept in the repository. The [second](#second-review-follow-up), [third](#third-review-follow-up), [fourth](#fourth-review-follow-up), [fifth](#fifth-review-follow-up), [sixth](#sixth-review-follow-up), [seventh](#seventh-review-follow-up), [eighth](#eighth-review-follow-up) and [ninth](#ninth-review-follow-up) review follow-ups, the [second part of the ninth](#ninth-review-follow-up-second-part) and the [tenth](#tenth-review-follow-up) describe later commits.

The general scenarios made 66 checks and all passed.

| Observation | Actual outcome |
| --- | --- |
| Legacy client without `service.turns` | Sixteen capabilities, no descriptor, no `service_run`, history kind `user`, both methods `unsupported_method`, no `sessions/service` directory. |
| Unsaved attached conversation | Status after the work matched status before it. The conversation stayed unsaved, discovery was unchanged, and a later ordinary turn contained no host text. |
| Saved attached conversation | Its history revision still paged after host work, and it accepted another turn. |
| Two opportunities in one work context | Same work session ID. The second request replayed the first with its host notice. |
| Model request | Host text appeared only in the user role, after the notice. `#git-status` stayed literal. No title request was sent. |
| Competing work | Ordinary and host starts returned `busy`. A second process got `session_busy` for the context and a `running` duplicate for the key. |
| Wrong identity | The attached session ID could not cancel the run, answer its approval or answer its client tool call. |
| Cancellation during approval | `cancelled`, no native effect, attempt recorded. A later approval in the ordinary conversation still worked. |
| 24 forced kills, 0–345 ms after sending a start | 2 `not_found`, 3 `not_started`, 3 `interrupted`, 16 `finished`. No model request had been sent for the first two states. No recorded key ran again. No crashed context was discoverable. |
| Kill after a synthetic write, before the run finished | `interrupted` with `effects:"unknown"`. Repeating the key did not repeat the write. A new key continued the context without a second write. |
| Input closed during a run | Attempt recorded as `finished`, `cancelled`. |
| Compaction inside a work context | History rotated and work continued. The two host inputs stayed `service` in the rotated file. The continuation that magi-code wrote after compaction was saved as `automatic_continuation`. Both attempts remained readable. |
| Permission repair | Accepted the new directories after leftover lock and temporary files were removed. It still refused an unknown file. |

## Review follow-up

An independent review of commit `351bcc99a5d3c6b41f22566d0dc61d39e990ea0e` reported six problems. Each was reproduced on that code, then exercised on the fixed code. These runs made 86 checks on the executable above, 40 on a copy with fault injection, and 32 on a copy that also ran the non-Unix ownership code on macOS. All passed. Only disposable source copies were instrumented.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| Later input after interrupted work | After a kill, the next model request held the old instruction without its call, receipt or any sign of interruption. | The request held the call, the receipt and one automatic note before the new input. Kills before a tool call, after a call without a result and after a result were exercised, plus cancellation and a provider error. Calls without a result were named, and no result was invented. |
| Origin of automatic messages | Continuations and review corrections had no label. A person who typed the host header was classified as the client. | Four kinds of automatic continuation, the review correction and delegated task prompts were labelled in the live request. Later turns repeated only the two continuations that are saved: after a response with only reasoning, and after an announced tool call that was not made. The other two continuations and the review correction were not saved. The copy of its task that a subagent keeps has no label. The person stayed a person. |
| Final record with a failed directory sync | The event said `degraded` and the lookup said `durable`. | After the run ended, in eleven fault cases and two kills around the final writes: event, lookup, restart and duplicate agreed whenever a final record was visible. No known key ran again. A lookup during the final writes was not exercised here; see the second follow-up. |
| 4096 conversation entries plus the hidden directory | `discovery_limit`. | Listed. 4095 and 4097 entries behaved the same with and without the directory. |
| Compaction threshold between the two projected sizes (5690 tokens) | No compaction: the size of a shorter message was checked. | Compacted. The checked and sent messages were the same. |
| Suspended owner, non-Unix ownership code | Two model runs for one key, or `not_started` while the owner could resume. | One run. A second process got `busy` or a `running` duplicate. macOS ownership behaved the same and reported `unconfirmed`. |

Eleven model requests from ordinary conversations, including recovery, kills and cancellation, were identical before and after the fix.

Two findings during the work:

- A follow-up turn could return `session_busy` while background summaries for the same work context were finishing. The child now shares its own writer lock for that context. The compaction run above covers it.
- `sessions repair-permissions` refuses leftover lock files in ordinary sessions too. This change does not alter that.

## Second review follow-up

A second independent review, of commit `c1f7f1fe50437189c89965360d0551122a1519aa`, reported four more problems. The three in code were reproduced on that commit and fixed in `9c3df13a8190d7f30ce34d536f50e3063cbfe183`, debug executable SHA-256 `81b04fb07386af3e8d31d67cd8e47f41a48ada4e4ddb4ae3673f30d501d0668f`. The fourth was wrong text in the contract and in this log.

New checks: 71 on that executable, 95 on a copy with fault injection and loopback addresses, and 39 on a copy that ran the non-Unix ownership code on macOS. All passed. The reviewed code failed 15 of 69 and 31 of 95 of the same checks. The earlier 66, 86, 40 and 32 checks also passed on the new code.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| Tool call ID used again in a later turn, or no ID from the provider | The next request lost the second result, or the call and its result. Ordinary conversations were affected too. Completion review paired the first result with the second call's arguments. | Every call was sent with its own result. Exercised in Chat Completions, Responses and Anthropic requests, live and after a restart, in host and ordinary conversations, with parallel calls over three turns, and, for Chat Completions, with a kill before and after the second result. |
| Repeated ID inside one turn | Responses requests kept the rejected call without a result. Completion review could show the rejected call's arguments. | The rejected call did not run and was not sent. The review showed the call that ran. |
| Lookup between the two final writes | `finished` with `degraded`, then `durable` in the event and later lookups. | `running` until the result was final. Pauses before, between and after the writes were held for 0.3 and 6.5 seconds. Three readers polled through one normal run and six with write or sync faults, and no `finished` answer changed. |
| Owner killed around the final writes | Already correct in four kill positions. | Unchanged: `interrupted`, `degraded`, `degraded` and `durable`, the same after a restart. |
| Duplicate checks of a settled attempt | In two runs, 207 and 305 of 1200 concurrent answers reported a `live` owner that did not exist. | None of 1200. |
| Writers kept in memory | 60 entries after 60 new work contexts. | One. 60 immediate reuses of one context also kept one, and none returned `session_busy`. |

Distinct IDs were sent unchanged, and the eleven ordinary model requests were again identical. A session written by the reviewed code got its lost result back when the fixed code continued it.

After a kill, an Antigravity work context received only the new input. This used the fake `agy` program, not Antigravity itself.

## Third review follow-up

A third independent review, of commit `5e55b36fde121753cab2a1208ad98b00ad38e0c9`, reported two more problems. Both were reproduced on that commit and fixed in `090747fa461a5b680544276801701135433c73b4`, debug executable SHA-256 `cd72b1a34081861f837580a4372625f7fc95ff3f83a4266cd4d1dc781dc91564`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| A provider ID equal to an ID that magi-code made for another call | With IDs A, A, then the made ID, Chat Completions requests held the third call without its result. Responses and Anthropic requests held neither. The same happened when the provider's ID came first. The saved session had every result. | Every answered call was sent once with its own arguments and result, under an ID of its own. |
| A competing start that reads "no record", then waits while another process runs the same key | While the competitor held the lock, `degraded`, `interrupted` and `not_started` attempts looked `running`, and `durable` ones had a `live` owner. | Lookups and duplicates gave the settled answer in every phase, with owner `none`. |

Call IDs were checked in the bodies of Chat Completions, Responses and Anthropic requests, in host and ordinary conversations, live and after a restart. The 15 ID patterns included chains of made IDs, provider IDs before and after the made one, parallel calls, 64-character IDs, rejected duplicates, and kills before a result. Two more, for Chat Completions, had no provider IDs. IDs already sent did not change as a conversation grew, and saved history kept the provider's IDs. Completion review had the right pairs, as it did on the reviewed code.

The competing start was stopped with signals before its lock and while it held it. Five kinds of ended attempt were used, each with a matching and a conflicting competitor. Other runs stopped or killed a process during admission, directly after its record appeared, and between the final writes. An active owner stayed visible beside a competitor. In 40 unsynchronized races of four starts and two lookups, each key ran once.

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Call IDs | 150 of 418 | 482 passed |
| Call IDs with completion review | 48 of 144 | 144 passed |
| Admission, macOS ownership code | 10 of 43 | 44 passed |
| Admission, non-Unix ownership code on macOS | 10 of 43 | 44 passed |

These four sets ran on copies with loopback addresses, stop points and fault injection. 328 of the call ID checks also passed on the executable above. All earlier checks passed again on the new code: 66, 86, 40 and 32, then 71, 95 and 39. The eleven ordinary model requests were again identical. The totals differ because the client stopped some conversations early on the reviewed code, when a call was missing from the request or IDs repeated, and because one admission check was added later.

## Fourth review follow-up

A fourth independent review, of commit `83aab93bb6900db66da436d1f6390cca5d82c565`, reported one more problem. It was reproduced on that commit and fixed in `10572c79ddc382bf6b40cdd1bd27c1599ca1392a`, debug executable SHA-256 `64581a80c183990a552c4c0a36ded445779dda86365b06ced76e031124b4200b`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| The note about oversized unfinished work gave a refused call the result of another call | `client__share` ran and succeeded. The model then proposed `write` with the same ID, which was refused. In Responses and Anthropic requests the next note said that both reported success. In Chat Completions requests it did not mention `write`. | The note listed the `client__share` result once and named `write` as not run. |

Fourteen cases were run oversized and at ordinary size, in the same child and after a restart. They covered refused calls with another name or other arguments, failed and missing results, several results, and one call sent more than once in a response. Chat Completions skipped the cases that its format or the scripted server could not express. No refused call ran, and no attempt key ran twice, on either version.

| Request format | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Responses | 44 of 292 | 292 passed |
| Chat Completions | 22 of 142 | 142 passed |
| Anthropic | 40 of 258 | 258 passed |

These sets ran on copies with loopback addresses. The Responses and Chat Completions sets also passed on the executable above. Four sessions saved by the reviewed code were described correctly when the fixed code continued them. In 36 pairs of ordinary conversations with the same failures, the next model request was identical on both versions apart from session IDs and the cache keys made from them. All earlier checks passed again.

A new key sent to the same context directly after a run was sometimes refused with `session_busy`, then accepted within 50 ms, although no other process used that context. This happened in 1 of 120 tries on the fixed code, 3 of 120 on the reviewed code and 0 of 120 on `5e55b36f`. The samples are too small to say when it began. The cause was not traced and the behavior was not changed; the contract now mentions it.

## Fifth review follow-up

A fifth independent review, of commit `b0428afc66c20b812c144aaee39b60acc1b12a71`, reported one more problem. It was reproduced on that code and fixed in `51b7ac22ea978cdeb0b03acc8c27e1877bae1987`, debug executable SHA-256 `3f02db996a70c6030515b325d56aa0ecef4b5f93b84cb583d752f815b1e0fc10`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| One Responses stream held two calls with the same call ID, and their arguments finished in another order than their items | `client__share` ran and `write` was refused. At ordinary size, the next request held `write` with the result of `client__share`, and the note said that `client__share` did not run. Oversized, the note listed `client__share` as both successful and not run, and left out `write`. With two `client__share` calls, the result was sent with the arguments of the refused one. | The next request held the call that ran, with its own arguments and result. The note named the refused call as not run. |

The checks read the saved events, the next model request and the dispatch counts. They covered both event orders, both index orders, other names, the same name with other arguments, successful and failed results, kills before a result, repeated items, a third call that never started, and arguments with secrets. Each was run at ordinary size and oversized. Cases with a result ran in the same child and after a restart, except the repeated items and the third call, which ran only after a restart.

| Event order | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Reversed | 187 | 0 |
| Matching | 46, all in cases with secrets | 0 |
| All checks | 233 of 2140 | 2140 passed |

These checks ran on the executable above. In each case one call ran, on either version. Secrets are hidden differently in saved proposals and in the record of the call, so a proposal can differ from its own call. The note then says that the proposal may be the call that started. The reviewed code has no such text, so it could not pass those cases.

In 24 pairs of ordinary conversations with these streams, the next model request was identical on both versions apart from session IDs and the cache keys made from them. An ordinary conversation therefore still pairs the result with the first saved call that has its ID. Four sessions saved by the reviewed code were replayed correctly by the fixed code. All earlier checks passed again, including 692 from the fourth follow-up.

## Sixth review follow-up

A sixth independent review, of commit `09ea3dbd47da620228e1022d3a8f6ed35f794d1d`, confirmed the fifth fix and reported three more problems. All were reproduced on that code and fixed in `7438839aac7369c6f772fbb0c57579420610bc7d`, debug executable SHA-256 `55552144759fcb43f09a6a2ab3a20e146c6d0f01e231ea37707ec6aae4ac486f`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| Two proposals with the same ID differed only in a hidden secret | The result could be sent with the refused proposal, and raw `workspace_token` values from saved proposals reached the next request. | The recorded call is always sent, with its secrets hidden. The note says that both proposals may be the call that started. |
| Several calls of one response had different IDs | A Chat Completions request held one assistant message per call, so a strict server refused every later turn. | The calls share one assistant message, followed directly by their results. |
| A provider sent blank call IDs | The tools ran, but their saved results were reported as missing. | The response fails before any of its tools run. Results that older versions saved are recovered if only one call can own them, and listed as unmatched otherwise. |

The checks ran on a copy of the code with loopback addresses, against servers that refuse requests outside the Chat Completions, Responses or Anthropic rules.

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Same ID with hidden or repaired arguments, Responses | 113 of 1062 | 1062 passed |
| The same, Anthropic | 6 of 54 | 54 passed |
| Parallel calls, host work, three request formats | 99 of 1109 | 1109 passed |
| Parallel calls, ordinary conversations | 36 of 378 | 378 passed |
| Blank and missing IDs | 106 of 522 | 522 passed |
| Blank IDs in later parts of a Chat Completions call | 3 of 6 | 6 passed |

Sessions saved by the reviewed code were also continued by the fixed code. All checks passed except 22 that look at the requests of the first run, which the reviewed code itself had sent. In 16 further checks, finished turns with blank IDs that a tolerant server had accepted were continued on a strict server. The fixed code passed all of them.

Ordinary conversations change where the old request was invalid. Of 171 pairs of requests, 145 were identical and 26 differed, and in all 26 the reviewed code had sent an invalid request. Such requests also occurred without any interruption, when instructions from a subdirectory arrived between the results of parallel calls.

All earlier checks passed again. One expectation from the fifth follow-up changed: if a response repeats a call that contains a secret, both copies are now reported as possibly started, because hiding the secret also hides whether they were equal.

Saved proposals are redacted as text, so values under keys such as `workspace_token` can stay readable in session files. Finished turns and ordinary conversations still send those proposals to the provider. This is older behavior and was not changed.

## Seventh review follow-up

A seventh independent review, of commit `cfadda271d8579dd01fa7a308cd7f4ab80fdd2b3`, reopened the blank ID problem and reported two more. All were reproduced on that code and fixed in `fc684e60a2439fe8f111cccedeee1c8d56724c4b`, debug executable SHA-256 `363a7d62dfd9a0299b88d25fa32f4ffc40edc601e45ebc480baa4d311d069bae`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| Blank call IDs in a stream that arrives in parts | The error could look like a broken stream. The turn then continued automatically and ran tools of a new response. | The ID is checked when it is first seen. The run fails with an error that is never retried or continued. |
| The note about unfinished work and secrets | If hiding a `password` made saved arguments unreadable as JSON, the note showed them as they were, with the raw `workspace_token`. | The note shows arguments only if it can hide secrets field by field, and a fixed text otherwise. |
| Call IDs that look like secrets | Different calls were saved with the same hidden ID. One result was lost, and the placeholder was sent as a call ID. | A hidden ID is never sent. A result is paired if one call can own it. Every other result is listed as unmatched. |

The checks ran on a copy of the code with loopback addresses, against strict servers, with Chat Completions, Responses and Anthropic streams.

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Invalid IDs and names, each stream sent in four ways | 1026 of 2196 | 2196 passed |
| The same after a finished call, and in ordinary conversations | 116 of 384 | 384 passed |
| Valid streams, each sent in four ways | 0 of 136 | 136 passed |
| Streams that really stop, and blank IDs before the stop | 8 of 48 | 48 passed |
| Secrets in proposals, complete requests searched | 92 of 1029 | 1029 passed |
| Streams that stop inside a call with secrets | 0 of 72 | 72 passed |
| Hidden IDs, unfinished host work | 690 of 3222 | 3222 passed |
| Hidden IDs, ordinary conversations | 456 of 912 | 912 passed |
| Hidden IDs, finished host work | 228 of 456 | 456 passed |
| Hidden IDs of Code Mode calls | 57 of 324 | 324 passed |

The four ways are: the whole stream at once, a pause of 180 ms before or after the invalid part, one event at a time, and cuts inside events. Sessions saved by the reviewed code were also continued by the fixed code: all 6015 checks of the secret and hidden ID groups passed.

In ordinary conversations, 171 of 171 compared requests were identical on both versions. Requests change only if a saved ID was hidden; the old request then held the placeholder. All earlier checks passed again, except three in one run of the reused ID checks. A new turn was refused there, and the client did not record the error code. The cause was not found. That set then passed in six of six runs. The reviewed code failed one check of the same kind in one of six runs.

## Eighth review follow-up

An eighth independent review, of commit `ee10fda58a248b7055d2f19de26bc85175d35a7b`, reported four problems. All were reproduced on that code and fixed in `eb2a2b129b394d09d9718b43036e3e45718258b4`, debug executable SHA-256 `0091319336bd427a1875701a6636e76c134e6a9c1a0f2863cfd3f3815cbd63eb`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| Another call in the place of an earlier one | A new ID at a used position started a second call. Both ran. A valid call also ran if the next one had no name. | The run fails before any tool of that response runs. The same applies to one ID for two calls. |
| Secrets in text inside arguments | JSON text inside a field could show a `workspace_token` or `password`, in the sent calls and in the note. | JSON text is rebuilt with its secrets hidden. Other text that gives a value to a secret field is withheld. |
| Long arguments in the note | With 32 parallel reads and hidden IDs, the note listed 27 calls and none of the 32 saved results. | The note counts 32 calls and 32 successful results, in 11,682 characters. |
| Results with a hidden ID | The raw session event was sent, with internal data and without the size limit. Cancelled ordinary turns lost most of the output. | The output is sent as a note, with the normal protection and size limit. |

For a 680-line file read under a hidden ID, the largest Chat Completions message was 75,108 characters before and 12,519 after. With a visible ID it is 12,351.

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Changed, missing and shared identities, each stream sent in four ways | 1264 of 2232 | 2232 passed |
| The same after a finished call, and in ordinary conversations | 748 of 1426 | 1426 passed |
| Valid streams, each sent in four ways | 16 of 184 | 184 passed |
| Streams that stop directly after the change | 48 of 126 | 126 passed |
| Secrets in nested text, complete requests searched | 138 of 606 | 606 passed |
| Text without secrets stays as it is | 0 of 162 | 162 passed |
| Counts in long notes | 138 of 558 | 558 passed |
| Results with hidden IDs, finished and unfinished work, ordinary conversations | 231 of 1227 | 1227 passed |
| Results with blank IDs, saved by an older version | 16 of 100 | 100 passed |

These checks ran on a copy of the code with loopback addresses. The Chat Completions and Responses parts, without the last row, also ran on the plain executable: 4959 passed. Sessions saved by the reviewed code and continued by the fixed code passed all 2553 checks of the secret, count and hidden ID groups.

The 16 failures of valid streams were refusals of streams that now work: a blank name that arrives later, another item ID for the same Responses call, and blank item IDs for parallel calls.

In ordinary conversations without hidden IDs, 171 of 171 compared requests were identical on both versions. The 8779 checks of the seventh review passed again. Some older checks used one ID for two calls in the same response, which is now refused. They now save that work with the reviewed code and continue it with the fixed code.

One check of the second review failed in two of five parallel runs, because new turns in the same context were refused. In the second of these runs the client recorded the refusals: `session_busy`, with no record of the attempt. The same key was accepted on the first retry, within 132 ms, and its run completed. The reviewed code did the same in one of three runs. In 120 direct follow-up turns, the fixed code refused one and the reviewed code two. The cause was not traced.

## Ninth review follow-up

A ninth independent review, of commit `6ecee35ee6a870b3447e26e38367b042be9ccd98`, reported four open problems. All were reproduced on that code and fixed in `2cb8a1f04b6e644839edb61b831194a0c467f769`, debug executable SHA-256 `09ea80323b0e4cf65e907c4057cf9c915d4a0acf47e589907ff4c281b6bc24b8`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| Responses calls without a usable ID or name | The call was dropped. The other calls of the response ran. | Every declared call is tracked until the response ends. If one is not identified and finished, the run fails before any tool of that response runs. |
| Arguments that change after they were complete | The first arguments ran, but saved items and later requests could hold others. | Complete arguments are fixed. Other values fail the response. Saved items are written from the call that runs. |
| Null `function_call` fields in Chat Completions | A null or empty field counted as a call without a name, so valid text and valid calls failed. | A null field counts as missing. A `function_call` without content is no call. |
| Text after a hidden secret | Text after a redaction marker and a space was kept, although it could be the rest of the secret. | Text is withheld as a whole if a part of it was hidden. |

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Unidentified and unfinished calls, each stream sent in four ways | 1560 of 2600 | 2600 passed |
| The same after a finished call | 294 of 468 | 468 passed |
| Valid Responses identities | 0 of 1630 | 1630 passed |
| Contradictory finished arguments, three APIs | 1312 of 2100 | 2100 passed |
| Valid repeats of arguments, three APIs | 325 of 1960 | 2000 passed |
| Text with null or empty `function_call` fields | 456 of 744 | 744 passed |
| Valid calls with such fields, and older calls | 185 of 845 | 1580 passed |
| Malformed older calls | 14 of 400 | 400 passed |
| Hidden secrets in text, complete requests searched | 288 of 2811 | 2811 passed |
| Text without secrets stays as it is | 0 of 270 | 270 passed |

Some totals differ because each saved result found in a request is checked, and failed runs leave fewer results.

These checks ran on a copy of the code with loopback addresses. The Chat Completions and Responses parts also ran on the plain executable: 13,426 passed. Unfinished work saved by the reviewed code, and by the older commit `ee10fda5`, was continued by the fixed code: 5634 checks passed for each.

The 6621 checks of the eighth review and the 8779 of the seventh passed again. In two older suites, 92 checks expected the text around a hidden secret to be sent. They now expect it to be withheld, and both suites pass.

In ordinary conversations, 171 of 171 compared requests were identical on the reviewed and the fixed code. Of 146 valid streams, the fixed code handled all. The reviewed code failed 52, `ee10fda5` 27, and `main` at `75690ca6` 29. With blank `function_call` fields, the last two sent an extra request after a complete answer.

The finish reason `function_call` now completes a call in the older field. Before, the turn ended without running it, also on `main`.

In 120 direct follow-up turns in the same context, two were refused with `session_busy` and no record of the attempt. The same key was accepted within 64 ms. The cause was not traced.

## Ninth review follow-up, second part

The second part of the ninth review, of commit `f8c7e9838c6db8fc2b8feedd0c3ec7f3d6ed8915` (code `2cb8a1f0`), reported five open problems. All were reproduced on that code. R13, R19, R20 and R21 were fixed in `32f4eec9605c4c22476ac1509aff5b6645a7d7b6`, and R14 in `2d10566bc2d478e5a054d6dc3ba8c479d9f7caad`. Debug executable SHA-256 `2d8f36719967193a4646f3778bf61977f3be9e42c735ab4539552b6d8a5fee0f`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| R13: a Responses call finished by other evidence | A message or reasoning item with the position or ID of a call could finish or replace it, and a call item with the status `incomplete` or `in_progress` ran. Argument events without a call item were ignored. In each case tools of the response ran. | Complete calls wait until the whole response was checked. Only the item of a call finishes it. Items of other types keep their own positions and IDs, and a collision fails the response. Argument events without a call item fail it. |
| R19: calls in both Chat Completions fields | A response with calls in `tool_calls` and in `function_call` ran one or both of them. | The response fails before any tool runs. A null or empty `function_call` is still no call. |
| R20: cut or filtered responses | Calls in a whole message, a whole older call, or an Anthropic block stopped by `max_tokens` ran. A later finish reason could make a cut response run its calls. A call declared after the end ran. | A cut response runs none of its calls, also if a later chunk says otherwise. A new call after the end fails the response. Usage, metadata and equal repeats can still follow. |
| R21: several older calls without an ID | All had the ID `call_legacy_function_call`, so the second in a turn failed as a repeat. | Each gets its own generated ID, and so does each Gemma inline call. Detection of repeated IDs is unchanged. |
| R14: text and shapes that saved redaction left partly readable | Text that ended in such a name, for example a comment ending in `_token`, counted as a bare name, so a redacted header or an assignment before it was sent. A name used as a word of a sentence, as in `my password is …`, kept the text. Name and value pairs with keys in another case kept the value, and so did option lists whose value looked like a name. | The redaction marker is checked first. Only text that is nothing but one name is kept. Name and value pairs with keys in any case, and option lists, hide every other value. A key that names a secret never keeps its value. |

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| R13: other item types, statuses, argument events | 1280 of 2000 | 2000 passed |
| R13: valid Responses streams | 0 of 560 | 560 passed |
| R19: calls in both fields | 680 of 1250 | 1250 passed |
| R19: one format, null and empty fields | 0 of 320 | 320 passed |
| R20: cut and filtered responses, three APIs | 80 of 280 | 280 passed |
| R20: calls after the end, data after the end | 268 of 550 | 550 passed |
| R21: older calls without an ID in one turn | 94 of 341 | 341 passed |
| R14: secrets in text and shapes, complete requests searched | 144 of 900 | 900 passed |
| Ordinary conversations with these streams | 96 of 120 | 120 passed |

Each stream was sent in four ways: whole, in two parts with a pause, one event per chunk, and in small pieces that split events. These checks ran on a copy of the code with loopback addresses. The Chat Completions and Responses parts also ran on the plain executable: 5943 passed. On the plain executable, the 13,426 checks of the ninth review and the 4959 of the eighth passed again too.

Unfinished work saved by the reviewed code, and by the older commit `ee10fda5`, was continued by the fixed code: 6372 checks passed for each.

The 14,603 checks of the first part of the ninth review, the 6621 of the eighth and the 8779 of the seventh passed again. So did the older suites. Some expectations changed on purpose:

- 27 checks expected text that names a secret in a sentence, such as `the password policy`, to be sent. They now expect it to be withheld.
- 16 checks expected each older call without an ID to have the ID `call_legacy_function_call`, and a second such call in one turn to fail as a repeat. They now expect a generated ID for each call, and both calls to run once.
- One recorded request now contains the text of a Chat Completions response that ended early. Before, the automatic continuation left it out.

In ordinary conversations, 171 of 171 compared requests were identical on the reviewed and the fixed code. Of 146 valid streams, both handled all. In the first part, `ee10fda5` failed 27 of them; `main` at `75690ca6` failed 29 again.

In a comparison with sessions saved by the reviewed code, 20 checks of old blank IDs failed. They failed in the same way when the reviewed code continued its own sessions, because they need an older build that ran calls with blank IDs. With such a build, all 409 checks passed.

The parser change also removed a side effect: before, every chunk or event with an ID was recorded as a possible call, also text, and this counted as tool-call progress. A cut Chat Completions response with only held-back text was then continued with a diagnostic that named tool-call progress, and without its text. Now held-back text counts as parsed text and is kept as partial output, and the diagnostic does not name tool-call progress. From the source, not measured: a Chat Completions stream that breaks before any text, reasoning, call, usage or completion can now be retried, as the rule for retries requires.

In two runs of 120 direct follow-up turns in the same context, one of them on the final code, none was refused with `session_busy`. The cause of the earlier refusals was not traced.

## Tenth review follow-up

The tenth review, of commit `29504a368cf0b363ddd49c178db48639356bedbb`, reported R13 again and three new problems, R20 (four parts) and R22. All were reproduced on that code and fixed in `ac343d0569fd50360196e7c91c4d42fea18af835`. Debug executable SHA-256 `b417c6dc5b8fd9ff833192fab39f20f8ae04f4b0eef04ef90db0e616798f987b`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| R13: an announced Responses call | An announcement (`response.output_item.added`, status `in_progress` or `incomplete`) counted as the item of the call. Argument events and `response.completed` then ran it without a finished item. | Only a finished call item, or a completed item in the final output, finishes a call. An announcement only declares it. |
| R20A: an empty Chat Completions entry after the end | An entry with only an index, sent before `stop` or `tool_calls`, became a call when a later chunk gave it an ID, a name and arguments. | Such an entry cannot become a call after the end. The response fails. |
| R20B: an Anthropic cut followed by another stop reason | A later `message_delta` replaced the stop reason, so `max_tokens` or `model_context_window_exceeded` then `tool_use`, or `pause_turn` then `end_turn`, ran the call. | The first cut stop reason is kept, in the live parser and in captured streams. A refusal is kept the same way. |
| R20C: Gemma inline calls after the end | Text that arrived after `stop` and held an inline call ran it. | Such a call fails the response. Text after the end without a call is kept as before. |
| R20D: unfinished arguments in a cut response | Partial argument JSON followed by `length` or `content_filter` failed the stream, and magi-code sent an automatic continuation. | The cut response ends without calls and without a further request. A stream that breaks still fails on unfinished arguments. |
| R22: Gemma inline calls beside structured calls | Inline calls in the text and calls in `tool_calls` or `function_call` of one response both ran. | The response fails before any tool runs, in either order and at any chunk boundary. Inline calls alone, several of them, and inline and structured calls in separate responses still run. |

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| R13: announced calls, with and beside finished calls | 320 of 500 | 500 passed |
| R13: valid Responses streams | 0 of 660 | 660 passed |
| R20A: empty entries after the end, and valid data after the end | 256 of 600 | 600 passed |
| R20B: Anthropic cuts followed by another stop reason, refusals | 44 of 166 | 166 passed |
| R20C: Gemma inline calls after the end, valid inline calls, text | 212 of 847 | 847 passed |
| R20D: unfinished arguments in cut responses | 60 of 266 | 266 passed |
| R22: inline calls beside structured calls | 576 of 900 | 900 passed |
| R22: one format per response, across responses | 0 of 292 | 292 passed |
| Ordinary conversations with these streams | 46 of 86 | 86 passed |

Each stream was sent whole, in two parts with a pause, one event per chunk, and in small pieces that split events, where the table rows allow it. These checks ran on a copy of the code with loopback addresses. All parts except R20B also ran on the plain executable and passed. Text that arrives after the end of a Gemma response is kept, as before (2 of 2 on both codes).

Checks of the ninth review that these changes touch passed again on the fixed code: valid Responses streams (560), one call format (320), cut responses (280), older calls without an ID (341) and ordinary conversations (120). So did recovery after a cut Chat Completions stream (22) and 146 valid streams in ordinary conversations. Other suites were not run again in this round.

Two behaviors changed on purpose:

- A cut Chat Completions response with unfinished arguments now ends without calls and without an automatic continuation. Before, it was continued.
- An Anthropic stream with a refusal followed by another stop reason now ends as a refusal. Before, it ran its calls.

### Delayed cutoffs with unfinished arguments

The next review, of `43d6d13c67c95b700b36ce4847dac989cc6b29be`, found that R20D still failed when the cut came after the arguments: a whole Chat Completions message (or older `function_call`) with unfinished JSON and no finish reason, then `length` or `content_filter` in a later chunk; or an Anthropic tool block with unfinished JSON, stopped, then `max_tokens`, `model_context_window_exceeded` or `pause_turn`. The arguments were parsed when the message or block arrived, before the stop reason was known. Fixed in `5611d84841353cbca0910e87f9a11931c45e57a5`: a whole Chat description now closes its arguments without deciding on them, and the Chat calls fail on malformed arguments only when the response completes without a cut. An Anthropic block with malformed arguments is held until `message_stop`, and fails the response there only if it was not cut or refused.

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| Cut after unfinished arguments, Chat Completions and Anthropic, with controls: no call runs, exactly one request | 33 of 51 cut runs (12 failed, 21 sent a second request) | 51 passed |
| All checks of these cases, including valid calls | 21 of 403 | 403 passed |

Malformed arguments in a whole Chat Completions message that then completes with `stop`, `tool_calls` or `function_call` still fail the run with one request. One case changed: a stream that breaks after a whole Chat message with malformed arguments is now continued, as a break after partial argument deltas already was; before, it failed without a second request. No call from the broken response runs. An Anthropic response with malformed arguments that ends with `tool_use` or `end_turn` is still continued without running the call, as before. The checks of R17 (4100) and of invalid older calls (400) passed again. Nothing else was run again.

### Cut responses, refusals and open Responses calls

The next review, of `944dc42b7709861f825af9838e1b331d06adb257`, confirmed R20D and reported R20E, R20F and R23. All three were reproduced on that code and fixed in `6de8920f8124798f051c30f83a5048e02784e55d`. Debug executable SHA-256 `b14c5409c22c25c2de1ddc7c2a6296af47e590bb1b56067bbe7335d79a6c25de`; copy with loopback addresses `8c72e5563d782d69bf1b0983d709069edeeff4371feb0f5f44bb2ef04ddfc5fd`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| R20E: a cut response with reasoning or intent text | The parser dropped the calls of the cut response. The runner then saw only reasoning, or text that said a tool would be used, and sent an automatic request. The tools of that second response ran. | The Chat Completions and Anthropic parsers report the cut to the runner. The runner then skips both automatic continuations, and the turn ends as it would without calls. |
| R20F: an Anthropic refusal after text or part of a call | The refusal was an untyped error. After text or part of a call, the stream code treated it as a broken stream, so the runner continued it and the run could complete. | A refusal is its own error kind. It is not retried, not treated as a broken stream and not continued. It is checked before any other end state, so a later stop reason, an unfinished block or a missing `message_stop` cannot replace it. |
| R23: a Responses call announced without IDs | Since `5611d848`, an announced call whose arguments were not finished accepted only the same text. The completed item in `response.completed` then failed the response. | Arguments have an explicit state: open, complete, or malformed (a whole Chat description only). Open arguments accept the completed item again, as before `5611d848`. Complete and malformed arguments still cannot change. |

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| R23: calls announced or finished without IDs, with controls and invalid streams, service and ordinary conversations | 33 of 456 (every valid case without shared IDs) | 561 passed |
| R20E Chat Completions: reasoning or intent text, then a cut whole message, delta call or no call, `length` and `content_filter` | 80 of 240 (60 runs sent a second request, 20 ordinary conversations) | 240 passed |
| R20E Anthropic: thinking or text, then a cut `tool_use` block or no block, three cut stop reasons | 36 of 108 | 108 passed |
| R20F: refusal after part of a call, a complete call, text or thinking; refusal then `tool_use` or `end_turn`; no `message_stop` | 72 of 120 (6 of 8 cases completed after an automatic request) | 120 passed; the run fails with one request, and `run.finished` and the attempt record agree |
| Controls: uncut reasoning only, uncut intent text, broken streams, earlier cut cases, valid calls | 0 of 123 | 123 passed |

The fixed code reports a refusal as `execution_failed` in `run.finished` and in the attempt record. The higher fixed count for R23 is because the valid cases on the reviewed code stopped before their later checks.

Two behaviors changed on purpose:

- A cut response that holds only reasoning, or text that says a tool will be used, now ends the turn without an automatic request. Uncut, both are still continued once.
- An Anthropic refusal after text or part of a call now fails the run. Before, it was continued, and the run could complete.

Not changed: a Responses `response.incomplete` event still takes the broken-stream path. Completion review, which is off by default, was not changed for cut responses. The R17 checks and other earlier suites were not run again in this round.

### Late stream errors, Jev review and call identity

The next review, of `ac453defbb98da8445d445320d795b7e3fc8714d`, reported R23 again (parallel calls), late stream errors after a cut or refusal (R20E/R20F), Jev completion review after a cut (R20E), and R24. All were reproduced on that code and fixed in `a24f029beaf4f8576ee4e0086eeb2cf506af527e`. Debug executable SHA-256 `5ceabf2a9a960214945915fcfa6667a516d3f999bd94b84291ca974e1d4e96c6`; copy with loopback addresses `f0e93ebc86ac9517f953bb47582cc43ce736561801122c072e5d35c92f6daebc`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| R23: two open calls without IDs, final output in another order | An item without IDs took the first open call with the same name. With one argument set left out, both items bound to the same call: one call ran twice, the other never ran. | The item first takes the open call whose arguments it repeats. Final items with arguments are matched before items without them. If calls with different arguments still fit, the response fails before any tool runs. Calls with equal arguments stay interchangeable. |
| R20E/R20F: a broken stream or stream error after a cut or refusal | The late error replaced the decision. It became a broken stream, so the runner continued it, and the tools of the second response ran. | Parsers report the cut or refusal they saw. After a late error, a cut ends cleanly with its text, no tools and no automatic request. A refusal replaces the error, so it is neither retried nor continued. Cancellation and invalid responses still win. |
| R20E: Jev completion review after a cut | An enforced failing review sent a corrective request, and its tools ran. | Completion review is skipped for a cut response. Explicit steering is unchanged. |
| R24: complete Anthropic arguments that are not valid JSON | An untyped error, treated as a broken stream and continued. | A typed invalid response. The run fails with one request. |

| Checks | Reviewed code failed | Fixed code |
| --- | --- | --- |
| R23: reviewer case and variants, partial and equal arguments, shared IDs, two ambiguous cases, earlier single-call cases; service and ordinary conversations | 56 of 642 (reviewer case ran `tool1` twice) | 675 passed; each case ran `tool0` and `tool1` once, ambiguous cases failed with one request |
| Chat Completions: `length`/`content_filter` after reasoning with an unfinished call or after intent text, then lost connection, malformed frame, or `[DONE]` and lost connection | 102 of 174 (3 requests, 1 tool) | 174 passed; 1 request, 0 tools |
| Anthropic: three cut stop reasons, then lost connection (with and without `message_stop`) or an `error` event; `max_tokens` with an unfinished block; refusal variants | 117 of 195 | 195 passed; cut runs complete with 1 request, refusals fail with 1 request |
| Jev review enforced, observation only and off; cut and uncut | 8 of 32 | 32 passed; enforced cut: 1 request, 0 tools; enforced uncut fail: continued once |
| R24: `{` and an unclosed object, `tool_use` and `end_turn`, with and without text | 80 of 254 | 254 passed; 1 request, run fails; `{}` and blank arguments still run |
| Controls: broken streams, uncut intent text, `response.incomplete`, valid calls | 0 of 108 | 108 passed |

A first version added the refusal to the late error as context. The cause of the error stayed in the chain, so the Anthropic refusal cases still continued (40 of 195 failed). The refusal now replaces the error.

Changed on purpose:

- A cut Anthropic response with an unfinished block at `message_stop` now ends cleanly. Before, it was a broken stream and was continued. A captured Claude subscription stream with `max_tokens` and an unfinished block now ends as a cut too; this was not run.
- A final Responses item without IDs that could finish several open calls with different arguments now fails the response.
- Completion review does not run for a cut response.
- Malformed complete Anthropic arguments now fail the run without continuation.

Not changed: a Responses `response.incomplete` event is still continued once. The earlier suites were not run again in this round.

### Call order, unresolved ambiguity and unfinished blocks

The next review, of `60616e6980450bf7bd693f2af9317b578c37ee8d`, reported R25 (a regression from `a24f029b`), R23 again, R24 again and R20E for other Chat finish reasons. All were reproduced on that code and fixed in `485754fa978a963bf16b4d86f0d7a9d18a7e2d67`. Debug executable SHA-256 `3236d32bb68bcb1b5e797feeabc780518d9e0c7a29d504cbe9242e643e0530a6`; copy with loopback addresses `919212b45e01b8294578540dbf89178f64115eb7a2f8fbb23b1e1460565b4f5f`.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| R25: the final output completes two streamed calls, one item leaves out its arguments or the order is reversed | The final output is matched by evidence first. Calls were released in that order, so the call without arguments ran last. The history kept the order of the final output. Dispatch and history could disagree. | Matching only decides which call an item is. After all items are matched and checked, the calls run, and their items are saved, in stream order: by position, else by when they were first seen. Calls that only the final output declares follow, in its order. Calls completed earlier in the stream keep their places in front. |
| R23: an item without IDs or arguments, while another call is still open | The item finished whichever open call came first, so arrival order decided which call ran. | It binds only when the choice changes nothing: all candidates are complete, or their evidence is equal and nothing later can change it. Else the response fails before any tool runs. With equal evidence it finishes an open call, so a repeat of a complete call never takes a completion. |
| R24: an Anthropic tool block still open at an uncut `message_stop`, or malformed arguments with another block still open | A broken stream, continued; the tools of the second response ran. | Malformed arguments fail first. An open tool block is an invalid response with the stream trace. No retry or continuation. A stream without `message_stop` is still continued. |
| R20E: a Chat finish reason other than `stop`, `tool_calls`, `function_call`, `length` and `content_filter` (such as `max_tokens`), then a lost connection or malformed frame | The reason was a cut, but did not complete the response, so the late error was continued. | Every explicit finish reason completes the response. Every reason except `stop`, `tool_calls` and `function_call` is a cut. Blank reasons count as missing. |

| Checks (this round, focused) | Reviewed code failed | Fixed code |
| --- | --- | --- |
| R25: both repeat, one omits, empty and null repetitions, final in order and reversed, interleaved and reordered events, calls completed in the stream, calls added by the final output; dispatch, recorded calls and history order | 111 of 1092 | 1092 passed |
| R23: reviewer case in 4 arrival orders, variant in 4 orders, equal open arguments, equal complete arguments in 4 orders, earlier R23 valid and ambiguous cases | 95 of 1081 | 1114 passed; ambiguous cases fail with 1 request and 0 tools |
| R20E: `max_tokens`, `end_turn` and a custom reason, with text or an unfinished call, then lost connection, malformed frame or `[DONE]`; earlier `length`/`content_filter` cases; broken streams, uncut intent text, valid calls | 84 of 512 | 512 passed; cut: 1 request, 0 tools |
| R24: open tool block with `tool_use`, `end_turn` or no stop reason, after text or thinking; malformed tool then open thinking or tool block; earlier R24 cases; cut, refusal, interruption and valid controls | 170 of 616 | 616 passed; 1 request, run fails |
| Jev review: enforced, observation only, off | 0 of 32 | 32 passed |

R23 has more checks on the fixed code because valid cases on the reviewed code stopped before their later checks. One of them, equal complete arguments with B finished first, failed on the reviewed code and now runs each call once.

Changed on purpose:

- Calls completed by the final output run in stream order. A call that only the final output declares now runs after the streamed calls, also if the final output lists it first.
- An item without IDs and arguments that could finish one of several open calls now fails the response.
- An Anthropic tool block still open at an uncut `message_stop` now fails the run without continuation.
- Every Chat finish reason other than `stop`, `tool_calls` and `function_call` is a cut, also after a late error.

The historical R1-R24 suites were not run again in this round.



## Platforms and limits

Other platforms: the full source of the first three fix commits passed `cargo check` on Linux arm64, but each build ran out of memory, so nothing ran there. The later fixes were not checked on Linux or Windows; they have no platform-specific code. On Windows, only the lock and record code was checked, with strict Clippy in a separate crate. That check does not cover the admission steps. Nothing ran on Windows.

Not exercised: running on Linux or Windows, live providers, Jev Bash approvals, a real power loss or storage failure, and every possible kill timing. Reused, blank and hidden IDs, and parallel calls, were not run through the Codex or Claude subscription providers, which build their requests with the same Responses and Anthropic code.
