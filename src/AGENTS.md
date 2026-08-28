# src agent guide

## Overview

`src/` contains the runtime: CLI routing, agent turns, provider transports, tools, sessions, prompt assembly, hooks, output, and Mission Control.

## Where to look

| Need | Location | Local role |
| --- | --- | --- |
| Entry and modes | `lib.rs`, `bin/`, `cli/`, `commands/` | Public entry, argument parsing, mode and slash-command routing. |
| Turn execution | `agent/` | Provider stream, tool calls, continuation, replay, and persistence. |
| Configuration | `config/` | `MC_HOME`, settings/auth, provider readiness, and scoped mutations. |
| Provider requests | `providers/` | Provider-specific bodies, auth, streams, retries, and diagnostics. |
| Tools and processes | `tools/`, `shell/`, `mcp/`, `lsp/` | Safe local tools, bounded processes, MCP, and optional diagnostics. |
| Durable state | `sessions/`, `context/`, `persistence.rs`, `compaction.rs` | JSONL lifecycle, context budgets, atomic storage, and compaction. |
| Display | `output/`, `rendering/`, `tui/` | Normalized events and terminal projections; not execution truth. |
| Provider-visible inputs | `instructions/`, `skills/`, `subagents/`, `../prompts/` | Runtime guidance discovery, filtering, and assembly. |

## Local conventions

- Keep public module facades narrow. The intentional crate-public seams are the config/context/session APIs and the process entry; runtime internals stay private unless external use proves a need.
- Keep CLI code responsible for selection and validation, not provider, tool, auth, session, or TUI policy.
- Keep extracted helper modules behind their owning facade: `agent/runner/`, `config/settings/`, and the neutral TUI projection helpers do not become new public subsystems.
- Prompt-visible changes need deterministic ordering, bounded reads, redaction, and focused verification.

## Boundaries

- Do not make a second runner in CLI, TUI, tests, or a provider module.
- Do not move durable or security-sensitive behavior into display-only modules, or widen filesystem/process access from a convenience helper.
