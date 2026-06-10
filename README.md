<p align="center">
  <img src="logo.png" alt="magi-code logo" width="100%">
</p>

<h1 align="center">magi-code</h1>

<p align="center">
  Local Rust CLI coding agent for repository-aware terminal work, provider-backed assistant turns, bounded tools, sessions, skills, subagents, and an optional Mission Control TUI.
</p>

<p align="center">
  <img alt="Rust 2024" src="https://img.shields.io/badge/Rust-2024-000000?logo=rust&logoColor=white">
  <img alt="Version 0.30.0" src="https://img.shields.io/badge/version-0.30.0-blue">
  <img alt="License: Custom recipient-use" src="https://img.shields.io/badge/license-custom%20recipient--use-lightgrey">
  <img alt="Binary: magi-code" src="https://img.shields.io/badge/binary-magi--code-4EAA25">
  <a href="docs/features/provider-authentication.md"><img alt="Providers" src="https://img.shields.io/badge/providers-Codex%20%7C%20custom-412991"></a>
  <a href="docs/features/mission-control-tui.md"><img alt="TUI" src="https://img.shields.io/badge/TUI-Mission%20Control-8A2BE2"></a>
</p>

> **TL;DR:** install the latest stable release tag, run `magi-code`, use `/login` to connect a provider, then launch from the repository you want the agent to work in.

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
| Repository-aware assistant | Runs from the active working directory, discovers user/repo `AGENTS.md` instructions, assembles prompt context, and streams provider responses. | [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md) |
| Multiple interfaces | Classic interactive shell, one-shot `--print` mode for scripts, and opt-in Mission Control TUI. | [Commands and interfaces](docs/features/commands-and-interfaces.md), [Mission Control TUI](docs/features/mission-control-tui.md) |
| Provider support | `openai-codex` and configured OpenAI-compatible custom providers. Codex reasoning-capable models request provider-authored reasoning summaries by default, show those summaries live in CLI and Mission Control, surface subagent reasoning summary lines in the Mission Control activity tree, replay readable summaries from sessions, and parse reported reasoning-token usage without displaying hidden chain-of-thought or `encrypted_content`. | [Provider authentication](docs/features/provider-authentication.md) |
| Local configuration | Uses `~/.mc` by default, with `MC_HOME` for isolated profiles or tests. | [Configuration](docs/features/configuration.md) |
| Safe-by-default tool contracts | Bounded file reads/writes/edits/searches, fuzzy path discovery, guarded shell execution, dev-browser-backed browser control, explicit tool output, pending `write` status, and session-recorded tool effects. | [Tools and safety model](docs/features/tools-and-safety.md) |
| Sessions and context | JSONL sessions under `~/.mc/sessions`, full structured history replay, token-aware budget checks, manual `/compact` replay checkpoints, opt-in `/prune-sessions` cleanup, local-only hook lifecycle history, and local cache entries. Mission Control context usage is live/projected during streaming: OpenAI Codex-supported models use tokenizer-backed projection, unsupported providers/models use estimates, and provider-reported usage wins when available. | [Sessions, context, and cache](docs/features/sessions-context-cache.md) |
| Extensibility points | User/repo skills, prompt fragment overrides, primary-agent profiles, subagent identity profiles with optional provider/model/reasoning overrides, and local tool-call hooks. | [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md), [Tool-call hooks](docs/features/tool-call-hooks.md), [Parallel subagents](docs/features/parallel-subagents.md) |

The crate builds one command-line binary: `magi-code`. If you prefer a shorter command, define your own shell alias such as `alias mc='magi-code'`; this repository does not ship an `mc` binary target.

Built-in `read` accepts a bounded `paths` list of known UTF-8 files:

```json
{ "paths": ["README.md"], "offset": 1, "limit": 2000 }
```

```json
{ "paths": ["README.md", "docs/features/tools-and-safety.md"], "offset": 1, "limit": 2000 }
```

`paths` accepts 1 to 8 files. Each file keeps the 1 MiB read cap and 2,000-line maximum; multi-file `ToolResult.content` is also capped at 1 MiB including headers, separators, content, and per-file `ERROR:` text. `offset`/`limit` apply to every requested path. `read` does not search or expand globs; use `fffind` for fuzzy path discovery or `ffgrep` for content search, then `read` known paths.

Built-in `fffind` fuzzy-searches indexed cwd-relative file and directory paths with bounded output:

