# Host-initiated turns

A client can ask `magi-code serve --stdio` to run work that no person typed, for example after a timer or an external event. This optional version-1 extension adds `service.turns`. It uses the existing runner and the existing limit of one active run. The client decides when to start work, whether to accept the result, and how to show it.

There is no scheduler, parallel run, notification, insertion into the user's conversation, or access to work history.

## Negotiate

Add `service.turns` to `initialize.required_capabilities`. The name limit rises by one: 17 names, or 19 with `client.tools`. Only negotiated clients receive the extra capability, `status.service_run`, and this descriptor in `extensions["service.turns"]`:

```json
{"revision":1,"input_bytes":16384,"attempt_key_bytes":64,"attempt_record_bytes":4096,"attempt_scope":"home_and_workspace","attempt_retention":"until_deleted","active_runs":1}
```

This page describes revision 1. Without negotiation, both methods return `unsupported_method` and other shapes do not change.

## Start work

`service.turn.start` takes exactly:

| Field | Meaning |
| --- | --- |
| `attempt_key` | Required. 1–64 ASCII bytes from `[A-Za-z0-9._-]`, chosen and saved by the client before it sends the request. |
| `input` | Required. Nonblank host text, at most 16384 UTF-8 bytes. |
| `work_session_id` | Optional. Omit it or send null for a new work context. Send an ID from an earlier reply to continue that exact context. |

```json
{"protocol":"magi-code.local-agent","version":1,"id":"s1","method":"service.turn.start","params":{"attempt_key":"nightly-0001","input":"Check the build and summarize failures."}}
{"protocol":"magi-code.local-agent","version":1,"type":"response","instance_id":"<child>","seq":4,"id":"s1","result":{"accepted":true,"duplicate":false,"attempt_key":"nightly-0001","work_session_id":"<work>","run_id":"<run>","provider":"configured-provider","model":"cached-model","notices":[]}}
```

