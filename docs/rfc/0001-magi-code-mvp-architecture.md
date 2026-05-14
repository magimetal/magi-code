# RFC-0001: magi-code MVP Architecture

- **Status:** Draft
- **Date:** 2026-05-13
- **Related:** [PRD-0001](../prd/0001-magi-code-cli-coding-agent-mvp.md), [ADR-0001](../adr/0001-use-rust-for-the-mvp-runtime.md), [ADR-0002](../adr/0002-use-mc-for-configuration-and-caches.md), [ADR-0004](../adr/0004-use-token-aware-context-and-local-caching.md), [ADR-0005](../adr/0005-subagent-parity-and-tool-safety-boundaries.md)

## Purpose

Define the MVP architecture for a CLI-first `magi-code` coding agent. This RFC translates the accepted PRD and ADR decisions into implementation-oriented component boundaries without introducing an extensions, packages, plugins, or RPC surface.

## Architecture Summary

`magi-code` is a Rust CLI/runtime started through either `mc` or `magi-code`. It runs an interactive session scoped to the current working directory, assembles instructions and context, sends prepared requests through an OpenAI Codex provider abstraction, executes built-in tools, persists JSONL session artifacts, and may delegate independent work to parallel subagents.

The runtime uses `~/.mc` for user configuration, credentials or credential references, local cache data, and session/state storage. Repository-local behavior is discovered from the active working directory and supported project files only.

## Major Components

### CLI Runtime

- Provides both `mc` and `magi-code` entrypoints.
- Starts in CLI-first interactive mode from the current working directory.
- Parses normal chat input separately from slash commands.
- Reports concise, path-aware and command-aware diagnostics.

### Provider Layer

- Exposes an OpenAI Codex provider implementation behind a provider abstraction.
- Keeps provider transport separate from context selection, tool execution, and subagent orchestration.
- Resolves provider configuration with deterministic precedence: CLI flags, then environment variables, then `~/.mc/auth.json` and `~/.mc/settings.json`.

### Configuration and Storage

- Uses `~/.mc` as the user-level root.
- Stores cache entries under `~/.mc/cache`.
- Stores session/state artifacts under `~/.mc` using JSONL session records for transcript-visible history and resumability.
- Keeps repository writes scoped to the active working directory.

### Instruction and Skill Discovery

- Loads user instructions from `~/.mc/AGENTS.md` when present.
- Loads repository instructions from repo-root `AGENTS.md` when present.
- Applies instruction precedence: product/system defaults, user AGENTS, repository AGENTS, loaded skill instructions, then the current user prompt.
- Discovers skills from:
  - `~/.mc/skills/<skill-name>/SKILL.md`
  - repo-root `.agents/skills/<skill-name>/SKILL.md`
  - `~/.agents/skills/<skill-name>/SKILL.md`
- Exposes discovered skills through `/skill:<name>` slash commands.

### Slash Commands

The MVP command set is:

- `/model`
- `/login`
- `/logout`
- `/session`
- `/new`
- `/compact`
- `/resume`
- `/quit`
- `/skill:<name>`

`/compact` is functional MVP behavior: it compacts or summarizes active context and fails clearly if a valid reduced context cannot be produced.

### Tool Runtime

Built-in MVP tools are:

- `read`: scoped text file reads.
- `bash`: command execution in the active working directory.
- `edit`: exact text replacement with non-unique or missing-match rejection.
- `write`: create or overwrite files while enforcing scope.
- `ffgrep`: ripgrep-backed fast content search.

All tool invocations and effects are represented in the session transcript. `read` and `ffgrep` are read-only and auto-executable. `bash`, `edit`, and `write` must reject out-of-scope paths or working directories.

### Context, Caching, and Compaction

- A token-aware context manager assembles system, developer, user, AGENTS, skill, tool, and conversation context within model limits.
- Reusable context segments are eligible for local caching when provider support allows it.
- Cache keys include model, provider, prompt/context fingerprint, and relevant source file fingerprints.
- Cache entries are invalidated when any keyed input changes.
- If assembled context exceeds budget, the runtime attempts deterministic compaction or summarization.
- If compaction cannot produce valid context under budget, the request hard-fails with an actionable diagnostic instead of silently truncating.

### Session Persistence

- Sessions are persisted as JSONL artifacts under `~/.mc` state/session storage.
- Records include user prompts, assistant responses, slash command results, tool calls, tool results, subagent summaries, diagnostics, and context/cache events where relevant.
- `/session`, `/resume`, and `/new` operate on this persistent session model.

### Parallel Subagents

Subagents are first-class agent sessions, not read-only workers.

- They have the same functional surface as the main agent: provider access, tools, skills, AGENTS.md discovery, context handling, and `~/.mc` configuration behavior unless explicit task context narrows it.
- Each subagent has isolated message history and session identity.
- Parent sessions pass bounded inherited context and explicit delegated task instructions.
- Parent sessions receive result snapshots including outputs, failures, and changed-file summaries.
- Parallel execution uses a batch cap of 10 and default concurrency of 4 unless changed by implementation policy.

### Safety and Concurrency Boundaries

- All file and shell effects are scoped to the active working directory.
- Tool activity is transcript-visible.
- File mutations go through a per-file mutation queue or equivalent coordination layer.
- Concurrent subagent results are isolated until aggregated by the parent session.
- Result isolation must prevent one subagent from silently overwriting another subagent's work.

## Non-Goals

The MVP architecture does not include:

- Extensions, packages, plugin system, package registry, or marketplace behavior.
- Full TUI-first product surface.
- RPC server or remote control protocol.
- Package manager behavior.
- Themes.
- Sharing, export, or import flows.
- Runtime loading from `docs/rfc`.

## Implementation Notes

- Keep provider, tool, context, session, and subagent modules separate enough to test independently.
- Keep exact cache serialization and tokenizer choices implementation-local unless they become migration-sensitive.
- Treat `docs/rfc` as documentation only. RFC files can guide implementation but must not be discovered as commands, skills, plugins, packages, or executable extension metadata.

## Open Gaps

- Exact Rust crate choices for CLI parsing, async runtime, HTTP streaming, terminal I/O, JSONL handling, and token estimation.
- Exact JSONL session schema.
- Exact cache serialization format and cache diagnostics shape.
- Exact per-file mutation queue API and conflict reporting format.
