# Instructions, prompts, skills, and primary agents

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Customize instruction discovery, runtime prompt fragments, primary-agent profiles, and skill discovery/autocomplete.

## Details

Instruction files are discovered from:

- `~/.magi-code/AGENTS.md`
- `AGENTS.md` in the active working directory
- absolute UTF-8 `.md` files listed in `settings.json` at `knowledge.instructions.additional_markdown_paths`
- opt-in runtime subdirectory `AGENTS.md` discovery when `knowledge.instructions.subdir_discovery: true`

Configured additional markdown files append after both startup `AGENTS.md` files, preserve settings array order, and are inherited by subagents. Entries must be absolute paths to readable `.md` files; relative paths, directories, non-markdown files, missing files, unreadable files, and invalid UTF-8 fail locally before provider requests. Do not put API keys, OAuth tokens, bearer headers, account ids, or private auth output in configured instruction files.

Provider-visible local markdown reads are bounded at 256 KiB per startup instruction or prompt template, 64 KiB per profile, 1 MiB per skill, and 256 KiB per runtime subdirectory instruction. Startup user, repository, and configured instruction files also share a 1 MiB aggregate byte budget. Reads reject oversize and invalid UTF-8 content without loading unbounded file bodies. Profile and skill files reject direct symlinks; instruction and template files preserve their existing caller-selected symlink behavior.

When `knowledge.instructions.subdir_discovery` is true, path-aware built-in tools (`read`, `view_image`, `hash_edit`, `write`, `list_files`, plus explicit-path `grep`, `find`, and `ast_grep`) load newly discovered subdirectory `AGENTS.md` files after tool touches. Discovery walks upward from touched path nearest-first, stays inside active project root, stops before root `AGENTS.md`, is symlink-safe, caps files at 256KB, and injects each canonical file once per session as provider-visible transcript/activity context. Excludes `bash`, browser, web/code search, MCP, skills, and subagents.

Startup instruction precedence:

```text
product/system defaults < ~/.magi-code/AGENTS.md < active-working-directory AGENTS.md < knowledge.instructions.additional_markdown_paths[] < current user prompt
```

Runtime assistant prompt templates are assembled from markdown fragments before dynamic `AGENTS.md` content. Bundled assistant defaults live at `prompts/system.md`, `prompts/tools.md`, `prompts/skills.md`, and `prompts/subagents.md`; user overrides live at `~/.magi-code/prompts/<fragment>.md` or `$MC_HOME/prompts/<fragment>.md`.

Supported template variables are exact and case-sensitive. Whitespace inside braces is invalid: use `{{has_ripgrep}}`, not `{{ has_ripgrep }}`. Unknown or malformed variables fail fast and name the fragment plus offending token.

| Variable | Valid fragments | Rendered meaning |
| --- | --- | --- |
| `{{has_ripgrep}}` | `system.md`, `tools.md`, `skills.md`, `compact.md` | `ripgrep is available` or `ripgrep is not available`, detected by a direct bounded local `rg --version` check. |
| `{{operating_system}}` | `system.md`, `tools.md`, `skills.md`, `compact.md` | Friendly runtime OS name such as `macOS`, `Linux`, `Windows`, or `the operating system is <target_os>` for other Rust target OS values. |
| `{{terminal_environment}}` | `system.md`, `tools.md`, `skills.md`, `compact.md` | Bounded terminal summary from allowlisted non-secret indicators only: `TERM_PROGRAM`, `TERM`, and `COLORTERM`; falls back to `terminal environment is unspecified`. |
| `{{SKILLS_LIST}}` | `system.md`, `tools.md`, `skills.md` | Generated enabled skill list as `- skill-name`, or `- skill-name: description` when skill frontmatter has a non-empty `description` after trimming; renders `- none` when no skills are enabled. |
| `{{LIST_SUBAGENTS}}` | `subagents.md` only | Generated subagent identity metadata without profile prompt bodies. |
`{{TOOLS_LIST}}` is unsupported. A custom prompt fragment containing it fails fast as an unsupported variable.

Runtime facts are local and bounded. They do not call providers or the network, read credential files, or expose arbitrary environment variables.

