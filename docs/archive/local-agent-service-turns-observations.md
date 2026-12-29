# Host-initiated turn observations

Historical evidence for the [host-initiated turns contract](../features/local-agent-service-turns.md), extension revision 1, prepared for #992.

Implementation commit `24d02c6846d1b51b58b6fb9d17e7c80826d33e90`, package 0.121.0, macOS 27.0.1 on arm64, rustc 1.99.0. Debug executable SHA-256 `233a61bda44b368674b9a2b24367ee8f27b4f5ba4e1e66c37d026bcf50dd4cb3`. A disposable Python client, separate from the backend code, exchanged frames over real pipes. It used an isolated `HOME`, `MC_HOME` and working directory, a scripted loopback model server, and a fake `agy` program for native permission requests. No live credentials or real model providers were used. The client was not kept in the repository.

The final run made 66 checks and all passed.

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
| 24 forced kills, 0–345 ms after sending a start | 1 `not_found`, 2 `not_started`, 3 `interrupted`, 18 `finished`. No model request had been sent for the first two states. No recorded key ran again. No crashed context was discoverable. |
| Kill after a synthetic write, before the run finished | `interrupted` with `effects:"unknown"`. Repeating the key did not repeat the write. A new key continued the context without a second write. |
| Input closed during a run | Attempt recorded as `finished`, `cancelled`. |
| Compaction inside a work context | History rotated and work continued with host origin. Every saved input stayed `service` and both attempts remained readable. |
| Permission repair | Accepted the new directories after leftover lock and temporary files were removed. It still refused an unknown file. |

Two findings during the work:

- A follow-up turn could return `session_busy` while background summaries for the same work context were finishing. The child now shares its own writer lock for that context. The compaction run above covers it.
- `sessions repair-permissions` refuses leftover lock files in ordinary sessions too. This change does not alter that.

Not exercised: Linux, Windows, live providers, Jev Bash approvals, a suspended owner process (`unconfirmed`), failed disk writes, and every possible kill timing. Local cross-target checks stopped on missing toolchains before reaching this code.
