# Parallel subagents

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Delegate bounded independent child-agent tasks and discover optional prompt-only identity profiles.

## Details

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

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
