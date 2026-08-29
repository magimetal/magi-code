# Configuration

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Configure local runtime state, settings precedence, global-only Fast mode, non-secret options, selected-model defaults, session retention, manual and opt-in automatic compaction, context limits, autocomplete, session titles, skill discovery roots, token-triggered streaming reminder rules, optional external `ax`-backed `web_extract`, and auth-record boundaries.

## Details

Runtime state lives under `~/.magi-code` by default. Set absolute `MC_HOME` to isolate runs for tests or separate profiles. Existing `~/.mc` auto-migrates on first launch only when `MC_HOME` is unset and `~/.magi-code` does not exist; if both directories exist, no migration occurs and `~/.magi-code` is used. Config/auth diagnostics name the resolved file under active `MC_HOME`.

```sh
MC_HOME=/tmp/mc-local cargo run --bin magi-code -- --no-session
```

Important paths:

| Path | Purpose |
| --- | --- |
| `~/.magi-code/settings.json` | Non-secret selected-model, output, retention, compaction, context, TUI autocomplete, Herdr opt-in, tool, model availability, MCP stdio/HTTP server, session-title, TTSR, custom-provider, instruction discovery, skill discovery/disabled-skill, selected-primary-agent, and global Fast-mode settings. Startup adds `$schema: "./state/settings.schema.json"` metadata when safe. |
| `.magi-code/settings.json` | Cwd-local project settings. Same schema as global `settings.json`; overrides global settings for current cwd only, except global-only `fast.enabled`. Hand-edit or commit per project. |
| `~/.magi-code/state/settings.schema.json` | Generated JSON Schema for `settings.json`, produced from Rust settings structs during startup. Non-secret and safe to regenerate. |
| `~/.magi-code/auth.json` | Provider-keyed credentials plus non-secret internal refresh metadata (`revision`, `provider_generations`). Keep private; CLI writes use owner-only permissions on Unix; users must not edit metadata. |
| `~/.magi-code/AGENTS.md` | User-level instructions. |
| `~/.magi-code/prompts/*.md` | Optional user overrides for bundled prompt fragments, including `compact.md` for `/compact` summaries. |
| `~/.magi-code/skills/<skill-name>/SKILL.md` | User-level skills. |
| `~/.magi-code/skills/<folder>/<skill-name>/SKILL.md` | User-level skills grouped one folder deep; skill name remains `<skill-name>`. |
| `~/.magi-code/subagents/<identity-id>.md` | Optional discoverable subagent identity profiles. |
| `~/.magi-code/primary-agents/<agent-id>.md` | Optional discoverable primary-agent profiles for Mission Control main-assistant selection. |
| `~/.magi-code/cache` | Local context/cache data, including sanitized model catalogs. |
| `~/.magi-code/sessions` | JSONL session artifacts. |
| `~/.magi-code/state` | Runtime state, including generated `settings.schema.json`. |

### Global-only Fast mode

`fast.enabled` is a non-secret boolean and defaults to `false`. It is **global-only**: it is read from and written to `$MC_HOME/settings.json` (or `~/.magi-code/settings.json`), and a cwd project `.magi-code/settings.json` value cannot override it in either direction. This is the exception to normal scalar project precedence; other `openai_codex` fields still merge normally.

When enabled, Fast propagates to eligible primary turns, subagents, and manual or automatic blocking compaction. Session-title requests are excluded from Fast mode.

Settings mutations use one absolute 30 s deadline shared across the per-file in-process mutex and cross-process file-lock acquisition; it covers lock acquisition only, not filesystem work after both locks are acquired.

Configuration precedence:

1. CLI flags: `--provider`, `--model`, `--api-key`, `--color`.
2. Environment variables: `MC_PROVIDER`, `MC_MODEL`, `NO_COLOR`, `MC_API_KEY`.
3. Local `.magi-code/settings.json` in cwd for project-scoped non-secret overrides, except global-only `fast.enabled`.
4. Global `$MC_HOME/settings.json` or `~/.magi-code/settings.json` for non-secret settings and provider-keyed `$MC_HOME/auth.json` or `~/.magi-code/auth.json` for credentials.
5. Runtime defaults: provider `openai-codex`, model `gpt-5.5`, color auto by stdout TTY, and `file_autocomplete_respects_gitignore: true`.

Project-scoped settings:

- Path: `<cwd>/.magi-code/settings.json`.
- Schema: same as global `~/.magi-code/settings.json`.
- Lookup: cwd only; no parent-directory traversal.
- Creation: not auto-created at startup. Mission Control `/skills`, `/tools`, `/subagents`, and `/models` create it on first Project-scope mutation.
- Writes: most CLI/settings writes remain global-only. Mission Control `/skills`, `/tools`, `/subagents`, and `/models` use `[Tab]` to choose Global or Project scope and write only selected scope.
- Invalid JSON: startup fails and names the local file path.
- Merge: defaults load first, then global, then local, then env/CLI. Objects deep-merge recursively; arrays replace entirely; scalars replace, except `fast.enabled`, which is restored from the global value and cannot be overridden by local settings.
- Maps: `mcp_servers` and `custom_providers` union by key; same key uses local value.

Global plus local merge example:

Global `~/.magi-code/settings.json`:

