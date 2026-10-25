# Configure magi-code

Use Mission Control for common settings. Edit JSON directly for options not exposed in the interface.

## Open settings

Enter `/settings`. Settings are grouped into Agent settings, Knowledge, Models, Tools, Optional Features, TUI, and PSM.

- `Tab` changes tabs.
- `Ctrl-G` switches between Global and Project scope.
- `Enter` edits or accepts a value.
- `Ctrl-S` saves and reloads settings for future actions.

Changes remain drafts until saved. Mission Control refreshes affected views after a successful save.

Knowledge → Skill Directories includes **Refresh Skills** to rescan saved directories and **Enable/Disable Skills** to open `/skills` in the current scope. Save directory edits before refreshing. Save or discard drafts before managing skill availability.

## Choose a scope

**Global** settings apply everywhere and live at `~/.magi-code/settings.json`. If `MC_HOME` is set, they live at `$MC_HOME/settings.json` instead.

**Project** settings apply only when magi-code starts in that exact directory. They live at `.magi-code/settings.json` under the launch directory. Magi-code does not search parent directories for project settings.

Project values override matching global values. Use global settings for preferences and project settings for repository-specific behavior.

Fast mode, appearance, panel layout, and MCP approvals are global-only. Arrays replace inherited lists rather than adding to them. Code Mode, MCP, LSP, and Bash file-tracking changes require a restart; most other settings saved through Mission Control apply to future actions.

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
    "appearance": { "theme": "matrix-green", "reduced_motion": false }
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
