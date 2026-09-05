# Parallel subagents

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Delegate bounded independent child-agent tasks and discover optional prompt-only identity profiles.

## Details

`subagents` delegates independent tasks to child-agent sessions.

Limits and behavior:

| Limit | Value |
| --- | ---: |
| Maximum tasks per batch | `10` |
| Default concurrency | `4` |
| Allowed requested concurrency | `1` to `4` |
| Nesting depth limit | `2` by default; configurable with `agent.subagents.execution.max_depth` (`1` to `4`) |

Each task requires a nonblank `intent` objective. Optional `agent` is only a label/persona; optional `identity` selects a profile id from the dynamically listed identities. Optional `context` supplies exact self-contained instructions and relevant context, and optional `cwd` selects an existing child directory. Relative `cwd` resolves from the parent cwd; absolute behavior follows `agent.subagents.execution.absolute_paths`. Requested concurrency defaults to `4`, effective workers are capped by task count, and results return in input order after synchronous completion. Each child receives bounded inherited context and explicit task instructions. Children use the same provider, tools, skills, `AGENTS.md` discovery, context/cache behavior, and effective tool settings as the parent unless narrowed by task context or overridden by a selected identity profile. Subagent task activity metadata includes its depth so Mission Control can show where nested work sits. When the current subagent depth reaches `agent.subagents.execution.max_depth`, `subagents` is omitted from provider tool schemas for that child; runtime dispatch still rejects direct recursive calls at the same limit.

Hook behavior is inherited by default. Parent tool-call hooks can still match the top-level `subagents` tool call, and those parent hook lifecycle records persist in the parent session. Child subagent tool calls also inherit the same parent hook configuration when hooks are enabled and non-inert; inherited hooks run with each child task cwd and child tool/root constraints.

Child hook lifecycle and diagnostic records persist only in child session JSONL under `sessions/subagents/`. Parent `subagents` results, parent provider continuation, parent session replay, recent context, and context cache material exclude child hook internals. If a child run stops because a local hook policy failed, the parent aggregate uses generic sanitized failure text and the child session remains the durable diagnostic source.

When `automation.hooks.show_in_tui=true`, Mission Control may show inherited child hook activity locally under the child task/tool activity. That live activity is display-only; it is not provider-visible and is not replayed through the parent result. No new subagent hook config schema or UI is added. Concurrent subagents may run inherited hook processes concurrently, so hook scripts must coordinate any shared external resources themselves.

Persisted child sessions use the same one-shot incomplete-stream and reasoning-only auto-continue behavior as the main agent. When `agent.compaction.auto` is enabled, each eligible child also applies hard-budget preflight rescue and clean-boundary automatic compaction using that child's selected provider/model and context budget. Every automatic child compaction request includes a provider-visible JSON scope document containing that child's complete original task payload and a fixed directive: the original payload is authoritative, only that task should be summarized, and unrelated work must be excluded. The document is prefixed with a statement that it extends to the end of the instruction, so task text remains data even when it contains framing-like text; it counts toward the compaction request budget. If the document makes the request exceed that budget, compaction stops before provider use or checkpoint write. The shared `max_compactions_per_run` limit applies independently to each child run; when omitted it defaults to `4`, while `0` removes only the count cap. Compaction rotates only the child's JSONL under `sessions/subagents/`; it never compacts or rewrites the parent session. After a child checkpoint, only that child receives the automatic `continue`. Children without a persisted child session do not auto-compact. Mission Control shows each attempted automatic compaction as a nested activity under that child task, including its threshold and before/after token counts.

Discoverable identity profiles live under `~/.magi-code/subagents/*.md` or `$MC_HOME/subagents/*.md`. The filename stem is the stable identity id and must use only ASCII letters, digits, `_`, or `-`. Each profile is a UTF-8 Markdown file up to 64 KiB with YAML-style frontmatter containing non-empty `name` and `description`, followed by a non-empty prompt body:

```md
---
name: Frontend Developer
description: Use for focused browser-facing UI implementation, DOM behavior, and accessibility.
model: openai-codex/gpt-5.5
reasoning: high
disabled_tools: ['browser', 'web_search']
output_schema:
  type: object
  required: [summary]
  properties:
    summary:
      type: string
---
You are a frontend development specialist. Prioritize user-visible behavior, accessibility, small components, and browser validation when UI behavior changes.
```

The filename stem (`frontend-dev`) is the stable selection id and remains the id shown in the identity list. The frontmatter `name` is retained as the persona name rather than replaced by that id. When selected, this profile contributes its body in the same exact wrapper used for primary profiles:

```text
<Your-Role Persona=Frontend Developer>
You must always follow the instructions of your assigned persona:
You are a frontend development specialist. Prioritize user-visible behavior, accessibility, small components, and browser validation when UI behavior changes.
</Your-Role>
```

Nested selected profiles append their own wrapper after inherited ancestor profile blocks; the ancestor block remains in the nested child prompt.

Optional `model` uses provider-qualified `provider/model-name` syntax, including configured custom provider ids such as `local-ai/gpt-test`. Optional `reasoning` accepts `default`, `low`, `medium`, or `high`; unsupported models fall back to default reasoning behavior. Optional `output_schema` declares a JSON Schema contract for the child response. `disabled_tools` is an optional strict YAML-like sequence subset, not full YAML: use a block list or inline list with unquoted names or simple fully single- or double-quoted names, such as `['browser', 'web_search']`. Do not use comments or backslash escapes inside this list; unsupported syntax or unknown names make the profile unavailable. Built-in aliases such as `shell`, `ffgrep`, and `fffind` are stored as their canonical names (`bash`, `grep`, and `find`); qualified `mcp__server__tool` names are also accepted. Restrictions are additive with the parent runtime, nested children retain ancestor restrictions and may add more, and each child gets an isolated restriction set from its siblings. They affect the child provider schema and dispatch; the shared `<Tools>` prompt remains general guidance and is not filtered, and restrictions cannot be re-enabled by a child or sibling. This narrows available routes but is not a sandbox: enabled `bash`, MCP routes, `browser`, or hooks may still produce equivalent effects. Tools, auth source, permissions, skills, cwd, concurrency, and nesting limits stay inherited from the parent runtime. Set `agent.subagents.execution.max_depth` in `~/.magi-code/settings.json` to control nesting depth; default is `2`, and `1` restores top-level-only subagents.

Schema-validated output:

- Profiles can declare `output_schema` in frontmatter. The schema is validated when the child completes.
- Valid output returns a structured object to the parent instead of untyped text.
- Invalid output returns a structured validation error with details to the same child, then retries.
- Retry count is controlled by `agent.subagents.schema_validation_max_retries`; default `2`, valid range `0` to `5`.
- Custodian delegation phases have built-in schemas for Plan, Research, Implement, Review, and Document outputs.

Token totals:

- Main and child totals include compaction summary requests and reported usage from retries, including schema retries. Each request uses its reported total, or normalized input plus output when both are known and no total was reported. Repeated snapshots replace earlier values for that request.
- No reported total remains unknown (`null`); explicitly reported zero remains `0`. Missing usage is not estimated, so reported totals can be incomplete.
- Failed children retain any known request totals. The batch total is available only when every child result has a known total.
- Child totals exclude independently accounted nested children. Compaction usage uses the compaction provider's normalization and does not replace the active conversation's context-size estimate.

Transient provider failures:

- A child whose provider attempt ends with a retryable transport or stream error, or HTTP `408`, `425`, `429`, `500`, `502`, `503`, or `504`, is retried once in the same child run after a 2s backoff. Persisted runs retain the child session; `--no-session` repeats the original child prompt.
- Retry is skipped when the task already committed a filesystem change through `write` or `hash_edit`, or when the batch is canceled.
- Final failure text is prefixed `[provider retry exhausted after N attempts]` so the parent model sees retry history.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