```json
{
  "selected_model": { "provider": "openai-codex", "model": "gpt-5.5" },
  "fast": { "enabled": true },
  "openai_codex": { "text_verbosity": "low" },
  "tools": { "bash": { "absolute_paths": true, "shell_expansion": true }, "disabled": ["write"] },
  "mcp_servers": { "global_docs": { "type": "stdio", "command": "docs-mcp" } },
  "custom_providers": { "local-ai": { "label": "Local AI", "base_url": "http://localhost:11434/v1" } },
  "skills": { "disabled": ["slow-skill"] },
  "subagents": { "disabled": ["reviewer"], "schema_validation_max_retries": 2 }
}
```

Local `<cwd>/.magi-code/settings.json`:

```json
{
  "selected_model": { "model": "repo-model" },
  "fast": { "enabled": false },
  "openai_codex": { "text_verbosity": "high" },
  "tools": { "bash": { "shell_expansion": false }, "disabled": [] },
  "mcp_servers": { "repo_docs": { "type": "stdio", "command": "repo-mcp" } },
  "custom_providers": { "local-ai": { "label": "Repo Local AI", "base_url": "http://127.0.0.1:11434/v1" } },
  "skills": { "disabled": [] },
  "subagents": { "disabled": [], "schema_validation_max_retries": 2 }
}
```

Effective settings: `selected_model.provider` stays `openai-codex`; `selected_model.model` becomes `repo-model`; `fast.enabled` stays `true` from global settings even though the project sets `false`; `openai_codex.text_verbosity` becomes `high`; `tools.bash.absolute_paths` stays `true`; `tools.bash.shell_expansion` becomes `false`; `tools.disabled`, `skills.disabled`, and `subagents.disabled` become empty arrays for this cwd; `mcp_servers` contains `global_docs` and `repo_docs`; `custom_providers.local-ai` uses local value.

Provider-specific auth exceptions: `openai-codex` ignores API keys and requires provider-keyed OAuth; `anthropic` checks `ANTHROPIC_API_KEY` first, then provider-keyed `anthropic` API-key auth, rejects OAuth/no-auth, and does not use `--api-key`, `MC_API_KEY`, or OpenAI keys such as `OPENAI_API_KEY`.

### Example `~/.magi-code/settings.json`

```json
{
  "$schema": "./state/settings.schema.json",
  "selected_model": {
    "provider": "openai-codex",
    "model": "gpt-5.5",
    "thinking_level": "default"
  },
  "no_color": false,
  "openai_codex": {
    "text_verbosity": "low"
  },
  "openai_responses": {
    "text_verbosity": "medium"
  },
  "anthropic_cache_ttl": "5m",
  "file_autocomplete_respects_gitignore": true,
  "integrations": {
    "herdr": {
      "enabled": false
    }
  },
  "tui": {
    "subagent_card_rows": 5
  },
  "session_titles": {
    "enabled": false,
    "provider": "local-provider",
    "model": "small-title-model"
  },
  "sessions": {
    "retention_days": 30
  },
  "compaction": {
    "provider": "local-provider",
    "model": "small-summary-model",
    "auto": {
      "enabled": true,
      "threshold_percent": 80,
      "threshold_tokens": 100000
    }
  },
  "context": {
    "enabled": true,
    "max_tokens": 128000,
    "reserve_tokens": 16384,
    "keep_recent_tokens": 20000,
    "model_overrides": {
      "openai-codex/gpt-5.5": { "max_tokens": 400000 },
      "local-provider/small-summary-model": {
        "max_tokens": 256000,
        "reserve_tokens": 32768
      }
    }
  },
  "ttsr": {
    "enabled": true,
    "rules": [
      { "pattern": "(?i)force push", "reminder": "Do not force-push unless explicitly requested in the current turn." }
    ]
  },
  "tools": {
    "read": { "absolute_paths": true },
    "view_image": {
      "absolute_paths": true,
      "max_image_bytes": 5242880,
      "vision_model": { "provider": "local-provider", "model": "vision-model-id" }
    },
    "hash_edit": { "absolute_paths": true },
    "write": { "absolute_paths": true },
    "grep": { "absolute_paths": true },
    "bash": { "absolute_paths": true, "shell_expansion": true },
    "web_extract": {},
    "subagents": { "absolute_paths": true, "max_depth": 2 },
    "output_compression": { "enabled": false }
  },
  "hooks": {
    "enabled": false,
    "show_in_tui": false,
    "injected_content": {
      "show_in_transcript": false,
      "show_in_activity_tree": false,
      "style": "content"
    },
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
  "skills": {
    "additional_paths": ["/Users/example/Dev/magi-skills/skills"],
    "disabled": ["example-skill-name"]
  },
  "instructions": {
    "subdir_discovery": true,
    "additional_markdown_paths": [
      "/Users/example/.magi-code/prompt-packs/team-rules.md",
      "/Users/example/Dev/shared-instructions/review-checklist.md"
    ]
  },
  "mcp_servers": {
    "filesystem": {
      "type": "stdio",
      "command": "node",
      "args": ["/path/to/server.js"],
      "env": { "MCP_ROOT": "/tmp/mcp-root" },
      "enabled": true,
      "timeout": 30
    },
    "remote_search": {
      "type": "http",
      "url": "https://mcp.example.com/mcp",
      "headers": {
        "Authorization": "{env:MCP_REMOTE_SEARCH_TOKEN}",
        "X-Team": "platform"
      },
      "enabled": true,
      "timeout": 30
    },
    "oauth_search": {
      "type": "http",
      "url": "https://mcp.example.com/mcp",
      "oauth": {
        "client_id": "your-client-id",
        "scopes": ["read", "tools"],
        "authorization_server": "https://auth.example.com"
      },
      "enabled": true,
      "timeout": 30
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
      "api_key_env_var": "HOSTED_PROVIDER_API_KEY",
      "models_dev_provider": "openrouter",
      "use_responses_endpoint": true,
      "supports_text_verbosity": true,
      "extra_models": ["provider-private-model"]
    }
  },
  "models": {
    "disabled": ["openai-codex/example-model"]
  },
  "selected_primary_agent": "tars"
}
```