```json
{ "query": "lib", "kind": "mixed", "limit": 20 }
```

`kind` defaults to `files` and accepts `files`, `directories`, or `mixed`. Optional `path` filters results to a directory under cwd. Directory output ends with `/`. The tool is read-only and does not replace `ffgrep` content search.

Built-in `ffgrep` searches file contents with FFF by default and falls back to the existing `rg` path, then Rust regex walker when `rg` cannot spawn:

```json
{ "pattern": "fn run", "path": "src", "limit": 20, "context": 2 }
```

`ffgrep` keeps the same schema and returns FFF-backed cwd-relative `path:line:content` lines with a hard visible `limit` and a 64 KiB provider-visible output byte cap. Fallback path text follows existing `rg`/Rust behavior when absolute paths are allowed and the search target is outside cwd. FFF ordering is deterministic but may differ from exact `rg` traversal order, especially with context plus small limits. Metadata reports `engine: "fff"` on the default path, `engine: "rg"` or `"rust"` on fallback.

Built-in `edit` keeps broad replacements explicit. Omitted or `false` `allow_multiple_matches` preserves the ambiguous-match error when `oldText` appears more than once; `allow_multiple_matches: true` replaces every non-overlapping literal occurrence in the original file content.

```json
{ "path": "README.md", "allow_multiple_matches": true, "edits": [{ "oldText": "old", "newText": "new" }] }
```

`bash` / `shell` runs through the host shell with bounded output and configurable preflight. `tools.bash.shell_expansion` defaults to `true` for normal `$VAR`, `~`, command-substitution, and brace expansion; set it to `false` in `~/.mc/settings.json` to reject those expansion characters before execution.

Built-in `browser` controls a browser through external `dev-browser` CLI. Install prerequisite yourself:

```sh
npm install -g dev-browser
dev-browser install
```

Typical workflow:

```text
browser({"command":"open https://example.com"})
browser({"command":"snapshot -i"})
browser({"command":"click @e12"})
browser({"command":"screenshot --full"})
browser({"command":"close"})
```

`screenshot` returns saved image path text, not inline image data. Transport supports `mode: "headless" | "headed" | "connect"`, optional `connectUrl` for connect mode, and `ignoreHttpsErrors` for managed headless/headed modes.

```text
browser({"command":"open https://localhost:3000", "mode":"headed", "ignoreHttpsErrors":true})
browser({"command":"snapshot -i", "mode":"connect", "connectUrl":"http://localhost:9222"})
```

Provider-visible curated tool output compression is opt-in and disabled by default. Set `tools.output_compression.enabled` to `true` to send compact deterministic summaries for recognized `bash` commands (`git status`, `git diff`, `cargo check`, `cargo test`) while preserving raw local/session tool results where magi-code already stores or displays them. Unrecognized commands and all non-`bash` tools pass through unchanged.

`parallel_subagents` can delegate up to 10 tasks with concurrency 1–4. Nested subagent batches are allowed to depth 2 by default; set `tools.parallel_subagents.max_depth` in `~/.mc/settings.json` to `1` for top-level-only delegation or up to `4` for deeper bounded nesting. Mission Control activity shows subagent depth, and providers stop seeing the `parallel_subagents` tool schema at the configured limit.

## Quick start

Requirements: Rust 1.88.0+ with Cargo, provider network access, and credentials for `openai-codex` or a configured custom provider. `rg`/ripgrep is optional; `ffgrep` uses FFF by default and falls back to `rg`/Rust when needed.

Install the latest stable release tag:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag v0.30.0 --locked magi-code
```

Run from the repository you want the agent to work in:

```sh
magi-code
```

Check installed version:

```sh
magi-code --version
```

Set up a provider from the interactive shell:

```text
/login
/login openai-codex
```

Launch Mission Control TUI:

```sh
magi-code --tui
```

Run one prompt for scripts or logs:

```sh
magi-code --print "Summarize this repository."
```

Add bounded local context to top-level prompts with supported hash tags:

```text
Review current changes. #git-status
Map repository layout first. #tree
```

`#tree` injects bounded `tree` output and `#git-status` injects bounded `git status` output after submission, before the provider request is built. Tags work in `--print`, classic shell, and Mission Control prompts; Mission Control autocompletes them with `#`. Commands run from the active working directory under the existing guarded bash execution, and failures are included as bounded context blocks instead of aborting the prompt.

Update to the latest stable release:

```sh
magi-code --update
```

