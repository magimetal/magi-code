# src agent guide

## Overview

`src/` contains the runtime: CLI routing, agent turns, provider transports, tools, sessions, prompt assembly, hooks, output, and Mission Control.

## Where to look

| Need | Location | Local role |
| --- | --- | --- |
| Entry and modes | `lib.rs`, `bin/`, `cli/`, `commands/` | Public entry, argument parsing, mode and slash-command routing. |
| Turn execution | `agent/` | Provider stream, tool calls, continuation, replay, and persistence. |
| Configuration | `config/` | `MC_HOME`, settings/auth, provider readiness, and scoped mutations. |
| Application service | `service/` | Versioned bounded JSONL protocol, dispatcher state, request-ID lifetime, and transport adapters. |
| Provider requests | `providers/` | Provider-specific bodies, auth, streams, retries, and diagnostics. |
| Tools and processes | `tools/`, `shell/`, `mcp/`, `lsp/` | Safe local tools, bounded processes, MCP, and optional diagnostics. |
| Durable state | `sessions/`, `context/`, `persistence.rs`, `compaction.rs` | JSONL lifecycle, context budgets, atomic storage, and compaction. |
| Shared runtime helpers | `cancellation.rs`, `path_utils.rs` | Crate-private cancellation and lexical path utilities reused by runtime subsystems. |
| Session titles | `session_titles.rs` | Title-provider/background orchestration delegates durable recording to `sessions/`. |
| Tool-output measurement | `tool_output_measurement.rs`, `tool_output_measurement/` | Bounded session scanning and codec measurement; private implementation children stay behind the facade. |
| Display | `output/`, `rendering/`, `tui/` | Normalized events and terminal projections; not execution truth. |
| Provider-visible inputs | `instructions/`, `skills/`, `subagents/`, `../prompts/` | Runtime guidance discovery, filtering, and assembly. |

## Local conventions

- Keep public module facades narrow. The intentional crate-public seams are the config/context/session APIs and the process entry; runtime internals stay private unless external use proves a need.
- Keep CLI code responsible for command/mode selection and flag validation, not provider, tool, auth, session, or TUI policy; provider selection is resolved by `agent/runner/preparation.rs`, and provider validation/construction by `providers/factory.rs`.
- Keep extracted helper modules behind their owning facade: `agent/runner/`, `config/settings/`, and the neutral TUI projection helpers do not become new public subsystems.
- Keep top-level `cancellation.rs` and `path_utils.rs` neutral and crate-private; do not recreate them under a subsystem.
- Keep `session_titles.rs` orchestration separate from `sessions/` durable storage; do not move title-provider work into the storage facade.
- Prompt-visible changes need deterministic ordering, bounded reads, redaction, and focused verification.
- Keep the application-service dispatcher transport-neutral and make adapters inject transport capabilities; write every outbound message and reserve request IDs only for in-flight work.

## Boundaries

- Do not make a second runner in CLI, TUI, tests, or a provider module.
- Do not move durable or security-sensitive behavior into display-only modules, or widen filesystem/process access from a convenience helper.
