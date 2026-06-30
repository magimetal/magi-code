<p align="center">
  <img src="logo.png" alt="magi-code logo" width="100%">
</p>

<h1 align="center">magi-code</h1>

<p align="center">
  Local Rust CLI coding agent for repository-aware terminal work, provider-backed assistant turns, bounded tools, sessions, skills, subagents, and optional Mission Control TUI.
</p>

<p align="center">
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-000000?logo=rust&logoColor=white">
  <img alt="Version 0.48.0" src="https://img.shields.io/badge/version-0.48.0-blue">
  <img alt="License: Custom recipient-use" src="https://img.shields.io/badge/license-custom%20recipient--use-lightgrey">
  <img alt="Binary: magi-code" src="https://img.shields.io/badge/binary-magi--code-4EAA25">
  <a href="docs/features/provider-authentication.md"><img alt="Providers" src="https://img.shields.io/badge/providers-Codex%20%7C%20Anthropic%20%7C%20custom-412991"></a>
  <a href="docs/features/mission-control-tui.md"><img alt="TUI" src="https://img.shields.io/badge/TUI-Mission%20Control-8A2BE2"></a>
  <a href="https://evalforge.ai/public/projects/b012a4a6-3110-4b0c-afe8-8dd1e0597de2"><img alt="EvalForge" src="https://evalforge.ai/api/cards/projects/b012a4a6-3110-4b0c-afe8-8dd1e0597de2/badge.svg"></a>
</p>

<p align="center">
  <a href="https://evalforge.ai/public/projects/b012a4a6-3110-4b0c-afe8-8dd1e0597de2"><img alt="EvalForge Report" src="https://evalforge.ai/api/cards/projects/b012a4a6-3110-4b0c-afe8-8dd1e0597de2.svg"></a>
</p>

> **TL;DR:** install latest stable release tag, run `magi-code`, use `/login` to connect provider, then launch from repository you want agent to work in.

---

## Table of contents