Built-in tool descriptions live in bundled markdown files at `prompts/tools/<tool>.md`. These files are compiled into the binary, not loaded from `$MC_HOME` at runtime. Edits affect provider-visible tool schema descriptions only; the normal `<Tools>` prompt contains guidance and does not enumerate tool definitions.

`/compact` uses a dedicated bundled prompt at `prompts/compact.md` for summary instructions. Override it with `~/.magi-code/prompts/compact.md` or `$MC_HOME/prompts/compact.md`; keep session history out of the file because runtime code supplies replay items to the compaction request.

Primary-agent profiles live under `~/.magi-code/primary-agents/*.md` or `$MC_HOME/primary-agents/*.md`. The filename stem is the stable id and must use only ASCII letters, digits, `_`, or `-`. Each UTF-8 Markdown profile uses frontmatter with non-empty `name` and `description`, followed by a non-empty prompt body:

```md
---
name: TARS
description: Deadpan tactical engineering assistant.
---
You are TARS. Prioritize concise execution, risk control, and evidence-backed verification.
```

Mission Control restores a valid `agent.primary_agent` id from `~/.magi-code/settings.json` after profile discovery; otherwise it starts with `Agent: None` in the prompt border and records a sanitized diagnostic for invalid or unavailable saved ids. `Shift-Tab` cycles through `None` plus valid discovered profiles and persists each change immediately, storing only the selected id or `null` for no selection. The selected body is appended only to the main assistant system prompt. Subagent prompts are not affected by primary-agent selection.

The selected primary-agent body is appended in this exact form (with the profile name and trimmed body substituted):

```text
<Your-Role Persona=TARS>
You must always follow the instructions of your assigned persona:
You are TARS. Prioritize concise execution, risk control, and evidence-backed verification.
</Your-Role>
```

Skills are discovered from these roots and layouts:

- `~/.magi-code/skills/<skill-name>/SKILL.md`
- `~/.magi-code/skills/<folder>/<skill-name>/SKILL.md`
- absolute `knowledge.skills.additional_paths` entries from `~/.magi-code/settings.json`, each containing direct `<skill-name>/SKILL.md` children or one-level `<folder>/<skill-name>/SKILL.md` groups
- active-working-directory `.agents/skills/<skill-name>/SKILL.md`
- active-working-directory `.agents/skills/<folder>/<skill-name>/SKILL.md`
- `~/.agents/skills/<skill-name>/SKILL.md`
- `~/.agents/skills/<folder>/<skill-name>/SKILL.md`

Skill name is always the directory immediately containing `SKILL.md`; the optional grouping folder is only organizational. Discovery does not recurse beyond one grouping folder.

The canonical skill identity—and the `$skill-name` autocomplete tag—comes from that directory name. A frontmatter `name` value does not override it. Frontmatter `description` remains provider-list metadata used for `{{SKILLS_LIST}}`; it does not affect autocomplete insertion.

Active-working-directory skills override configured additional paths, `~/.magi-code` skills, and legacy `~/.agents` skills with the same name. Configured additional paths override `~/.magi-code` and legacy roots; later configured paths override earlier configured paths. Relative `knowledge.skills.additional_paths` entries are skipped with diagnostics. Discovery retains only each selected path and parsed frontmatter; it does not retain skill bodies. Mission Control can autocomplete enabled skill names as literal `$skill-name` prompt tags anywhere in the editor; `/skills` changes are reflected in future suggestions. `$skill-name` is prompt guidance, not a separate loader. Detailed content is read from the current file on demand through `read` targets `skill://<name>` and `skill://<name>/<relative-reference>`. Primary skill reads use one bounded, no-follow file handle, while reference reads keep their existing containment, traversal, file-type, symlink, UTF-8, and size checks.

For Mission Control skill autocomplete, a top-level `argument-hint` is a display-only helper beside `$skill-name`. Under the current flat frontmatter parser it must be a single-line scalar; matching single- or double-quote wrappers are supported. Multiline or block YAML values are unsupported and are not interpreted as argument hints. The value is sanitized, collapsed to one line, and width-bounded to 160 display columns before display. Missing or blank values keep the `skill` helper. The provider prompt, accepted insertion (`$skill-name`, with its existing trailing-space behavior), and skill loading semantics are unchanged.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