Supported slash commands:

| Command | What it does |
| --- | --- |
| `/help` | Open the Mission Control help overlay; classic shell reports it is TUI-only. |
| `/compact [custom instructions]` | Summarize earlier session turns into a replay boundary. |
| `/login` | Connect OpenAI Codex or configure a custom provider. |
| `/logout` | Remove provider auth or custom provider metadata. |
| `/model <provider>/<model-name>` | Select a provider-qualified model. |
| `/new` | Start a new session. |
| `/prune-sessions [days]` | Delete old local session JSONL files; default is sessions older than 30 days, custom days must be one positive integer, and the active session is skipped. |
| `/quit` | Exit magi-code. |
| `/sessions` | Open a two-column Mission Control session switcher with selected-session preview; classic shell reports it is TUI-only. |
| `/skills` | Manage assistant skill availability; classic shell reports it is TUI-only. |
| `/system-prompt` | Show the current computed system prompt in Mission Control. |

User customization files:

| File path | Purpose |
| --- | --- |
| `~/.mc/AGENTS.md` | Global user instructions. |
| `~/.mc/skills/<skill-name>/SKILL.md` | User-level skills. |
| `~/.mc/skills/<folder>/<skill-name>/SKILL.md` | User-level skills grouped one folder deep; skill name remains `<skill-name>`. |
| `~/.mc/settings.json` `skills.additional_paths` | Optional absolute external roots containing direct `<skill-name>/SKILL.md` skill directories or one-level `<folder>/<skill-name>/SKILL.md` groups. |
| `~/.mc/primary-agents/<agent-id>.md` | Mission Control primary-agent profiles for main-assistant selection. |
| `~/.mc/subagents/<identity-id>.md` | Subagent identity profiles with optional provider/model/reasoning overrides. |

See [Installation and updates](docs/features/installation-and-updates.md) for release-tag installs, stable `magi-code --update`, built binaries, and recommended aliases.

## Feature documentation

| Area | Dedicated docs |
| --- | --- |
| Install/update flow | [Installation and updates](docs/features/installation-and-updates.md) |
| Settings, paths, env vars | [Configuration](docs/features/configuration.md) |
| Provider login/logout | [Provider authentication](docs/features/provider-authentication.md) |
| Prompt-cache audit scripts | [Prompt-cache audit scripts](docs/features/prompt-cache-audit-scripts.md) |
| CPU hotspot profiling | [CPU hotspot profiling](docs/features/cpu-hotspot-profiling.md) |
| CLI flags and slash commands | [Commands and interfaces](docs/features/commands-and-interfaces.md) |
| Mission Control interface | [Mission Control TUI](docs/features/mission-control-tui.md) |
| Sessions, context, cache | [Sessions, context, and cache](docs/features/sessions-context-cache.md) |
| Instructions, prompt templates, skills, primary agents | [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md) |
| Built-in tools and boundaries | [Tools and safety model](docs/features/tools-and-safety.md) |
| Provider-visible tool summaries | [Tool output compression](docs/features/tool-output-compression.md) |
| Tool-call hooks | [Tool-call bash hooks](docs/features/tool-call-hooks.md) |
| Subagent delegation | [Parallel subagents](docs/features/parallel-subagents.md) |
| Common fixes | [Troubleshooting](docs/features/troubleshooting.md) |
| Credential and shell safety | [Security notes](docs/features/security.md) |

Feature docs index: [docs/features/](docs/features/)

## Configuration essentials

Runtime state lives under `~/.mc` by default. Set `MC_HOME` to isolate runs for tests or separate profiles:

```sh
MC_HOME=.mc-local cargo run --bin magi-code -- --no-session
```

Important local paths:

| Path | Purpose |
| --- | --- |
| `~/.mc/settings.json` | Non-secret selected-model, output, context, TUI autocomplete/effects, Herdr opt-in, tool, session-title, custom-provider, skill discovery/disabled-skill, and selected-primary-agent settings. |
| `~/.mc/auth.json` | Provider-keyed credentials. Keep private; CLI writes use owner-only permissions on Unix. |
| `~/.mc/AGENTS.md` | User-level instructions. |
| `~/.mc/prompts/*.md` | Optional user overrides for bundled prompt fragments, including strict `{{...}}` variables documented in [Instructions, prompts, skills, and primary agents](docs/features/instructions-prompts-skills-and-agents.md), plus `compact.md` for `/compact` summaries. |
| `~/.mc/skills/<skill-name>/SKILL.md` | User-level skills. |
| `~/.mc/skills/<folder>/<skill-name>/SKILL.md` | User-level skills grouped one folder deep; skill name remains `<skill-name>`. |
| `~/.mc/subagents/<identity-id>.md` | Optional discoverable subagent identity profiles with optional provider/model/reasoning overrides. |
| `~/.mc/primary-agents/<agent-id>.md` | Optional discoverable primary-agent profiles for Mission Control main-assistant selection. |
| `~/.mc/cache` | Local context/cache data, including sanitized model catalogs. |
| `~/.mc/sessions` | JSONL session artifacts. `/prune-sessions [days]` deletes eligible old top-level session files from this directory only; deleted sessions cannot be resumed through `magi-code`. |