- [What it does](#what-it-does)
- [Quick start](#quick-start)
- [Feature documentation](#feature-documentation)
- [Configuration essentials](#configuration-essentials)
- [Security essentials](#security-essentials)
- [Repository layout](#repository-layout)
- [Project docs](#project-docs)
- [License](#license)

## What it does

| Capability | Included behavior | More detail |
| --- | --- | --- |
| Repository-aware assistant | Runs from active working directory, discovers user/repo `AGENTS.md`, assembles prompt context, and streams provider responses. | [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md) |
| Multiple interfaces | Classic interactive shell, one-shot `--print` mode, opt-in Mission Control TUI, and `dna` codebase fingerprint subcommand. | [Commands and interfaces](docs/features/commands-and-interfaces.md), [Mission Control TUI](docs/features/mission-control-tui.md), [Codebase DNA fingerprint](docs/features/codebase-dna.md) |
| Provider support | `openai-codex`, first-class Anthropic Messages API-key provider, direct `claude-code` Anthropic Messages integration using Claude Code OAuth with API-key fallback, plus configured OpenAI-compatible custom providers, with provider-authored reasoning summaries where supported and hidden chain-of-thought kept hidden. | [Provider authentication](docs/features/provider-authentication.md) |
| Local configuration | Defaults to `~/.magi-code`; supports `MC_HOME` for isolated profiles/tests, global non-secret `settings.json`, and cwd-local `.magi-code/settings.json` project overrides. | [Configuration](docs/features/configuration.md) |
| Bounded tools | File read/write/edit/search, structural `repo_map`, guarded shell execution, local image inspection through configured vision models, browser control, public HTTP(S) `web_fetch`, web/code search, skill loading, visible tool effects, and safe subagent summaries. | [Tools and safety model](docs/features/tools-and-safety.md), [Security notes](docs/features/security.md) |
| Sessions and context | JSONL sessions, structured replay, context budget checks, `/compact` checkpoints, `/prune-sessions`, and local cache data. | [Sessions, context, and cache](docs/features/sessions-context-cache.md) |
| Extensibility | User/repo skills, prompt fragment overrides, primary-agent profiles, subagent identity profiles, tool-call hooks, and optional tool output compression. | [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md), [Tool-call hooks](docs/features/tool-call-hooks.md), [Tool output compression](docs/features/tool-output-compression.md), [Parallel subagents](docs/features/parallel-subagents.md) |
| Maintainer evals | Prompt-fixture dump, tool-choice evals, native skill benches, candidate skill gates, and SkillOpt artifact bridge live in isolated eval harness crate. | [Eval harness and skill benches](docs/features/eval-harness-and-skill-benches.md), [Eval crate README](evals/magi-code-evals/README.md) |

The crate builds one command-line binary: `magi-code`. If you prefer shorter command, define shell alias such as `alias mc='magi-code'`; this repository does not ship `mc` binary target.

## Quick start

Requirements: Rust 1.88.0+ with Cargo, provider network access, and credentials for `openai-codex`, `anthropic`, or configured custom provider. `rg`/ripgrep is optional but preferred for content search; `grep` uses a bounded Rust fallback when `rg` is unavailable.

Install latest stable release tag:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.48.0 --locked magi-code
```

Run from target repository:

```sh
magi-code
magi-code --version
```

Connect provider from interactive shell or environment:

```text
/login
/login openai-codex
```

```sh
ANTHROPIC_API_KEY="<ANTHROPIC_API_KEY>" magi-code --provider anthropic --model claude-sonnet-4-5-20250929 --print "Reply with only: ok"

# Claude Code direct HTTP path; reads Claude Code OAuth from Keychain or ~/.claude.
claude auth login
magi-code --provider claude-code --model sonnet --print "Reply with only: ok"
```

Launch Mission Control TUI:

```sh
magi-code --tui
```

Run one prompt for scripts/logs:

```sh
magi-code --print "Summarize this repository."
```

Add bounded local context to prompts:

```text
Review current changes. #git-status
Map repository layout first. #tree
```

`#git-status` and `#tree` work in `--print`, classic shell, and Mission Control. Commands run from active cwd through guarded bash; failures become bounded context blocks instead of aborting prompt.

Update installed binary:

```sh
magi-code --update
```

Common slash commands: `/help`, `/login`, `/logout`, `/model`, `/new`, `/compact`, `/prune-sessions`, `/sessions`, `/skills`, `/tools`, `/subagents`, `/mcp`, `/system-prompt`, `/quit`. Mission Control `/skills`, `/tools`, and `/subagents` modals use `[Tab]` to switch write scope between global `~/.magi-code/settings.json` (or `MC_HOME/settings.json`) and exact cwd `<cwd>/.magi-code/settings.json`; `[Enter]` toggles selected row in active scope. Full flags, slash-command behavior, and prompt tags live in [Commands and interfaces](docs/features/commands-and-interfaces.md).

Maintainer/debug prompt fixture dump:

```sh
magi-code --dump-prompt --provider anthropic
```

Generate a codebase DNA fingerprint:

```sh
magi-code dna
magi-code dna --path ../other-repo
```

`magi-code dna` walks the current directory (respecting `.gitignore`), classifies files by language, and renders a deterministic ASCII-art DNA double-helix encoding language distribution. Same codebase snapshot always produces the same fingerprint. See [Codebase DNA fingerprint](docs/features/codebase-dna.md).

`--dump-prompt` prints machine-readable JSON with provider-ready eval system prompt and tool schemas, then exits without authentication. Dump mode strips installed skills, subagent identities, and AGENTS/instruction context so prompt-guidance evals stay focused on built-in tool guidance. Eval harness and skill bench docs live in [Eval harness and skill benches](docs/features/eval-harness-and-skill-benches.md); full command reference lives in [evals/magi-code-evals/README.md](evals/magi-code-evals/README.md).

User customization files live under `~/.magi-code` (`AGENTS.md`, `settings.json`, configured absolute markdown instruction files, `prompts/`, `skills/`, `primary-agents/`, `subagents/`). Project-scoped settings can live at `<cwd>/.magi-code/settings.json` and override global settings for that cwd only. Full configuration and customization rules live in [Configuration](docs/features/configuration.md) and [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md).

See [Installation and updates](docs/features/installation-and-updates.md) for release-tag installs, stable `magi-code --update`, built binaries, and aliases.

## Feature documentation

| Area | Dedicated docs |
| --- | --- |
| Install/update flow | [Installation and updates](docs/features/installation-and-updates.md) |
| Commands and interfaces | [Commands and interfaces](docs/features/commands-and-interfaces.md) |
| Codebase DNA fingerprint | [Codebase DNA fingerprint](docs/features/codebase-dna.md) |
| Configuration | [Configuration](docs/features/configuration.md) |
| Provider login/logout | [Provider authentication](docs/features/provider-authentication.md) |
| Mission Control interface | [Mission Control TUI](docs/features/mission-control-tui.md) |
| Sessions, context, cache | [Sessions, context, and cache](docs/features/sessions-context-cache.md) |
| Instructions, prompt templates, skills, primary agents | [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md) |
| Built-in tools and boundaries | [Tools and safety model](docs/features/tools-and-safety.md) |
| MCP stdio/HTTP tools | [MCP stdio and HTTP tools](docs/features/mcp-stdio-tools.md) |
| Provider-visible tool summaries | [Tool output compression](docs/features/tool-output-compression.md) |
| Tool-call hooks | [Tool-call bash hooks](docs/features/tool-call-hooks.md) |
| Subagent delegation | [Parallel subagents](docs/features/parallel-subagents.md) |
| Common fixes | [Troubleshooting](docs/features/troubleshooting.md) |
| Credential and shell safety | [Security notes](docs/features/security.md) |
| Maintainer eval harness | [Eval harness and skill benches](docs/features/eval-harness-and-skill-benches.md), [Eval crate README](evals/magi-code-evals/README.md) |

Feature docs index: [docs/features/](docs/features/)

### Built-in tool notes

| Tool | Purpose | Supported languages | Key args |
| --- | --- | --- | --- |
| `repo_map` | Compact ranked structural codebase map using tree-sitter symbol extraction. | Rust, Python, TypeScript/TSX, Go | `path`, `query`, `maxTokens` |

## Configuration essentials

- Runtime state defaults to `~/.magi-code`.
- Existing `~/.mc` auto-migrates on first launch only when `MC_HOME` is unset and `~/.magi-code` does not exist. If both directories exist, no migration occurs and `~/.magi-code` is used.
- Set `MC_HOME` to isolate runs, profiles, or tests.
- `~/.magi-code/settings.json` stores non-secret configuration only, includes generated `$schema` editor metadata pointing to `~/.magi-code/state/settings.schema.json`, and supports optional `instructions.additional_markdown_paths`, opt-in `instructions.subdir_discovery`, `mcp_servers` stdio/HTTP tool servers, per-model `context.model_overrides`, disabled lists such as `tools.disabled`, `skills.disabled`, and `subagents.disabled`, plus custom-provider `extra_models` catalog overrides such as `zai` + `glm-5.2`.
- `~/.magi-code/auth.json` stores provider-keyed credentials; keep it private.
- Precedence: CLI flags > environment variables > exact cwd `<cwd>/.magi-code/settings.json` > `~/.magi-code/settings.json`/`auth.json` > defaults. No parent-directory project settings search.
- Full schema, paths, examples, hooks, custom providers, skills, prompt variables, and TUI settings live in [Configuration](docs/features/configuration.md). Hook provider context injection display uses `hooks.injected_content.*` for Mission Control transcript/activity visibility; these settings do not enable injection itself.

Opt-in subdirectory `AGENTS.md` discovery:

```json
{"instructions": {"subdir_discovery": true}}
```

Default false. When enabled, path-aware built-in tools (`read`, `view_image`, `edit`, `write`, `list_files`, plus explicit-path `grep`, `find`, and `ast_grep`) load newly discovered subdirectory `AGENTS.md` files as provider-visible context, nearest ancestor first. Walk stays inside active project root, stops before root `AGENTS.md`, is symlink-safe, caps files at 256KB, and dedupes per session. Excludes `bash`, browser, web/code search, MCP, skills, and subagents.

MCP stdio and HTTP tool servers are configured under `mcp_servers` in `settings.json` and exposed to the agent as `mcp__<server>__<tool>`. Diagnose setup with `magi-code mcp list` or `magi-code mcp test <server>`; authenticate OAuth HTTP servers with `magi-code mcp login <server>`. Full transport, OAuth, security, header-redaction, and diagnostics details live in [MCP stdio and HTTP tools](docs/features/mcp-stdio-tools.md).

Example `view_image` vision tool settings:

```json
{
  "tools": {
    "view_image": {
      "vision_model": {
        "provider": "local-vision",
        "model": "vision-model-id"
      },
      "absolute_paths": true,
      "max_image_bytes": 5242880
    }
  }
}
```

`view_image` requires an absolute `path` and `prompt`, supports `png`, `jpg`, `jpeg`, `gif`, and `webp`, and sends image bytes to configured `openai-codex`/`openai` Responses API, Anthropic, Claude Code direct Anthropic Messages API, or OpenAI-compatible custom provider vision model. It never falls back to active chat model.

Example custom provider catalog override:

```json
{
  "custom_providers": {
    "zai": {
      "label": "Z.ai",
      "base_url": "https://api.z.ai/api/coding/paas/v4",
      "api_key_env_var": "ZAI_API_KEY",
      "extra_models": ["glm-5.2"]
    }
  }
}
```

`extra_models` augments provider `/models` discovery for validation; it does not replace live catalog parsing.

Example isolated run:

```sh
MC_HOME=.mc-local cargo run --bin magi-code -- --no-session
```

## Security essentials

- Never commit `~/.magi-code/auth.json`, access tokens, refresh tokens, API keys, account ids, transcripts containing secrets, or live auth output.
- Do not use `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY` for `openai-codex` OAuth, `anthropic`, or `claude-code`; Anthropic uses `ANTHROPIC_API_KEY` or provider-keyed API-key auth only, and `claude-code` isolates API-key env vars from its Claude Code OAuth direct HTTP path to avoid API billing.
- Provider credentials are assistant transport credentials only; `magi-code --update` uses Git/GitHub SSH authentication.
- `bash` / `shell` has guardrails but no OS-level isolation; sandbox hostile repositories separately.
- MCP stdio servers are external local processes. MCP HTTP servers are remote or localhost endpoints and must use HTTPS except localhost loopback HTTP. Keep `settings.json` non-secret: use `{env:VAR_NAME}` for sensitive static HTTP headers, never literal bearer/API keys. For OAuth HTTP MCP, configure `oauth`, run `magi-code mcp login <server>`, and keep tokens in `$MC_HOME/mcp-tokens/<server>.json` with owner-only permissions. magi-code redacts HTTP header values, OAuth tokens, and sanitized URLs in diagnostics. Use `magi-code mcp list` and `magi-code mcp test <server>` for diagnostics.
- `web_fetch` performs one public HTTP(S) GET with required `url` and optional `maxTokens` (1,000–10,000, default 5,000), blocks private/local DNS targets, follows no redirects, sends no auth/custom headers/body/cookies, and extracts HTML to readable Markdown/text without JavaScript rendering.
- Search tools require `EXA_API_KEY` from process environment only; never store it in settings, auth files, sessions, hooks, fixtures, or prompts.

See [Security notes](docs/features/security.md) and [Tools and safety model](docs/features/tools-and-safety.md) for full boundaries.

## Repository layout

```text
.
├── README.md                  # Project overview and feature-doc entrypoint
├── Cargo.toml                 # Rust 2024 crate; lib `magi_code`, bin `magi-code`
├── Cargo.lock                 # Locked dependency graph
├── config/                    # Example non-secret settings
├── docs/                      # Feature docs, PRDs, ADRs, RFCs, release notes
├── evals/                     # Maintainer eval harness crates and cases
├── prompts/                   # Bundled runtime prompt fragments
├── scripts/                   # Maintainer audit/profiling/live-check helpers
├── src/                       # CLI, provider, tool, session, skill, subagent, TUI code
└── tests/                     # Integration regressions
```

## Project docs

Public Rust API compatibility is guarded in CI with `cargo semver-checks` on pull requests against base branch. New public exports should be intentional and covered by `tests/foundation.rs` or equivalent external-use evidence.

- [Feature documentation](docs/features/)
- [Eval harness and skill benches](docs/features/eval-harness-and-skill-benches.md)
- [Eval crate README](evals/magi-code-evals/README.md)
- [Release checklist and update policy](docs/release.md)
- [PRDs](docs/prd/)
- [ADRs](docs/adr/)
- [RFCs](docs/rfc/)

## License

This project uses custom owner-retained recipient-use license. Copyright and ownership remain with owner, while authorized recipients are allowed broad use, modification, copying, deployment, hosted/SaaS operation for third-party access, and commercial use. Providing copies, redistribution, and sublicensing require express written permission. See [LICENSE](LICENSE).

---

<p align="center">
  Keep mission bounded. Keep credentials redacted. Let tools do useful work, not magic tricks.
</p>
