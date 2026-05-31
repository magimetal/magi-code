# Instructions, prompts, skills, and primary agents

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Customize instruction discovery, runtime prompt fragments, primary-agent profiles, and skill discovery/autocomplete.

## Details

Instruction files are discovered from:

- `~/.mc/AGENTS.md`
- `AGENTS.md` in the active working directory

Instruction precedence:

```text
product/system defaults < ~/.mc/AGENTS.md < active-working-directory AGENTS.md < current user prompt
```

Runtime assistant prompt templates are assembled from markdown fragments before dynamic `AGENTS.md` content. Bundled assistant defaults live at `prompts/system.md`, `prompts/tools.md`, `prompts/skills.md`, and `prompts/subagents.md`; user overrides live at `~/.mc/prompts/<fragment>.md` or `$MC_HOME/prompts/<fragment>.md`. Supported variables are `{{TOOLS_LIST}}`, `{{SKILLS_LIST}}`, and `{{LIST_SUBAGENTS}}` in `subagents.md`.

`/compact` uses a dedicated bundled prompt at `prompts/compact.md` for summary instructions. Override it with `~/.mc/prompts/compact.md` or `$MC_HOME/prompts/compact.md`; keep session history out of the file because runtime code supplies replay items to the compaction request.

Primary-agent profiles live under `~/.mc/primary-agents/*.md` or `$MC_HOME/primary-agents/*.md`. The filename stem is the stable id and must use only ASCII letters, digits, `_`, or `-`. Each UTF-8 Markdown profile uses frontmatter with non-empty `name` and `description`, followed by a non-empty prompt body:

```md
---
name: TARS
description: Deadpan tactical engineering assistant.
---
You are TARS. Prioritize concise execution, risk control, and evidence-backed verification.
```

Mission Control restores a valid `selected_primary_agent` id from `~/.mc/settings.json` after profile discovery; otherwise it starts with `Agent: None` in the prompt border and records a sanitized diagnostic for invalid or unavailable saved ids. `Shift-Tab` cycles through `None` plus valid discovered profiles and persists each change immediately, storing only the selected id or `null` for no selection. The selected body is appended only to the main assistant system prompt. Subagent prompts are not affected by primary-agent selection.

Skills are discovered from these roots and layouts:

- `~/.mc/skills/<skill-name>/SKILL.md`
- `~/.mc/skills/<folder>/<skill-name>/SKILL.md`
- absolute `skills.additional_paths` entries from `~/.mc/settings.json`, each containing direct `<skill-name>/SKILL.md` children or one-level `<folder>/<skill-name>/SKILL.md` groups
- active-working-directory `.agents/skills/<skill-name>/SKILL.md`
- active-working-directory `.agents/skills/<folder>/<skill-name>/SKILL.md`
- `~/.agents/skills/<skill-name>/SKILL.md`
- `~/.agents/skills/<folder>/<skill-name>/SKILL.md`

Skill name is always the directory immediately containing `SKILL.md`; the optional grouping folder is only organizational. Discovery does not recurse beyond one grouping folder.

Active-working-directory skills override configured additional paths, `~/.mc` skills, and legacy `~/.agents` skills with the same name. Configured additional paths override `~/.mc` and legacy roots; later configured paths override earlier configured paths. Relative `skills.additional_paths` entries are skipped with diagnostics. Mission Control can autocomplete enabled skill names as literal `$skill-name` prompt tags anywhere in the editor; `/skills` changes are reflected in future suggestions. The built-in `skill` tool loads detailed skill content on demand by discovered skill name and optional skill-local reference path.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
