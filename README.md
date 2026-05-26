<p align="center">
  <img src="logo.png" alt="magi-code logo" width="100%">
</p>

<h1 align="center">magi-code</h1>

<p align="center">
  Local Rust CLI coding agent for repository-aware terminal work, provider-backed assistant turns, bounded tools, sessions, skills, subagents, and an optional Mission Control TUI.
</p>

<p align="center">
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-000000?logo=rust&logoColor=white">
  <img alt="Version 0.16.0" src="https://img.shields.io/badge/version-0.16.0-blue">
  <img alt="License: Custom recipient-use" src="https://img.shields.io/badge/license-custom%20recipient--use-lightgrey">
  <img alt="Binary: magi-code" src="https://img.shields.io/badge/binary-magi--code-4EAA25">
  <a href="#provider-authentication"><img alt="Providers" src="https://img.shields.io/badge/providers-Codex%20%7C%20custom-412991"></a>
  <a href="#mission-control-tui"><img alt="TUI" src="https://img.shields.io/badge/TUI-Mission%20Control-8A2BE2"></a>
</p>

> **TL;DR:** build or install `magi-code`, run `/login openai-codex` or configure a custom provider, then launch it from the repository you want the agent to work in.

---

## Table of contents

- [What it does](#what-it-does)
- [Requirements](#requirements)
- [Quick start](#quick-start)
- [Install and run](#install-and-run)
- [Configuration](#configuration)
- [Provider authentication](#provider-authentication)
- [Commands and interfaces](#commands-and-interfaces)
- [Mission Control TUI](#mission-control-tui)
- [Sessions, context, and cache](#sessions-context-and-cache)
- [Instructions, prompts, and skills](#instructions-prompts-and-skills)
- [Tools and safety model](#tools-and-safety-model)
- [Parallel subagents](#parallel-subagents)
- [Troubleshooting](#troubleshooting)
- [Security notes](#security-notes)
- [Repository layout](#repository-layout)
- [License](#license)
- [Project docs](#project-docs)

## What it does

| Capability | Included behavior |
| --- | --- |
| Repository-aware assistant | Runs from the active working directory, discovers user/repo `AGENTS.md` instructions, assembles prompt context, and streams provider responses. |
| Multiple interfaces | Classic interactive shell, one-shot `--print` mode for scripts, and opt-in Mission Control TUI. |
| Provider support | `openai-codex` and configured OpenAI-compatible custom providers. |
| Local configuration | Uses `~/.mc` by default, with `MC_HOME` for isolated profiles or tests. |
| Safe-by-default tool contracts | Bounded file reads/writes/edits/searches, guarded shell execution, explicit tool output, and session-recorded tool effects. |
| Sessions and context | JSONL sessions under `~/.mc/sessions`, token-aware context assembly, and local cache entries keyed by provider/model/prompt inputs. |
| Extensibility points | User/repo skills, prompt fragment overrides, and prompt-only subagent identity profiles. |

The crate builds one command-line binary: `magi-code`. If you prefer a shorter command, define your own shell alias such as `alias mc='magi-code'`; this repository does not ship an `mc` binary target.

## Requirements

- Rust 1.88.0+ toolchain with Cargo: <https://rustup.rs/>
- Network access for live provider calls.
- Credentials for at least one provider:
  - ChatGPT/Codex OAuth for `openai-codex`;
  - or a configured OpenAI-compatible custom provider.
- Optional: `rg`/ripgrep on `PATH` for fastest `ffgrep` searches. The runtime falls back to a Rust regex walker when `rg` is unavailable.

Check your local tools:

```sh
rustc --version
cargo --version
rg --version   # optional
```

## Quick start

```sh
git clone https://github.com/magimetal/magi-code.git
cd magi-code
cargo build
cargo run --bin magi-code -- --help
```

Start an interactive shell through Cargo:

```sh
cargo run --bin magi-code --
```

Authenticate from the interactive shell:

```text
/login openai-codex
```

Run a script-safe one-shot prompt:

```sh
cargo run --bin magi-code -- --print "Summarize this repository."
```

Launch Mission Control:

```sh
cargo run --bin magi-code -- --tui
```

## Install and run

### Run through Cargo

```sh
cargo run --bin magi-code
cargo run --bin magi-code -- --print "Find the main entrypoints."
cargo run --bin magi-code -- --tui
```

A trailing prompt without `--print` uses the same one-shot print path:

```sh
cargo run --bin magi-code -- "Summarize the current directory."
```

### Run a built binary

```sh
cargo build
./target/debug/magi-code

cargo build --release
./target/release/magi-code
```

### Install from this clone

```sh
cargo install --path . --locked
magi-code
```

Make sure Cargo's bin directory is on `PATH`:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
```

### Install from GitHub

Install a release tag when one is available. The authenticated SSH form is recommended for protected distribution:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked
```

Update an installed Cargo binary to the latest stable release with:

```sh
magi-code --update
```

`magi-code --update` discovers the newest immutable stable SemVer release tag, then runs the Cargo install equivalent of:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

SSH authentication is delegated to your existing Git/GitHub SSH setup. Provider credentials such as Codex OAuth tokens, `OPENAI_API_KEY`, `MC_API_KEY`, custom-provider keys, and `--api-key` are not install credentials and are not reused for updates.

The command reinstalls into Cargo's active install root/bin directory for the invoking environment. If you are running a source-checkout binary, or another `magi-code` appears earlier on `PATH`, the next shell invocation may still use that other binary.

For a moving development snapshot:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --branch main --locked --force
```

### Recommended aliases

```sh
alias mc='magi-code'
alias mcp='magi-code --print'
alias mcc='magi-code --continue'
```

For a checked-out development copy that you do not want to install:

```sh
alias magi-code-dev='cargo run --manifest-path /absolute/path/to/magi-code/Cargo.toml --bin magi-code --'
```

Use it from any repository:

```sh
magi-code-dev
magi-code-dev --print "Summarize this repo."
```

## Configuration

Runtime state lives under `~/.mc` by default. Set `MC_HOME` to isolate runs for tests or separate profiles:

```sh
MC_HOME=.mc-local cargo run --bin magi-code -- --no-session
```

Important paths:

| Path | Purpose |
| --- | --- |
| `~/.mc/settings.json` | Non-secret provider, model, output, context, TUI autocomplete, tool, session-title, custom-provider, disabled-skill, and selected-primary-agent settings. |
| `~/.mc/auth.json` | Provider-keyed credentials. Keep private; CLI writes use owner-only permissions on Unix. |
| `~/.mc/AGENTS.md` | User-level instructions. |
| `~/.mc/prompts/*.md` | Optional user overrides for bundled prompt fragments. |
| `~/.mc/skills/<skill-name>/SKILL.md` | User-level skills. |
| `~/.mc/subagents/<identity-id>.md` | Optional discoverable subagent identity profiles. |
| `~/.mc/primary-agents/<agent-id>.md` | Optional discoverable primary-agent profiles for Mission Control main-assistant selection. |
| `~/.mc/cache` | Local context/cache data, including sanitized model catalogs. |
| `~/.mc/sessions` | JSONL session artifacts. |
| `~/.mc/state` | Runtime state. |

Configuration precedence:

1. CLI flags: `--provider`, `--model`, `--api-key`.
2. Environment variables: `MC_PROVIDER`, `MC_MODEL`, `NO_COLOR`, `MC_API_KEY`.
3. `~/.mc/settings.json` for non-secret settings and provider-keyed `~/.mc/auth.json` for credentials.
4. Runtime defaults: provider `openai-codex`, model `gpt-5.5`, `no_color: false`, and `file_autocomplete_respects_gitignore: true`.

### Example `~/.mc/settings.json`

```json
{
  "provider": "openai-codex",
  "model": "gpt-5.5",
  "thinking_level": "default",
  "no_color": false,
  "file_autocomplete_respects_gitignore": true,
  "session_titles": {
    "enabled": false,
    "provider": "local-provider",
    "model": "small-title-model"
  },
  "context": {
    "enabled": true,
    "max_tokens": 128000,
    "reserve_tokens": 16384,
    "keep_recent_tokens": 20000
  },
  "tools": {
    "read": { "absolute_paths": true },
    "edit": { "absolute_paths": true },
    "write": { "absolute_paths": true },
    "ffgrep": { "absolute_paths": true },
    "bash": { "absolute_paths": true },
    "parallel_subagents": { "absolute_paths": true }
  },
  "hooks": {
    "enabled": false,
    "payload": "redacted",
    "timeout_seconds": 5,
    "stdout_max_bytes": 8192,
    "stderr_max_bytes": 8192,
    "failure_policy": "warn",
    "before_tool": [
      {
        "label": "audit-before",
        "command": "./scripts/magi-hook-before.sh",
        "include_tools": ["bash", "write"]
      }
    ],
    "after_tool": [
      {
        "label": "audit-after",
        "command": "./scripts/magi-hook-after.sh",
        "failure_policy": "ignore"
      }
    ]
  },
  "custom_providers": {
    "local-provider": {
      "label": "Local Provider",
      "base_url": "http://localhost:11434/v1"
    },
    "hosted-provider": {
      "label": "Hosted Provider",
      "base_url": "https://provider.example/v1",
      "api_key_env_var": "HOSTED_PROVIDER_API_KEY"
    }
  },
  "disabled_skills": ["example-skill-name"],
  "selected_primary_agent": "tars"
}
```

Notes:

- `thinking_level` is optional and non-secret. Supported values are `default`, `low`, `medium`, and `high`; `default` sends no explicit provider reasoning-effort parameter. In v1, explicit reasoning effort is sent only for reasoning-capable `openai-codex` models (`gpt-5*` and `o*`). Unsupported models and custom providers safely omit reasoning fields and use provider defaults. This controls effort only; it does not expose chain-of-thought, hidden reasoning, encrypted reasoning, or raw provider payloads.
- `session_titles` is disabled by default. AI-generated friendly titles run only when `enabled: true` and both `provider` and `model` are explicit, non-blank strings; there is no fallback to the active assistant provider/model, CLI flags, or environment defaults. Disabled settings may retain provider/model for later reuse.
- When enabled for a new persisted session, title generation starts best-effort in the background after the first durable user message. Titles are sanitized, capped at 50 characters, stored as append-only session metadata, and do not rename session IDs/files. This may incur separate provider network/cost.
- Mission Control displays a friendly title when present and falls back to the short session ID otherwise.
- `file_autocomplete_respects_gitignore` defaults to `true`. Mission Control `@filename` autocomplete stays cwd-scoped and bounded, includes dotfiles when they are not ignored, and excludes files matched by repository `.gitignore` patterns. Set it to `false` to include gitignored files in autocomplete candidates without changing file-tool permissions or attaching file contents.
- `context.keep_recent_tokens` is legacy compatibility config. Active provider requests replay full structured session history and fail over budget instead of recent-slicing history.
- `tools.<tool>.absolute_paths` defaults to `true` for `read`, `edit`, `write`, `ffgrep`, `bash`, and `parallel_subagents`. Relative paths are resolved from the runtime cwd and cannot escape it; absolute paths may target locations outside cwd. Set an individual tool to `false` to restore cwd-bounded absolute-path behavior for that tool.
- `bash` / `shell` still runs through the host shell with conservative preflight and is not an OS sandbox; `tools.bash.absolute_paths` only controls absolute path tokens, not OS-level isolation.
- `disabled_skills` is normally maintained by `/skills` in Mission Control TUI. It stores skill names only; skill files are not edited or deleted.
- `selected_primary_agent` is optional. Mission Control TUI writes a primary-agent profile id there, or `null` when cycling back to `None`.
- API-key values, OAuth tokens, refresh tokens, account ids, bearer headers, primary-agent prompt bodies, and auth metadata do not belong in `settings.json`.

### Tool-call bash hooks

Hooks are optional local shell commands that run immediately before or after built-in tool calls. Use them for local auditing, policy gates, notifications, or trusted validation that should stay outside provider prompts.

Hook facts:

- Disabled by default. No hook process starts unless `hooks.enabled` is `true` and at least one matching hook is configured.
- Hooks wrap built-in tools only: `read`, `bash`/`shell`, `edit`, `write`, `ffgrep`, `skill`, `parallel_subagents`, `web_search`, and `code_search`.
- Each hook receives one JSON payload on stdin and runs in the agent cwd.
- Hook stdout/stderr is local diagnostic material only. It is not sent to providers and cannot rewrite tool arguments or results.
- Hook execution is separate from the provider-callable `bash` tool, so hooks do not recurse through tool calls.
- Hook diagnostics are recorded as local-only session events. They are excluded from provider replay. A blocked tool result is still returned to the assistant, but with a sanitized message only.
- `parallel_subagents` is wrapped as one top-level tool call. Hooks do not automatically run inside child subagent sessions for each child tool call.

#### Quick start

Add this to `~/.mc/settings.json`:

```json
{
  "hooks": {
    "enabled": true,
    "payload": "redacted",
    "failure_policy": "warn",
    "before_tool": [
      {
        "label": "audit-before",
        "command": "./scripts/magi-hooks/audit-before.sh"
      }
    ],
    "after_tool": [
      {
        "label": "audit-after",
        "command": "./scripts/magi-hooks/audit-after.sh",
        "failure_policy": "ignore"
      }
    ]
  }
}
```

Create scripts in the repository where you launch `magi-code`:

```sh
mkdir -p scripts/magi-hooks
cat > scripts/magi-hooks/audit-before.sh <<'SH'
#!/usr/bin/env bash
set -euo pipefail
mkdir -p .magi-hooks
cat >> .magi-hooks/tool-hooks.jsonl
printf '\n' >> .magi-hooks/tool-hooks.jsonl
SH
chmod +x scripts/magi-hooks/audit-before.sh

cat > scripts/magi-hooks/audit-after.sh <<'SH'
#!/usr/bin/env bash
set -euo pipefail
mkdir -p .magi-hooks
cat >> .magi-hooks/tool-hooks.jsonl
printf '\n' >> .magi-hooks/tool-hooks.jsonl
SH
chmod +x scripts/magi-hooks/audit-after.sh
```

Configured hook command strings must pass magi-code's conservative preflight. Prefer script paths like `./scripts/magi-hooks/audit-before.sh` over inline shell.

#### Configuration schema

Global settings under `hooks`:

| Field | Type | Default | Bounds / values | Meaning |
| --- | --- | --- | --- | --- |
| `enabled` | boolean | `false` | `true` or `false` | Master switch. `false` makes hooks inert. |
| `payload` | string | `"redacted"` | `"redacted"`, `"full"` | Default payload mode for hooks. |
| `timeout_seconds` | integer | `5` | `1` to `60` | Per-hook process timeout. Timeout is hook failure. |
| `stdout_max_bytes` | integer | `8192` | `1` to `65536` | Max captured stdout bytes. Exceeding cap is hook failure; output is suppressed in diagnostics. |
| `stderr_max_bytes` | integer | `8192` | `1` to `65536` | Max captured stderr bytes. Exceeding cap is hook failure; output is suppressed in diagnostics. |
| `failure_policy` | string | `"warn"` | `"ignore"`, `"warn"`, `"block"`, `"fail"` | Default handling for hook failures. `block` is valid only for `before_tool`. |
| `before_tool` | array | `[]` | hook definitions | Hooks run before matching tool dispatch. |
| `after_tool` | array | `[]` | hook definitions | Hooks run after matching tool dispatch. `failure_policy: "block"` is rejected here. |

Hook definition fields inside `before_tool` or `after_tool`:

| Field | Type | Default | Meaning |
| --- | --- | --- | --- |
| `label` | string | `"hook"` | Local diagnostic label. Empty labels become `"hook"`. |
| `command` | string | required | Shell command to run after safety preflight. |
| `payload` | string | global `hooks.payload` | Override payload mode for this hook. |
| `failure_policy` | string | global `hooks.failure_policy` | Override failure policy for this hook. `block` only works in `before_tool`. |
| `timeout_seconds` | integer | global `hooks.timeout_seconds` | Override timeout, `1` to `60`. |
| `stdout_max_bytes` | integer | global `hooks.stdout_max_bytes` | Override stdout cap, `1` to `65536`. |
| `stderr_max_bytes` | integer | global `hooks.stderr_max_bytes` | Override stderr cap, `1` to `65536`. |
| `include_tools` | string array | `[]` | If non-empty, hook runs only for exact tool names listed. Prefer canonical tool names: `read`, `bash`, `edit`, `write`, `ffgrep`, `skill`, `parallel_subagents`, `web_search`, `code_search`. |
| `exclude_tools` | string array | `[]` | Hook does not run for exact tool names listed. Applied after `include_tools`. |

Hard runtime limit: stdin JSON payload is capped at 1 MiB. If serialized hook input exceeds that cap, the hook fails before spawning.

Complete example:

```json
{
  "hooks": {
    "enabled": true,
    "payload": "redacted",
    "timeout_seconds": 5,
    "stdout_max_bytes": 8192,
    "stderr_max_bytes": 8192,
    "failure_policy": "warn",
    "before_tool": [
      {
        "label": "audit-before",
        "command": "./scripts/magi-hooks/audit-jsonl.sh",
        "include_tools": ["bash", "write", "edit"]
      },
      {
        "label": "block-dangerous-bash",
        "command": "./scripts/magi-hooks/block-dangerous-bash.sh",
        "payload": "full",
        "failure_policy": "block",
        "include_tools": ["bash"]
      }
    ],
    "after_tool": [
      {
        "label": "after-log",
        "command": "./scripts/magi-hooks/after-log.sh",
        "failure_policy": "ignore",
        "exclude_tools": ["read", "ffgrep"]
      }
    ]
  }
}
```

#### Lifecycle

For each provider-requested built-in tool call:

1. magi-code records the tool call in the session.
2. Matching `before_tool` hooks run in array order.
3. If all before hooks continue, target tool runs.
4. magi-code records the tool result in the session.
5. Matching `after_tool` hooks run in array order with both request and result payload fields.
6. Hook warnings are displayed locally and recorded as local-only `hook_diagnostic` session events.
7. Provider continuation receives the normal tool result, or a sanitized blocked-tool result if a before hook blocked the tool.

Hook failure categories are `exit`, `timeout`, `runner`, `stdin`, and `output-limit`.

#### Payloads

Every hook receives one JSON object on stdin.

Before payload shape:

```json
{
  "phase": "before_tool",
  "hook": { "label": "audit-before" },
  "tool": { "name": "bash", "call_id": "call_abc123" },
  "cwd": "/Users/example/project",
  "payload_mode": "redacted",
  "request": {
    "command": {
      "redacted": true,
      "kind": "command",
      "bytes": 42
    },
    "timeout": 30
  }
}
```

After payload shape:

```json
{
  "phase": "after_tool",
  "hook": { "label": "after-log" },
  "tool": { "name": "write", "call_id": "call_def456" },
  "cwd": "/Users/example/project",
  "payload_mode": "redacted",
  "request": {
    "path": "notes.txt",
    "content": {
      "redacted": true,
      "kind": "content",
      "bytes": 20
    }
  },
  "result": {
    "tool_name": "write",
    "success": true,
    "content": "<redacted:tool-output>",
    "metadata": {
      "path": "notes.txt"
    }
  }
}
```

`payload: "redacted"` summarizes or removes sensitive material before the hook sees it:

- command bodies: `command`, `cmd`
- file/edit contents: `content`, `oldText`, `old_text`, `newText`, `new_text`
- captured output: `stdout`, `stderr`, `output`
- credential-shaped keys: API keys, tokens, bearer/OAuth values, auth codes, account ids, and similar fields
- credential-shaped substrings inside strings

`payload: "full"` sends original tool request JSON and full tool result JSON to the hook process. Use it only for trusted local scripts because it can expose command bodies, file contents, tool output, and secrets already present in tool inputs/results.

Full before payload example for trusted validation:

```json
{
  "phase": "before_tool",
  "hook": { "label": "trusted-write-validator" },
  "tool": { "name": "write", "call_id": "call_xyz789" },
  "cwd": "/Users/example/project",
  "payload_mode": "full",
  "request": {
    "path": "src/generated.rs",
    "content": "pub fn generated() -> &'static str { \"ok\" }"
  }
}
```

#### Failure policies

| Policy | Before hook failure | After hook failure |
| --- | --- | --- |
| `ignore` | Continue silently. | Continue silently. |
| `warn` | Continue and show sanitized local warning. Default. | Continue and show sanitized local warning. Default. |
| `block` | Prevent target tool. Assistant receives sanitized blocked result. | Not allowed. `after_tool` cannot block because target already ran; config using it is rejected. |
| `fail` | Stop the turn before target tool runs. | Preserve original tool result locally, then fail the turn before provider continuation. |

A hook failure means non-zero exit, timeout, runner/preflight error, stdin write error, or stdout/stderr exceeding configured capture limits.

#### Command safety and cwd

Hook commands run through the platform shell with cwd set to the agent cwd:

- Unix-like hosts: `/bin/bash -lc <command>`
- Windows hosts: PowerShell (`pwsh` or `powershell.exe`) when available

Before spawning, magi-code rejects hook command strings containing shell expansion characters that make cwd-scoping ambiguous:

```text
$  ~  `  {  }
```

It also rejects `cd`, parent-directory path components such as `..`, and absolute paths when `tools.bash.absolute_paths` is `false`. With the default `tools.bash.absolute_paths: true`, absolute hook command paths may pass preflight, but script paths inside the repository are easier to review and move across machines.

Safe command examples:

```text
./scripts/magi-hooks/audit-jsonl.sh
./scripts/magi-hooks/block-dangerous-bash.sh
scripts/magi-hooks/after-log.sh
```

Rejected command examples:

```text
echo "$PWD"
cd scripts && ./hook.sh
../hooks/audit.sh
~/hooks/audit.sh
./scripts/{audit,notify}.sh
```

Put complex logic inside scripts. The script body may use normal shell features; the restriction applies to the configured hook command string.

#### Script examples

Audit every hook payload to local JSONL:

```sh
#!/usr/bin/env bash
set -euo pipefail
mkdir -p .magi-hooks
cat >> .magi-hooks/tool-hooks.jsonl
printf '\n' >> .magi-hooks/tool-hooks.jsonl
```

Before gate for dangerous bash commands. Configure this hook with `payload: "full"`, `failure_policy: "block"`, and `include_tools: ["bash"]`:

```sh
#!/usr/bin/env bash
set -euo pipefail
payload=$(cat)
command=$(printf '%s' "$payload" | jq -r '.request.command // ""')
case "$command" in
  *"git push --force"*|*"rm -rf"*|*"curl "*"| sh"*)
    printf 'blocked dangerous command pattern\n' >&2
    exit 42
    ;;
esac
```

After log or notification. Configure as `after_tool` with `failure_policy: "ignore"` so notification issues never change tool behavior:

```sh
#!/usr/bin/env bash
set -euo pipefail
payload=$(cat)
mkdir -p .magi-hooks
tool=$(printf '%s' "$payload" | jq -r '.tool.name')
success=$(printf '%s' "$payload" | jq -r '.result.success // "n/a"')
printf '%s tool=%s success=%s\n' "$(date -u +%FT%TZ)" "$tool" "$success" >> .magi-hooks/after.log
```

Trusted full-payload write validator. Configure with `payload: "full"`, `failure_policy: "block"`, and `include_tools: ["write"]`:

```sh
#!/usr/bin/env bash
set -euo pipefail
payload=$(cat)
path=$(printf '%s' "$payload" | jq -r '.request.path // ""')
content=$(printf '%s' "$payload" | jq -r '.request.content // ""')
case "$path" in
  *.pem|*.key|.env|*/.env)
    printf 'refusing write to secret-like path\n' >&2
    exit 10
    ;;
esac
if printf '%s' "$content" | grep -Eq 'sk-[A-Za-z0-9_-]{16,}|Authorization: Bearer '; then
  printf 'refusing credential-like content\n' >&2
  exit 11
fi
```

Include/exclude tools example:

```json
{
  "hooks": {
    "enabled": true,
    "before_tool": [
      {
        "label": "mutating-tools-only",
        "command": "./scripts/magi-hooks/mutation-gate.sh",
        "include_tools": ["write", "edit", "bash"]
      }
    ],
    "after_tool": [
      {
        "label": "everything-except-noisy-readers",
        "command": "./scripts/magi-hooks/after-summary.sh",
        "exclude_tools": ["read", "ffgrep"]
      }
    ]
  }
}
```

#### Privacy and sessions

- Redacted mode is default because hook payloads can contain command bodies, file contents, and tool output.
- Full mode is local only, but local scripts can write, print, forward, or leak what they receive. Use full mode only with scripts you control.
- Hook diagnostics are sanitized before terminal display and before session persistence.
- Hook stdout/stderr contents are not shown in diagnostics; failures report status/category with stdout/stderr suppressed.
- Session JSONL may include local-only `hook_diagnostic` events. They are not replayed to providers during session continuation.
- A `before_tool` block creates a provider-visible tool result saying the tool was blocked by local hook policy. Hook label and detailed script output are redacted from that result.

#### Troubleshooting hooks

| Symptom | Likely cause | Fix |
| --- | --- | --- |
| Hook never runs | `hooks.enabled` is `false`, arrays are empty, or filters do not match tool name. | Enable hooks and check exact names in `include_tools` / `exclude_tools`. |
| Settings fail to load with `block` error | `after_tool` hook inherits or sets `failure_policy: "block"`. | Set that after hook to `ignore`, `warn`, or `fail`. |
| Command rejected before spawn | Command string contains `$`, `~`, backticks, `{}`, `cd`, `..`, or disallowed absolute path. | Move logic into a script and configure a simple script path. |
| Hook times out | Script exceeds `timeout_seconds` or waits for interactive input. | Read stdin once, avoid prompts, increase timeout up to `60`. |
| Hook fails with `stdin` | Full payload exceeded 1 MiB or child closed stdin early. | Use redacted mode, narrow `include_tools`, or make script drain stdin. |
| Hook fails with `output-limit` | Script printed more than stdout/stderr caps. | Write large logs to files; keep stdout/stderr short; raise cap up to `65536`. |
| Script cannot find files | Hooks run in agent cwd, not necessarily the magi-code repository. | Use paths relative to the project where you launch `magi-code`, or reviewed absolute paths. |
| Script sees redacted content | Default payload mode is `redacted`. | Use per-hook `payload: "full"` only for trusted validators. |
| Assistant did not see hook warning | Hook diagnostics are local-only. | Inspect terminal/TUI transcript or session JSONL; use block/fail policy when provider-visible behavior must change. |

### Settings, env vars, and auth records

| Environment variable | `settings.json` field | `auth.json` field/source | Classification |
| --- | --- | --- | --- |
| `MC_PROVIDER` | `provider` | None | Non-secret runtime option. |
| `MC_MODEL` | `model` | None | Non-secret runtime option. |
| `NO_COLOR` | `no_color` | None | Non-secret styling option; env presence overrides settings. |
| `MC_HOME` | None | None | Bootstrap path selector for config/state location. |
| `MC_API_KEY` | None | Provider-keyed credential records where applicable. | Secret process credential; never store in settings. Not used for `openai-codex`. |
| Custom provider key env var | `custom_providers.<id>.api_key_env_var` stores the variable name only. | None | Secret value is read only from the named environment variable at runtime. |
| `EXA_API_KEY` | None | None | Secret process credential for `web_search` and `code_search`. Never store in `settings.json`, `auth.json`, sessions, hooks, fixtures, or prompts. |
| Session-title provider/model | `session_titles.provider`, `session_titles.model` | Existing provider-keyed/custom-provider auth only. | Non-secret ids; used only when `session_titles.enabled` is `true`. No fallback to active assistant provider/model. |
| Thinking level selected in settings or Mission Control | `thinking_level` | None | Optional non-secret reasoning-effort label: `default`, `low`, `medium`, or `high`; unsupported providers/models omit provider reasoning fields. |
| Primary-agent profile id selected in Mission Control | `selected_primary_agent` | None | Optional non-secret id only; prompt bodies and credentials are never stored in settings. |

Search tool setup uses environment only:

```sh
EXA_API_KEY=<EXA_API_KEY> magi-code --print "Use web_search for current Rust release notes, cite sources."
```

`EXA_API_KEY` is never a `settings.json` or `auth.json` field. Search tools never reuse `OPENAI_API_KEY`, `MC_API_KEY`, provider OAuth tokens, bearer headers, or custom-provider keys.

For `openai-codex`, durable credentials belong only in provider-keyed OAuth records in `~/.mc/auth.json`, for example:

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

Codex model discovery uses this OAuth auth path. It does not use `--api-key`, `MC_API_KEY`, `OPENAI_API_KEY`, or custom-provider credentials.

## Provider authentication

Never commit real credentials, copied tokens, account ids, terminal auth output, or transcripts containing secrets.

### Custom OpenAI-compatible providers

Use `/login custom-provider` to add a provider. Setup stores only non-secret metadata in `~/.mc/settings.json`: provider id, display label, normalized API-root base URL, and optional API-key environment variable name.

Base URLs must be API roots ending in `/v1`, for example `https://provider.example/v1` or loopback development URLs such as `http://localhost:11434/v1`. Endpoint URLs such as `/responses`, `/models`, `/completions`, and `/chat/completions` are rejected. Non-loopback `http://` URLs are rejected.

Provider ids use lowercase slug syntax such as `local-provider`; `openai-codex` is reserved. You may use a custom provider id such as `openai` if you want to configure OpenAI through the custom-provider workflow. If an API-key env var is configured, only that named variable is read at runtime and it must be non-empty for the provider to be ready.

```sh
# No-auth local provider:
magi-code --provider local-provider --model model-name --print "Reply with only: ok"

# Env-var-backed provider:
export HOSTED_PROVIDER_API_KEY="<CUSTOM_PROVIDER_API_KEY>"
magi-code --provider hosted-provider --model model-name --print "Reply with only: ok"
```

Use `/logout <custom-provider-id>` to remove local custom provider metadata. This does not touch credentials, sessions, unrelated settings, or other providers.

### Codex backend provider: `openai-codex`

`openai-codex` uses the Codex backend responses endpoint at `https://chatgpt.com/backend-api/codex/responses` and requires provider-keyed OAuth credentials plus a ChatGPT account id.

Recommended setup:

```text
/login openai-codex
```

The login flow starts a ChatGPT account browser OAuth flow, displays the authorization URL in the active interface, binds a loopback listener to `127.0.0.1:1455` for the registered redirect URI `http://localhost:1455/auth/callback`, and stores credentials in `~/.mc/auth.json` or `$MC_HOME/auth.json`. Mission Control supports `Ctrl-Y` to copy the URL and `Ctrl-O` to open it in a browser. If loopback callback fails, both classic shell and Mission Control provide a transient manual paste fallback for the final redirect URL or authorization code.

Do not pass Codex OAuth tokens through `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY`. The runtime refuses API-key/runtime-token auth for `openai-codex` to avoid sending the wrong secret to the wrong transport.

Logout is local-only:

```text
/logout openai-codex
```

It removes the local OpenAI Codex OAuth record from `auth.json`; it does not revoke remote provider tokens or sign out browser sessions.

Live smoke after authentication:

```sh
magi-code --provider openai-codex --model gpt-5.5 --print "Reply with only: ok"
```

## Commands and interfaces

Startup flags:

```sh
magi-code                         # start a new interactive session
magi-code --no-session            # interactive shell without session persistence
magi-code --continue              # continue the most recent session, or create one if none exists
magi-code --resume <SESSION_ID>   # resume a specific session
magi-code --provider local-provider # override provider
magi-code --model gpt-5.5         # override model
magi-code --api-key <KEY>         # process-local API-key override; do not use for openai-codex OAuth
magi-code --print "Prompt"        # one-shot prompt with plain streamed output
magi-code "Prompt"                # same one-shot behavior using a trailing prompt
magi-code --update                # update installed Cargo binary from authenticated SSH release source
magi-code --tui                   # opt-in Mission Control TUI; requires TTY stdin/stdout
```

Use `magi-code --print "Prompt"` or `magi-code "Prompt"` for scripts, logs, pipes, or command substitution. Print mode writes plain streamed assistant output and keeps visible tool blocks plain for parsing or archival.

Classic interactive shell output uses terminal styling only when stdout is a TTY. Set `NO_COLOR=1` or `"no_color": true` in `settings.json` to disable color and unicode styling. Non-TTY classic output and `--print` output use plain rendering.

Interactive slash commands:

| Command | Behavior |
| --- | --- |
| `/login` | List login providers in classic shell; open a login provider modal in Mission Control. |
| `/login openai-codex` | Start OpenAI Codex OAuth. |
| `/login custom-provider` | Configure a custom OpenAI-compatible provider. |
| `/logout` | List logout-capable providers in classic shell; open a logout provider modal in Mission Control. |
| `/logout openai-codex` | Remove local OpenAI Codex auth after confirmation/cancel handling. |
| `/logout <custom-provider-id>` | Remove local custom provider metadata from settings after confirmation. |
| `/new` | Create and switch to a new session. |
| `/model <provider>/<model-name>` | Validate against discovered or cached provider catalog, switch active provider/model, and persist settings. |
| `/model` | Print provider-qualified usage in classic shell; open the TUI model picker in Mission Control. |
| `/sessions` | Open a Mission Control session switcher; classic shell reports that it is TUI-only. |
| `/skills` | Open the Mission Control skill enable/disable modal; classic shell reports that it is TUI-only. |
| `/system-prompt` | Open a read-only Mission Control modal showing the computed system prompt. |
| `/quit` | Exit the shell or TUI. |

Unknown slash commands return a clear error and are recorded as diagnostics when a session is active.

## Mission Control TUI

`magi-code --tui` launches the opt-in Mission Control interface. It cannot be combined with `--print` or trailing prompt arguments, and it requires both stdin and stdout to be TTYs. For non-interactive use, pipes, or automation, use `--print`.

Mission Control streams assistant text into a transcript, tracks tool calls in an activity tree, and shows safe summarized context for the selected activity. The prompt border displays the active provider/model and current effective `Thinking` level; the footer omits provider/model/thinking duplication. The header displays the running package version as `MAGI-CODE vX.Y.Z` before the focus indicator. On startup, Mission Control also launches one best-effort unauthenticated public GitHub stable-release check in the background. If a newer immutable release tag exists, it shows a non-modal update notice with this command form:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

The update check is Mission Control-only, ignores prereleases and `main`, does not use provider credentials or API keys, and network/rate-limit/malformed-response failures are non-fatal and may be silent. `magi-code --update` remains a separate explicit user action that runs the authenticated SSH Cargo install path documented above.

`write` and `edit` calls appear in the transcript and activity tree while running, then reconcile to success or failure when the tool completes. Completed successful `edit` activities show a readable applied unified-diff-style preview in the Selected Activity Detail pane only. Typing `/` as the first prompt character opens slash-command suggestions for `/login`, `/logout`, `/model`, `/skills`, `/sessions`, `/system-prompt`, `/new`, and `/quit`. Typing `@` anywhere in the prompt opens fuzzy file-tag suggestions for regular files under the active working directory; accepted suggestions insert slash-normalized relative tags such as `@src/lib.rs`. Typing `$` anywhere in the prompt opens fuzzy skill-tag suggestions for enabled discovered skills; accepted suggestions insert literal tags such as `$rust-dev`. Skill tags are prompt text only: they do not auto-load skills or add provider/session metadata.

Useful controls:

| Control | Behavior |
| --- | --- |
| `Enter` | Submit prompt. |
| `Shift-Enter` | Insert newline. |
| `Ctrl-C` | Clear input, or exit when input is empty. |
| `Ctrl-D` | Exit. |
| `Tab` | Toggle prompt/activity focus. |
| `Shift-Tab` | Cycle primary-agent selection (`None`, then discovered profiles). |
| `Alt-T` | Cycle the active model's thinking level and persist it. Unsupported providers/models show a diagnostic and keep provider defaults. |
| `Ctrl-T` | Focus the activity tree. |
| `Ctrl-Shift-Right` / `Ctrl-Shift-Left` | Switch to activity-focused columns, or restore transcript-focused columns. `Alt-Right` / `Alt-Left` remain secondary aliases where terminals deliver them. |
| `Esc` | Focus prompt, close help/modal, or cancel active modal action. |
| `F1` | Toggle help. |
| `Up` / `Down` | Navigate prompt suggestions, model/session/skill/provider modals, or activity selection depending on focus. Prompt suggestions include slash commands at the first character, `@filename` file tags anywhere in the prompt, and `$skill-name` enabled skill tags anywhere in the prompt. File-tag autocomplete is cwd-scoped, bounded, includes non-ignored dotfiles, and respects `.gitignore` by default; set `"file_autocomplete_respects_gitignore": false` in `settings.json` to include ignored files. Skill-tag autocomplete uses the current enabled-skill set from `/skills` and inserts literal prompt text only. |
| `Alt-E` / `Alt-C` | Expand or collapse all activities. While a prompt is running, `Alt-C` instead requests cancellation of that active prompt and does not submit editor text. |
| `Alt-F` / `Alt-R` | Select the first failed or running activity. |

During a running prompt, the transcript bottom status border shows `(alt-c to cancel)` next to the activity/status label while cancellation is still actionable. Cancellation stops at the next safe runtime boundary; an already-started blocking provider request or tool may finish its current blocking call before Mission Control reports the run as settled and accepts the next prompt.

During OpenAI Codex login, Mission Control shows wrapped OAuth instructions in a modal. `Ctrl-Y` copies the URL, `Ctrl-O` opens it in the OS browser, and pasted fallback input is treated as transient/redacted.

## Sessions, context, and cache

Sessions are JSONL files under `~/.mc/sessions`. They record user prompts, assistant responses, diagnostics, tool calls/results, context/cache events, and subagent summaries where applicable. Slash-command errors are recorded as diagnostics when a session is active.

Default context budget:

| Setting | Default |
| --- | ---: |
| `context.enabled` | `true` |
| `context.max_tokens` | `128000` |
| `context.reserve_tokens` | `16384` |
| `context.keep_recent_tokens` | `20000` (legacy; not used for active provider replay) |

Active session continuity replays full provider-visible JSONL history as ordered structured conversation records before the current user prompt. Prior user turns, assistant text, provider response items, tool calls, and tool results remain distinct; local telemetry such as hook diagnostics, session titles, and context-cache events is excluded.

No session history is silently summarized, recent-sliced, or truncated for provider requests. If full assembled request exceeds `context.max_tokens - context.reserve_tokens` while `context.enabled` is `true`, the run fails locally before provider dispatch with estimated size, threshold, and remediation. Current remediation: start a new session; explicit compaction is future work.

`context.keep_recent_tokens` remains accepted for settings compatibility and bounded non-provider helper reads, but it no longer selects active provider-visible session history.

Reusable context diagnostics may be cached under `~/.mc/cache`. Cache keys are SHA-256 hex digests over provider, model, stable system prompt, ordered structured conversation input, and file fingerprints when present. These are local diagnostics only; provider-side cache hits are opportunistic and not promised.

OpenAI Codex model catalogs are cached under `~/.mc/cache/model-catalog/openai-codex.json`. Catalog cache entries contain sanitized model identifiers and display metadata only, never API keys, OAuth tokens, bearer headers, account ids, or raw provider responses.

## Instructions, prompts, and skills

Instruction files are discovered from:

- `~/.mc/AGENTS.md`
- `AGENTS.md` in the active working directory

Instruction precedence:

```text
product/system defaults < ~/.mc/AGENTS.md < active-working-directory AGENTS.md < current user prompt
```

Runtime prompt templates are assembled from markdown fragments before dynamic `AGENTS.md` content. Bundled defaults live at `prompts/system.md`, `prompts/tools.md`, `prompts/skills.md`, and `prompts/subagents.md`; user overrides live at `~/.mc/prompts/<fragment>.md` or `$MC_HOME/prompts/<fragment>.md`. Supported variables are `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` in `subagents.md`.

Primary-agent profiles live under `~/.mc/primary-agents/*.md` or `$MC_HOME/primary-agents/*.md`. The filename stem is the stable id and must use only ASCII letters, digits, `_`, or `-`. Each UTF-8 Markdown profile uses frontmatter with non-empty `name` and `description`, followed by a non-empty prompt body:

```md
---
name: TARS
description: Deadpan tactical engineering assistant.
---
You are TARS. Prioritize concise execution, risk control, and evidence-backed verification.
```

Mission Control restores a valid `selected_primary_agent` id from `~/.mc/settings.json` after profile discovery; otherwise it starts with `Agent: None` in the prompt border and records a sanitized diagnostic for invalid or unavailable saved ids. `Shift-Tab` cycles through `None` plus valid discovered profiles and persists each change immediately, storing only the selected id or `null` for no selection. The selected body is appended only to the main assistant system prompt. Subagent prompts are not affected by primary-agent selection.

Skills are discovered from these roots:

- `~/.mc/skills/<skill-name>/SKILL.md`
- active-working-directory `.agents/skills/<skill-name>/SKILL.md`
- `~/.agents/skills/<skill-name>/SKILL.md`

Active-working-directory skills override `~/.mc` skills with the same name; `~/.mc` skills override legacy `~/.agents` skills. Mission Control can autocomplete enabled skill names as literal `$skill-name` prompt tags anywhere in the editor; `/skills` changes are reflected in future suggestions. The built-in `skill` tool loads detailed skill content on demand by discovered skill name and optional skill-local reference path.

## Tools and safety model

The model can request these built-in tools:

| Tool | Contract |
| --- | --- |
| `read` | Read a scoped UTF-8 text file up to 1 MiB with optional 1-based line offset and maximum line limit of 2,000. |
| `bash` / `shell` | Run a non-interactive command in the active working directory with conservative cwd preflight, timeout, and bounded captured output. Unix-like hosts use `/bin/bash -lc`; native Windows hosts use PowerShell. |
| `edit` | Apply up to 64 exact unique non-overlapping text replacements to a UTF-8 file up to 1 MiB. |
| `write` | Create/overwrite a file and create parent directories as needed, with content limited to 1 MiB. |
| `ffgrep` | Search with ripgrep when available, otherwise a Rust regex walker. |
| `skill` | Load a discovered skill's full `SKILL.md` or one relative reference file from that skill directory, up to 1 MiB. |
| `parallel_subagents` | Run independent delegated tasks in bounded parallel child sessions, optionally selecting a discovered subagent `identity`. |
| `web_search` | Search current public web information through EXA REST `/search`. Accepts `query` or up to 5 `queries`, `numResults` 1–10 (default 5), `includeContent` (default false), `recencyFilter` `day`/`week`/`month`/`year`, and up to 20 bare-domain include/exclude filters (`-domain.com` excludes). Requires `EXA_API_KEY`. |
| `code_search` | Search programming/API docs, examples, GitHub discussions, and code-oriented sources through EXA REST `/search`. Accepts `query` and `maxTokens` 1,000–10,000 (default 5,000); query is enriched with official documentation/code examples/GitHub terms and output is capped. Requires `EXA_API_KEY`. |

Visible tool-call blocks remain plain in `--print` and trailing-prompt modes. Mutating `write` and `edit` calls appear as soon as they start with `STATUS: running`, safe path/size or edit-count metadata, and then resolve with the final success/failure block. `web_search` and `code_search` calls show query/result/truncation metadata and redact EXA credential-shaped text. `skill` calls that load a reference file show the requested relative reference path in transcript/tool info and Mission Control activity metadata while running and after completion. Pending `write`/`edit` entries do not include file contents or edit replacement payloads. Mission Control activity detail may additionally show successful `edit` changes as display-only diffs; those diffs are not added to provider tool results, JSONL sessions, or classic plain tool blocks.

```text
--- TOOL START: read ---
STATUS: success
PATH: README.md
OUTPUT:
<tool output>
--- TOOL END: read ---
```

Safety boundaries:

- Tool calls and effects are represented in the session transcript.
- Relative paths are resolved from the active working directory and cannot escape it. `read`, `edit`, `write`, `ffgrep`, `bash`, and `parallel_subagents` allow absolute paths by default; each can opt out with `tools.<tool>.absolute_paths: false` to require cwd-bounded absolute-path behavior.
- `read` and `ffgrep` are read-only.
- `edit` and `write` reject final symlink mutation targets and enforce size/count limits.
- Cwd/root checks reduce accidental escapes and common symlink escapes, but they are not a full TOCTOU-safe sandbox against a malicious concurrent local process racing the filesystem.
- `bash` / `shell` runs through the host shell and is not an OS sandbox.
- `skill` resolves names only against the already-discovered skill list; absolute paths, traversal, directories, symlink escapes, non-UTF-8 files, and files over 1 MiB are rejected.
- `web_search` and `code_search` use direct EXA REST only, require `EXA_API_KEY` in the process environment, do not use `MC_API_KEY`/`OPENAI_API_KEY`, do not read EXA keys from settings/auth files, and have no MCP or `fetch_content` fallback.
- Search outputs are bounded: EXA connect timeout 5s, request timeout 20s, web inline content 2,000 chars/source and 8,000 chars/query, code context up to `maxTokens * 4` chars (clamped 4,000–40,000), and provider-visible tool output 48 KiB with explicit `[truncated]` markers.
- Visible tool output mirrors tool result content. Do not ask tools to read or print secrets unless you accept those secrets appearing in terminal output and session artifacts.
- File mutations are coordinated by per-file mutation locks.

## Parallel subagents

`parallel_subagents` delegates independent tasks to child agent sessions.

Limits and behavior:

| Limit | Value |
| --- | ---: |
| Maximum tasks per batch | `10` |
| Default concurrency | `4` |
| Allowed requested concurrency | `1` to `4` |
| Nesting depth limit | `1` |

Each child receives bounded inherited context and explicit task instructions. Children use the same provider, tools, skills, `AGENTS.md` discovery, context/cache behavior, and effective tool settings as the parent unless narrowed by task context.

Discoverable identity profiles live under `~/.mc/subagents/*.md` or `$MC_HOME/subagents/*.md`. The filename stem is the stable identity id and must use only ASCII letters, digits, `_`, or `-`. Each profile is a UTF-8 Markdown file up to 64 KiB with YAML-style frontmatter containing non-empty `name` and `description`, followed by a non-empty prompt body:

```md
---
name: frontend-dev
description: Use for focused browser-facing UI implementation, DOM behavior, and accessibility.
---
You are a frontend development specialist. Prioritize user-visible behavior, accessibility, small components, and browser validation when UI behavior changes.
```

Profiles are prompt-only: they do not alter tools, provider/model, auth, permissions, skills, cwd, concurrency, or nesting limits.

## Troubleshooting

### Build or launch problems

- `cargo: command not found`: install Rust from <https://rustup.rs/> and restart your shell.
- `magi-code: command not found`: run through Cargo, install with `cargo install --path . --locked`, or add `~/.cargo/bin` to `PATH`.
- Alias runs in the wrong project: use `--manifest-path /absolute/path/to/magi-code/Cargo.toml` in the alias and keep the trailing `--` before CLI flags.
- `rg: command not found`: install ripgrep for faster `ffgrep`; fallback search still works without it.
- `magi-code --update` fails with `current version is not stable SemVer`: install or run a stable `vMAJOR.MINOR.PATCH` release before using the stable self-update path.
- `magi-code --update` fails with Cargo/Git/SSH output: confirm `cargo --version`, GitHub SSH key access, and that `ssh -T git@github.com` succeeds for the account with repository access. Provider login does not grant Git install access.
- `magi-code --update` appears to succeed but behavior did not change: verify Cargo's bin directory is earlier on `PATH` than any source-checkout or other installed binary.

### Auth and provider problems

- `missing auth for provider 'openai-codex'`: run `/login openai-codex` or add provider-keyed OAuth credentials under `~/.mc/auth.json`.
- `missing ChatGPT account id`: add `accountId` to the `openai-codex` auth record or use an access token that carries the account id claim.
- `provider 'openai-codex' requires provider-keyed OAuth auth`: do not use `--api-key` or `MC_API_KEY` for Codex OAuth.
- `missing auth for provider 'openai'`: configure `openai` as a custom provider first, or select `openai-codex` after `/login openai-codex`.
- `401`/`403` from Codex backend: token may be expired, scoped incorrectly, or from a mismatched account. Re-run `/login openai-codex`; do not paste tokens into logs.
- Wrong provider selected: check `--provider`, `MC_PROVIDER`, and `~/.mc/settings.json` in precedence order.

### Session, context, and skill problems

- Resume fails: verify the session id exists under `~/.mc/sessions`.
- Broken skills: validate each `SKILL.md` is readable and located under a supported skill root.
- Unexpected instructions: check both `~/.mc/AGENTS.md` and `AGENTS.md` in the directory where you launched `magi-code`.

## Security notes

- Do not commit `~/.mc/auth.json`, access tokens, refresh tokens, API keys, account ids, transcripts containing secrets, or live auth output.
- Use provider-keyed auth records so OpenAI API keys and Codex OAuth tokens cannot be confused.
- Prefer environment variables for short-lived local smoke tests and `~/.mc/auth.json` with restrictive permissions for longer-lived local use.
- On Unix, `auth.json` must be owner-only (`0600` or stricter); CLI writes use `0600`, and symlinked auth files are rejected before parsing.
- Review tool calls and transcript output when working in sensitive repositories.
- Provider credentials are assistant transport credentials only. They are never used for `magi-code --update`, Cargo, Git, or GitHub SSH authentication.
- `magi-code --update` uses the fixed non-secret SSH Git URL `ssh://git@github.com/magimetal/magi-code.git`, captures Cargo/Git output, and redacts credential-shaped diagnostics before displaying failures.
- Set `MC_HOME` to an isolated directory when testing with disposable config/state.
- `bash` / `shell` has guardrails but no OS-level isolation. Use additional sandboxing for hostile repositories or untrusted prompts.

## Repository layout

```text
.
├── README.md                  # User CLI/auth/session/tool contract
├── Cargo.toml                 # Rust 2024 crate; lib `magi_code`, bin `magi-code`
├── Cargo.lock                 # Locked dependency graph
├── config/
│   └── example.settings.json  # Minimal non-secret settings example
├── prompts/                   # Bundled runtime prompt fragments
├── src/
│   ├── bin/magi-code.rs       # Binary entrypoint
│   ├── cli/                   # Flags/env/settings/auth/session routing
│   ├── commands/              # Slash-command registry
│   ├── config/                # Settings/auth path resolution and persistence
│   ├── providers/             # OpenAI/Codex/custom provider transport
│   ├── sessions/              # JSONL sessions
│   ├── skills/                # Skill discovery and filtering
│   ├── subagents/             # Bounded child sessions and identity profiles
│   ├── tools/                 # Built-in tool dispatch and safety checks
│   └── tui/                   # Mission Control ratatui UI
├── tests/                     # Integration regressions
└── docs/                      # Project governance and maintainer documentation
```

## License

This project uses a custom owner-retained recipient-use license. Copyright and ownership remain with the owner, while authorized recipients are allowed broad use, modification, copying, deployment, hosted/SaaS operation for third-party access, and commercial use. Providing copies, redistribution, and sublicensing require express written permission. See [LICENSE](LICENSE).

## Project docs

- [Release checklist and update policy](docs/release.md)
- [Documentation index](docs/)
- [PRDs](docs/prd/)
- [ADRs](docs/adr/)
- [RFCs](docs/rfc/)

---

<p align="center">
  Keep the mission bounded. Keep the credentials redacted. Let the tools do useful work, not magic tricks.
</p>
