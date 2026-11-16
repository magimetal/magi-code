# Configure magi-code

Use Mission Control for common settings. Edit JSON directly for options not exposed in the interface.

## Open settings

Enter `/settings`. Choose a task, search with `/`, or select **Browse every setting**.

- `Tab` moves between the list, Review, Save, and Discard.
- `Ctrl-G` switches between Global and Project scope.
- `Enter` edits or accepts a value.
- `Ctrl-S` saves and reloads settings for future actions.

Changes remain drafts until saved. Mission Control refreshes affected views after a successful save.

Manage agents and skills → Skills includes **Rescan saved skill directories** and **Enable/Disable Skills**. `/skills` opens the same availability page directly. Availability and directory edits share the settings draft; save directory edits before rescanning.

## Choose a scope

**Global** settings apply everywhere and live at `~/.magi-code/settings.json`. If `MC_HOME` is set, they live at `$MC_HOME/settings.json` instead.

**Project** settings apply only when magi-code starts in that exact directory. They live at `.magi-code/settings.json` under the launch directory. Magi-code does not search parent directories for project settings.

Project values override matching global values. Use global settings for preferences and project settings for repository-specific behavior.

Fast mode, appearance, panel layout, and MCP approvals are global-only. Arrays replace inherited lists rather than adding to them. Code Mode, MCP, and Bash file-tracking changes require a restart; most other settings saved through Mission Control apply to future actions.

## Beta features

Open **Beta features**, or search for `beta`. **Enable beta features** controls all beta functionality and its settings; it is off by default. While off, the page describes current beta features. Turn it on to reveal grouped PSM and Jev settings below the toggle, in one place. The equivalent JSON setting is `"beta": true`, in Global or Project scope.

PSM controls appear only while beta is enabled. PSM also needs **Maintain background summaries** enabled. Save with `Ctrl-S` and restart. Turning beta off preserves PSM settings and saved summaries but prevents new background work after restart.

Jev settings also require beta opt-in. Open **Jev** on the **Beta features** page, enable **Jev tooling** at the top, then individual checks in the groups below, with `TYPESAFE_API_KEY` in the launch environment. All seven check groups require Jev tooling. Turning beta off hides Jev settings and stops new Jev work after restart without deleting configuration, caches, or historical assessments.

## Edit JSON directly

A small settings file looks like this:

```json
{
  "$schema": "./state/settings.schema.json",
  "schema_version": 2,
  "agent": {
    "fast": { "enabled": false }
  },
  "interface": {
    "appearance": { "theme": "flexoki-dark", "reduced_motion": false }
  }
}
```

Keep `schema_version` at `2`. The generated schema supplies completion and descriptions in editors that support JSON Schema.

Never store API keys, OAuth tokens, bearer headers, or account IDs in settings. Provider keys belong in environment variables; Codex OAuth credentials are managed by `/login`.

## Other settings screens

- `/model` selects an enabled cached model.
- `/skills` enables or disables discovered skills.
- `/settings` → Tools enables or disables tools, including Code Mode and Magi Control.
- `/subagents` enables or disables subagent profiles.
- `/mcp` approves discovered MCP servers.
- `/theme` previews and saves a theme.

These screens show Global and Project scope where supported.

## Temporary launch overrides

Launch flags such as `--provider`, `--model`, and `--theme` override saved choices for that process. Environment variables can also override selected settings. Use these for temporary runs, not durable configuration.

## Advanced reference

See [Configuration reference](../features/configuration.md) for every setting, merge rules, environment variables, validation, and file locations.