`accepted:true` means the attempt record is [confirmed on disk](#what-survives-a-failure) and the run was admitted. It does not mean that input was saved or that work succeeded. The usual [run events](local-agent-protocol.md#turns-approvals-and-events) follow, with the work context in `session_id`.

No attached conversation is required. An attached one, saved or unsaved, keeps its handle, selection revision, history revision and background jobs. A work context always uses the provider, model and effort selected when the child started. `selection.set` does not apply to it.

## Work contexts stay separate

- Work contexts live in `$MC_HOME/sessions/service/`, outside the ordinary session directory, from the first byte. Session lists, discovery, `session.open` and Mission Control do not show or open them, including after a crash on first use.
- `service.turn.start` opens only work contexts. An ordinary session ID returns `session_missing`.
- Workspace, history and writer checks match `session.open`.
- `status` keeps the attached `session_id` and reports a null `run_id` while host work runs. The run is in `service_run`: `{"attempt_key":string,"work_session_id":string,"run_id":string}`, otherwise null.
- `turn.cancel`, `approval.answer` and client tool replies need the work session ID and its run ID. The attached session's ID returns `stale_run` or `stale_approval`.
- `run.finished.revision` identifies work history that no operation can read. Do not pass it to `history.page`.
- Background Bash jobs started by host work stop before the run finishes.

## Origin and authority

Input is saved with `origin:"service"`. The model receives it in the user role, after a fixed `[Host service input]` notice which says that the client started the work, that no person typed or approved it, and that it grants no permission. The saved text includes the notice, so replay keeps it. Host text never enters system or developer instructions.

magi-code also writes messages of its own during this work. They start with `[magi-code automatic message]`, a notice that no person or client typed the message and that it grants no permission. Not all of them are saved:

| Message | Saved as | Sent again in later turns |
| --- | --- | --- |
| Host input | Input with `origin:"service"` | Yes |
| Continuation after a response with only reasoning, or one that announced a tool call but made none | Input with `origin:"automatic_continuation"` | Yes |
| Continuation after compaction | Input with `origin:"automatic_continuation"` | Yes |
| Delegated task prompt | Input with `origin:"automatic_continuation"`, in the subagent's own session | Only in that subagent |
| Continuation after an incomplete response, or after repeated whitespace in tool arguments | Diagnostic only, not the message | No |
| Completion-review correction | Diagnostic only, not the message | No |
| [Note about unfinished work](#continue-after-unfinished-work) | Not saved | Written again from the saved history |

Other context that magi-code adds does not carry this notice: compaction summaries, directory instructions, hook text and the copy of a delegated task that a subagent keeps.

With an Antigravity model, only the host input row applies. Antigravity keeps its own history, so magi-code sends it the current input and nothing else.

Origin comes from the saved field, never from the text. A person who types either header in an ordinary conversation is still recorded and reviewed as a person. Optional completion and tool-output reviews name the client application, not the user, as the requester.

Host input is not treated as the user clarifying a delegated task. It does not expand context commands such as `#git-status`, request a skill suggestion, or generate a session title. Compaction is told to keep the attribution and the notes about unfinished work. A model writes the compaction summary, so its wording is not guaranteed.

Tool policy, hooks, approvals and MCP rules are unchanged. An approval still needs an answer, expires after 60 seconds and is denied by default.

## Continue after unfinished work

Work can stop without a complete answer: it was cancelled, it failed, or the process died. The next turn in that context then sends the model the old input, the saved tool calls with their results, and one automatic note. The note:

- says how the work ended, or that no record of finishing was saved;
- says that the old input is history, not a new request;
- lists each call that may have run without a saved result as one that may have run fully, partly or not at all;
- names each proposed call that did not run because another call in the same work already had its ID;
- names each proposed call that may be a call that started, if hidden secrets make that impossible to tell;
- lists calls and saved results that cannot be matched, because their saved IDs do not tell the calls apart. This happens when IDs look like secrets and are hidden, or when an older version ran calls with blank IDs.

Only calls that are known to have started are sent with a result. magi-code records each call before it runs, and it sends that record, never the model's proposal. Secrets stay hidden in it. Proposals only explain the note: they are compared by ID, name and arguments, not by their order in the model's response. The note shows a proposal's arguments only if their secrets can be hidden field by field. Otherwise it shows a fixed text in their place.

Arguments can hold text with secrets of its own, such as JSON, YAML or a code block. JSON text is rebuilt with its secrets hidden, also if it is encoded several times. Other text is replaced as a whole if saved history already hid a part of it, because the hidden part does not show where the secret ended. This rule always applies first. Text is also replaced if it contains the name of a secret field anywhere, also as a word of a sentence or as part of a longer name such as `workspace_token` or `dbPassword`. Only text that is nothing but one such name, such as `api_key` or `--password`, is kept. In objects and lists, a value under a key that names a secret is hidden. A value that is only the name of a secret stays, and every other value beside it is hidden, also one that looks like a name. This covers name and value pairs with keys in any case, such as `{"NAME": "Authorization", "Value": …}`, and option lists such as `["--password", …]`. This applies to the calls that are sent and to the note. It also withholds harmless text such as `token: 5` or `the password policy`. Only common secret names are recognized: a secret that has no such name near it, and that saved history did not partly hide, can still be sent. The tool, the result and the reported outcome are always kept.

A result finds its call only by ID. Tools run only after the whole model response has arrived and was checked. The run fails before any tool of a response runs if the response:

- contains a call with a blank ID or without an ID or name;
- changes the ID, name or finished arguments of a call;
- completes without finishing a call that it declared. Only the item of a call can finish it. A message or reasoning item never does. A call item with the status `incomplete` or `in_progress`, or argument events without a call item, leave the call unfinished. So does an announced call item (`response.output_item.added`), also with complete arguments;
- uses one ID for two calls, puts another call in the place of an earlier one, or gives an item of another type the position or ID of a call;
- sends calls in more than one way: in the `tool_calls` field, in the older `function_call` field of Chat Completions, or as Gemma inline calls in its text;
- declares a new call after it was complete. This includes an empty entry at a known position that later gets an ID, a name or arguments, and a Gemma inline call in text that arrives after the end.

It is not retried or continued automatically. A repeat of a finished call can leave its arguments out, and usage or metadata can follow the end of a response. A Responses call can be announced without IDs, or finished without them, if the other item gives them: the completed item in `response.completed` then finishes the announced call, also after part of its arguments. An item without IDs finishes the open call whose arguments it repeats. If it could finish several calls and the choice would change what runs, the response fails before any of its tools run. This includes an item without IDs and arguments while an open call remains. The order of the items never decides. All items of a response are matched before any call runs. The calls then run, and are saved, in stream order: by position, or else by when they were first seen. Calls that only `response.completed` declares follow, in its order. Its order never changes the order of streamed calls. The older `function_call` field needs no ID, and magi-code gives each such call its own. It is no call if it is null or has no content. A hidden ID is never sent to a provider: its result is sent under a new ID if only one call can own it, and is listed in the note otherwise.

A response can end in four other ways, and each is handled differently:

- **Cut response.** The provider ended the response early: any Chat Completions finish reason other than `stop`, `tool_calls` and `function_call`, such as `length`, `content_filter` or a server's own reason like `max_tokens`, or the Anthropic stop reasons `max_tokens`, `model_context_window_exceeded` and `pause_turn`. None of its calls runs, also if a later chunk or event gives another reason. Its arguments can be unfinished, also if the cut is reported only after them. The turn ends as it would without calls, and no automatic request follows. This also applies to a cut response that holds only reasoning, or text that says a tool will be used; uncut, such responses are continued once. A broken stream, a malformed frame or a stream error after the cut does not change this: the text that arrived is kept, and the turn ends cleanly. Completion review does not reopen a cut turn.
- **Refusal.** An Anthropic `refusal` fails the run. None of its calls runs, also unfinished ones. It is never retried or continued, also if text or part of a call came first, a later stop reason says otherwise, the stream ends without `message_stop`, or the stream then breaks or reports an error. `run.finished` and the attempt record both report the run as failed.
- **Malformed completed response.** A response that completes without a cut or refusal, but with unfinished or invalid arguments, fails the run before any tool runs. This includes complete Anthropic tool arguments that are not valid JSON, also if another block is still open, and an Anthropic tool block that is still open at `message_stop`. It is not retried or continued.
- **Interrupted stream.** A stream that breaks before the response completes runs none of its calls. After text, reasoning or part of a call, magi-code continues it once with an automatic request. A Responses `response.incomplete` event is handled this way too.

No result is invented. If the saved history is too large to send, the note lists the omitted results instead, each with the tool that produced it and whether that tool reported success.

The note holds at most 12,000 characters after its heading. If its calls and results do not fit one by one, it gives exact counts by tool and reported outcome instead, still separate for each group above. With very many tools, the least used ones share the line `(other tools)`. Arguments are added only as far as they fit, so they never push out a result.

The note informs the model but does not control it, so check external effects yourself.

This does not apply to an Antigravity model. magi-code resumes the linked native session and sends only the new input, without old input, saved results or a note. What the model knows about the unfinished work depends on Antigravity.

## Recover a lost reply

Look up the key, even if you never received a run ID:

```json
{"protocol":"magi-code.local-agent","version":1,"id":"g1","method":"service.attempt.get","params":{"attempt_key":"nightly-0001"}}
{"protocol":"magi-code.local-agent","version":1,"type":"response","instance_id":"<child>","seq":3,"id":"g1","result":{"attempt_key":"nightly-0001","state":"interrupted","owner":"none","effects":"unknown","work_session_id":"<work>","run_id":"<run>","outcome":null,"persistence":null,"error_code":null}}
```

The lookup only reads. It creates, repairs and locks nothing.

| `state` | Meaning |
| --- | --- |
| `not_found` | No record in this storage home and workspace. Only `attempt_key` and `state` are returned. |
| `running` | A process still owns the attempt and its result is not final. This includes the short time in which the owner saves the final record. |
| `not_started` | The owner is gone and no model task request or tool ran. A compaction request may have been sent. |
| `interrupted` | The owner is gone after work could have started. How far it got is unknown. |
| `finished` | The run ended and its result no longer changes. `outcome`, `persistence` and `error_code` match `run.finished`. |

`effects` is `none` only when the record proves that no model task request or tool ran. Otherwise it is `unknown`, **including for a completed run**. A finished run does not prove that an external change succeeded, so check the external system.

`owner` is `live`, `none` or `unconfirmed`. On macOS and Linux, `unconfirmed` means that a process with the recorded ID exists but stopped renewing its lock. The owner may be suspended, or another program may have reused the ID. On other systems the operating system holds the lock, so a suspended owner stays `live`. A suspended owner is never treated as gone, and a second process cannot take over its attempt. A process that only checks the same key is never reported as the owner.

If the owner dies while it saves the final record, the lookup reports what was saved: `finished` with `degraded` or `durable`, or `interrupted` if no final record was written. If another program has reused the process ID, the attempt can stay `running` with owner `unconfirmed` until that program exits. If the process died before it saved a record, the key can stay `busy` in the same way.

A repeated `service.turn.start` with the same key, input and `work_session_id` never runs again, in any state. It returns the lookup result:

```json
{"accepted":false,"duplicate":true,"attempt":{"attempt_key":"nightly-0001","state":"finished","owner":"none","effects":"unknown","work_session_id":"<work>","run_id":"<run>","outcome":"completed","persistence":"durable","error_code":null}}
```

Repeat the original parameters exactly: if the first request omitted `work_session_id`, omit it again. The same key with different parameters returns `attempt_conflict`. To try again, decide that repeating is safe, then use a new key.

### Scope and retention

A key belongs to one storage home and one canonical workspace. Records are files in `sessions/service/attempts/`. They hold hashes, IDs and the outcome, not the key or input. Compaction does not change them. magi-code never deletes work contexts or attempt records, and `/prune-sessions` does not cover them. If you delete a record, its key becomes `not_found` and can run again.

### What survives a failure

A saved record survives a crash or restart of magi-code. Surviving a power loss or storage failure also needs a confirmed disk sync. magi-code confirms the first record before it accepts the start, and the `running` record before any model task request or tool. If either cannot be confirmed, no work runs.

On macOS and Linux, the sync covers the file and its directory. On other systems it covers only the file, so a power loss can still remove a recent record. Its key would then be `not_found` and could run again.

`run.finished` and a later lookup report the same `persistence`, unless the final record cannot be written at all. The event then reports `degraded`, and the lookup reports `interrupted`, or `not_started` if no work ran. After a power loss, a lookup can show an older state than the event did.

`durable` means that the run history was saved and a final record was confirmed. `degraded` means that at least one of these is not known. It does not mean that the work failed.

## Errors

Shared startup, workspace and history errors still apply. Errors leave the connection usable. A rejected start normally leaves no record. After `persistence_failed`, a record can remain: no work ran, but the key is used.

| Code | Meaning |
| --- | --- |
| `invalid_params` | Bad key, blank or oversized input, bad ID, or unknown field. |
| `busy` | This child has an active run or operation, or another process is admitting the same key. Applies to both methods, so use `status.service_run` during a run. |
| `session_busy` | Another process owns the work context. It can also appear briefly directly after a run in the same context. No record is left, so you can send the same request again. |
| `session_missing` | No such work context. |
| `attempt_conflict` | The key was used with different parameters. |
| `attempt_unavailable` | The record is unreadable or unsafe. The outcome is unknown. Do not repeat the work. |
| `persistence_failed` | The record could not be confirmed. Look up the key before you act. |

`operation.cancel` can stop a start before its record is saved. After admission, use `turn.cancel`.

[Recorded observations](../archive/local-agent-service-turns-observations.md) list what was exercised.
