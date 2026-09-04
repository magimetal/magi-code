# Configuration

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Configure local runtime state, settings precedence, global-only Fast mode and appearance, non-secret options, selected-model defaults, session retention, manual and opt-in automatic compaction, its per-run limit, context limits, autocomplete, session titles, skill discovery roots, token-triggered streaming reminder rules, optional external `ax`-backed `web_extract`, and auth-record boundaries.

## Details

Runtime state lives under `~/.magi-code` by default. Set absolute `MC_HOME` to isolate runs for tests or separate profiles. Existing `~/.mc` auto-migrates on first launch only when `MC_HOME` is unset and `~/.magi-code` does not exist; if both directories exist, no migration occurs and `~/.magi-code` is used. Config/auth diagnostics name the resolved file under active `MC_HOME`.

### Settings schema and migration

Current settings use `schema_version: 2` and the canonical grouped paths shown in the examples below. During normal interactive, `--print`, or TUI agent startup, unversioned files and files with schema version 1 are migrated automatically to v2 and persistently rewritten. Early routes such as `--help` and `--version` may normalize old settings in memory without rewriting the file. This applies to the global settings file and an existing exact-cwd project settings file; migration does not search parent directories or create a project file. Unsupported schema versions fail locally and are not rewritten. Migration preserves unrelated fields where possible; canonical writes use v2 paths. Before a persistent pre-v2 migration replaces an existing file, it creates the adjacent `<original filename>.pre-v2.bak` backup (for example, `settings.json.pre-v2.bak`) with the exact original bytes and Unix rwx permission bits. Backups are never overwritten: an identical existing regular backup with matching Unix rwx permission bits is reused, while a different backup or a symlink/non-regular collision blocks replacement. On non-Unix platforms, backup mode is not compared. Migration is locked against other magi-code settings writes; users should not edit the same file concurrently during migration.

```sh
MC_HOME=/tmp/mc-local cargo run --bin magi-code -- --no-session
```

Important paths:

| Path | Purpose |
| --- | --- |
| `~/.magi-code/settings.json` | Non-secret settings grouped under `agent`, `providers`, `capabilities`, `knowledge`, `automation`, `sessions`, and `interface`, including selected model, output, retention, compaction, context, TUI autocomplete, Herdr, tools, model availability, MCP, session titles, TTSR, custom providers, instruction/skill discovery, primary-agent selection, and global Fast mode. Startup adds `$schema: "./state/settings.schema.json"` metadata when safe. |
| `.magi-code/settings.json` | Cwd-local project settings. Same schema as global `settings.json`; overrides global settings for current cwd only, except global-only `agent.fast` and `interface.appearance`. Hand-edit or commit per project. |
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

Each global or project `settings.json` file and the generated settings schema has a 1,048,576-byte limit. `auth.json` has the same limit. Startup and settings/auth updates reject oversized files with a path-specific error before parsing or rewriting them.

### Compaction configuration

Automatic compaction is disabled by default. Set `agent.compaction.auto.enabled` to `true` and configure `threshold_percent` (`1..=100`) and/or `threshold_tokens` (`> 0`); either threshold may trigger first, and both use the lower effective cutoff. `max_compactions_per_run` defaults to `4` when omitted, accepts `0..=255`, and `0` removes only the count cap. Compaction provider and model are both omitted to inherit the active selection, or both must be nonblank overrides. Automatic compaction is limited to persisted primary and child sessions at safe boundaries; child sessions are isolated. Checkpoint storage remains authoritative according to commit stage, and Mission Control displays the bounded sanitized summary in one compaction card/activity item.

### Global-only Fast mode

`agent.fast.enabled` is a non-secret boolean and defaults to `false`. It is **global-only**: it is read from and written to `$MC_HOME/settings.json` (or `~/.magi-code/settings.json`), and a cwd project `.magi-code/settings.json` value cannot override it in either direction. `interface.appearance` is also **global-only**. These are exceptions to normal scalar project precedence; other settings merge normally.

When enabled, Fast propagates to eligible primary turns, subagents, and manual or automatic blocking compaction. Session-title requests are excluded from Fast mode.

Settings mutations use one absolute 30 s deadline shared across the per-file in-process mutex and cross-process file-lock acquisition; it covers lock acquisition only, not filesystem work after both locks are acquired.

Configuration precedence:

1. CLI flags: `--provider`, `--model`, `--api-key`, `--color`.
2. Environment variables: `MC_PROVIDER`, `MC_MODEL`, `NO_COLOR`, `MC_API_KEY`.
3. Local `.magi-code/settings.json` in cwd for project-scoped non-secret overrides, except global-only `agent.fast` and `interface.appearance`.
4. Global `$MC_HOME/settings.json` or `~/.magi-code/settings.json` for non-secret settings and provider-keyed `$MC_HOME/auth.json` or `~/.magi-code/auth.json` for credentials.
5. Runtime defaults: provider `openai-codex`, model `gpt-5.5`, color auto by stdout TTY, and `interface.tui.autocomplete.respects_gitignore: true`.

Project-scoped settings:

