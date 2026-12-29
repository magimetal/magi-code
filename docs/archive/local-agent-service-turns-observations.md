# Host-initiated turn observations

Historical evidence for the [host-initiated turns contract](../features/local-agent-service-turns.md), extension revision 1, prepared for #992.

Implementation commit `3f460d99ac5740f4877b45163f6570e1dc0d9f91`, package 0.121.0, macOS 27.0.1 on arm64, rustc 1.99.0. Debug executable SHA-256 `51066c27f37128c72354cef5826af623e5264fb19921e45f3f233107d56cd30d`. A disposable Python client, separate from the backend code, exchanged frames over real pipes. It used an isolated `HOME`, `MC_HOME` and working directory, a scripted loopback model server, and a fake `agy` program for native permission requests. No live credentials or real model providers were used. The client was not kept in the repository.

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
| Compaction inside a work context | History rotated and work continued with host origin. Every saved input stayed `service` and both attempts remained readable. |
| Permission repair | Accepted the new directories after leftover lock and temporary files were removed. It still refused an unknown file. |

## Review follow-up

An independent review of commit `351bcc99a5d3c6b41f22566d0dc61d39e990ea0e` reported six problems. Each was reproduced on that code, then exercised on the fixed code. These runs made 86 checks on the executable above, 40 on a copy with fault injection, and 32 on a copy that also ran the non-Unix ownership code on macOS. All passed. Only disposable source copies were instrumented.

| Problem | Reviewed code | Fixed code |
| --- | --- | --- |
| Later input after interrupted work | After a kill, the next model request held the old instruction without its call, receipt or any sign of interruption. | The request held the call, the receipt and one automatic note before the new input. Kills before a tool call, after a call without a result and after a result were exercised, plus cancellation and a provider error. Calls without a result were named, and no result was invented. |
| Origin of automatic messages | Continuations and review corrections had no label. A person who typed the host header was classified as the client. | All were labelled as automatic, live and in replay, including delegated tasks. The person stayed a person. |
| Final record with a failed directory sync | The event said `degraded` and the lookup said `durable`. | Eleven fault cases and two kills around the final writes: event, lookup, restart and duplicate agreed whenever a final record was visible. No known key ran again. |
| 4096 conversation entries plus the hidden directory | `discovery_limit`. | Listed. 4095 and 4097 entries behaved the same with and without the directory. |
| Compaction threshold between the two projected sizes (5690 tokens) | No compaction: the size of a shorter message was checked. | Compacted. The checked and sent messages were the same. |
| Suspended owner, non-Unix ownership code | Two model runs for one key, or `not_started` while the owner could resume. | One run. A second process got `busy` or a `running` duplicate. macOS ownership behaved the same and reported `unconfirmed`. |

Eleven model requests from ordinary conversations, including recovery, kills and cancellation, were identical before and after the fix.

Two findings during the work:

- A follow-up turn could return `session_busy` while background summaries for the same work context were finishing. The child now shares its own writer lock for that context. The compaction run above covers it.
- `sessions repair-permissions` refuses leftover lock files in ordinary sessions too. This change does not alter that.

Other platforms: the full source passed `cargo check` on Linux arm64, but its build ran out of memory, so nothing ran there. On Windows, only the lock and record code was checked, with strict Clippy in a separate crate. Nothing ran on Windows.

Not exercised: running on Linux or Windows, live providers, Jev Bash approvals, a real power loss or storage failure, and every possible kill timing.
