# Commands and interfaces

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Use Mission Control for terminal conversations or the application service for other frontends. The only shipped binary is `magi-code`; for a shorter command, define `alias mc='magi-code'`.

## Details

### Choose an interface

```sh
magi-code                         # open Mission Control
magi-code --no-session            # Mission Control without session persistence
magi-code --continue              # continue the most recent session, or create one if none exists
magi-code --resume <SESSION_ID>   # resume a specific session
magi-code --provider local-provider # override provider
magi-code --model gpt-5.5         # override model
magi-code --api-key <KEY>         # process-local API-key override where supported; ignored for openai-codex and anthropic
magi-code --version               # print the installed magi-code version and exit
magi-code --update                # update this Cargo installation without starting a session
magi-code --theme <THEME>         # appearance theme for this run
magi-code --prompt "Prompt"       # Mission Control with an initial prompt
/trusted/magi-code daemon start-or-connect --workspace /absolute/project --executable /trusted/magi-code
```

Mission Control requires TTY stdin/stdout. `--prompt` supplies its initial prompt and rejects whitespace-only text. For non-interactive clients, use the JSONL application service, not a plain-text prompt pipe. `--tui`, `--print`, positional prompts, and `--color` are no longer accepted.

Frontend service clients on macOS/Linux use persistent wire v2 over a private Unix socket. Start-or-connect returns discovery JSON, not a stdio conversation stream. Open the socket, validate the identity/exact package handshake, then initialize v2 before mutations. Accepted turns survive disconnect; Stop is explicit. `--app service` is retired without fallback. See [Application service](application-service.md) and [trusted daemon launch](unix-daemon.md). No Windows service transport is provided.

`--resume` rejects invalid IDs as usage errors (exit 2). Missing, unreadable, unsafe, or bounded-read sessions fail before provider execution (exit 1), without exposing paths or persisted content. `--continue` resumes the latest eligible session or creates one if none exists. Neither attachment flag can be combined with `--no-session`.

### Mission Control startup queue

During startup, you can edit immediately and queue one prompt. The editor clears for a separate draft; a second submission is rejected. `Alt-C` cancels the queue without losing the draft. `/help` and `/quit` work immediately; other slash commands are blocked until readiness. An untouched `--prompt` uses the same queue and runs once after readiness and the input fence.

