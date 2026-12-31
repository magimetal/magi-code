# Antigravity subscription

Use the installed Google Antigravity CLI (`agy`) as a native agent. Antigravity runs the model, tools, sign-in and compaction. Magi-code shows the activity, asks you to approve native permissions and keeps a link to the native session.

Setup: [Provider authentication](provider-authentication.md#antigravity-subscription).

## Runtime ownership

| Owner | Responsibility |
| --- | --- |
| Installed `agy` CLI | Google sign-in, model access, inference, native tools, native history and compaction |
| Magi-code | Prompt input, display of observed activity, permission prompts, cancellation, local session link |

Each turn starts the unmodified official CLI as `agy acp` and talks to it with the Agent Client Protocol (ACP, JSON-RPC on stdio, protocol version 1). Magi-code does not read, copy, proxy or store Google credentials. It does not send raw inference requests and never passes `--dangerously-skip-permissions`.

Every `agy` child process (`agy acp` and `agy models`) runs without `GEMINI_API_KEY`, `GOOGLE_API_KEY`, `GOOGLE_GENAI_USE_VERTEXAI`, `GOOGLE_CLOUD_PROJECT`, `GOOGLE_CLOUD_LOCATION` and `GOOGLE_APPLICATION_CREDENTIALS`. Magi-code never selects the ACP API-key auth method. If Antigravity is signed out, the turn fails with sign-in guidance; magi-code never falls back to another provider, model or billing method.

Magi-code also removes the credentials it reads for its other providers and tools: `ANTHROPIC_API_KEY`, `ANTHROPIC_AUTH_TOKEN`, `ANTHROPIC_FOUNDRY_API_KEY`, `CLAUDE_CODE_OAUTH_TOKEN`, `OPENAI_API_KEY`, `MC_API_KEY`, `TYPESAFE_API_KEY`, `EXA_API_KEY` and the `api_key_env_var` of each configured custom provider. These names come from one list in `src/auth/credential_env.rs`. A repository check rejects any string literal ending in `KEY`, `TOKEN`, `SECRET` or `PASSWORD` outside that file (except the Google names above), so a new fixed credential name must be added to the list. The check is a name-pattern check: a credential variable whose name does not end in one of those words is not caught. If `agy models` cannot read the settings to find custom-provider keys, the probe fails instead of running.

All other environment variables are inherited, because Antigravity runs its native tools (shell commands, builds) with the user's environment. Other secrets in the shell environment are therefore visible to Antigravity's tools in the same way as to any program the user starts. Start magi-code from a shell without those secrets if Antigravity must not see them.

## Turns

1. Magi-code saves your prompt to the session before it starts `agy`.
2. It starts `agy acp` in its own process group in the workspace directory and sends `initialize`.
3. The first turn sends `session/new`. Later turns send `session/resume` with the linked native session id.
4. If you selected a model, magi-code sends `session/set_model`. An unknown model fails the turn; no other model is used. If no Antigravity model is selected, the Antigravity default (`currentModelId`) is used.
5. Magi-code saves the link (`native_agent_session`: engine, native session id, model) before it sends `session/prompt`. The link is local-only and never goes to a provider.
6. When the prompt ends, magi-code stops the process group.

Only the current prompt text is sent. Magi-code does not send its system prompt, host tools, hooks, skills or local history, and does not replay local history as native history. Antigravity keeps its own history.

The same applies to [host-initiated turns](local-agent-service-turns.md). The input is saved and sent with its host notice, but magi-code adds no note about earlier unfinished work, no automatic continuation and no completion review.

Host safety controls do not apply to native tools: hooks, Jev bash protection, the selected primary agent, MCP servers and client tools. When one of these is active, the turn shows one warning that lists them. Antigravity's own permission requests still open an approval prompt; see [Permissions](#permissions).

Only one turn runs at a time. Prompts typed during a turn are not sent mid-turn.

## Session engine lock

A session's context lives in one agent only, so context never needs a summary handoff between agents.

- After the first Antigravity turn, the session is bound to Antigravity. You can switch between Antigravity models, because `session/set_model` changes the model of the same native session. Another provider is refused: "this session is bound to the native agent 'antigravity' … Use /new to change provider".
- A session that already has host-agent turns cannot switch to Antigravity: "this session already has turns from another provider … Use /new to start an Antigravity session".
- A new or empty session accepts any provider.

The check runs before the prompt is saved, so a refused turn leaves history unchanged. `/model` in Mission Control and local-agent `selection.set` (`selection_invalid`; an unreadable session gives `session_invalid`) refuse the switch earlier. `/rewind` and host compaction refuse Antigravity sessions, because the native context cannot be truncated or summarized by magi-code; `/rewind` refuses before it lists prompts. The binding and the latest native session link (`native_session_id`, `native_model`) are read from the session metadata sidecar (schema version 5), rebuilt from the JSONL history when stale; turns do not scan the history. Antigravity user inputs carry `"native_engine": "antigravity"`; the `native_agent_session` event sets the binding and the link. A new native session is linked right after `session/new`, before model selection, so a failed model switch does not leave an unlinked native session. Native tool results save the tool arguments with the display result, so reopened sessions show the same tool details.

## Display

| ACP update | Magi-code display |
| --- | --- |
| `agent_message_chunk` (text) | Streaming assistant text, saved when the turn ends |
| `tool_call`, `tool_call_update` | Tool card named `antigravity_<tool>`. Antigravity already ran the tool; magi-code never runs it again |
| `usage_update` (`used`, `size`) | Current context use, as reported |
| `session/prompt` result `usage` | Turn token usage, as reported |

Magi-code saves finished native tool results only as display records. They are not provider tool calls and are never replayed. Magi-code does not invent reasoning, usage or context values. When `agy` does not report a value, it is not shown.

## Permissions

`session/request_permission` opens an **Agent Permission** prompt with the action title, kind, paths, proposed edits and raw input.

- Approve → `allow_once`.
- Deny → `reject_once`.
- Cancelled turn, or no matching option → `cancelled`.

Magi-code never selects an "always allow" option. Without an approval interface (for example, a non-interactive run), every request is denied.

## Cancellation and failures

Cancellation sends `session/cancel` and waits up to 5 seconds for `agy` to stop. Then magi-code stops the process group. If `agy` already closed its input, exits during the wait or answers the prompt with an error after the cancel, the turn is still marked cancelled, not failed. Text already received stays visible and is saved once, with the usage `agy` reported for the prompt, if any; the turn is marked cancelled. Open tool cards are marked cancelled. Usage values come only from what `agy` reports; when `agy` omits `totalTokens`, no total is saved.

| Failure | Result |
| --- | --- |
| `agy` not installed | Turn fails with install guidance |
| Signed out (ACP `-32000` on `session/new` or `session/resume`) | Turn fails with sign-in guidance |
| Resume fails | Turn fails. No new native session starts, so earlier Antigravity context is not silently dropped. Start a new magi-code session to continue |
| Unknown model (ACP `-32602`) | Turn fails. Refresh the catalog and select a listed model |
| No reply to setup for 90 seconds | Turn fails |
| No prompt activity for 30 minutes | Turn fails |
| ACP message larger than 4 MiB | Turn fails |

Error text from `agy` is shortened, cleaned of control characters and redacted. Only the first 4 KiB of `agy` stderr is kept, and only for error messages.

## Model catalog

Catalog refresh runs `agy models` with a 20-second limit and lists each returned model. A canceled refresh stops `agy models` and is not cached. The full catalog load runs the Antigravity and Claude subscription checks in parallel with the other providers. Readiness uses the same command; a successful result is cached for 5 seconds and a failed result for 2 seconds, so a fresh sign-in is noticed within seconds. Saving a custom provider while Antigravity is active does not run `agy models`. Magi-code stores no tokens and `/logout` does not apply. Sign out with the Antigravity CLI.

Antigravity is not in the automatic provider fallback order. Select it explicitly with `/model antigravity-subscription/<model>` or `--provider antigravity-subscription`.

## Limits

- Unix only (macOS, Linux, or WSL).
- Text prompts only. Images and attachments are not sent.
- No mid-turn steering. Queue the next prompt after the turn ends.
- Host compaction, session titles and subagents do not use this provider; they fail closed instead of sending local history to Antigravity. `/rewind` is refused for Antigravity sessions. The session summarizer does not inherit Antigravity as its provider; set `agent.summarizer.provider`/`agent.summarizer.model` to use it while Antigravity is active.
- Context never moves between Antigravity and another provider. Use `/new` to change provider; see [Session engine lock](#session-engine-lock).
- Antigravity quota (`agy usage`) is not shown.
- Native session titles (`session_info_update`) are not shown.

## Verification limits

Tested with `agy` 1.5.25 on macOS. Other versions and platforms are not validated. ACP fields may change between `agy` versions. Check Google's current Antigravity terms before you use a subscription through a third-party client; this support does not certify that use.