- Path: `<cwd>/.magi-code/settings.json`.
- Schema: same as global `~/.magi-code/settings.json`.
- Lookup: cwd only; no parent-directory traversal.
- Creation: not auto-created at startup. Mission Control `/skills`, `/tools`, `/subagents`, and `/models` create it on first Project-scope mutation.
- Writes: most CLI/settings writes remain global-only. Mission Control `/skills`, `/tools`, `/subagents`, and `/models` use `[Tab]` to choose Global or Project scope and write only selected scope.
- Invalid JSON: startup fails and names the local file path.
- Merge: defaults load first, then global, then local, then env/CLI. Objects deep-merge recursively; arrays replace entirely; scalars replace, except global-only `agent.fast` and `interface.appearance`.
- Maps: `capabilities.mcp` and `providers.custom` union by key; same key uses local value.

Global plus local merge example:

Global `~/.magi-code/settings.json`:

```json
{
  "agent": {
    "model": { "provider": "openai-codex", "model": "gpt-5.5" },
    "fast": { "enabled": true },
    "subagents": { "disabled": ["reviewer"] }
  },
  "providers": {
    "openai_codex": { "text_verbosity": "low" },
    "custom": { "local-ai": { "label": "Local AI", "base_url": "http://localhost:11434/v1" } }
  },
  "capabilities": {
    "tools": { "bash": { "absolute_paths": true, "shell_expansion": true }, "disabled": ["write"] },
    "mcp": { "global_docs": { "type": "stdio", "command": "docs-mcp" } }
  },
  "knowledge": { "skills": { "disabled": ["slow-skill"] } }
}
```

Local `<cwd>/.magi-code/settings.json`:

```json
{
  "agent": {
    "model": { "model": "repo-model" },
    "fast": { "enabled": false },
    "subagents": { "disabled": [], "schema_validation_max_retries": 2 }
  },
  "providers": {
    "openai_codex": { "text_verbosity": "high" },
    "custom": { "local-ai": { "label": "Repo Local AI", "base_url": "http://127.0.0.1:11434/v1" } }
  },
  "capabilities": {
    "tools": { "bash": { "shell_expansion": false }, "disabled": [] },
    "mcp": { "repo_docs": { "type": "stdio", "command": "repo-mcp" } }
  },
  "knowledge": { "skills": { "disabled": [] } }
}
```

Effective settings: `agent.model.provider` stays `openai-codex`; `agent.model.model` becomes `repo-model`; `agent.fast.enabled` stays `true` from global settings even though the project sets `false`; `providers.openai_codex.text_verbosity` becomes `high`; `capabilities.tools.bash.absolute_paths` stays `true`; `capabilities.tools.bash.shell_expansion` becomes `false`; `capabilities.tools.disabled`, `knowledge.skills.disabled`, and `agent.subagents.disabled` become empty arrays for this cwd; `capabilities.mcp` contains `global_docs` and `repo_docs`; `providers.custom.local-ai` uses local value.

Provider-specific auth exceptions: `openai-codex` ignores API keys and requires provider-keyed OAuth; `anthropic` checks `ANTHROPIC_API_KEY` first, then provider-keyed `anthropic` API-key auth, rejects OAuth/no-auth, and does not use `--api-key`, `MC_API_KEY`, or OpenAI keys such as `OPENAI_API_KEY`.

### Example `~/.magi-code/settings.json`

```json
{
  "$schema": "./state/settings.schema.json",
  "schema_version": 2,
  "agent": {
    "model": {
      "provider": "openai-codex",
      "model": "gpt-5.5",
      "thinking_level": "default"
    },
    "fast": {
      "enabled": false
    },
    "primary_agent": "tars",
    "compaction": {
      "provider": "local-provider",
      "model": "small-summary-model",
      "auto": {
        "enabled": true,
        "max_compactions_per_run": 4,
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
        "openai-codex/gpt-5.5": {
          "max_tokens": 400000
        },
        "local-provider/small-summary-model": {
          "max_tokens": 256000,
          "reserve_tokens": 32768
        }
      }
    },
    "reminders": {
      "enabled": true,
      "rules": [
        {
          "pattern": "(?i)force push",
          "reminder": "Do not force-push unless explicitly requested in the current turn."
        }
      ]
    },
    "subagents": {
      "execution": {
        "absolute_paths": true,
        "max_depth": 2
      }
    }
  },
  "providers": {
    "openai_codex": {
      "text_verbosity": "low"
    },
    "openai_responses": {
      "text_verbosity": "medium"
    },
    "anthropic": {
      "cache_ttl": "5m"
    },
    "custom": {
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
        "request_headers": {
          "x-opencode-session": { "source": "conversation_id" }
        },
        "extra_models": [
          "provider-private-model"
        ]
      }
    },
    "catalog": {
      "disabled": [
        "openai-codex/example-model"
      ]
    }
  },
  "capabilities": {
    "tools": {
      "read": {
        "absolute_paths": true
      },
      "view_image": {
        "absolute_paths": true,
        "max_image_bytes": 5242880,
        "vision_model": {
          "provider": "local-provider",
          "model": "vision-model-id"
        }
      },
      "hash_edit": {
        "absolute_paths": true
      },
      "write": {
        "absolute_paths": true
      },
      "grep": {
        "absolute_paths": true
      },
      "bash": {
        "absolute_paths": true,
        "shell_expansion": true
      },
      "web_extract": {},
      "output_compression": {
        "enabled": false
      }
    },
    "mcp": {
      "filesystem": {
        "type": "stdio",
        "command": "node",
        "args": [
          "/path/to/server.js"
        ],
        "env": {
          "MCP_ROOT": "/tmp/mcp-root"
        },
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
          "scopes": [
            "read",
            "tools"
          ],
          "authorization_server": "https://auth.example.com"
        },
        "enabled": true,
        "timeout": 30
      }
    }
  },
  "knowledge": {
    "instructions": {
      "subdir_discovery": true,
      "additional_markdown_paths": [
        "/Users/example/.magi-code/prompt-packs/team-rules.md",
        "/Users/example/Dev/shared-instructions/review-checklist.md"
      ]
    },
    "skills": {
      "additional_paths": [
        "/Users/example/Dev/magi-skills/skills"
      ],
      "disabled": [
        "example-skill-name"
      ]
    }
  },
  "automation": {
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
          "include_tools": [
            "bash",
            "write"
          ]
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
    "integrations": {
      "herdr": {
        "enabled": false
      }
    }
  },
  "sessions": {
    "retention_days": 30,
    "titles": {
      "enabled": false,
      "provider": "local-provider",
      "model": "small-title-model"
    }
  },
  "interface": {
    "no_color": false,
    "tui": {
      "subagent_card_rows": 16,
      "autocomplete": {
        "respects_gitignore": true
      }
    }
  }
}
```

