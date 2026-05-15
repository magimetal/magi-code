# magi-code

`magi-code` is a local Rust CLI coding-agent MVP. It runs from a repository, loads local/user instructions, talks to OpenAI-compatible provider transports, executes a bounded tool set, records JSONL sessions, and can delegate independent work to parallel subagents.

Two binaries are built from the same runtime:

- `mc`
- `magi-code`

## Status

MVP implementation is complete per [PRD-0001](docs/prd/0001-magi-code-cli-coding-agent-mvp.md). The current provider surface supports:

- `openai-codex`: Codex backend transport with provider-keyed OAuth/access-token auth.
- `openai`: standard OpenAI Responses API with API-key auth.

Known transport/auth constraints are listed in [Known limitations](#known-limitations).

## Features

- Interactive terminal coding-agent session scoped to the current working directory, with assistant responses streamed as they are generated.
- One-shot `--print` mode for single prompts, with streamed assistant response text.
- Provider selection and model override through CLI flags, environment variables, and `~/.mc` config.
- User and repository instruction discovery via `AGENTS.md`.
- Skill discovery from user and repository skill roots, invokable through `/skill:<name>`.
- Built-in slash commands for session, auth, model, compaction, and skill workflows.
- Built-in tools: `read`, `bash`, `edit`, `write`, `ffgrep`, and `parallel_subagents` when configured by the agent runtime.
- JSONL session persistence under `~/.mc/sessions`.
- Token-aware context assembly, local context cache, and manual/automatic compaction.
- Parallel subagents with the same tool/skill/instruction surface as the parent, bounded by concurrency and nesting limits.

## Install, build, and run

Requirements:

- Rust toolchain with Cargo.
- Network access for live provider calls.
- `rg`/ripgrep on PATH for the `ffgrep` tool.

Build locally:

```sh
cargo build
```

Run the short binary:

```sh
cargo run --bin mc
```

Run the long binary:

```sh
cargo run --bin magi-code
```

After building, direct binary examples also work:

```sh
./target/debug/mc
./target/debug/magi-code
```

## Quickstart

1. Choose a provider.
2. Create `~/.mc/settings.json`.
3. Create `~/.mc/auth.json` with placeholder-free real credentials on your machine only.
4. Start `mc` from a repository.

Example `~/.mc/settings.json`:

```json
{
  "provider": "openai-codex",
  "model": "gpt-5.5",
  "context": {
    "enabled": true,
    "max_tokens": 128000,
    "reserve_tokens": 16384,
    "keep_recent_tokens": 20000
  }
}
```

Start an interactive session:

```sh
cargo run --bin mc
```

Run a one-shot prompt:

```sh
cargo run --bin mc -- --print "Summarize this repository."
```

## Configuration

Runtime files live under `~/.mc` by default. Set `MC_HOME` to use a different root for tests or isolated runs.

Important paths:

- `~/.mc/settings.json`: provider, model, and context budget settings.
- `~/.mc/auth.json`: provider-keyed credentials. Keep mode `0600` on Unix-like systems.
- `~/.mc/AGENTS.md`: user-level instructions.
- `~/.mc/skills/<skill-name>/SKILL.md`: user-level skills.
- `~/.mc/cache`: local context/cache data.
- `~/.mc/sessions`: JSONL session artifacts.
- `~/.mc/state`: runtime state.

Configuration precedence:

1. CLI flags: `--provider`, `--model`, `--api-key`.
2. Environment: `MC_PROVIDER`, `MC_MODEL`, `MC_API_KEY`; `OPENAI_API_KEY` only applies to provider `openai`.
3. `~/.mc/auth.json` and `~/.mc/settings.json`.
4. Runtime defaults: provider `openai-codex`, model `gpt-5.5`, reasoning effort `medium` for reasoning-capable models.

## Provider setup

### `openai-codex`

`openai-codex` uses the Codex backend transport at `https://chatgpt.com/backend-api/codex/responses`. It requires provider-keyed OAuth/access-token credentials and a ChatGPT account id either in `accountId` or derivable from the access token.

Example `~/.mc/auth.json` shape with redacted values:

```json
{
  "openai-codex": {
    "type": "oauth",
    "access": "<CODEX_ACCESS_TOKEN>",
    "refresh": "<OPTIONAL_REFRESH_TOKEN>",
    "expires": 1999999999,
    "accountId": "<CHATGPT_ACCOUNT_ID>"
  }
}
```

Do not pass Codex OAuth tokens through `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY`. The runtime intentionally refuses API-key/runtime-token auth for `openai-codex` to avoid sending the wrong secret to the wrong transport.

Live Codex smoke, after `~/.mc/auth.json` is configured with a real token:

```sh
cargo run --bin mc -- --provider openai-codex --model gpt-5.5 --print "Reply with only: ok"
```

### `openai`

`openai` uses the standard OpenAI Responses API at `https://api.openai.com/v1/responses` and requires an API key.

Provider-keyed `~/.mc/auth.json` example:

```json
{
  "openai": {
    "type": "api_key",
    "key": "<OPENAI_API_KEY>"
  }
}
```

Environment override example:

```sh
OPENAI_API_KEY="<OPENAI_API_KEY>" cargo run --bin mc -- --provider openai --print "Reply with only: ok"
```

Interactive login currently writes API-key auth only for provider `openai`:

```text
/login <OPENAI_API_KEY>
```

## Usage

### Interactive shell

From a repository:

```sh
cargo run --bin mc
```

The shell prints a startup summary, creates or attaches to a session unless `--no-session` is used, then accepts normal prompts and slash commands. Assistant response text streams during normal prompts as provider deltas arrive. When the agent executes a tool, the shell also prints a clearly delimited tool block with the tool name, status, relevant metadata, and output before continuing the assistant response.

Useful startup flags:

```sh
cargo run --bin mc -- --provider openai --model gpt-5.5
cargo run --bin mc -- --continue
cargo run --bin mc -- --resume <SESSION_ID>
cargo run --bin mc -- --no-session
```

### One-shot print mode

`--print` sends one prompt and streams the assistant response as it is generated. Tool calls are shown in stdout in the same delimited block format used by the interactive shell:

```sh
cargo run --bin mc -- --print "Find the main entrypoints."
```

A trailing prompt without `--print` also runs the same streaming print mode:

```sh
cargo run --bin mc -- "Find the main entrypoints."
```

## Sessions

Sessions are JSONL artifacts under `~/.mc/sessions`. They record user prompts, assistant responses, diagnostics, tool calls/results, context/cache events, slash command output, and subagent summaries where applicable.

Session controls:

- Start a new default session: `mc`
- Do not create or attach a session: `mc --no-session`
- Continue the most recent session: `mc --continue`
- Resume a specific session at startup: `mc --resume <SESSION_ID>`
- Show current session inside the shell: `/session`
- Create a new session inside the shell: `/new`
- Resume inside the shell: `/resume <SESSION_ID>`

## Instructions: `AGENTS.md`

Instruction files are discovered from:

- `~/.mc/AGENTS.md`
- repo-root `AGENTS.md`

Instruction precedence is:

```text
product/system defaults < ~/.mc/AGENTS.md < repo-root AGENTS.md < loaded skill instructions < current user prompt
```

Missing `AGENTS.md` files are not fatal.

## Skills

Skills are discovered from these roots:

- `~/.mc/skills/<skill-name>/SKILL.md`
- repo-root `.agents/skills/<skill-name>/SKILL.md`
- `~/.agents/skills/<skill-name>/SKILL.md`

Invoke a skill for the next prompt:

```text
/skill:<skill-name>
```

The skill body is injected as additional task context for the next model request. Malformed or unreadable skill files are reported or skipped without crashing startup.

## Slash commands

Built-in MVP commands:

- `/model`: show current model.
- `/model <name>`: set model and persist it to `~/.mc/settings.json`.
- `/login`: show auth state.
- `/login <api-key>`: save API-key auth for provider `openai` only.
- `/logout`: remove auth for the active provider.
- `/session`: show active session id.
- `/new`: create and switch to a new session.
- `/compact`: compact/summarize active session context.
- `/resume <session-id>`: switch to an existing session.
- `/quit`: exit the shell.
- `/skill:<name>`: load a discovered skill for the next prompt.

Unknown slash commands return a clear error and are recorded as diagnostics when a session is active.

## Tools and safety notes

The agent can request these tools:

- `read`: read a scoped text file, with optional line offset/limit.
- `bash`/`shell`: run a command in the active working directory and return stdout, stderr, and exit status.
- `edit`: apply exact text replacements; rejects missing or non-unique matches.
- `write`: create or overwrite a file; creates parent directories as needed.
- `ffgrep`: ripgrep-backed content search from the active repository.
- `parallel_subagents`: run independent delegated tasks in bounded parallel child sessions.

Visible tool-call blocks:

```text
--- TOOL START: read ---
STATUS: success
PATH: README.md
OUTPUT:
<tool output>
--- TOOL END: read ---
```

Blocks appear in both interactive mode and one-shot print mode. Metadata is specific to each tool, such as `PATH`, `COMMAND`, `PATTERN`, edit/write sizes, exit status, or subagent task counts. Sessions still record tool calls/results separately using the raw tool result content. Visible output mirrors existing tool result content, so avoid asking tools to read or print secrets unless you are comfortable with those secrets appearing in terminal output.

Safety model:

- Tool calls and effects are represented in the session transcript.
- `read` and `ffgrep` are read-only and auto-executable.
- `edit` and `write` reject paths outside the active working directory.
- `bash` runs commands in the active working directory and uses conservative preflight checks for obvious escape attempts, but it is not an operating-system sandbox and cannot guarantee containment of all command side effects.
- File mutations are coordinated by per-file mutation locks.

## Parallel subagents

`parallel_subagents` lets the model delegate independent tasks to child agent sessions.

Behavior and limits:

- Maximum tasks per batch: 10.
- Default concurrency: 4.
- Requested concurrency is clamped to the default maximum.
- Nesting depth limit: 1; subagents cannot recursively launch more subagents.
- Each child receives bounded inherited context and explicit task instructions.
- Children use the same provider, tools, skills, `AGENTS.md` discovery, and cwd safety rules as the parent unless narrowed by task context.
- Results include status, output/error, session id/path, and changed-file summaries.

## Context, cache, and compaction

The context manager assembles system, developer, user, `AGENTS.md`, skill, tool, conversation, and session context within a token budget.

Default budget settings:

- `max_tokens`: `128000`
- `reserve_tokens`: `16384`
- `keep_recent_tokens`: `20000`

If assembled context exceeds budget, the runtime attempts compaction/summarization. If compaction cannot produce valid context under budget, the request fails with an actionable diagnostic instead of silently truncating.

Reusable context segments may be cached under `~/.mc/cache`. Cache keys include model, provider, prompt/context fingerprint, and relevant source file fingerprints; cache entries invalidate when keyed inputs change.

Manual compaction:

```text
/compact
```

## Testing and verification

Common local checks:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo run --bin mc -- --help
cargo run --bin magi-code -- --help
```

Interactive no-auth/no-session smoke:

```sh
cargo run --bin mc -- --no-session
```

Live provider smoke examples use placeholders only. Replace placeholders locally; never commit real secrets.

```sh
OPENAI_API_KEY="<OPENAI_API_KEY>" cargo run --bin mc -- --provider openai --print "Reply with only: ok"

cargo run --bin mc -- --provider openai-codex --model gpt-5.5 --print "Reply with only: ok"
```

## Troubleshooting live auth

- `missing auth for provider 'openai-codex'`: add provider-keyed OAuth credentials under `~/.mc/auth.json`.
- `missing ChatGPT account id`: add `accountId` to the `openai-codex` auth record or use an access token that carries the account id claim.
- `provider 'openai-codex' requires provider-keyed OAuth auth`: do not use `--api-key` or `MC_API_KEY` for Codex OAuth.
- `provider 'openai' requires an API key`: use `OPENAI_API_KEY`, `MC_API_KEY`, `--api-key`, or provider-keyed `openai` auth.
- 401/403 from Codex backend: token may be expired, scoped incorrectly, or from a mismatched account. Re-import credentials; do not paste tokens into logs.
- Wrong provider selected: check `--provider`, `MC_PROVIDER`, and `~/.mc/settings.json` in precedence order.
- Broken skills: validate each `SKILL.md` is readable and located under a supported skill root.

## Project docs

- [MVP PRD](docs/prd/0001-magi-code-cli-coding-agent-mvp.md)
- [RFC-0001: MVP architecture](docs/rfc/0001-magi-code-mvp-architecture.md)
- [ADR-0001: Use Rust for the MVP runtime](docs/adr/0001-use-rust-for-the-mvp-runtime.md)
- [ADR-0002: Use `~/.mc` for configuration and caches](docs/adr/0002-use-mc-for-configuration-and-caches.md)
- [ADR-0004: Use token-aware context and local caching](docs/adr/0004-use-token-aware-context-and-local-caching.md)
- [ADR-0005: Subagent parity and tool safety boundaries](docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md)
- [ADR-0006: Separate OpenAI API-key and Codex OAuth transports](docs/adr/0006-separate-openai-api-key-and-codex-oauth-transports.md)

## Known limitations

- No built-in OAuth browser login or refresh-token renewal flow for `openai-codex`.
- No Codex WebSocket transport; Codex calls use the Codex backend responses endpoint.
- Providers are limited to `openai-codex` and `openai`.
- No extensions/packages/plugin marketplace or runtime plugin system.
- `bash` is guarded by conservative preflight and cwd scoping, not by a full OS sandbox.
- `ffgrep` depends on local ripgrep availability.
- Context token estimation is approximate.
- Subagent concurrency is bounded and nesting is disabled beyond one child level.

## Security notes

- Do not commit `~/.mc/auth.json`, access tokens, refresh tokens, API keys, account ids, transcripts containing secrets, or live auth output.
- Use provider-keyed auth records so `openai` API keys and `openai-codex` OAuth tokens cannot be confused.
- Prefer environment variables for short-lived local smoke tests and `~/.mc/auth.json` with restrictive permissions for longer-lived local use.
- Review tool calls and transcript output when working in sensitive repositories.