Notes:

- Startup generates `$MC_HOME/state/settings.schema.json` (or `~/.magi-code/state/settings.schema.json` when `MC_HOME` is unset) from Rust settings structs and adds `$schema: "./state/settings.schema.json"` to `settings.json` when the file is missing or already valid. Existing custom `$schema` values and unknown top-level fields are preserved. Settings mutations preserve unknown keys in the supported nested objects `fast`, `openai_codex`, `openai_responses`, `tools`, `hooks`, `subagents`, and `models` (including unknown sibling fields in `openai_responses`). Other nested objects, and unsupported fields inside nested objects, may be normalized or dropped when typed settings are rewritten. Malformed JSON, non-object JSON, serde-invalid settings, or custom-provider-invalid settings are not rewritten; runtime validation remains authoritative.
- `no_color` disables ANSI color when `--color` is absent. Color precedence is `--color <auto|always|never>` > `settings.no_color` > `NO_COLOR` > auto stdout TTY detection. `NO_COLOR` is color-only; it does not disable Unicode marks or the line editor.
- `openai_codex.text_verbosity` is optional and non-secret. Accepted values are `low`, `medium`, and `high`; default is `low`. It applies only to OpenAI Codex Responses API request `text.verbosity` as a provider output-style hint. It does not control reasoning effort, expose chain-of-thought, reveal encrypted reasoning, or guarantee exact output length.
- `openai_responses.text_verbosity` is optional and accepts `low`, `medium`, or `high`. Codex uses the shared value first and falls back to legacy `openai_codex.text_verbosity` otherwise. Custom Responses providers emit `text.verbosity` only when the shared value exists and both `custom_providers.<id>.use_responses_endpoint` and `supports_text_verbosity` are enabled; with no applicable value, the request field remains omitted. Verbosity affects visible detail, output size, latency, and cost; it does not control reasoning effort, hidden chain-of-thought, tool calls, or hard output-token limits.
- `fast.enabled` is optional, non-secret, and defaults to `false`. It is **global-only**: project values are ignored in both directions. `/fast` toggles the global value and preserves unknown top-level fields plus unknown keys in supported nested settings objects; unsupported nested fields may be normalized or dropped. It affects eligible primary turns, subagents, and manual or automatic blocking compaction when the provider capability makes Fast effective; session-title requests are excluded. Codex uses catalog-advertised tiers with its documented fallback, while custom providers require explicit nested `fast_mode` capability metadata. Unsupported providers or models do not request a Fast service tier.
- `$schema` is editor metadata ignored by the settings parser. It does not validate `auth.json`, replace runtime validation, or allow credential fields in settings.
- Legacy flat settings keys `provider`, `model`, `thinking_level`, `herdr`, and `disabled_skills` are still read for existing files. Canonical writes use `selected_model`, `integrations.herdr`, and `skills.disabled` and do not re-emit those legacy flat keys.
- MCP HTTP settings require HTTPS for remote servers and OAuth endpoints; HTTP is limited to `localhost`, `127.0.0.0/8`, and `[::1]`. MCP and OAuth HTTP clients reject redirects, and URL userinfo is invalid. Keep bearer tokens, API keys, and OAuth credentials in environment references or protected token storage, never settings.
- `instructions.additional_markdown_paths` is optional and non-secret. Each entry must be an absolute path to a readable UTF-8 `.md` file. Files append after `~/.magi-code/AGENTS.md` and active-working-directory `AGENTS.md` in configured order, and inherited subagents receive the same content. Invalid relative, non-markdown, missing, directory, unreadable, or non-UTF-8 entries fail locally before any provider request. Do not put API keys, OAuth tokens, bearer headers, account ids, or private auth output in configured instruction files.
- `instructions.subdir_discovery` defaults to `false`. Set `true` to load subdirectory `AGENTS.md` files when path-aware built-in tools touch paths: `read`, `view_image`, `hash_edit`, `write`, `list_files`, plus explicit-path `grep`, `find`, and `ast_grep`. Discovery walks upward from touched path nearest-first, stays inside active project root, stops before root `AGENTS.md`, is symlink-safe, caps files at 256KB, and injects each canonical file once per session as provider-visible transcript/activity context. Existing startup instruction paths and replayed `SubdirInstructionLoad` audit events seed dedupe. Excludes `bash`, browser, web/code search, MCP, skills, and subagents.
- `skills.additional_paths` is optional and non-secret. Each entry must be an absolute directory path containing direct `<skill-name>/SKILL.md` children or one-level `<folder>/<skill-name>/SKILL.md` grouped children. Relative entries are skipped and reported as skill-discovery diagnostics. Configured roots are discovered after legacy `~/.agents/skills` and `~/.magi-code/skills`, before active-repository `.agents/skills`; later configured roots override earlier configured roots for same-name skills. Skill discovery does not recurse beyond one grouping folder.
- `selected_model.thinking_level` is optional and non-secret. Parseable values are `default`, `low`, `medium`, `high`, `xhigh`, and `max`; the active provider/model determines which values are selectable/effective. `openai-codex/gpt-5.5` supports `default|low|medium|high|xhigh`; `zai/glm-5.2` supports `default|high|max`; existing `openai-codex` `gpt-5*` and `o*` models except `gpt-5.5` keep `default|low|medium|high`. Unsupported selected values clamp to `default`, which sends no explicit provider reasoning-effort parameter. Catalog `reasoning.efforts` metadata can provide exact custom-provider lists; legacy boolean reasoning metadata maps only to `default|low|medium|high`. This controls effort only; it does not expose chain-of-thought, hidden reasoning, encrypted reasoning, or raw provider payloads.
- `mcp_servers` is optional and non-secret. It supports stdio tool servers (`type`, `command`, optional `args`, non-secret `env`, `enabled`, `timeout`) and Streamable HTTP tool servers (`type: "http"`, `url`, optional `headers`, optional `oauth`, `enabled`, `timeout`). HTTP URLs must use HTTPS except `localhost`/loopback HTTP. Sensitive static HTTP headers (`Authorization`, `Proxy-Authorization`, names containing `token`, `secret`, or `api-key`) must use `{env:VAR_NAME}`; non-sensitive headers may use literals. OAuth config supports placeholder/public `client_id`, `scopes`, and optional `authorization_server`; tokens are stored under `$MC_HOME/mcp-tokens/<server>.json` after `magi-code mcp login <server>`, never in settings. OAuth is mutually exclusive with static `Authorization` / `Proxy-Authorization` headers. Header values and OAuth tokens are redacted in output. Server and tool name components are each non-empty and use only ASCII letters, digits, `_`, or `-`; neither may contain `__`. Server ids cannot end with `_`, but tool names may. Qualified names are exactly `mcp__<server>__<tool>` and limited to 64 UTF-8 bytes. Diagnose with `magi-code mcp list` and `magi-code mcp test <server>`. Client Credentials, Device Code, legacy SSE, WebSocket, resources, and prompts are not supported. See [MCP stdio and HTTP tools](mcp-stdio-tools.md).
- `custom_providers.<id>.models_dev_provider` is optional, non-secret `models.dev` provider namespace metadata. Explicit values override provider-id fallback. When omitted, magi-code uses the custom provider id (`custom_providers.<id>`) as the exact `models.dev` namespace; a custom provider id `openai` therefore uses namespace `openai`. Enrichment still requires an exact namespace and exact model id match in `models.dev`; magi-code does not infer namespaces from labels, hosts, model prefixes, or base URLs. If your provider id differs from the desired `models.dev` namespace, set `models_dev_provider` explicitly; for example, provider id `custom-openai` using the OpenAI API root needs `models_dev_provider: "openai"` to use OpenAI metadata. `limit.context`/`limit.input` can update context budget metadata; `limit.output` is stored as output-token metadata and never used as context budget.
- `custom_providers.<id>.extra_models` is optional, non-secret provider-local model ids appended to discovered `/models` results for catalog validation. Use it when a compatible provider accepts a model before listing it, for example `"extra_models": ["glm-5.2"]` under provider id `zai`. Entries are model ids only, not `provider/model` strings. Overrides augment discovered models, dedupe against live `/models`, participate in catalog cache invalidation, and do not replace the OpenAI-compatible `/models` parser.
- `custom_providers.<id>.use_responses_endpoint` is optional, non-secret, provider-local endpoint metadata. Omitted or `false` sends runtime requests to `{base_url}/chat/completions`; `true` sends runtime requests to `{base_url}/responses`. Model discovery still uses `{base_url}/models`. `base_url` remains an API root URL such as `/v1`, `/v4`, `/api`, or a bare HTTPS host, not an endpoint URL. `/login custom-provider` does not prompt for this field; edit `settings.json` to opt in. `openai-codex` is separate and unaffected.
- `custom_providers.<id>.fast_mode` is optional, non-secret, and explicit. Set `{"service_tier":"priority","models":["model-name"]}` to opt a custom provider into Fast for that exact model, or use `"models":["*"]` for all models; capability is never inferred from provider or model names. The service tier is trimmed of outer whitespace at load time. Model IDs are preserved exactly, are not trimmed, and must be 1–200 Unicode characters with no leading, trailing, or internal whitespace. `*` is valid only as the sole exact model entry. The generated schema uses `^\S{1,200}$` and raw `uniqueItems`, so exact duplicates are rejected by both schema and runtime; runtime additionally rejects control characters and secret-like values, which JSON Schema cannot express.
- `sessions.retention_days` is a non-secret unsigned day count. It defaults to `30`; `0` disables background cleanup. See [Sessions, context, and cache](sessions-context-cache.md) for cleanup scope and safety behavior.
- `custom_providers.<id>.supports_text_verbosity` is optional, non-secret, and defaults to `false`. Set it only when provider accepts OpenAI Responses `text.verbosity`; endpoint selection alone does not prove field support.
- `custom_providers.<id>.reasoning_protocol` is optional, non-secret, and defaults to `gpt-like` when omitted. This selects request-field dialect, not model capability. For `gpt-like`, exact non-empty catalog `reasoning_efforts` metadata wins; otherwise `supports_reasoning: true` exposes `default|low|medium|high`, while missing or false metadata exposes only `default`. `anthropic-like` keeps selectable levels intersected with `default|high|max` and emits enabled `thinking` fields for `high`/`max` with budgets clamped below output limits. Unsupported persisted levels clamp non-destructively to `default`; no endpoint, label, alias, base URL, or `extra_models` inference is used.
- `session_titles` is disabled by default. AI-generated friendly titles run only when `enabled: true` and both `provider` and `model` are explicit, non-blank strings; there is no fallback to the active assistant provider/model, CLI flags, or environment defaults. Disabled settings may retain provider/model for later reuse.
- `compaction` is optional and non-secret. Provider/model rules are shared by `/compact` and automatic compaction: absent fields inherit active assistant provider/model; when either override is present, both must be non-blank. Credentials stay in provider-keyed `auth.json` records or configured environment variables only.
- Automatic compaction is disabled when `compaction.auto` is absent or `compaction.auto.enabled` is false. To enable it, set `enabled: true` and at least one trigger: `threshold_percent` from `1` through `100` and/or `threshold_tokens` greater than `0`. An enabled object with neither trigger is invalid; both triggers are valid. With both set, whichever condition is reached first triggers, and the continuation policy uses the lower effective token cutoff. `threshold_percent` compares projected next-request tokens with active model maximum, not `context.max_tokens - context.reserve_tokens`; `threshold_tokens` is a fixed projected-token count.
- Automatic mode applies to eligible persisted primary and child sessions with context budgeting enabled and runs at clean completed-turn or settled tool-continuation boundaries before another provider request. At or above the configured trigger it reuses `/compact` physical history rotation and summary boundary. Child compaction rotates only that child's JSONL under `sessions/subagents/`, never the parent session. Pending primary steering replaces fallback continuation. Without steering, runtime durably records and submits literal lowercase `continue` as a `user_input` payload with `origin: "automatic_compaction"`; CLI and Mission Control label it `automatic`. Repeated same-run compaction requires new provider-visible growth and is capped at four attempts. Failure sends no fallback continuation.
- When enabled for a new persisted session, title generation starts best-effort in the background after the first durable user message. Titles are sanitized, capped at 50 characters, stored as append-only session metadata, and do not rename session IDs/files. This may incur separate provider network/cost.
- Mission Control displays a friendly title when present and falls back to the short session ID otherwise.
- `file_autocomplete_respects_gitignore` defaults to `true`. Mission Control `@filename` autocomplete stays cwd-scoped and bounded, includes dotfiles when they are not ignored, and excludes files matched by repository `.gitignore` patterns. Set it to `false` to include gitignored files in autocomplete candidates without changing file-tool permissions or attaching file contents.
- `integrations.herdr.enabled` is optional and disabled by default. Set `"integrations": { "herdr": { "enabled": true } }` to opt in to best-effort, local agent-state reporting when magi-code is already running inside Herdr. Runtime env must also provide `HERDR_ENV=1` and `HERDR_PANE_ID`; optional `HERDR_SOCKET_PATH` overrides the Unix socket path, otherwise magi-code uses `~/.config/herdr/herdr.sock`. The integration reports HERDR protocol state values (`idle`, `working`, and `blocked`), app-lifetime lifecycle messages/outcomes (`ready`, `thinking`, `running`, `done`, `cancelled`, and `needs attention`), and a separate final `release` operation, plus the selected session ID only, bounded/sanitized session-title metadata, and safe canonical/generic provider-tool labels plus direct `bash` progress; subagents are excluded. It never launches Herdr, changes stdout/stderr, or writes Herdr data into provider requests, prompts, tool payloads, or session replay. Socket/reporting failures are ignored and never fail agent execution. Native HERDR session recognition/restore is not supported yet; see [GitHub issue #366](https://github.com/magimetal/magi-code/issues/366).
- TachyonFX Mission Control effects and the supported `tui.effects` setting were removed by issue #128 / ADR-0040. `settings.json` currently has no documented Mission Control effects setting; any leftover nested `tui.effects` value from older files is historical and has no active user-facing behavior.
- `context.model_overrides` is optional and non-secret. Keys must exactly match the active `provider/model` string, for example `openai-codex/gpt-5.5` or `zai/glm-5.2`; magi-code does not trim, normalize, infer, or validate model existence from these keys. Matching overrides apply after global context settings and cached catalog context-window metadata, so explicit local settings win when upstream metadata is missing, stale, or wrong. Overrides can set `max_tokens`, `reserve_tokens`, and `keep_recent_tokens`; oversizing `max_tokens` only changes local budgeting and can still be rejected by the provider.
- `context.keep_recent_tokens` is legacy compatibility config. Active provider requests replay full structured session history and fail over budget instead of recent-slicing history.
- `ttsr.enabled` defaults to `false`. When enabled, `ttsr.rules` accepts up to 128 optional non-secret `{ "pattern", "reminder" }` objects. `pattern` must be non-empty valid regex; `reminder` must be non-empty. Rules inspect assistant text deltas and completed tool-call arguments during streaming; a match aborts the stream, records hidden local `ttsr_injection`, injects the reminder, and retries the turn. Built-in defaults cover destructive commands, secret exfiltration, credential routing, cwd widening, and force push. TTSR is mid-stream control, separate from hook phase-boundary execution.
- `tools.<tool>.absolute_paths` defaults to `true` for every built-in tool that accepts caller-controlled OS paths: `read`, `view_image`, `hash_edit`, `write`, `grep`, `find`, `list_files`, `repo_map`, `ast_grep`, `bash`, and `subagents`. `ffgrep` and `fffind` remain accepted dispatch aliases for `grep` and `find`; `parallel_subagents` is only the legacy settings-key alias for `tools.subagents`. For applicable tools, relative paths resolve from runtime cwd and cannot escape it; absolute paths may target locations outside cwd. Set one tool to `false` to keep its absolute paths cwd-bounded. Scheme-based `read` targets, browser-generated files, skill references, and MCP arguments use separate guards.
- `tools.web_extract.ax_path` is optional and non-secret. When set to a nonblank path, it is authoritative and magi-code does not fall back to `PATH`; when unset, magi-code searches `PATH`. Blank or whitespace-only values are invalid. Absolute paths are recommended; relative configured paths are accepted and resolved/canonicalized during provider-run setup. Compatibility is probed with `ax --version` and `ax --help`; accepted output must report a version in the range `>=0.1.25,<0.2.0`, identify `ax`, support source/stdin input, and list the required extraction options. Detection runs once per provider-run invocation, caching the resolved path and version for that invocation and inherited subagents; it does not copy, hash, or cryptographically pin the binary. Install ax separately using the official [ax project](https://ax.yusuke.run/) and [install guidance](https://ax.yusuke.run/#install); it is not bundled or a Cargo dependency, and magi-code never installs it or rewrites `curl`. `tools.disabled` accepts `web_extract`; if no compatible ax is available or the tool is disabled, the tool and all runtime routing mentions disappear.
- `tools.subagents.max_depth` defaults to `2`, allowing one nested subagent batch from a child and hiding the `subagents` provider schema at the limit. Accepted settings are bounded to `1` through `4`; set `1` to restore top-level-only subagents. Mission Control subagent task activity includes depth metadata for nested visibility.
- `subagents.schema_validation_max_retries` defaults to `2` and is bounded `0` through `5`. It controls retries after a child profile `output_schema` validation failure; validation details are returned to the child for repair, and valid output returns structured data to the parent.
- `tools.output_compression.enabled` defaults to `false`. Set it to `true` to send curated provider-visible summaries for recognized `bash` / `shell` commands: short/porcelain `git status`, supported patch-shaped `git diff` including only the strict `git -C <path> diff`, `git -C <path> --no-pager diff`, and `git --no-pager -C <path> diff` prefixes with one unquoted ASCII path token using only letters, digits, `/`, `.`, `_`, or `-` and not starting with `-`, plain `git log --oneline`, and human-readable `cargo check` / `cargo test` with optional strict `cargo +<toolchain> check/test` qualification. Qualified Git status/log and Cargo clippy/build forms are not recognized. Bare or long-form status, incompatible Git output forms (including diff output indicators), Git log patch/stat/format/decorate/parent/child forms, Cargo machine-readable formats, Cargo `-h`/`--help`, `--timings` and equal forms, `--future-incompat-report`, `--color=always` or split `--color always`, Cargo test `--list`, all libtest `--format` forms (split/equal, including after `--`), and Cargo test `--nocapture` / `--show-output` / `--no-capture` (including after `--`) pass through unchanged. Literal pipelines pass through; exact fd redirects remain supported. Commands containing quotes, backslash escapes, parameter/command/brace/tilde expansion, glob syntax, or other uncertain shell syntax pass through unchanged. Git diff validation stops at the first exact `--`, so later option-looking tokens are pathspecs. Compression changes only provider-visible output while raw local/session tool results stay preserved. See [Tool output compression](tool-output-compression.md).
- `tools.bash.shell_expansion` defaults to `true`, so the `bash` / `shell` tool permits normal shell expansion such as `$VAR`, `~`, command substitution, and brace expansion. Set it to `false` to restore the stricter cwd preflight that rejects `$`, `~`, backticks, `{`, and `}` before execution.
- `bash` / `shell` still runs through the host shell with configurable preflight and is not an OS sandbox; `tools.bash.absolute_paths` and `tools.bash.shell_expansion` only control pre-execution checks, not OS-level isolation.
- `hooks.show_in_tui` is optional, non-secret, and defaults to `false`. It only affects Mission Control display for already-enabled matching hook lifecycle rows: `true` shows hook running/success/failure activity rows; it does not make hooks execute when `hooks.enabled` is `false`, and it does not control provider context injection visibility.
- `hooks.injected_content` is optional, non-secret, and controls Mission Control visibility for provider context injection only. `show_in_transcript` and `show_in_activity_tree` both default to `false`; enable either surface gate to display provider context injection rows without changing provider injection behavior. `style` defaults to `content`, which shows redacted/truncated injected content; set `style: "metadata"` to hide injected content and show only label, status, item count, and byte count.
- `skills.disabled` is normally maintained by `/skills` in Mission Control TUI. It stores skill names only; skill files are not edited or deleted.
- `models.disabled` is normally maintained by `/models` in Mission Control TUI. It stores canonical `provider/model` ids only. Disabled models are marked and blocked in `/setmodel`; active model is not auto-switched, and CLI `--model` bypasses this list.
- `selected_primary_agent` is optional. Mission Control TUI writes a primary-agent profile id there, or `null` when cycling back to `None`.
- API-key values, OAuth tokens, refresh tokens, account ids, bearer headers, primary-agent prompt bodies, and auth metadata do not belong in `settings.json`. `auth.json` may contain non-secret internal `revision` and `provider_generations` metadata; it remains private and owner-only on Unix, and users must not edit that metadata.
- `tui.subagent_card_rows` controls the fixed activity-row area in live subagent cards and defaults to `5`. It must be between `1` and `50`.

## Settings, env vars, and auth records

| Environment variable | `settings.json` field | `auth.json` field/source | Classification |
| --- | --- | --- | --- |
| `MC_PROVIDER` | `selected_model.provider` | None | Non-secret runtime option. |
| `MC_MODEL` | `selected_model.model` | None | Non-secret runtime option. |
| `NO_COLOR` | `no_color` | None | Non-secret ANSI color option. Precedence: `--color` > `settings.no_color` > `NO_COLOR` > auto TTY. Does not disable Unicode marks or line editor. |
| `MC_HOME` | None | None | Bootstrap path selector for config/state location. Must be absolute when set; resolved paths are used in diagnostics. |
| OpenAI Responses text verbosity | `openai_responses.text_verbosity` (`"low"`, `"medium"`, or `"high"`); Codex fallback `openai_codex.text_verbosity` | None | Optional non-secret response text verbosity hint. Codex uses the shared value first, then the legacy fallback; custom Responses providers emit it only when the shared value and both Responses capability settings are enabled. An omitted applicable value leaves the request field omitted. |
| Fast mode | `fast.enabled` (`true` or `false`) | None | Optional non-secret **global-only** setting; defaults `false`. `/fast` writes global settings and preserves unknown top-level fields plus unknown keys in supported nested objects, including unknown sibling fields in `openai_responses`; unsupported nested fields may be normalized or dropped. Project values cannot override it. |
| Anthropic prompt-cache TTL | `anthropic_cache_ttl` (`"5m"` or `"1h"`) | None | Optional non-secret request-cache setting for `anthropic` only. Cache control is omitted when absent; cache writes can increase cost and savings are not guaranteed. |
| `MC_API_KEY` | None | Provider-keyed credential records where applicable. | Secret process credential; never store in settings. Not used for `openai-codex`. |
| Custom provider metadata namespace | `custom_providers.<id>.models_dev_provider` | `custom_providers.<id>` | Optional non-secret exact `models.dev` provider namespace for catalog enrichment; explicit values override provider-id fallback; never a credential. |
| Custom provider catalog override models | `custom_providers.<id>.extra_models` | None | Optional non-secret provider-local model ids appended to discovered `/models` results for validation; for example `glm-5.2` under `zai`. |
| Custom provider endpoint mode | `custom_providers.<id>.use_responses_endpoint` | None | Optional non-secret provider-local metadata. Omitted/false uses `{base_url}/chat/completions`; true uses `{base_url}/responses`; no `auth.json` source. |
| Custom provider key env var | `custom_providers.<id>.api_key_env_var` stores the variable name only. | None | Secret value is read only from the named environment variable at runtime. |
| MCP stdio server env | `mcp_servers.<id>.env` | None | Optional non-secret child-process environment values. The child receives `PATH` plus the Windows startup baseline, then the explicit configured overlay; never store API keys, OAuth tokens, bearer headers, or provider credentials here. |
| MCP HTTP header env reference | `mcp_servers.<id>.headers.<name>` stores `{env:VAR_NAME}` only. | None | Secret header value is read only from the named environment variable at runtime. Required for sensitive header names; all header values are redacted in diagnostics. |
| Session retention | `sessions.retention_days` | None | Non-secret local option. See [Sessions, context, and cache](sessions-context-cache.md). |
| MCP HTTP OAuth config | `mcp_servers.<id>.oauth.client_id`, `scopes`, `authorization_server` | `$MC_HOME/mcp-tokens/<id>.json` after `magi-code mcp login <id>` | Settings fields are non-secret placeholders/public ids only. Access tokens, refresh tokens, client secrets, auth codes, PKCE verifier/state values, and bearer headers never belong in settings. |
| `EXA_API_KEY` | None | None | Secret process credential for `web_search` and `code_search`. Never store in `settings.json`, `auth.json`, sessions, hooks, fixtures, or prompts. |
| Session-title provider/model | `session_titles.provider`, `session_titles.model` | Existing provider-keyed/custom-provider auth only. | Non-secret ids; used only when `session_titles.enabled` is `true`. No fallback to active assistant provider/model. |
| Compaction mode/triggers/provider/model | `compaction.auto.enabled`, one or both of `compaction.auto.threshold_percent` and `compaction.auto.threshold_tokens`, `compaction.provider`, `compaction.model` | Existing provider-keyed/custom-provider auth or configured provider environment variable only. | Auto mode is disabled when missing/default. Enabling requires at least one valid trigger: percentage `1`–`100` and/or positive fixed token threshold. If both are set, the first reached condition wins and the lower effective token cutoff drives continuation policy. Provider/model ids are shared by manual and automatic compaction; absent overrides inherit active assistant provider/model, while partial or blank overrides fail locally. |
| Thinking level selected in settings or Mission Control | `selected_model.thinking_level` | None | Optional non-secret reasoning-effort label: `default`, `low`, `medium`, `high`, `xhigh`, or `max`; active model clamps unsupported values to `default`. |
| Herdr agent-state reporting | `integrations.herdr.enabled` | None | Optional local integration. Requires `HERDR_ENV=1` and `HERDR_PANE_ID`; `HERDR_SOCKET_PATH` optionally selects Unix socket. Disabled by default and best-effort only. |
| Skill additional discovery roots | `skills.additional_paths` | None | Optional non-secret absolute directory paths containing direct `<skill-name>/SKILL.md` children or one-level `<folder>/<skill-name>/SKILL.md` grouped children; relative entries are skipped with diagnostics. |
| Configured markdown instructions | `instructions.additional_markdown_paths` | None | Optional non-secret absolute `.md` file paths appended after `AGENTS.md` in configured order and inherited by subagents. Invalid paths fail locally before provider requests. |
| Disabled skill names | `skills.disabled` | None | Optional non-secret skill-name list maintained by `/skills`; skill files are not edited or deleted. |
| Disabled model ids | `models.disabled` | None | Optional non-secret `provider/model` list maintained by `/models`; `/setmodel` marks and blocks these rows; CLI `--model` bypasses. |
| Per-model context budget overrides | `context.model_overrides.<provider/model>.max_tokens`, `reserve_tokens`, `keep_recent_tokens` | None | Optional non-secret local budget overrides. Exact `provider/model` key matches only; applied after cached catalog metadata; does not change provider-side model capability. |
| Token-triggered streaming reminders | `ttsr.enabled`, `ttsr.rules[]` | None | Optional non-secret mid-stream safety reminders. Defaults disabled; set `ttsr.enabled: true` to inspect assistant deltas or completed tool-call arguments, abort current stream on match, record hidden local `ttsr_injection`, inject reminder, and retry. |
| Bash shell expansion policy | `tools.bash.shell_expansion` | None | Optional non-secret tool setting. Defaults `true`; set `false` to reject `$`, `~`, backticks, `{`, and `}` in `bash` / `shell` commands before execution. |
| Optional external static-HTML extractor | `tools.web_extract.ax_path` | None | Optional non-secret path to a separately installed compatible `ax`; the configured path is authoritative when set and `PATH` is used only when it is unset; blank/whitespace-only values are invalid; absolute is recommended, and relative paths are accepted and canonicalized during provider-run setup. Compatibility uses version/help probes; detection runs once per provider-run invocation and caches the resolved path/version for that invocation and inherited subagents. It does not copy, hash, or cryptographically pin the binary. `tools.disabled` may disable `web_extract`. |
| Subagent max depth | `tools.subagents.max_depth` | None | Optional non-secret tool limit. Defaults `2`, bounded `1`–`4`; legacy `tools.parallel_subagents.max_depth` remains accepted as a settings-key alias. |
| Parallel subagent schema retries | `subagents.schema_validation_max_retries` | None | Optional non-secret retry limit for `output_schema` validation failures. Defaults `2`, bounded `0`–`5`; invalid child output receives validation details and retries until limit. |
| Tool output compression | `tools.output_compression.enabled` | None | Optional non-secret provider-visible compression flag. Defaults off; when true, recognized `bash` commands send curated summaries to provider while raw local/session tool results stay preserved. |
| Hook TUI visibility | `hooks.show_in_tui` | None | Optional non-secret display flag. Defaults off; only shows already-enabled hook lifecycle activity in Mission Control. Does not control provider context injection visibility. |
| Provider context injection UI visibility | `hooks.injected_content.show_in_transcript`, `hooks.injected_content.show_in_activity_tree`, `hooks.injected_content.style` | None | Optional non-secret Mission Control display settings. Surface gates default off; style defaults `content`, or `metadata` to hide injected content text. Does not enable provider context injection itself. |
| Primary-agent profile id selected in Mission Control | `selected_primary_agent` | None | Optional non-secret id only; prompt bodies and credentials are never stored in settings. |

Search tool setup uses environment only:

```sh
EXA_API_KEY=<EXA_API_KEY> magi-code --print "Use web_search for current Rust release notes, cite sources."
```

`EXA_API_KEY` is never a `settings.json` or `auth.json` field. Search tools never reuse `OPENAI_API_KEY`, `MC_API_KEY`, provider OAuth tokens, bearer headers, or custom-provider keys.

For `openai-codex`, durable credentials belong only in provider-keyed OAuth records in `~/.magi-code/auth.json`, for example:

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

## Related docs

- [Tool-call bash hooks](tool-call-hooks.md)
- [Provider authentication](provider-authentication.md)
- [Tool output compression](tool-output-compression.md)
- [Tools and safety model](tools-and-safety.md)

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