Custom providers may set `request_headers` on inference requests. Each key is an HTTP header name and currently supports `{ "source": "conversation_id" }`. The resolved value is an opaque ID that stays stable across turns, tool continuations, retries, compaction, and resumed persisted sessions. Requests without a persisted session receive a provider-instance ID. These headers are not sent to the model catalog endpoint. Transport-owned names such as `authorization`, `content-type`, `accept`, and `user-agent` are rejected, names are compared case-insensitively, and at most 32 entries are allowed. Header values cannot be stored directly in settings; credentials remain in provider API-key environment variables or auth records.

For OpenCode Go, configure `"x-opencode-session": { "source": "conversation_id" }` as shown above.

Notes:

- Startup generates `$MC_HOME/state/settings.schema.json` (or `~/.magi-code/state/settings.schema.json` when `MC_HOME` is unset) from Rust settings structs and adds `$schema: "./state/settings.schema.json"` to `settings.json` when the file is missing or already valid. Existing custom `$schema` values and unknown top-level fields are preserved. Settings mutations preserve existing unknown fields in supported nested settings objects when those fields are not changed. Malformed JSON, non-object JSON, serde-invalid settings, or custom-provider-invalid settings are not rewritten; runtime validation remains authoritative.
- `interface.no_color` disables ANSI color when `--color` is absent. Color precedence is `--color <auto|always|never>` > `interface.no_color` > `NO_COLOR` > auto stdout TTY detection. `NO_COLOR` is color-only; it does not disable Unicode marks or the line editor.
- `providers.openai_codex.text_verbosity` is optional and non-secret. Accepted values are `low`, `medium`, and `high`; default is `low`. It applies only to OpenAI Codex Responses API request `text.verbosity` as a provider output-style hint. It does not control reasoning effort, expose chain-of-thought, reveal encrypted reasoning, or guarantee exact output length.
- `providers.openai_responses.text_verbosity` is optional and accepts `low`, `medium`, or `high`. It overrides legacy `providers.openai_codex.text_verbosity` for Codex; legacy remains the Codex fallback. Custom Responses providers emit `text.verbosity` only when this shared value exists and `providers.custom.<id>.use_responses_endpoint` plus `supports_text_verbosity` are true. Otherwise the field stays omitted. Verbosity affects visible detail, output size, latency, and cost; it does not control reasoning effort, hidden chain-of-thought, tool calls, or hard output-token limits.
- `agent.fast.enabled` is optional, non-secret, and defaults to `false`. It is **global-only**: project values are ignored in both directions. `/fast` toggles the global value, preserves unrelated and unknown settings fields, and affects eligible primary turns, subagents, and manual or automatic blocking compaction when the provider capability makes Fast effective; session-title requests are excluded. Codex uses catalog-advertised tiers with its documented fallback, while custom providers require explicit nested `fast_mode` capability metadata. Unsupported providers or models do not request a Fast service tier.
- `$schema` is editor metadata ignored by the settings parser. It does not validate `auth.json`, replace runtime validation, or allow credential fields in settings.
- Legacy flat settings keys `provider`, `model`, `thinking_level`, `herdr`, and `disabled_skills` are still read for existing files. Canonical writes use `agent.model`, `automation.integrations.herdr`, and `knowledge.skills.disabled` and do not re-emit those legacy flat keys.
- MCP HTTP settings require HTTPS for remote servers and OAuth endpoints; HTTP is limited to `localhost`, `127.0.0.0/8`, and `[::1]`. MCP and OAuth HTTP clients reject redirects, and URL userinfo is invalid. Keep bearer tokens, API keys, and OAuth credentials in environment references or protected token storage, never settings.
- `knowledge.instructions.additional_markdown_paths` is optional and non-secret. Each entry must be an absolute path to a readable UTF-8 `.md` file. Files append after `~/.magi-code/AGENTS.md` and active-working-directory `AGENTS.md` in configured order, and inherited subagents receive the same content. Invalid relative, non-markdown, missing, directory, unreadable, or non-UTF-8 entries fail locally before any provider request. Do not put API keys, OAuth tokens, bearer headers, account ids, or private auth output in configured instruction files.
- `knowledge.instructions.subdir_discovery` defaults to `false`. Set `true` to load subdirectory `AGENTS.md` files when path-aware built-in tools touch paths: `read`, `view_image`, `hash_edit`, `write`, `list_files`, plus explicit-path `grep`, `find`, and `ast_grep`. Discovery walks upward from touched path nearest-first, stays inside active project root, stops before root `AGENTS.md`, is symlink-safe, caps files at 256KB, and injects each canonical file once per session as provider-visible transcript/activity context. Existing startup instruction paths and replayed `SubdirInstructionLoad` audit events seed dedupe. Excludes `bash`, browser, web/code search, MCP, skills, and subagents.
- `knowledge.skills.additional_paths` is optional and non-secret. Each entry must be an absolute directory path containing direct `<skill-name>/SKILL.md` children or one-level `<folder>/<skill-name>/SKILL.md` grouped children. Relative entries are skipped and reported as skill-discovery diagnostics. Configured roots are discovered after legacy `~/.agents/skills` and `~/.magi-code/skills`, before active-repository `.agents/skills`; later configured roots override earlier configured roots for same-name skills. Skill discovery does not recurse beyond one grouping folder.
- `agent.model.thinking_level` is optional and non-secret. Parseable values are `default`, `low`, `medium`, `high`, `xhigh`, and `max`; the active provider/model determines which values are selectable/effective. `openai-codex/gpt-5.5` supports `default|low|medium|high|xhigh`; `zai/glm-5.2` supports `default|high|max`; existing `openai-codex` `gpt-5*` and `o*` models except `gpt-5.5` keep `default|low|medium|high`. Unsupported selected values clamp to `default`, which sends no explicit provider reasoning-effort parameter. Catalog `reasoning.efforts` metadata can provide exact custom-provider lists; legacy boolean reasoning metadata maps only to `default|low|medium|high`. This controls effort only; it does not expose chain-of-thought, hidden reasoning, encrypted reasoning, or raw provider payloads.
- `capabilities.mcp` is optional and non-secret. It supports stdio tool servers (`type`, `command`, optional `args`, non-secret `env`, `enabled`, `timeout`) and Streamable HTTP tool servers (`type: "http"`, `url`, optional `headers`, optional `oauth`, `enabled`, `timeout`). HTTP URLs must use HTTPS except `localhost`/loopback HTTP. Sensitive static HTTP headers (`Authorization`, `Proxy-Authorization`, names containing `token`, `secret`, or `api-key`) must use `{env:VAR_NAME}`; non-sensitive headers may use literals. OAuth config supports placeholder/public `client_id`, `scopes`, and optional `authorization_server`; tokens are stored under `$MC_HOME/mcp-tokens/<server>.json` after `magi-code mcp login <server>`, never in settings. OAuth is mutually exclusive with static `Authorization` / `Proxy-Authorization` headers. Header values and OAuth tokens are redacted in output. Server and tool name components are each non-empty and use only ASCII letters, digits, `_`, or `-`; neither may contain `__`. Server ids cannot end with `_`, but tool names may. Qualified names are exactly `mcp__<server>__<tool>` and limited to 64 UTF-8 bytes. Diagnose with `magi-code mcp list` and `magi-code mcp test <server>`. Client Credentials, Device Code, legacy SSE, WebSocket, resources, and prompts are not supported. See [MCP stdio and HTTP tools](mcp-stdio-tools.md).
- `providers.custom.<id>.models_dev_provider` is optional, non-secret `models.dev` provider namespace metadata. Explicit values override provider-id fallback. When omitted, magi-code uses the custom provider id (`providers.custom.<id>`) as the exact `models.dev` namespace, and enrichment still requires an exact namespace and exact model id match. It does not infer namespaces from labels, hosts, model prefixes, or base URLs.
- `providers.custom.<id>.extra_models` is optional, non-secret provider-local model ids appended to discovered `/models` results for catalog validation. Use it when a compatible provider accepts a model before listing it, for example `"extra_models": ["glm-5.2"]` under provider id `zai`. Entries are model ids only, not `provider/model` strings. Overrides augment discovered models, dedupe against live `/models`, participate in catalog cache invalidation, and do not replace the OpenAI-compatible `/models` parser.
- `providers.custom.<id>.use_responses_endpoint` is optional, non-secret, provider-local endpoint metadata. Omitted or `false` sends runtime requests to `{base_url}/chat/completions`; `true` sends runtime requests to `{base_url}/responses`. Model discovery still uses `{base_url}/models`. `base_url` remains an API root URL such as `/v1`, `/v4`, `/api`, or a bare HTTPS host, not an endpoint URL. `/login custom-provider` does not prompt for this field; edit `settings.json` to opt in. `openai-codex` is separate and unaffected.
- `providers.custom.<id>.fast_mode` is optional, non-secret, and explicit. Set `{ "service_tier": "priority", "models": ["model-name"] }` to opt a custom provider into Fast for that exact model, or use `"models": ["*"]` for all models; capability is never inferred from provider or model names. The service tier is trimmed of outer whitespace at load time. Model IDs are preserved exactly, are not trimmed, and must be 1–200 Unicode characters with no leading, trailing, or internal whitespace. `*` is valid only as the sole exact model entry. The generated schema uses `^\S{1,200}$` and raw `uniqueItems`, so exact duplicates are rejected by both schema and runtime; runtime additionally rejects control characters and secret-like values, which JSON Schema cannot express.
- `sessions.retention_days` is a non-secret unsigned day count. It defaults to `30`; `0` disables background cleanup. See [Sessions, context, and cache](sessions-context-cache.md) for cleanup scope and safety behavior.
- `providers.custom.<id>.supports_text_verbosity` is optional, non-secret, and defaults to `false`. Set it only when provider accepts OpenAI Responses `text.verbosity`; endpoint selection alone does not prove field support.
- `providers.custom.<id>.reasoning_protocol` is optional, non-secret, and defaults to `gpt-like` when omitted. This selects request-field dialect, not model capability. For `gpt-like`, exact non-empty catalog `reasoning_efforts` metadata wins; otherwise `supports_reasoning: true` exposes `default|low|medium|high`, while missing or false metadata exposes only `default`. `anthropic-like` keeps selectable levels intersected with `default|high|max` and emits enabled `thinking` fields for `high`/`max` with budgets clamped below output limits. Unsupported persisted levels clamp non-destructively to `default`; no endpoint, label, alias, base URL, or `extra_models` inference is used.
- `sessions.titles` is disabled by default. AI-generated friendly titles run only when `enabled: true` and both `provider` and `model` are explicit, non-blank strings; there is no fallback to the active assistant provider/model, CLI flags, or environment defaults. Disabled settings may retain provider/model for later reuse.
- `agent.compaction` is optional and non-secret. Provider/model rules are shared by `/compact` and automatic compaction: absent fields inherit active assistant provider/model; when either override is present, both must be non-blank. Credentials stay in provider-keyed `auth.json` records or configured environment variables only.
- Automatic compaction is disabled when `agent.compaction.auto` is absent or `agent.compaction.auto.enabled` is false. To enable it, set `enabled: true` and at least one trigger: `threshold_percent` from `1` through `100` and/or `threshold_tokens` greater than `0`. `max_compactions_per_run` is optional: omission defaults to `4`, `0` removes only the per-run compaction-count cap (existing provider, tool, context, and cancellation bounds still apply), and `1` through `255` set a finite limit for automatic compactions in one primary or child run. An enabled object with neither trigger is invalid; both triggers are valid. With both triggers set, whichever condition is reached first triggers, and the continuation policy uses the lower effective token cutoff. `threshold_percent` compares projected next-request tokens with active model maximum, not `agent.context.max_tokens - agent.context.reserve_tokens`; `threshold_tokens` is a fixed projected-token count.
- Automatic mode applies to eligible persisted primary and child sessions with context budgeting enabled and runs at clean completed-turn or settled tool-continuation boundaries before another provider request. At or above the configured trigger it reuses `/compact` physical history rotation and summary boundary. Child compaction rotates only that child's JSONL under `sessions/subagents/`, never the parent session. Pending primary steering replaces fallback continuation. Without steering, runtime durably records and submits literal lowercase `continue` as a `user_input` payload with `origin: "automatic_compaction"`; CLI and Mission Control label it `automatic`. Repeated same-run compaction requires new provider-visible growth and stops at the configured finite limit. Setting `0` removes only the per-run compaction-count cap; existing provider, tool, context, and cancellation bounds still apply. A hard-budget preflight compaction counts toward a finite limit. Failure sends no fallback continuation.
- When enabled for a new persisted session, title generation starts best-effort in the background after the first durable user message. Titles are sanitized, capped at 50 characters, stored as append-only session metadata, and do not rename session IDs/files. This may incur separate provider network/cost.
- Mission Control displays a friendly title when present and falls back to the short session ID otherwise.
- `interface.tui.autocomplete.respects_gitignore` defaults to `true`. Mission Control `@filename` autocomplete stays cwd-scoped and bounded, includes dotfiles when they are not ignored, and excludes files matched by repository `.gitignore` patterns. Set it to `false` to include gitignored files in autocomplete candidates without changing file-tool permissions or attaching file contents.
- `automation.integrations.herdr.enabled` is optional and disabled by default. Set `"automation": { "integrations": { "herdr": { "enabled": true } } }` to opt in to best-effort, local agent-state reporting when magi-code is already running inside Herdr. Runtime env must also provide `HERDR_ENV=1` and `HERDR_PANE_ID`; optional `HERDR_SOCKET_PATH` overrides the Unix socket path, otherwise magi-code uses `~/.config/herdr/herdr.sock`. The integration reports HERDR protocol state values (`idle`, `working`, and `blocked`), app-lifetime lifecycle messages/outcomes (`ready`, `thinking`, `running`, `done`, `cancelled`, and `needs attention`), and a separate final `release` operation, plus the selected session ID only, bounded/sanitized session-title metadata, and safe canonical/generic provider-tool labels plus direct `bash` progress; subagents are excluded. It never launches Herdr, changes stdout/stderr, or writes Herdr data into provider requests, prompts, tool payloads, or session replay. Socket/reporting failures are ignored and never fail agent execution. Native HERDR session recognition/restore is not supported yet; see [GitHub issue #366](https://github.com/magimetal/magi-code/issues/366).
- TachyonFX Mission Control effects and the supported `tui.effects` setting were removed by issue #128 / ADR-0040. `settings.json` currently has no documented Mission Control effects setting; any leftover nested `tui.effects` value from older files is historical and has no active user-facing behavior.
- `agent.context.model_overrides` is optional and non-secret. Keys must exactly match the active `provider/model` string, for example `openai-codex/gpt-5.5` or `zai/glm-5.2`; magi-code does not trim, normalize, infer, or validate model existence from these keys. Matching overrides apply after global context settings and cached catalog context-window metadata, so explicit local settings win when upstream metadata is missing, stale, or wrong. Overrides can set `max_tokens`, `reserve_tokens`, and `keep_recent_tokens`; oversizing `max_tokens` only changes local budgeting and can still be rejected by the provider.
- `agent.context.keep_recent_tokens` is legacy compatibility config. Active provider requests replay full structured session history and fail over budget instead of recent-slicing history.
- `agent.reminders.enabled` defaults to `false`. When enabled, `agent.reminders.rules` accepts up to 128 optional non-secret `{ "pattern", "reminder" }` objects. `pattern` must be non-empty valid regex; `reminder` must be non-empty. Rules inspect assistant text deltas and completed tool-call arguments during streaming; a match aborts the stream, records hidden local `ttsr_injection`, injects the reminder, and retries the turn. Built-in defaults cover destructive commands, secret exfiltration, credential routing, cwd widening, and force push. TTSR is mid-stream control, separate from hook phase-boundary execution.
- `capabilities.tools.<tool>.absolute_paths` defaults to `true` for every built-in tool that accepts caller-controlled OS paths: `read`, `view_image`, `hash_edit`, `write`, `grep`, `find`, `list_files`, `repo_map`, `ast_grep`, `bash`, and `subagents`. `ffgrep` and `fffind` remain accepted dispatch aliases for `grep` and `find`; `tools.subagents` and `tools.parallel_subagents` are only legacy settings-key aliases for `agent.subagents.execution`. For applicable tools, relative paths resolve from runtime cwd and cannot escape it; absolute paths may target locations outside cwd. Set one tool to `false` to keep its absolute paths cwd-bounded. Scheme-based `read` targets, browser-generated files, skill references, and MCP arguments use separate guards.
- `capabilities.tools.web_extract.ax_path` is optional and non-secret. When set to a nonblank path, it is authoritative and magi-code does not fall back to `PATH`; when unset, magi-code searches `PATH`. Blank or whitespace-only values are invalid. Absolute paths are recommended; relative configured paths are accepted and resolved/canonicalized during provider-run setup. Compatibility is probed with `ax --version` and `ax --help`; accepted output must report a version in the range `>=0.1.25,<0.2.0`, identify `ax`, support source/stdin input, and list the required extraction options. Detection runs once per provider-run invocation, caching the resolved path and version for that invocation and inherited subagents; it does not copy, hash, or cryptographically pin the binary. Install ax separately using the official [ax project](https://ax.yusuke.run/) and [install guidance](https://ax.yusuke.run/#install); it is not bundled or a Cargo dependency, and magi-code never installs it or rewrites `curl`. `capabilities.tools.disabled` accepts `web_extract`; if no compatible ax is available or the tool is disabled, the tool and all runtime routing mentions disappear.
- `agent.subagents.execution.max_depth` defaults to `2`, allowing one nested subagent batch from a child and hiding the `subagents` provider schema at the limit. Accepted settings are bounded to `1` through `4`; `agent.subagents.execution.absolute_paths` controls whether child cwd paths may be absolute.
- `agent.subagents.schema_validation_max_retries` defaults to `2` and is bounded `0` through `5`. It controls retries after a child profile `output_schema` validation failure; validation details are returned to the child for repair, and valid output returns structured data to the parent.
- `capabilities.tools.output_compression.enabled` defaults to `false`. Set it to `true` to send curated provider-visible summaries for recognized `bash` / `shell` commands: short/porcelain `git status`, supported patch-shaped `git diff` including only the strict `git -C <path> diff`, `git -C <path> --no-pager diff`, and `git --no-pager -C <path> diff` prefixes with one unquoted ASCII path token using only letters, digits, `/`, `.`, `_`, or `-` and not starting with `-`, plain `git log --oneline`, and human-readable `cargo check` / `cargo test` with optional strict `cargo +<toolchain> check/test` qualification. Qualified Git status/log and Cargo clippy/build forms are not recognized. Bare or long-form status, incompatible Git output forms (including diff output indicators), Git log patch/stat/format/decorate/parent/child forms, Cargo machine-readable formats, Cargo `-h`/`--help`, `--timings` and equal forms, `--future-incompat-report`, `--color=always` or split `--color always`, Cargo test `--list`, all libtest `--format` forms (split/equal, including after `--`), and Cargo test `--nocapture` / `--show-output` / `--no-capture` (including after `--`) pass through unchanged. Literal pipelines pass through; exact fd redirects remain supported. Commands containing quotes, backslash escapes, parameter/command/brace/tilde expansion, glob syntax, or other uncertain shell syntax pass through unchanged. Git diff validation stops at the first exact `--`, so later option-looking tokens are pathspecs. Compression changes only provider-visible output while raw local/session tool results stay preserved. See [Tool output compression](tool-output-compression.md).
- `capabilities.tools.bash.shell_expansion` defaults to `true`, so the `bash` / `shell` tool permits normal shell expansion such as `$VAR`, `~`, command substitution, and brace expansion. Set it to `false` to restore the stricter cwd preflight that rejects `$`, `~`, backticks, `{`, and `}` before execution.
- `bash` / `shell` still runs through the host shell with configurable preflight and is not an OS sandbox; `capabilities.tools.bash.absolute_paths` and `capabilities.tools.bash.shell_expansion` only control pre-execution checks, not OS-level isolation.
- `automation.hooks.show_in_tui` is optional, non-secret, and defaults to `false`. It only affects Mission Control display for already-enabled matching hook lifecycle rows: `true` shows hook running/success/failure activity rows; it does not make hooks execute when `automation.hooks.enabled` is `false`, and it does not control provider context injection visibility.
- `automation.hooks.injected_content` is optional, non-secret, and controls Mission Control visibility for provider context injection only. `show_in_transcript` and `show_in_activity_tree` both default to `false`; enable either surface gate to display provider context injection rows without changing provider injection behavior. `style` defaults to `content`, which shows redacted/truncated injected content; set `style: "metadata"` to hide injected content and show only label, status, item count, and byte count.
- `knowledge.skills.disabled` is normally maintained by `/skills` in Mission Control TUI. It stores skill names only; skill files are not edited or deleted.
- `providers.catalog.disabled` is normally maintained by `/models` in Mission Control TUI. It stores canonical `provider/model` ids only. Disabled models are marked and blocked in `/setmodel`; active model is not auto-switched, and CLI `--model` bypasses this list.
- `agent.primary_agent` is optional. Mission Control TUI writes a primary-agent profile id there, or `null` when cycling back to `None`.
- API-key values, OAuth tokens, refresh tokens, account ids, bearer headers, primary-agent prompt bodies, and auth metadata do not belong in `settings.json`. `auth.json` may contain non-secret internal `revision` and `provider_generations` metadata; it remains private and owner-only on Unix, and users must not edit that metadata.
- `interface.tui.subagent_card_rows` controls the fixed activity-row area in live subagent cards and defaults to `16`. It must be between `1` and `50`.

## Settings, env vars, and auth records

| Environment variable | `settings.json` field | `auth.json` field/source | Classification |
| --- | --- | --- | --- |
| `MC_PROVIDER` | `agent.model.provider` | None | Non-secret runtime option. |
| `MC_MODEL` | `agent.model.model` | None | Non-secret runtime option. |
| `NO_COLOR` | `interface.no_color` | None | Non-secret ANSI color option. Precedence: `--color` > `interface.no_color` > `NO_COLOR` > auto TTY. Does not disable Unicode marks or line editor. |
| `MC_HOME` | None | None | Bootstrap path selector for config/state location. Must be absolute when set; resolved paths are used in diagnostics. |
| OpenAI Codex text verbosity | `providers.openai_codex.text_verbosity` (`"low"`, `"medium"`, or `"high"`) | None | Optional non-secret legacy Codex response text verbosity hint. Defaults `low`; does not control reasoning effort or hidden chain-of-thought. |
| OpenAI Responses text verbosity | `providers.openai_responses.text_verbosity` (`"low"`, `"medium"`, or `"high"`) | None | Optional non-secret response text verbosity hint. Codex uses this shared value first, then the legacy Codex value; custom Responses providers emit it only when this value and both Responses capability settings are enabled. An omitted applicable value leaves the request field omitted. |
| Fast mode | `agent.fast.enabled` (`true` or `false`) | None | Optional non-secret **global-only** setting; defaults `false`. `/fast` writes global settings and preserves unrelated/unknown fields; project values cannot override it. |
| Anthropic prompt-cache TTL | `providers.anthropic.cache_ttl` (`"5m"` or `"1h"`) | None | Optional non-secret request-cache setting for `anthropic` only. Cache control is omitted when absent; cache writes can increase cost and savings are not guaranteed. |
| `MC_API_KEY` | None | Provider-keyed credential records where applicable. | Secret process credential; never store in settings. Not used for `openai-codex`. |
| Custom provider metadata namespace | `providers.custom.<id>.models_dev_provider` | `providers.custom.<id>` | Optional non-secret exact `models.dev` provider namespace for catalog enrichment; explicit values override provider-id fallback; never a credential. |
| Custom provider catalog override models | `providers.custom.<id>.extra_models` | None | Optional non-secret provider-local model ids appended to discovered `/models` results for validation; for example `glm-5.2` under `zai`. |
| Custom provider endpoint mode | `providers.custom.<id>.use_responses_endpoint` | None | Optional non-secret provider-local metadata. Omitted/false uses `{base_url}/chat/completions`; true uses `{base_url}/responses`; no `auth.json` source. |
| Custom provider key env var | `providers.custom.<id>.api_key_env_var` stores the variable name only. | None | Secret value is read only from the named environment variable at runtime. |
| MCP stdio server env | `capabilities.mcp.<id>.env` | None | Optional non-secret child-process environment values. The child receives `PATH` plus the Windows startup baseline, then the explicit configured overlay; never store API keys, OAuth tokens, bearer headers, or provider credentials here. |
| MCP HTTP header env reference | `capabilities.mcp.<id>.headers.<name>` stores `{env:VAR_NAME}` only. | None | Secret header value is read only from the named environment variable at runtime. Required for sensitive header names; all header values are redacted in diagnostics. |
| Session retention | `sessions.retention_days` | None | Non-secret local option. See [Sessions, context, and cache](sessions-context-cache.md). |
| MCP HTTP OAuth config | `capabilities.mcp.<id>.oauth.client_id`, `scopes`, `authorization_server` | `$MC_HOME/mcp-tokens/<id>.json` after `magi-code mcp login <id>` | Settings fields are non-secret placeholders/public ids only. Access tokens, refresh tokens, client secrets, auth codes, PKCE verifier/state values, and bearer headers never belong in settings. |
| `EXA_API_KEY` | None | None | Secret process credential for `web_search` and `code_search`. Never store in `settings.json`, `auth.json`, sessions, hooks, fixtures, or prompts. |
| Session-title provider/model | `sessions.titles.provider`, `sessions.titles.model` | Existing provider-keyed/custom-provider auth only. | Non-secret ids; used only when `sessions.titles.enabled` is `true`. No fallback to active assistant provider/model. |
| Compaction mode/triggers/provider/model/limit | `agent.compaction.auto.enabled`, one or both of `agent.compaction.auto.threshold_percent` and `agent.compaction.auto.threshold_tokens`, optional `agent.compaction.auto.max_compactions_per_run`, `agent.compaction.provider`, `agent.compaction.model` | Existing provider-keyed/custom-provider auth or configured provider environment variable only. | Auto mode is disabled when missing/default. Enabling requires at least one valid trigger: percentage `1`–`100` and/or positive fixed token threshold. The per-run limit defaults to `4` when omitted; `0` removes only the per-run compaction-count cap, while existing provider, tool, context, and cancellation bounds still apply; `1`–`255` are finite limits. A preflight compaction counts toward a finite limit. If both triggers are set, the first reached condition wins and the lower effective token cutoff drives continuation policy. Provider/model ids are shared by manual and automatic compaction; absent overrides inherit active assistant provider/model, while partial or blank overrides fail locally. |
| Thinking level selected in settings or Mission Control | `agent.model.thinking_level` | None | Optional non-secret reasoning-effort label: `default`, `low`, `medium`, `high`, `xhigh`, or `max`; active model clamps unsupported values to `default`. |
| Herdr agent-state reporting | `automation.integrations.herdr.enabled` | None | Optional local integration. Requires `HERDR_ENV=1` and `HERDR_PANE_ID`; `HERDR_SOCKET_PATH` optionally selects Unix socket. Disabled by default and best-effort only. |
| Skill additional discovery roots | `knowledge.skills.additional_paths` | None | Optional non-secret absolute directory paths containing direct `<skill-name>/SKILL.md` children or one-level `<folder>/<skill-name>/SKILL.md` grouped children; relative entries are skipped with diagnostics. |
| Configured markdown instructions | `knowledge.instructions.additional_markdown_paths` | None | Optional non-secret absolute `.md` file paths appended after `AGENTS.md` in configured order and inherited by subagents. Invalid paths fail locally before provider requests. |
| Disabled skill names | `knowledge.skills.disabled` | None | Optional non-secret skill-name list maintained by `/skills`; skill files are not edited or deleted. |
| Disabled model ids | `providers.catalog.disabled` | None | Optional non-secret `provider/model` list maintained by `/models`; `/setmodel` marks and blocks these rows; CLI `--model` bypasses. |
| Per-model context budget overrides | `agent.context.model_overrides.<provider/model>.max_tokens`, `reserve_tokens`, `keep_recent_tokens` | None | Optional non-secret local budget overrides. Exact `provider/model` key matches only; applied after cached catalog metadata; does not change provider-side model capability. |
| Token-triggered streaming reminders | `agent.reminders.enabled`, `agent.reminders.rules[]` | None | Optional non-secret mid-stream safety reminders. Defaults disabled; set `agent.reminders.enabled: true` to inspect assistant deltas or completed tool-call arguments, abort current stream on match, record hidden local `ttsr_injection`, inject reminder, and retry. |
| Bash shell expansion policy | `capabilities.tools.bash.shell_expansion` | None | Optional non-secret tool setting. Defaults `true`; set `false` to reject `$`, `~`, backticks, `{`, and `}` in `bash` / `shell` commands before execution. |
| Optional external static-HTML extractor | `capabilities.tools.web_extract.ax_path` | None | Optional non-secret path to a separately installed compatible `ax`; the configured path is authoritative when set and `PATH` is used only when it is unset; blank/whitespace-only values are invalid; absolute is recommended, and relative paths are accepted and canonicalized during provider-run setup. Compatibility uses version/help probes; detection runs once per provider-run invocation and caches the resolved path/version for that invocation and inherited subagents. It does not copy, hash, or cryptographically pin the binary. `capabilities.tools.disabled` may disable `web_extract`. |
| Subagent execution limits | `agent.subagents.execution.max_depth`, `agent.subagents.execution.absolute_paths` | None | Optional non-secret limits. Depth defaults `2`, bounded `1`–`4`; absolute child paths follow `absolute_paths`. |
| Parallel subagent schema retries | `agent.subagents.schema_validation_max_retries` | None | Optional non-secret retry limit for `output_schema` validation failures. Defaults `2`, bounded `0`–`5`; invalid child output receives validation details and retries until limit. |
| Tool output compression | `capabilities.tools.output_compression.enabled` | None | Optional non-secret provider-visible compression flag. Defaults off; when true, recognized `bash` commands send curated summaries to provider while raw local/session tool results stay preserved. |
| Hook TUI visibility | `automation.hooks.show_in_tui` | None | Optional non-secret display flag. Defaults off; only shows already-enabled hook lifecycle activity in Mission Control. Does not control provider context injection visibility. |
| Provider context injection UI visibility | `automation.hooks.injected_content.show_in_transcript`, `automation.hooks.injected_content.show_in_activity_tree`, `automation.hooks.injected_content.style` | None | Optional non-secret Mission Control display settings. Surface gates default off; style defaults `content`, or `metadata` to hide injected content text. Does not enable provider context injection itself. |
| Primary-agent profile id selected in Mission Control | `agent.primary_agent` | None | Optional non-secret id only; prompt bodies and credentials are never stored in settings. |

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