Execution waits for settings/policy, the selected primary agent, enabled subagent profiles, and every enabled MCP server. Display metadata does not block it. Critical startup failure restores the terminal, exits nonzero, and never runs the queue. See [startup and readiness](mission-control-tui.md#startup-and-readiness) and [cleanup limits](mission-control-tui.md#exit-and-cleanup-limits) for timing, strict MCP startup, and worker bounds.

### Run a shell command directly

Submit `!command` (for example, `!git status`) with `!` as the very first character to execute immediately through guarded bash in the active cwd, without a provider request or provider authentication. Normal tool restrictions, hooks, and cancellation still apply. The command and output appear locally in Mission Control but are not added to durable session history.

### Add prompt context

```text
Review current changes. #git-status
Map repository layout first. #tree
Address the review notes. #diff-changes
```

Exact standalone `#tree` and `#git-status` expand after submission in Mission Control, before request construction and context-budget checks. They run bounded `tree` and `git status` commands in the active cwd through guarded bash. Missing commands and other failures become bounded context blocks rather than aborting the prompt. Unknown tags, `#40`, Markdown headings, and embedded forms such as `abc#tree` stay ordinary text.

Standalone `#diff-changes` adds only unresolved line comments through the [Diff review backend](diff-review.md), without bash or a changed-file scan. Each includes its ID, path, side, line, original anchor, stale status, and text; changed code and file lists are excluded. An empty result says `No unresolved Diff comments.` Root user prompts and consumed steering include comments only with this tag. Failures report an error. Subagent and internal prompts do not expand it. Expanded content enters session history; resolving or deleting a comment does not erase earlier messages.

### Color and exit codes

Color is disabled when saved `interface.no_color` is `true` **or** `NO_COLOR` is present (even empty). Saved `false` does not override the environment. Otherwise terminal detection applies. Unicode and animation settings are separate from color. See [Runtime theming](runtime-theming.md).

Exit codes: `0` success/help, `1` runtime/provider/tool/general failure, `2` usage/config/launch-validation failure.

### Slash commands

| Command | Use |
| --- | --- |
| `/help` | Open Mission Control help, also available with `F1`. |
| `/update` | Update with Cargo while idle, then reopen this exact session; see [Installation and updates](installation-and-updates.md#update-with-cargo). |
| `/login` | Open Connect Provider. |
| `/login openai-codex` | Start Codex OAuth or select it in the TUI modal. |
| `/login custom-provider` | Configure a label, base URL, and optional API-key environment-variable name, never the key value. |
| `/logout` | Open the logout picker. |
| `/logout openai-codex` | Remove local Codex auth after confirmation. |
| `/logout anthropic` | Remove the local provider-keyed auth record after confirmation; cannot unset or override higher-priority `ANTHROPIC_API_KEY`. |
| `/logout <custom-provider-id>` | Remove local custom-provider metadata after confirmation. |
| `/new` | Create and switch to a new session. |
| `/side` | Open or reopen the independent [side conversation](side-agent.md); no arguments, unavailable with `--no-session`. Only `/reset` is accepted inside it. |
| `/compact [custom instructions]` | Summarize the active persisted session for future requests; retain raw history locally. |
| `/summarize-start`, `/summarize-stop` | Start or stop the active session's [Summary pane observer](session-summarizer.md); preserves existing entries. |
| `/fast [on|off|status]` | Toggle Fast with no argument, set it with `on`/`off`, or report without writing with `status`. |
| `/changes` | List sanitized file-tool snapshots by user turn, without file bytes or diffs. |
| `/rewind [--to <turn>] [--mode conversation\|files\|both] [--dry-run]` | Rewind before a selected prompt: conversation only (default), files only, or both. |
| `/export` | Write an unencrypted, private local session ZIP. It may contain sensitive data; do not assume it is safe to share. |
| `/prune-sessions [days]` | Delete sessions strictly older than 30 days by default, or the supplied positive integer. Active sessions stay. |
| `/model <provider>/<model-name>` | Validate against the cached catalog, switch provider/model, and persist settings. |
| `/model` | Open the cached model picker, also available with `Alt-M` while idle. Never refreshes catalogs, even on selection or with stale/missing cache. Use `/settings` → Models → **Refresh catalog** to fetch models. |
| `/settings` | Edit grouped Global/Project settings; explicit save, restart required. |
| `/usage` | Fetch current Codex quota directly using magi-code's Codex login. |
| `/sessions` | Open the Mission Control session list and preview. |
| `/skills`, `/tools`, `/subagents` | Enable/disable discovered items in Mission Control. |
| `/mcp` | Toggle configured MCP servers; changes apply on the next launch, not `/new`. |
| `/system-prompt` | Inspect the computed system prompt in a read-only Mission Control modal. |
| `/theme` | Change appearance; see [Runtime theming](runtime-theming.md). |
| `/quit` | Exit. |

Slash commands belong to Mission Control; service clients use protocol requests. Unknown slash commands report an error and record a diagnostic when a session is active.

### Mission Control provider connection

`/login` opens the staged Connect Provider modal with current provider status. OAuth stays in the modal; API-key providers show environment setup guidance rather than collecting keys. See [Provider connection](mission-control-tui.md#provider-connection) for keys, cancellation, and replacement confirmation.

### Fast mode behavior

`/fast` writes the non-secret global `agent.fast.enabled` setting; invalid arguments print `usage: /fast [on|off|status]`. A run keeps its starting settings snapshot. In Mission Control, writes run only while idle and outside the UI loop; memory changes only after a successful disk write. While a write is pending, another mutation, prompt, or compaction is blocked and its input is restored. Status, invalid usage, help, and quit remain available during active work.

Accepted writes settle during cleanup, with no fixed total wait if filesystem work stalls after lock acquisition. Later work uses the updated snapshot after a successful write. See [Configuration](configuration.md) for eligibility and [Fast mode](mission-control-tui.md#fast-mode) for display states and failure handling.

### Maintain sessions and restore files

`/compact`, `/export`, `/changes`, `/rewind`, and `/prune-sessions` are local maintenance commands, not chat prompts. Only compaction calls a provider; changes and rewind need no provider auth. Mission Control rejects compaction, export, rewind execution, and pruning during active work.

`/rewind` opens a prompt picker, including prompts with no file changes. `Up`/`Down` selects a prompt; `Tab` cycles **conversation only**, **files only**, and **both**. `Enter` confirms; `Esc` cancels. The picker shows the latest 100 retained prompts; `/rewind --to <turn>` can select an earlier retained prompt. Use `--mode conversation|files|both` to preselect a mode. `--dry-run` never mutates.

- **Conversation only** (default): creates and switches to a new session containing history strictly before the selected prompt. That prompt returns to the editor, unsent. The next provider request uses the new history; files stay unchanged.
- **Files only**: restores captured changes from the selected prompt onward; the current conversation and session remain active.
- **Both**: creates the conversation fork first, then restores files. File conflicts can make restoration partial; the result appears in the new transcript.

The original conversation remains available in the session picker until pruned. Selecting it restores its conversation, not its files. Rewind is not a whole-worktree backup: file restoration covers captured `write`/`hash_edit` changes, not bash or external edits. Prompts removed from active JSONL by compaction are not selectable; retained prompts keep their turn numbers and earlier compaction summaries.

Restore verifies hashes to avoid overwriting later user edits. Secret/denied paths, files over the 1 MiB snapshot limit, missing blobs, and hash conflicts are skipped and reported. Created files are removed directly using containment-safe filesystem operations, not OS trash. Their post-images remain recovery evidence while checkpoint references exist; pruning or storage failure can make snapshots unavailable. A final directory-sync failure after mutation reports a committed-but-undurable warning. Output never includes file bytes, diffs, blob hashes, denied paths, or secret-looking paths.

For retention, export contents, compaction, and permission repair, see [Sessions, context, and cache](sessions-context-cache.md). Deleted sessions cannot be resumed; pruning continues after individual failures and reports deleted, skipped, and failed counts with bounded error categories.

### Use Mission Control settings modals

`/settings` opens five tabs (Context, Agent settings, Models, Tools, Other) with local drafts. `Tab` changes tabs, `Ctrl-G` switches Global/Project, and `Ctrl-S` saves after accepting any value edit with `Enter`. Restart to apply changes. See [Edit settings](configuration.md#edit-settings-in-mission-control) for fields, keys, and discard behavior.

`/skills`, `/tools`, and `/subagents` use keyboard-only checkbox lists. `Tab` selects Global (`$MC_HOME/settings.json`, default `~/.magi-code/settings.json`) or Project (exact cwd `.magi-code/settings.json`, no parent search). `Enter` writes only that scope; `Esc` closes. Project disabled lists replace global lists, so an empty project list can re-enable globally disabled items.

Model availability is now in `/settings` → Models; `/models` is retired. The scrollable list includes enabled and disabled catalog models. Use Up/Down and Enter or click a row to toggle its draft checkbox. Above the list, **Refresh catalog** accepts a click or Enter when selected; it is unavailable while refreshing. Refresh keeps drafts intact. Ctrl-S stores canonical `provider/model` IDs in `providers.catalog.disabled`; restart to apply exclusions to `/model`. Disabling the active model does not switch it. CLI `--model` is an explicit override.

Opening Models uses cached rows and never requests a catalog refresh; an empty cache shows a manual-refresh hint.

`/mcp` lists servers from `CONFIG_DIR/.mcp.json` and `cwd/.mcp.json`, with stdio/http type and an enabled checkbox. Servers default disabled. `Up`/`Down` selects, `Enter` saves a global `capabilities.mcp_approvals[canonical_source_path][name]` boolean, and `Esc` closes. Project settings cannot approve servers. Toggles apply next launch, not after `/new`; live managers do not reconnect.

Disabled definitions still undergo structural parsing, but missing environment variables do not block discovery. Enabling expands environment references and validates runtime fields before saving; failure leaves approval unchanged. Approval is tied to path/name, not a definition fingerprint, so edits at the same path and name retain approval.

`/usage` fetches Codex quota directly from `https://chatgpt.com/backend-api/wham/usage` off the UI thread using magi-code's stored Codex OAuth login. Each invocation requests fresh data; failures show an error rather than cached quota. It shows percentage-remaining gauges and reset times for the returned usage windows. No external CLI or Claude Code integration is used. Run `/login openai-codex` if authentication is missing or invalid. `Esc`/`q` closes; arrows, `PgUp`/`PgDn`, `Home`, and `End` scroll. Session-switcher controls are in the [TUI guide](mission-control-tui.md#switch-or-export-a-session).

### Available tools

Built-ins include `read`, `write`, `hash_edit`, `grep`, `find`, `list_files`, `bash`/`shell`, `view_image`, `subagents`, `web`, and `ast_grep`. `web` provides search/open for public research. `ffgrep` and `fffind` are dispatch aliases; `parallel_subagents` is only a legacy settings-key alias, not a callable tool.

Optional LSP diagnostics accompany successful edits. See [Tools and safety](tools-and-safety.md) and [LSP diagnostics](lsp-diagnostics.md).