Prompt-template variables use exact, case-sensitive `{{...}}` syntax. Supported variables are `{{has_ripgrep}}`, `{{operating_system}}`, `{{terminal_environment}}`, `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and subagents-only `{{LIST_SUBAGENTS}}`; malformed or unknown variables fail instead of rendering empty text.

### Configuration precedence

Precedence, highest to lowest:

1. CLI flags
2. Environment variables
3. `~/.mc/settings.json` plus provider-keyed `~/.mc/auth.json`
4. Runtime defaults

Additional configuration notes:

- Active assistant selection lives in `selected_model.provider`, `selected_model.model`, and optional `selected_model.thinking_level`. Legacy flat keys `provider`, `model`, `thinking_level`, `herdr`, and `disabled_skills` are still read from existing files, but settings writes use normalized `selected_model`, `integrations.herdr`, and `skills.disabled` keys.
- `openai-codex` requests `reasoning.summary = "auto"` by default for reasoning-capable Codex models. Classic CLI and Mission Control render provider-authored thinking summaries live, Mission Control shows child subagent reasoning summary lines as activity-tree rows under the subagent task, and session replay restores readable summary entries. Hidden chain-of-thought and `reasoning.encrypted_content` remain provider continuation data only and are not displayed. When the provider reports `output_tokens_details.reasoning_tokens`, magi-code carries it with normal usage state and Mission Control shows the optional thinking-token count.
- `skills.additional_paths` accepts absolute directory paths containing direct `<skill-name>/SKILL.md` children or one-level `<folder>/<skill-name>/SKILL.md` grouped children. These roots are discovered after legacy `~/.agents/skills` and `~/.mc/skills`, before active-repository `.agents/skills`; later configured paths override earlier configured paths for same-name skills, while active-repository skills still override all user/configured roots. Skill discovery does not recurse beyond one grouping folder.
- `/compact` uses the active provider/model by default. To use a separate summary model, set both non-secret `compaction.provider` and `compaction.model`.
- Custom provider settings may include optional non-secret `models_dev_provider` to opt into exact `models.dev` namespace enrichment for matching model ids. When omitted, magi-code uses the custom provider id (`custom_providers.<id>`) as the exact `models.dev` namespace.
- Custom provider settings may include optional non-secret `use_responses_endpoint`. Omitted or `false` keeps `{base_url}/chat/completions`; `true` uses `{base_url}/responses`. `base_url` must still be the `/v1` API root. `/login custom-provider` does not prompt for this field; edit `settings.json` to opt in. `openai-codex` is unaffected.
- Explicit `models_dev_provider` overrides provider-id fallback. If your provider id differs from the desired `models.dev` namespace, set `models_dev_provider` explicitly; for example, provider id `custom-openai` using the OpenAI API root needs `models_dev_provider: "openai"` to use OpenAI metadata.
- Enrichment never infers namespaces from labels, hosts, model prefixes, or base URLs. Output-token limits are not used as context budgets.
- Hook commands are shell command strings. Python scripts work when invoked shell-compatibly, such as `python3 scripts/magi-hooks/audit.py` or an executable shebang script.
- Hook stdin uses a versioned `magi-code.tool_hook` schema with context metadata, best-effort `affected_paths`, and safe large full-payload `payload_ref`/`omitted_too_large` handling while preserving legacy `request`/`result` summaries.
- Hook lifecycle start/success/failure records persist as local-only session history when hooks run and sessions are enabled. Inherited subagent hook records stay in child session JSONL and out of parent provider replay/results.
- CPU hotspot profiling defaults to a credential-free, offline maintainer workflow using synthetic fixtures and an isolated `MC_HOME`; see [CPU hotspot profiling](docs/features/cpu-hotspot-profiling.md).
- `integrations.herdr.enabled` is disabled by default. Set `"integrations": { "herdr": { "enabled": true } }` to opt in to best-effort local state reporting when magi-code is already running inside Herdr. Runtime env must also include `HERDR_ENV=1` and `HERDR_PANE_ID`; `HERDR_SOCKET_PATH` optionally selects the Unix socket. magi-code reports coarse lifecycle status through Herdr-valid agent states, never launches Herdr, and Herdr failures never affect agent execution.
- Mission Control effects are configured with non-secret `tui.effects: "off"|"reduced"|"standard"|"full"` and default to `standard`:
  - `off`: disables TachyonFX effect creation, processing, and animation.
  - `reduced`: keeps a static running indicator plus finite focus, submit, and visible-row activity completion color flashes with no activity motion or assistant reveal.
  - `standard`: enables animated running prompt indicator, focus flash, prompt submit pulse, visible active transcript-card border pulse for running assistant/tool cards, visible activity completion flash, rate-limited activity row shimmer/branch sweep for start/non-terminal/selected refresh triggers, and final assistant reveal after run completion.
  - `full`: currently matches `standard` for shipped effects.
- Activity completion and movement effects target only visible activity tree rows; active transcript-card border effects target only visible running card borders; assistant reveal targets only visible final assistant transcript rows.
- Hidden, scrolled-away, modal-covered, selection-active, and too-small targets skip or cancel.
- Success completion flashes green; failure flashes lavender; canceled activity does not trigger completion flash.
- Preview deltas, preview-only final previews, and streamed assistant deltas do not trigger movement/reveal.
- Effect state is display-only and never written to JSONL.
- Mission Control live hook success rows are opt-in via non-secret `hooks.show_in_tui: true` and remain off by default.

See [Configuration](docs/features/configuration.md) for schema details and examples.

## Security essentials

- Never commit `~/.mc/auth.json`, access tokens, refresh tokens, API keys, account ids, transcripts containing secrets, or live auth output.
- Do not use `--api-key`, `MC_API_KEY`, or `OPENAI_API_KEY` for `openai-codex` OAuth.
- Provider credentials are assistant transport credentials only; `magi-code --update` uses Git/GitHub SSH authentication, not provider auth.
- `bash` / `shell` has guardrails but no OS-level isolation. Use additional sandboxing for hostile repositories or untrusted prompts.
- Search tools require `EXA_API_KEY` from the process environment only; never store it in settings, auth files, sessions, hooks, fixtures, or prompts.

See [Security notes](docs/features/security.md) and [Tools and safety model](docs/features/tools-and-safety.md) for full boundaries.

## Repository layout

```text
.
├── README.md                  # Consumable project overview and feature-doc entrypoint
├── Cargo.toml                 # Rust 2024 crate; lib `magi_code`, bin `magi-code`
├── Cargo.lock                 # Locked dependency graph
├── config/
│   └── example.settings.json  # Minimal non-secret settings example
├── docs/
│   ├── features/              # User-facing feature documentation
│   ├── prd/                   # Product requirements and status index
│   ├── adr/                   # Architecture decisions and status index
│   ├── rfc/                   # Design notes
│   └── release.md             # Maintainer release checklist/update policy
├── prompts/                   # Bundled runtime prompt fragments
├── scripts/                   # Maintainer prompt-cache audit and live-check scripts
├── src/                       # CLI, provider, tool, session, skill, subagent, and TUI implementation
└── tests/                     # Integration regressions
```

## Project docs

Public Rust API compatibility is guarded in CI with `cargo semver-checks` on pull requests against the base branch. New public exports should be intentional and covered by `tests/foundation.rs` or equivalent external-use evidence.

- [Feature documentation](docs/features/)
- [Release checklist and update policy](docs/release.md)
- [PRDs](docs/prd/)
- [ADRs](docs/adr/)
- [RFCs](docs/rfc/)

## License

This project uses a custom owner-retained recipient-use license. Copyright and ownership remain with the owner, while authorized recipients are allowed broad use, modification, copying, deployment, hosted/SaaS operation for third-party access, and commercial use. Providing copies, redistribution, and sublicensing require express written permission. See [LICENSE](LICENSE).

---

<p align="center">
  Keep the mission bounded. Keep the credentials redacted. Let the tools do useful work, not magic tricks.
</p>
