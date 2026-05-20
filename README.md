# magi-code

`magi-code` is a local Rust CLI coding-agent MVP. It runs inside a repository, loads user and active-working-directory instructions, calls OpenAI-compatible provider transports, exposes a bounded set of file/shell tools, records JSONL sessions, and can delegate independent work to bounded parallel subagents.

The crate builds one command-line binary: `magi-code`. If you prefer a shorter command, define your own shell alias such as `alias mc='magi-code'`.

## Current status

The MVP implementation is complete per [PRD-0001](docs/prd/0001-magi-code-cli-coding-agent-mvp.md). Supported providers are:

- `openai-codex` — Codex backend responses transport with provider-keyed OAuth/access-token auth.
- `openai` — standard OpenAI Responses API with API-key auth.
- Custom OpenAI-compatible providers configured with a provider id, label, API-root base URL, and API-key environment variable name.

See [Known limitations](#known-limitations) before relying on this in sensitive or automated environments. This CLI is useful, but it is not an OS sandbox. Comforting lie removed.

## Features

- Interactive terminal coding-agent sessions scoped to the current working directory.
- One-shot prompt mode with plain, script-safe streamed assistant output via `--print` or a trailing prompt.
- Opt-in Mission Control TUI for the polished transcript, activity, and tool-context experience.
- Provider/model selection through CLI flags, environment variables, and `~/.mc/settings.json`.
- User and active-working-directory instruction discovery through `AGENTS.md`.
- Skill discovery from supported skill roots for prompt context assembly.
- Slash commands in both classic shell and Mission Control TUI for `/login`, `/logout`, `/new`, `/model`, and `/quit`, plus TUI-only `/system-prompt` prompt inspection, `/skills` skill availability management, and `/sessions` session switching.
- Built-in tools: `read`, `bash`/`shell`, `edit`, `write`, `ffgrep`, `skill`, and `parallel_subagents`; shell execution is platform-aware (`bash` on Unix-like hosts, PowerShell on native Windows).
- JSONL session persistence under `~/.mc/sessions`.
- Token-aware context assembly and local context cache.
- Parallel subagents with bounded task count, concurrency, and nesting.

## Prerequisites

Install these before building from a fresh clone:

- Rust toolchain with Cargo: <https://rustup.rs/>
- Optional but recommended: `rg`/ripgrep on `PATH` for fastest `ffgrep` searches. If `rg` is unavailable, the runtime falls back to a Rust regex walker.

For live provider calls after the CLI is built or launched, also prepare:

- Network access.
- Provider credentials for `openai`, `openai-codex`, or a configured custom OpenAI-compatible provider.

Check your local toolchain:

```sh
rustc --version
cargo --version
rg --version   # optional
```

## Clone and build

```sh
git clone <REPO_URL> magi-code
cd magi-code
cargo build
```

Run local verification checks when changing the project:

```sh
cargo fmt --check
cargo check
cargo test
cargo clippy -- -D warnings
cargo audit # if installed; CI runs a RustSec audit
```

Show CLI help:

```sh
cargo run --bin magi-code -- --help
```

## Install or run locally

### Run through Cargo

Interactive shell:

```sh
cargo run --bin magi-code
```

One-shot prompt with plain output for scripts and pipes:

```sh
cargo run --bin magi-code -- --print "Summarize this repository."
```

A trailing prompt without `--print` also runs the same one-shot print mode:

```sh
cargo run --bin magi-code -- "Find the main entrypoints."
```

Mission Control TUI:

```sh
cargo run --bin magi-code -- --tui
```

### Run the built binary directly

After `cargo build`:

```sh
./target/debug/magi-code
```

For an optimized local binary:

```sh
cargo build --release
./target/release/magi-code
```

### Install the latest release from GitHub

After the first public release is tagged, the default user install path is the latest immutable release tag from GitHub. Replace `vX.Y.Z` with an existing release tag:

```sh
cargo install --git https://github.com/magimetal/magi-code.git --tag vX.Y.Z --locked
```

To update frequently, replace `vX.Y.Z` with the latest release tag and force Cargo to replace the installed binary:

```sh
cargo install --git https://github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

`--locked` uses the repository lockfile for reproducible dependency resolution. `main` is a moving development target, not the normal user install target. If you explicitly want a development snapshot:

```sh
cargo install --git https://github.com/magimetal/magi-code.git --branch main --locked --force
```

See [docs/release.md](docs/release.md) for the maintainer release checklist, update policy, and the intended update-check behavior.

Then run:

```sh
magi-code
```

Make sure Cargo's bin directory is on `PATH`:

```sh
export PATH="$HOME/.cargo/bin:$PATH"
```

Add that line to your shell profile if needed.

### Install from the clone

For local development, install from a checked-out clone:

```sh
cargo install --path .
```

## Recommended aliases

The project only builds and installs `magi-code`. If you want a short `mc` command, define it yourself after installing or building the binary.

For `zsh` (`~/.zshrc`) or `bash` (`~/.bashrc`):

```sh
alias mc='magi-code'
alias mcp='magi-code --print'
alias mco='magi-code --provider openai'
alias mcc='magi-code --continue'
```

If you do not want to install the binary, add an alias that launches the checked-out project through Cargo:

```sh
alias magi-code-dev='cargo run --manifest-path /absolute/path/to/magi-code/Cargo.toml --bin magi-code --'
```

Use it from any repository:

```sh
magi-code-dev
magi-code-dev --print "Summarize this repo."
magi-code-dev --provider openai --model gpt-5.5
```

Reload your shell after editing the profile:

```sh
source ~/.zshrc   # or: source ~/.bashrc
```

## Runtime files and configuration

Runtime state lives under `~/.mc` by default. Set `MC_HOME` to isolate runs for testing or separate profiles:

```sh
MC_HOME=.mc-local cargo run --bin magi-code -- --no-session
```

Important paths:

- `~/.mc/settings.json` — non-secret provider, model, output styling, and context budget settings.
- `~/.mc/auth.json` — provider-keyed credentials. Keep this private; Unix writes use mode `0600` when written by the CLI.
- `~/.mc/AGENTS.md` — user-level instructions.
- `~/.mc/prompts/*.md` — optional user overrides for runtime prompt fragments (`$MC_HOME/prompts/*.md` when `MC_HOME` is set).
- `~/.mc/skills/<skill-name>/SKILL.md` — user-level skills.
- `~/.mc/subagents/<identity-id>.md` — optional discoverable subagent identity profiles (`$MC_HOME/subagents/*.md` when `MC_HOME` is set).
- `~/.mc/cache` — local context/cache data, including sanitized model catalogs under `~/.mc/cache/model-catalog/`.
- `~/.mc/sessions` — JSONL session artifacts.
- `~/.mc/state` — runtime state.

Configuration precedence:

1. CLI flags: `--provider`, `--model`, `--api-key`.
2. Environment variables: `MC_PROVIDER`, `MC_MODEL`, `NO_COLOR`, `MC_API_KEY`; `OPENAI_API_KEY` only applies when provider is `openai`.
3. `~/.mc/settings.json` for non-secret settings, and provider-keyed `~/.mc/auth.json` for credentials.
4. Runtime defaults: provider `openai-codex`, model `gpt-5.5`, `no_color: false`, and reasoning effort `medium` for reasoning-capable OpenAI requests.

Settings parity and exclusions:

| Environment variable | `settings.json` field | `auth.json` field/source | Precedence and classification |
| --- | --- | --- | --- |
| `MC_PROVIDER` | `provider` | None | Non-secret runtime option. CLI `--provider` overrides env; env overrides settings. |
| `MC_MODEL` | `model` | None | Non-secret runtime option. CLI `--model` overrides env; env overrides settings. |
| `NO_COLOR` | `no_color` | None | Non-secret classic interactive styling option. Env presence overrides settings. |
| `MC_HOME` | None | None | Bootstrap path selector; it locates `settings.json` and `auth.json`, so it remains env-only. |
| `MC_API_KEY` | None | Provider-keyed credential records in `~/.mc/auth.json`; for `openai`, use `{ "openai": { "type": "api_key", "key": "<OPENAI_API_KEY>" } }`. | Secret process credential. CLI `--api-key` overrides env; env overrides `auth.json`. Never store in settings. Not supported for `openai-codex` OAuth. |
| `OPENAI_API_KEY` | None | `{ "openai": { "type": "api_key", "key": "<OPENAI_API_KEY>" } }` in `~/.mc/auth.json`. | Secret credential for provider `openai`. CLI `--api-key` and `MC_API_KEY` override it; env overrides `auth.json`. Never store in settings. |
| Custom provider key env var | Optional `custom_providers.<id>.api_key_env_var` stores the variable name only. Omitted means no-auth. | None. | Secret value is read only from the named environment variable at runtime. Blank/omitted means no Authorization header. Magi-code stores the env var name, never the API-key value. |

For `openai-codex`, durable credentials belong only in provider-keyed OAuth records in `~/.mc/auth.json`, for example `{ "openai-codex": { "type": "oauth", "access": "<CODEX_ACCESS_TOKEN>", "accountId": "<CHATGPT_ACCOUNT_ID>" } }`. OAuth tokens and account ids are excluded from `settings.json` and model-catalog caches. Codex model discovery uses this OAuth auth path; it does not use `--api-key`, `MC_API_KEY`, `OPENAI_API_KEY`, or the standard OpenAI `/v1/models` API.

Example `~/.mc/settings.json`:

```json
{
  "provider": "openai-codex",
  "model": "gpt-5.5",
  "no_color": false,
  "context": {
    "enabled": true,
    "max_tokens": 128000,
    "reserve_tokens": 16384,
    "keep_recent_tokens": 20000
  },
  "tools": {
    "read": {
      "absolute_paths": true
    }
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
  }
}
```

Tool-specific settings live under the optional `tools` section. `tools.read.absolute_paths` defaults to `true`: relative `read` paths are still resolved from the runtime cwd and cannot escape it, while absolute `read` paths may target files outside cwd. Set it to `false` to restore cwd-bounded absolute-path behavior for `read`. Mutation tools (`write`, `edit`) and `ffgrep` remain cwd-scoped.

## Provider authentication

Never commit real credentials, copied tokens, account ids, terminal auth output, or transcripts containing secrets.

### OpenAI API-key provider: `openai`

`openai` uses the standard OpenAI Responses API at `https://api.openai.com/v1/responses`.

Option A: use an environment variable for a short-lived run:

```sh
OPENAI_API_KEY="<OPENAI_API_KEY>" cargo run --bin magi-code -- --provider openai --print "Reply with only: ok"
```

Option B: use provider-keyed `~/.mc/auth.json`:

```json
{
  "openai": {
    "type": "api_key",
    "key": "<OPENAI_API_KEY>"
  }
}
```

Option C: pass an API key as a process-local runtime override:

```sh
magi-code --provider openai --api-key <OPENAI_API_KEY>
```

Provider selection follows the normal CLI/env/settings precedence. For persistent credentials, use provider-keyed `~/.mc/auth.json`.

### Custom OpenAI-compatible providers

Use `/login custom-provider` to add a custom provider. In Mission Control TUI this opens a readable three-step modal: provider label, base URL, then optional API-key environment variable name. The provider id is derived from the label, so `Local Provider` becomes `local-provider`. In the classic shell, setup uses prompts and still stores only non-secret metadata in `~/.mc/settings.json`: provider id, display label, normalized API-root base URL, and an optional API-key environment variable name. It never prompts for or stores an API-key value.

Base URLs must be API roots ending in `/v1`, for example `https://provider.example/v1` or loopback development URLs such as `http://localhost:11434/v1`. Trailing slashes are trimmed. Endpoint URLs such as `/responses`, `/models`, and `/chat/completions` are rejected; Magi-code derives `{base}/responses` for execution and `{base}/models` for discovery. Non-loopback `http://` URLs are rejected.

Provider ids use lowercase slug syntax such as `local-provider`; `openai` and `openai-codex` are reserved. API-key environment variable names must look like variable names, for example `HOSTED_PROVIDER_API_KEY`, not pasted secrets. Leave the API-key env var blank when the provider does not require auth; Magi-code then sends no `Authorization` header and does not fall back to `OPENAI_API_KEY`, `MC_API_KEY`, or `--api-key`. If an env var is configured, only that named variable is read at runtime and it must be non-empty for the provider to be ready.

After setup, select models with provider-qualified ids:

```sh
# No-auth local provider:
magi-code --provider local-provider --model model-name --print "Reply with only: ok"

# Env-var-backed provider:
export HOSTED_PROVIDER_API_KEY="<CUSTOM_PROVIDER_API_KEY>"
magi-code --provider hosted-provider --model model-name --print "Reply with only: ok"
```

Use `/logout <custom-provider-id>` to remove local custom provider metadata. This does not touch `auth.json`, sessions, unrelated settings, or other providers.

### Codex backend provider: `openai-codex`

`openai-codex` uses the Codex backend responses endpoint at `https://chatgpt.com/backend-api/codex/responses`.

It requires provider-keyed OAuth credentials and a ChatGPT account id either in `accountId` or derivable from the access token. The recommended setup is `/login openai-codex` from the classic shell or `/login` in Mission Control TUI. The command starts a ChatGPT account browser OAuth flow, displays the browser authorization URL in the active interface (shell output or a wrapping TUI modal), uses the registered redirect URI `http://localhost:1455/auth/callback` while binding the local listener to loopback `127.0.0.1:1455`, stores the resulting provider-keyed OAuth record in `~/.mc/auth.json` (or `$MC_HOME/auth.json`), and uses owner-only permissions on Unix. In Mission Control, press `Ctrl-Y` in the active login modal to copy the URL via the terminal clipboard protocol, or `Ctrl-O` to ask the OS to open it in a browser. If the browser callback cannot reach the terminal, both classic shell and Mission Control provide a transient manual paste fallback for the final redirect URL or authorization code; fallback input is not added to shell history, is cleared after submit/cancel, and is not recorded in sessions.

Example stored `~/.mc/auth.json` shape with redacted values:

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

Do not pass Codex OAuth tokens through `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY`. The runtime refuses API-key/runtime-token auth for `openai-codex` to avoid sending the wrong secret to the wrong transport. Expired or nearly expired Codex access tokens are refreshed before provider requests and model discovery when a refresh token is available; refresh failures surface an actionable `/login openai-codex` diagnostic instead of silently using stale access tokens. If the provider omits a replacement refresh token during refresh, Magi-code preserves the prior refresh token in `auth.json`.

Use `/logout` to list logout-capable providers and `/logout openai-codex` to remove only the local OpenAI Codex OAuth record from `~/.mc/auth.json` or `$MC_HOME/auth.json`. Logout is local-only: it does not revoke remote provider tokens or sign out browser sessions, and it does not remove settings, sessions, transcripts, model caches, standard `openai` API-key auth, or unrelated provider records. Classic shell logout asks for explicit confirmation: `yes`/`y` deletes; `no`/`n`, empty input, malformed input, EOF, and interrupted input preserve credentials. In Mission Control TUI, `/logout` opens a provider modal; select with `Enter` or cancel with `Esc`. Logout status and errors avoid credential material.

Live smoke after `/login openai-codex` succeeds or `~/.mc/auth.json` contains real Codex credentials:

```sh
cargo run --bin magi-code -- --provider openai-codex --model gpt-5.5 --print "Reply with only: ok"
```

## Common commands

Startup flags:

```sh
magi-code                         # start a new interactive session
magi-code --no-session            # interactive shell without session persistence
magi-code --continue              # continue the most recent session, or create one if none exists
magi-code --resume <SESSION_ID>   # resume a specific session
magi-code --provider openai       # override provider
magi-code --model gpt-5.5         # override model
magi-code --api-key <KEY>         # process-local API-key override; do not use for openai-codex OAuth
magi-code --print "Prompt"        # one-shot prompt with plain, script-safe streamed output
magi-code "Prompt"                # same one-shot behavior using a trailing prompt
magi-code --tui                   # opt-in Mission Control TUI; requires TTY stdin/stdout
```

## Choosing an interface

Use `magi-code --tui` when you want the best human transcript and tool-activity experience. Mission Control is the rich visual interface: assistant text streams into a transcript, tool calls are tracked in the activity tree, and selected activity details show safe summarized context.

Use `magi-code --print "Prompt"` or `magi-code "Prompt"` when you need simple terminal output for scripts, logs, pipes, or command substitution. Print mode writes plain streamed assistant output and preserves the classic plain tool blocks for visible tool results.

Classic interactive shell output uses terminal styling only when stdout is a TTY; set `NO_COLOR=1` or `"no_color": true` in `~/.mc/settings.json` to disable color and unicode styling. `NO_COLOR` presence overrides the settings value. Non-TTY classic output and `--print` output use plain rendering.

Interactive slash commands include a parity set shared by the classic shell and Mission Control TUI:

- `/login` — list login providers in the classic shell; in Mission Control TUI, open a login provider modal.
- `/login openai-codex` — start OpenAI Codex ChatGPT account OAuth in the classic shell. It displays a browser URL, waits for the local callback, and also accepts a one-time sensitive manual paste of the final redirect URL or authorization code when loopback is unavailable. Manual fallback input is not added to shell history. Tokens, auth codes, account ids, and bearer headers are not printed or recorded in sessions.
- `/login custom-provider` — in Mission Control TUI, collect label → base URL → optional API-key environment variable in a multi-step modal and derive the provider id from the label; in the classic shell, prompt for provider metadata. Blank env var means no-auth. Stores metadata only; never stores key values.
- `/logout` — list logout-capable providers in the classic shell; in Mission Control TUI, open a logout provider modal.
- `/logout openai-codex` — remove local OpenAI Codex auth from `~/.mc/auth.json` or `$MC_HOME/auth.json` after confirmation/cancel handling; this does not revoke remote provider sessions or remove unrelated auth/settings/sessions/caches.
- `/logout <custom-provider-id>` — remove local custom provider metadata from settings after confirmation.
- `/new` — create and switch to a new session.
- `/model <provider>/<model-name>` — validate the model against the discovered or cached provider catalog, switch active provider/model, and persist `settings.provider` plus `settings.model` while preserving unrelated settings.
- `/model` — in the classic shell, print provider-qualified usage; in Mission Control TUI, open a keyboard model picker aggregated across configured providers where discovery/cache is available.
- `/quit` — exit the shell or TUI.
- `/sessions` — in Mission Control TUI, open a modal listing saved sessions most-recent-first; in the classic shell, reports that it is TUI-only.

Mission Control TUI also supports `/system-prompt`, which opens a read-only modal showing the current fully computed system prompt for the active runtime context. It does not edit, reload, save, export, or mutate prompt templates, provider state, auth, sessions, or model selection.

Mission Control TUI also supports `/skills`, which opens a modal listing discovered assistant skills. Skills start enabled by default. Use `Up`/`Down` to move, `Enter` to enable/disable the selected skill, and `Esc` to close. Disabled skill names are saved as `disabled_skills` in the config directory `settings.json`; skill files are not edited or deleted. Disabled skills are omitted from assistant-visible skill prompt context, the built-in `skill` tool, and subagent inherited skill availability. In the classic shell, `/skills` reports that it is only available in Mission Control TUI.

`/model` uses provider-qualified ids and isolates provider catalog failures: one provider's auth/network failure does not block entries from another configured provider. If live discovery fails but a usable provider-scoped cache exists, selection can use stale cached entries with a diagnostic. Model caches contain sanitized model metadata only, never API keys, OAuth tokens, bearer headers, or account ids.

Unknown slash commands return a clear error and are recorded as diagnostics when a session is active.

## Mission Control TUI

`magi-code --tui` launches the opt-in Mission Control interface from [PRD-0005](docs/prd/0005-live-tui-streaming-assistant-tool-events.md) and the display-event architecture accepted in [ADR-0007](docs/adr/0007-opt-in-ratatui-mission-control-tui.md). It cannot be combined with `--print` or trailing prompt arguments, and it requires both stdin and stdout to be TTYs. For non-interactive use, pipes, or automation, use `--print` instead.

Mission Control is the recommended interface for human transcript review and live tool/activity context. Assistant text streams into the transcript as provider deltas arrive. Tool calls appear in the activity tree when they start, transition to success/failure when they finish, and expose safe metadata plus a bounded, sanitized final output preview in the selected activity details pane.

Prompt controls: type normally, `Enter` submits, `Shift-Enter` inserts a newline, arrow keys move the prompt cursor, `Alt-Up`/`Alt-Down` scroll a long prompt, `Ctrl-C` clears input or exits when empty, and `Ctrl-D` exits. Typing `/` as the first prompt character shows slash-command suggestions for `/login`, `/logout`, `/model`, `/skills`, `/sessions`, `/system-prompt`, `/new`, and `/quit`; leading whitespace hides suggestions. While suggestions are visible, `Up`/`Down` navigate, `Tab` accepts the selected suggestion, and `Esc` dismisses it. `/new` starts a fresh session and clears transcript/activity/detail/help scroll UI. `/sessions` opens a session switcher modal ordered by most recent use; use `Up`/`Down` or mouse wheel to move, `Enter` to switch the active session for subsequent prompts, and `Esc` to cancel. Switching resets the visible display and hydrates the selected session's saved transcript and activity history. `/model` opens a modal in the TUI when no model argument is supplied; use `Up`/`Down` to move, `Enter` to select, and `Esc` to cancel. `/skills` opens the skill enable/disable modal; use `Up`/`Down` to move, `Enter` to toggle, and `Esc` to close. `/system-prompt` opens a read-only modal with the current fully computed system prompt; use `Up`/`Down`, `PageUp`/`PageDown`, `Home`, and `End` to scroll, and `Esc` or `q` to close. `/login` opens a provider modal; select OpenAI Codex or Custom Provider with `Enter` or cancel with `Esc`. Custom Provider opens a three-step setup modal; `Enter` advances/saves, blank API-key env var means no-auth, and `Esc` cancels without writing settings. `/logout` opens a local-auth removal modal; select OpenAI Codex or a custom provider with `Enter` or cancel with `Esc`. During OpenAI Codex login the TUI shows wrapped OAuth URL/instructions in a modal, `Ctrl-Y` copies the URL, `Ctrl-O` opens it in the OS browser, typed/pasted text is treated as transient redacted manual fallback input, and `Esc` cancels the worker without writing credentials. `/quit` exits when submitted from the prompt.

Activity controls: `Ctrl-T` focuses the activity tree, `Esc` focuses the prompt, `Tab`/`Shift-Tab` toggles focus, `Up`/`Down` or `Alt-K`/`Alt-J` move selection, `Left`/`Right` or `Alt-H`/`Alt-L` collapse/expand, `Alt-E` expands all, `Alt-C` collapses all, `Alt-F` selects the first failed activity, and `Alt-R` selects the first running activity. `F1` toggles help. `PageUp`/`PageDown` and `Alt-Up`/`Alt-Down` scroll the selected activity detail pane when activity focus is active. Mouse wheel scrolling follows the hovered transcript, activity tree, detail, prompt, or help pane.

v1 bash/shell behavior is running status plus final preview only: stdout/stderr are not streamed live while the process is running. Classic shell, `--print`, trailing prompt mode, provider payloads, and JSONL sessions keep their existing behavior.

## Sessions, context, and cache

Sessions are JSONL files under `~/.mc/sessions`. They record user prompts, assistant responses, diagnostics, tool calls/results, context/cache events, and subagent summaries where applicable. Slash-command errors are recorded as diagnostics when a session is active.

The context manager assembles the system prompt, current user prompt, discovered `AGENTS.md` files, tool-result continuation data, and recent session context within a token budget.

Default context budget:

- `max_tokens`: `128000`
- `reserve_tokens`: `16384`
- `keep_recent_tokens`: `20000`

If assembled context exceeds budget, the request fails with an actionable diagnostic rather than silently truncating or reducing context.

Reusable context segments may be cached under `~/.mc/cache`. Cache keys are SHA-256 hex digests that include provider, model, system prompt, and assembled message context; cache entries invalidate when keyed inputs change.

OpenAI Codex model catalogs are cached separately under `~/.mc/cache/model-catalog/openai-codex.json`. Catalog cache entries contain only sanitized model identifiers and display metadata; they must not contain OAuth access tokens, refresh tokens, API keys, account IDs, authorization headers, or raw provider responses.

## Instructions and skills

Instruction files are discovered from:

- `~/.mc/AGENTS.md`
- `AGENTS.md` in the active working directory

Instruction precedence:

```text
product/system defaults < ~/.mc/AGENTS.md < active-working-directory AGENTS.md < current user prompt
```

Missing `AGENTS.md` files are not fatal.

Runtime prompt templates are assembled from markdown fragments before dynamic `AGENTS.md` content. Bundled defaults live at `prompts/system.md`, `prompts/tools.md`, `prompts/skills.md`, and `prompts/subagents.md`; user overrides live at `~/.mc/prompts/<fragment>.md` or `$MC_HOME/prompts/<fragment>.md` when `MC_HOME` is set. Each fragment falls back independently, so overriding only `system.md` still uses bundled defaults for the other fragments. The base system prompt order is rendered `system.md`, rendered `tools.md`, rendered `skills.md`, then dynamically discovered `AGENTS.md` instructions. When discoverable subagent profiles or diagnostics exist, rendered `subagents.md` is appended to the parent system prompt. Supported variables are `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` in `subagents.md`; unknown or malformed variables fail prompt construction with an actionable error. Prompt templates are sent to providers and included in prompt/cache context, so do not put secrets in them.

Skills are discovered from these roots:

- `~/.mc/skills/<skill-name>/SKILL.md`
- active-working-directory `.agents/skills/<skill-name>/SKILL.md`
- `~/.agents/skills/<skill-name>/SKILL.md`

Active-working-directory skills override `~/.mc` skills with the same name; `~/.mc` skills override legacy `~/.agents` skills.

The built-in `skill` tool loads detailed skill content on demand. Parameters are `name` (required, exactly one discovered skill name) and `reference` (optional, a relative file path under that selected skill directory):

```json
{ "name": "docs-product-requirement-document" }
```

```json
{ "name": "docs-product-requirement-document", "reference": "references/prd-template.md" }
```

Without `reference`, the tool returns the exact UTF-8 contents of the selected `SKILL.md`, including frontmatter. With `reference`, it returns the exact UTF-8 contents of that skill-local file. Skill precedence stays unchanged: the selected skill is the same active-working-directory/`~/.mc`/legacy entry shown in the prompt. The tool does not rediscover skills and unknown names do not fall back to filesystem paths.

Malformed or unreadable skill files are reported or skipped without crashing startup.

## Tools and safety model

The model can request these built-in tools:

- `read` — read a scoped UTF-8 text file up to 1 MiB with optional 1-based line offset and a maximum line limit of 2,000.
- `bash` / `shell` — run a non-interactive command in the active working directory with conservative cwd preflight, timeout, and bounded captured output (stdout 64 KiB, stderr 16 KiB). Unix-like hosts execute through `/bin/bash -lc`; native Windows hosts execute through PowerShell (`pwsh` when available, otherwise `powershell.exe`) with `-NoProfile -NonInteractive -Command`. It is not an OS sandbox.
- `edit` — apply up to 64 exact unique non-overlapping text replacements to a UTF-8 file up to 1 MiB; each replacement side is limited to 256 KiB and final content to 1 MiB.
- `write` — create/overwrite a file and create parent directories as needed, with content limited to 1 MiB.
- `ffgrep` — search with ripgrep when available, otherwise a Rust regex walker.
- `skill` — load a discovered skill's full `SKILL.md` or one relative reference file from the selected skill directory, up to 1 MiB.
- `parallel_subagents` — run independent delegated tasks in bounded parallel child sessions, optionally selecting a discovered subagent `identity`.

Visible tool-call blocks remain plain in `--print` and trailing-prompt modes so existing scripts can parse or archive them safely:

```text
--- TOOL START: read ---
STATUS: success
PATH: README.md
OUTPUT:
<tool output>
--- TOOL END: read ---
```

Safety notes:

- Tool calls and effects are represented in the session transcript.
- `read` and `ffgrep` are read-only.
- `edit` and `write` reject paths outside the active working directory, reject final symlink mutation targets, and enforce the size/count limits above.
- Cwd/root checks reduce accidental escapes and common symlink escapes, but they are not a full TOCTOU-safe sandbox against a malicious concurrent local process racing the filesystem.
- `bash` / `shell` runs in the active working directory using the host shell (`bash` on Unix-like hosts, PowerShell on native Windows) and uses conservative preflight checks for obvious escape attempts. It is not an OS sandbox; no OS-level isolation is provided. Use command syntax appropriate for the host OS.
- `skill` resolves `name` only against the already-discovered skill list. Reference paths are relative to the selected skill directory; absolute paths, traversal/`..`, root or Windows prefix components, directories, missing files, symlinks/symlink escapes, non-regular files, non-UTF-8 files, and files over 1 MiB are rejected. Default `SKILL.md` loads use the same selected-directory boundary and pre-read byte limit.
- Visible tool output mirrors tool result content. Do not ask tools to read or print secrets unless you accept those secrets appearing in terminal output and session artifacts.
- File mutations are coordinated by per-file mutation locks.

## Parallel subagents

`parallel_subagents` delegates independent tasks to child agent sessions.

Behavior and limits:

- Maximum tasks per batch: 10.
- Default concurrency: 4.
- Requested concurrency must be between 1 and 4; omitted concurrency defaults to 4 and effective workers are capped by task count.
- Nesting depth limit: 1; subagents cannot recursively launch more subagents.
- Each child receives bounded inherited context and explicit task instructions.
- Each task may include optional `identity`, selecting a discovered profile by filename stem id such as `frontend-dev`; the existing `agent` field remains only a label/persona hint.
- If `identity` is omitted, the child keeps generic subagent behavior and receives no profile prompt.
- Children use the same provider, tools, skills, `AGENTS.md` discovery, context/cache behavior, and cwd safety rules as the parent unless narrowed by task context.
- Profiles are prompt-only: they do not alter tools, provider/model, auth, permissions, skills, cwd, concurrency, or nesting limits.
- Results include status, selected identity, output/error, session id/path, and changed-file summaries. Changed-file summaries include successful child `write`/`edit` tool paths only; shell-side mutations are not inferred.

Discoverable identity profiles live under `~/.mc/subagents/*.md` (or `$MC_HOME/subagents/*.md`). The filename stem is the stable identity id and must use only ASCII letters, digits, `_`, or `-`; path-like ids and dots are rejected. Each profile is a UTF-8 Markdown file up to 64 KiB with YAML-style frontmatter containing non-empty `name` and `description`, followed by a non-empty prompt body:

```md
---
name: frontend-dev
description: Use for focused browser-facing UI implementation, DOM behavior, and accessibility.
---
You are a frontend development specialist. Prioritize user-visible behavior, accessibility, small components, and browser validation when UI behavior changes.
```

The parent assistant can see only identity ids, descriptions, and sanitized diagnostics rendered through the `prompts/subagents.md` template's `{{LIST_SUBAGENTS}}` placeholder; profile `name` frontmatter remains required for format compatibility but is normalized to the filename-stem identity id for storage and display. Profile prompt bodies are appended only to selected child subagent system prompts. Unknown, malformed, empty-body, invalid-id, unreadable, or oversized profiles produce clear diagnostics and are not silently treated as generic subagents.

## Troubleshooting

### Build or launch problems

- `cargo: command not found`: install Rust from <https://rustup.rs/> and restart your shell.
- `magi-code: command not found`: run through Cargo, install with `cargo install --path .`, or add `~/.cargo/bin` to `PATH`. If you want `mc`, define a shell alias such as `alias mc='magi-code'`.
- Alias runs in the wrong project: use `--manifest-path /absolute/path/to/magi-code/Cargo.toml` in the alias and keep the trailing `--` before CLI flags.
- `rg: command not found`: install ripgrep for faster `ffgrep`; the fallback search still works without it.

### Auth and provider problems

- `missing auth for provider 'openai-codex'`: run `/login openai-codex` or add provider-keyed OAuth credentials under `~/.mc/auth.json`.
- `missing ChatGPT account id`: add `accountId` to the `openai-codex` auth record or use an access token that carries the account id claim.
- `provider 'openai-codex' requires provider-keyed OAuth auth`: do not use `--api-key` or `MC_API_KEY` for Codex OAuth.
- `provider 'openai' requires an API key`: use `OPENAI_API_KEY`, `MC_API_KEY`, `--api-key`, or provider-keyed `openai` auth.
- `401`/`403` from Codex backend: token may be expired, scoped incorrectly, or from a mismatched account. Re-run `/login openai-codex`; do not paste tokens into logs.
- Wrong provider selected: check `--provider`, `MC_PROVIDER`, and `~/.mc/settings.json` in precedence order.

### Session, context, and skill problems

- Resume fails: verify the session id exists under `~/.mc/sessions`.
- Broken skills: validate each `SKILL.md` is readable and located under a supported skill root.
- Unexpected instructions: check both `~/.mc/AGENTS.md` and `AGENTS.md` in the directory where you launched `magi-code`.

## Known limitations

- OpenAI Codex OAuth is implemented for local loopback callback plus transient manual pasted redirect/code fallback in both classic shell and Mission Control; live OAuth smoke remains opt-in because it needs browser, network, and user credentials.
- No Codex WebSocket transport; Codex calls use the Codex backend responses endpoint.
- Providers are limited to `openai-codex` and `openai`.
- No extension/package/plugin marketplace or runtime plugin system.
- `bash` / `shell` is guarded by conservative preflight and cwd scoping, not by a full OS sandbox; Windows uses PowerShell internally but does not gain OS-level isolation.
- Provider streaming has no total request deadline, but stalled provider reads are bounded by an idle timeout and return an actionable error.
- Context token estimation is approximate.
- Subagent concurrency is bounded and nesting is disabled beyond one child level.

## Security notes

- Do not commit `~/.mc/auth.json`, access tokens, refresh tokens, API keys, account ids, transcripts containing secrets, or live auth output.
- Use provider-keyed auth records so OpenAI API keys and Codex OAuth tokens cannot be confused.
- Prefer environment variables for short-lived local smoke tests and `~/.mc/auth.json` with restrictive permissions for longer-lived local use. On Unix, `auth.json` must be owner-only (`0600` or stricter); CLI writes use `0600`, and symlinked auth files are rejected before parsing.
- Review tool calls and transcript output when working in sensitive repositories.
- Set `MC_HOME` to an isolated directory when testing with disposable config/state.

## Project docs

- [MVP PRD](docs/prd/0001-magi-code-cli-coding-agent-mvp.md)
- [RFC-0001: MVP architecture](docs/rfc/0001-magi-code-mvp-architecture.md)
- [ADR-0001: Use Rust for the MVP runtime](docs/adr/0001-use-rust-for-the-mvp-runtime.md)
- [ADR-0002: Use `~/.mc` for configuration and caches](docs/adr/0002-use-mc-for-configuration-and-caches.md)
- [ADR-0004: Use token-aware context and local caching](docs/adr/0004-use-token-aware-context-and-local-caching.md)
- [ADR-0005: Subagent parity and tool safety boundaries](docs/adr/0005-subagent-parity-and-tool-safety-boundaries.md)
- [ADR-0006: Separate OpenAI API-key and Codex OAuth transports](docs/adr/0006-separate-openai-api-key-and-codex-oauth-transports.md)
