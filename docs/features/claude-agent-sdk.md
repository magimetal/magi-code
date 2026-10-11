# Claude Agent SDK boundary

Setup: [Provider authentication](provider-authentication.md#claude-subscription).

## Runtime ownership

Magi-code uses the official TypeScript SDK from a plain JavaScript sidecar. The SDK has no official Rust binding. Its [overview](https://code.claude.com/docs/en/agent-sdk/overview) also documents direct CLI subprocess use for other languages.

| Owner | Responsibility |
| --- | --- |
| Rust provider | Request projection, deadlines, cancellation, process-group cleanup, ordered event delivery and tool validation |
| Embedded `claude_sdk.mjs` | Load global SDK `0.3.293`, call `query()` once, forward bounded messages and report native exit |
| SDK | Claude Code control protocol and query lifecycle |
| Installed Claude CLI | Subscription login, refresh, model access and authenticated Messages request |
| One-admission relay | Forward one generation to Anthropic, insert ordered host history, capture and validate upstream response |
| Host agent runner | Durable history, approvals, tools, continuation and compaction |

Node.js 18+, npm and the exact global SDK package are external runtime dependencies. Rust embeds the sidecar source; there is no JavaScript build step or extra magi-code binary. The sidecar resolves `npm root --global` with a ten-second timeout and a 4 KiB output cap. It never imports a workspace package. A missing or different SDK version fails closed with the pinned installation command.

`pathToClaudeCodeExecutable` selects the installed CLI by absolute path, rather than the SDK's bundled CLI. The sidecar's custom spawn keeps the CLI in Rust's process group. The group also contains the inert MCP server. Each request creates one sidecar and at most one CLI; neither is pooled or reused between requests. Temporary options and tool inventory live inside an owner-private temporary directory.

The SDK replaces manual CLI input frames and replay acknowledgements. The relay still supplies the complete host conversation, so SDK session files and private assistant-input fields are unnecessary. Signed thinking, tool call identities, tool results and compaction output follow the same host projection. `persistSession: false` prevents a second durable transcript.

This boundary reduces reliance on undocumented CLI input behavior. It does not remove Claude Code, guarantee faster generation, or solve upstream stalls. Compared with direct CLI launch, it adds Node, npm package management and a process. Python would also require another runtime and package; JavaScript uses the SDK's native message objects without a Python conversion layer.

## Execution and failure policy

Built-in CLI tools and skills are disabled. User/project/local settings are disabled with `settingSources: []`; managed policy still applies. Strict MCP configuration exposes only the inert host inventory. Magi-code replaces the system prompt and disables native compaction. CLI authentication stays separate from Anthropic API-key billing. The [subscription guidance](https://support.claude.com/en/articles/15036540-use-the-claude-agent-sdk-with-your-claude-plan) permits SDK and third-party usage against subscription limits.

The sidecar performs no query retry. `CLAUDE_CODE_MAX_RETRIES=0` and `CLAUDE_CODE_DISABLE_NONSTREAMING_FALLBACK=1` constrain the CLI, but the relay enforces the one-generation rule independently. A second Messages request is denied even after partial output. No failure selects a different model, provider, authentication method or billing route. The CLI remains the sole owner of subscription credential refresh.

Upstream text, reasoning and usage may stream before completion. Tools and the remaining ordered suffix require all of:

- Valid upstream stop and usage records.
- SDK assistant, result and `message_stop` records.
- Successful native exit and successful sidecar exit.
- A tool name in the request's host inventory.

A completed tool-use response may terminate the one-turn CLI with `error_max_turns` and exit 1. That exact boundary is accepted only with a validated upstream tool call. An SDK exception is accepted only at this boundary with native exit 1; other exceptions fail the request. A result whose subtype is `success` but whose `is_error` is true is not success.

Native messages are capped at 1 MiB each and cross a 16-message bounded Rust channel. The sidecar awaits stdout writes. Existing relay request/response caps, startup and semantic-progress deadlines, finalization grace and 30-minute overall deadline remain authoritative. Cancellation or failure terminates the whole process group before tool release. SDK exception text is not logged; it can contain prompts or credential-bearing URLs.

## Context capacity

The input ceiling remains 202,000 estimated tokens, with the existing compaction reserve and thresholds. Neither SDK `modelUsage.contextWindow` nor a catalog's published window raises it. There is no automatic `[1m]` suffix, extra-usage opt-in or API-key fallback.

A larger supported window requires successful requests through this exact host replay path for the intended SDK, CLI, model and account combination. It also requires explicit billing review. Smaller-window recovery uses host compaction or an explicit user selection, not a hidden SDK retry.

## Bridge comparison

Reference: [pi-claude-bridge at `b2e7255`](https://github.com/elidickinson/pi-claude-bridge/tree/b2e7255ece0b8bfd3a6429fd5c147fd59984c785), inspected independently of the earlier checkout mentioned in issue #885.

- Its TypeScript SDK integration confirms that SDK adoption still launches Claude Code. Its configurable installed executable is also appropriate here.
- Its shared session synchronization rewrites Claude JSONL files. Cancellation can rotate the session UUID to avoid late orphan writes. Magi-code instead projects its durable history into each admitted request, with no mirrored session or cursor to repair.
- Its provider bridges tools while the SDK query remains alive. Magi-code completes and validates each provider response before releasing tools, then starts a fresh query for host continuation.
- Its usage mapping retains partial counters. `modelUsage` logs the served context window; that metadata alone does not qualify magi-code's replay path.
- Its long-context selection combines measured model IDs, plan settings and explicit extra-usage choices. Those measurements do not transfer to another replay path or account. Magi-code retains its conservative ceiling.
- Its retry and model-fallback behavior is not adopted. Magi-code's relay denies a second generation regardless of SDK behavior.

## Native verification scope

Observed on macOS with Node `24.21.0`, SDK `0.3.293`, installed Claude CLI `2.1.283`, `claude-opus-4-6`, and a Claude Max subscription. Harmless prompts used isolated magi-code settings and workspace directories. Credentials were not copied. Synthetic history and controlled local HTTP responses are identified below; they are not production transcripts.

| Workflow | Observation |
| --- | --- |
| Text | Native `serve --stdio` returned `SDK_OK`; input and completion were durable |
| Thinking and tool continuation | Signed thinking preceded one host `write` call; a fresh SDK query accepted its replay and returned `THINKING_OK` |
| Reopen and replay | A second user turn recovered the earlier marker without tools |
| Long history | Synthetic 80K-token reference payload traversed native host replay; upstream reported 88,113 input tokens and returned all three markers in order, in 8.9 seconds |
| Compaction | Lowering the isolated host threshold compacted the large conversation and completed a fresh SDK continuation; a subsequent native cancellation retained signed thinking |
| Cancellation | Cancellation after the first text delta produced durable partial output and a cancelled terminal record; all three observed descendant processes exited |
| Partial failure | Killing the sidecar after the first text delta produced durable partial output and a failed terminal record; no tool was released and all three observed descendants exited |
| Auth/quota | Real SDK and CLI against controlled local 401 and 429 responses each made one Messages request, reported `is_error: true`, and exited 1 |
| Authentication isolation | A native host-tool round trip succeeded with a deliberately invalid `ANTHROPIC_API_KEY` in the parent environment; subscription children did not use it |
| Truncated upstream | Against a controlled local incomplete SSE response, the CLI attempted two requests despite both retry flags; production relay enforcement is therefore retained |

The controlled HTTP observations exercise SDK/CLI failure handling, not live account exhaustion or Anthropic's real 401/429 responses. They do not replace the relay's independent status and complete-response checks. No context window above 202K, Linux/WSL runtime, or other account/model combination is qualified by these observations.

The installed SDK occupied approximately 282 MiB including its package dependencies and bundled native runtime on this machine. That is additional to Node and the separately installed CLI. One matched host-tool/continuation sample took 5.832 seconds with the installed direct-relay `magi-code 0.96.7` and 6.139 seconds with the SDK build, including network work. The baseline executable SHA-256 was `a3fb9d323b8307756ac2140b4f794eb85a518be1945c008fb04272ca0fcb9cfe`. These samples establish neither a latency gain nor a reliability rate. SDK adoption is justified by removing manual replay protocol ownership, not measured speed.
