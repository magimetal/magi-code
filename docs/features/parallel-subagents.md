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

Hook behavior is inherited by default. Parent tool-call hooks can still match the top-level `parallel_subagents` tool call, and those parent hook lifecycle records persist in the parent session. Child subagent tool calls also inherit the same parent hook configuration when hooks are enabled and non-inert; inherited hooks run with each child task cwd and child tool/root constraints.

Child hook lifecycle and diagnostic records persist only in child session JSONL under `sessions/subagents/`. Parent `parallel_subagents` results, parent provider continuation, parent session replay, recent context, and context cache material exclude child hook internals. If a child run stops because a local hook policy failed, the parent aggregate uses generic sanitized failure text and the child session remains the durable diagnostic source.

When `hooks.show_in_tui=true`, Mission Control may show inherited child hook activity locally under the child task/tool activity. That live activity is display-only; it is not provider-visible and is not replayed through the parent result. No new subagent hook config schema or UI is added. Concurrent subagents may run inherited hook processes concurrently, so hook scripts must coordinate any shared external resources themselves.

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
