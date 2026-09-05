# Commands and interfaces

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Use startup flags, one-shot print mode, classic interactive shell commands, and Mission Control command entry points.

## Details

Startup flags:

```sh
magi-code                         # start a new interactive session
magi-code --no-session            # interactive shell without session persistence
magi-code --continue              # continue the most recent session, or create one if none exists
magi-code --resume <SESSION_ID>   # resume a specific session
magi-code --provider local-provider # override provider
magi-code --model gpt-5.5         # override model
magi-code --api-key <KEY>         # process-local API-key override where supported; ignored for openai-codex and anthropic
magi-code --version               # print the installed magi-code version and exit
magi-code --color <auto|always|never> # ANSI color: flag > interface.no_color > NO_COLOR > auto TTY
magi-code --print "Prompt"        # one-shot prompt with plain streamed output
magi-code "Prompt"                # same one-shot behavior using a trailing prompt
magi-code --tui                   # opt-in Mission Control TUI; requires TTY stdin/stdout
magi-code --tui --prompt "Prompt" # launch Mission Control with an initial prompt
magi-code --app service           # app-service JSONL protocol over stdin/stdout
```
`--app service` is the machine-facing interface. It writes only versioned protocol JSONL to stdout and sends startup/I/O diagnostics to stderr. It supports `initialize`, `status`, `capabilities`, `turn.start`, `turn.cancel`, `auth.status`, `auth.login.start`, `auth.login.callback`, `auth.login.cancel`, and `auth.logout`. Turns use the configured full agent runtime and can create or attach sessions; authentication uses the protected shared store without exposing credentials. See [Application service](application-service.md) for the companion-facing contract.

`--prompt` is named and TUI-only; it rejects whitespace-only text. Positional `PROMPT` keeps existing classic/print behavior and is rejected with `--tui`. Mission Control also rejects `--print` and requires TTY stdin/stdout. The CLI still loads settings/config, instructions, skills, and session setup/discovery before entering the TUI runtime. It schedules automatic session pruning before TUI entry on an unjoined background thread; pruning may overlap interactive startup and is not readiness-critical. Once that runtime starts, it paints an interactive first frame before Mission Control readiness completes. The accepted controlled `TestBackend` responsiveness gate is strict `<50 ms>` from process-side edit receipt through bounded post-drain/state projection to completed Ratatui draw; `<16 ms>` remains a non-gating, unverified physical-terminal target, and no physical TTY test has been performed. See [Mission Control TUI](mission-control-tui.md) for readiness, queue, and failure behavior.

### Mission Control startup queue

Mission Control execution waits for the current settings/policy snapshot, selected primary-agent resolution, enabled subagent profiles, and every configured enabled MCP server through connect, initialize, and `tools/list`. Autocomplete, session titles, Git/branch data, and other display metadata do not block the gate. Decoration is best effort and may be detached after a short shutdown grace. During the gate, one normal prompt may be accepted into an immutable queue; the editor clears for a new draft, a second submission is rejected, and `Alt-C` cancels the queued prompt while preserving that draft. `/help` and `/quit` are immediate; other slash commands wait until readiness.

After readiness, an input fence releases the queued prompt exactly once. An untouched `--prompt` follows the same path. An execution-critical startup failure restores the terminal before worker cleanup, exits nonzero, and never runs the queue. Critical/provider cleanup requests cancellation first and bounds each worker join to 2 s before detach/error. Mission Control may require every configured enabled MCP server to be ready even though classic/print execution and standalone `mcp list`/`mcp test` diagnostics keep their best-effort per-server behavior; see [MCP stdio and HTTP tools](mcp-stdio-tools.md) for blocking HTTP request limits.

Use `magi-code --print "Prompt"` or `magi-code "Prompt"` for scripts, logs, pipes, or command substitution. Print mode writes plain streamed assistant output by default, but `--color=always` forces ANSI color even when stdout is not a TTY and `--color=never` suppresses it.

`--resume` validates session IDs as usage input (exit 2). Missing, unreadable, unsafe, or bounded-read sessions fail before provider execution with a runtime diagnostic (exit 1) that omits paths and persisted content. `--continue` resumes latest eligible session or creates one when none exists. `--no-session` cannot be combined with either attachment flag.

Session maintenance: `magi-code sessions repair-permissions` repairs only recognized existing legacy session objects. Default mode prompts on TTY; `--yes` applies non-interactively; `--dry-run` previews count without mutation. `--yes` and `--dry-run` conflict. `MC_HOME` is resolved before inspection; unsafe layouts fail closed.

Provider-callable built-in tools include `read`, `write`, `hash_edit`, `grep`, `find`, `list_files`, `repo_map`, `bash`/`shell`, `browser`, `view_image`, `subagents`, `web_search`, `code_search`, and `ast_grep`. `web_extract` is added only when compatibility probes accept a compatible external `ax` for the current provider-run invocation and the tool is not disabled. Detection runs once per provider-run invocation; its resolved path/version result is cached for that invocation and inherited by subagents. If no compatible `ax` is available or the tool is disabled, `web_extract` and its routing guidance are not advertised. `grep` and `find` also accept the dispatch aliases `ffgrep` and `fffind`; `parallel_subagents` is only a legacy settings-key alias, not a callable tool. LSP support is opt-in and adds post-edit diagnostics injection to successful `write` and `hash_edit` results; see [LSP diagnostics](lsp-diagnostics.md).

Top-level prompt context tags expand after submission in `--print`, classic shell, and Mission Control before provider request construction and context-budget checks. Supported tags are exact standalone `#tree` for bounded `tree` output and `#git-status` for bounded `git status` output. Commands run from the active working directory through the existing guarded bash execution path; failures such as missing `tree` or a non-Git directory are included as bounded context blocks. Unknown tags, issue references such as `#40`, Markdown headings, and embedded forms such as `abc#tree` remain ordinary prompt text.

Classic interactive shell output uses terminal styling only when stdout is a TTY unless `--color=always` forces ANSI color. Color precedence is `--color` > `interface.no_color` > `NO_COLOR` > auto TTY detection. `NO_COLOR` disables ANSI color only; Unicode marks and line editor stay gated by stdin/stdout TTY, not color settings.

Exit codes: `0` success/help, `1` runtime/provider/tool/general failure, `2` usage/config/launch-validation failure.

Interactive slash commands:

| Command | Behavior |
| --- | --- |
| `/help` | Open the Mission Control help overlay; classic shell reports that it is TUI-only. |
| `/login` | List providers in classic shell; open the staged **Connect Provider** modal in Mission Control. |
| `/login openai-codex` | Start OpenAI Codex OAuth, or select OpenAI Codex in the Mission Control modal. |
| `/login custom-provider` | Configure custom-provider metadata; the Mission Control form accepts a label, base URL, and optional API-key environment-variable name, never the key value. |
| `/logout` | List logout-capable providers in classic shell; open a logout provider modal in Mission Control. |
| `/logout openai-codex` | Remove local OpenAI Codex auth after confirmation/cancel handling. |
| `/logout anthropic` | Remove only the provider-keyed local `anthropic` auth record after confirmation. It cannot unset or override `ANTHROPIC_API_KEY`, which has highest precedence. |
| `/logout <custom-provider-id>` | Remove local custom provider metadata from settings after confirmation. |
| `/compact [custom instructions]` | Run manual session compaction for the active persisted session. Older turns stay in JSONL history; future provider requests use the generated summary boundary plus later turns. Fails locally with no checkpoint when sessions are disabled, no active session exists, provider/auth/config fails, or the compaction request exceeds context budget. Mission Control rejects it while another provider run is active. |
| `/fast [on|off|status]` | Toggle global Fast mode; no argument toggles, `on`/`off` set it, and `status` reports without mutation. Invalid arguments print `usage: /fast [on|off|status]`. |
| `/new` | Create and switch to a new session. |
| `/changes` | Show sanitized, read-only file changes from this session that can be rewound. Lists write/hash_edit tool snapshots by user turn and marks excluded, oversized, missing-blob, secret-path, and other non-rewindable entries without file bytes or diffs. Bash side effects are non-rewindable and not snapshotted. |
| `/rewind [--to <turn>] [--dry-run]` | Preview or apply filesystem restore from the latest rewindable turn back through `<turn>`. No-arg interactive shell prompts for a turn; Mission Control opens a picker modal across rewindable target turns. Mutation requires confirmation: shell defaults `y/N` to No, TUI requires Enter in the preview modal. `--dry-run` never mutates. Secret paths, denied paths, oversized files, missing blobs, and hash conflicts are skipped/reported as non-rewindable or unavailable. |
| `/export` | Write the active persisted session to a unique `$MC_HOME/exports/<SESSION_ID>-<UTC>.zip` archive. Unix-only in v1; the ZIP is unencrypted and contains raw potentially sensitive session, project, and tool data, so private local permissions do not make it safe to share. It refuses arguments, overwrite, custom destinations, and import. |
| `/prune-sessions [days]` | Delete old local sessions. With no argument it prunes sessions older than 30 days; with one positive integer such as `/prune-sessions 7` it uses that many days. Active sessions are never deleted, Mission Control rejects pruning while a prompt/tool run is active, and partial deletion continues while reporting bounded per-session categories such as `permission_denied` or `not_found`. |
| `/setmodel <provider>/<model-name>` | Validate against discovered or cached provider catalog, switch active provider/model, and persist settings. |
| `/setmodel` | Print provider-qualified usage in classic shell; open the TUI model picker in Mission Control. [Alt-M] opens the same picker from the prompt border when no prompt is running. Disabled models stay visible with `[disabled]` and cannot be selected. CLI `--model` bypasses disabled model settings. |
| `/models` | Open Mission Control model enable/disable modal; `[Tab]` switches Global/Project settings scope; classic shell reports that it is TUI-only. |
| `/usage` | Open Mission Control provider usage/quota modal backed by `quota-axi --json`; missing `quota-axi` shows install instructions; classic shell reports that it is TUI-only. |
| `/sessions` | Open a two-column Mission Control session switcher with selected-session preview; classic shell reports that it is TUI-only. |
| `/skills` | Open Mission Control skill enable/disable modal; `[Tab]` switches Global/Project settings scope; classic shell reports that it is TUI-only. |
| `/tools` | Open Mission Control tool enable/disable modal; `[Tab]` switches Global/Project settings scope; classic shell reports that it is TUI-only. |
| `/subagents` | Open Mission Control subagent profile enable/disable modal; `[Tab]` switches Global/Project settings scope; classic shell reports that it is TUI-only. |
| `/mcp` | Open the Mission Control MCP server enable/disable modal; classic shell reports that it is TUI-only. Changes persist to settings and take effect on the next magi-code launch, not after an in-process `/new`. |
| `/system-prompt` | Open a read-only Mission Control modal showing the computed system prompt. |
| `/quit` | Exit the shell or TUI. |

### Mission Control provider connection

`/login` uses one staged **Connect Provider** modal. Its first stage lists OpenAI Codex, Anthropic, and Custom Provider with current status; `Up`/`Down` selects a row and `Enter` starts setup.

- **OpenAI Codex:** OAuth stays in the modal. `Ctrl-Y` copies the authorization URL; `Ctrl-O` opens it in the browser. Paste the final redirect URL or authorization code into the transient, redacted fallback field and press `Enter`. `Esc` cancels active OAuth.
- **Anthropic:** The modal shows environment/API-key setup guidance instead of requesting or storing the key.
- **Custom Provider:** Enter a label, base URL, and optional API-key environment-variable name. The form never accepts the key value. `Tab` and `Shift-Tab` move between fields. Reusing an existing provider id requires explicit replacement confirmation; `Enter` replaces it and `Esc` returns to the form.
- **Outcomes:** Success closes with `Enter` or `Esc`. An error offers `Enter` to retry, `Backspace` or `Left` to go back, and `Esc` to close. Before Saving, cancel preserves existing credentials and settings; OAuth cancellation stops active OAuth. Saving is non-cancellable once durable custom-provider persistence begins: the modal stays open and reconciles completion.

### Fast mode behavior

`/fast` is available in classic shell and Mission Control. It writes non-secret `agent.fast.enabled` in global settings; `status` never writes. In Mission Control, mutations are idle-only. `/fast status` and invalid usage remain available during an active run. Persistence runs off the UI loop and the in-memory value changes only after disk success. While a write is pending, a second Fast mutation and a new prompt or compaction launch are blocked and their input is restored; status, help, and quit remain usable. Accepted persistence is settled during cleanup; cleanup waits for accepted Fast persistence workers without a fixed total bound if filesystem work after lock acquisition stalls.

A run keeps the settings snapshot captured at start. In Mission Control, the startup snapshot is authoritative; after a successful `/fast` write, later work uses the updated snapshot. See [Configuration](configuration.md) and [Mission Control TUI](mission-control-tui.md) for scope and display behavior.

`/compact` is maintenance command, not chat input. It uses the active provider/model unless `settings.json` contains both non-blank `agent.compaction.provider` and `agent.compaction.model`, loads summary instructions from bundled `prompts/compact.md` or `~/.magi-code/prompts/compact.md`, runs without tools/tool definitions, and preserves historical tool call/result replay inside the compaction request. `/new` starts a fresh session; `/compact` keeps current session file and appends one checkpoint event.

`/export` is local maintenance, not chat input. Classic shell creates the archive directly; Mission Control requires an idle run and performs the work off the UI loop. It is Unix-only in v1, has no custom destination or import, and warns that the unencrypted archive contains raw potentially sensitive session/project/tool data; private permissions do not make it safe to share. Export holds session locks through publication and reports bounded diagnostics.

`/changes` and `/rewind` are local maintenance commands, not chat input. They never route to the provider and do not require provider auth. Rewind covers agent file-tool writes/edits captured in the current session only; it is not whole-worktree rollback. Restore is hash-gated to avoid clobbering later user edits. Created files are removed directly through containment-safe filesystem operations after hash verification; no OS trash operation is used. The checkpoint post-image remains in local checkpoint storage as recovery evidence while its ledger reference is retained; snapshots are limited to 1 MiB and can be unavailable after pruning or storage failure. A committed filesystem mutation whose final directory sync fails is reported with a committed-but-undurable warning. File bytes, diffs, blob hashes, denied paths, and secret-looking paths are never printed.

`/prune-sessions [days]` is destructive local cleanup, not chat input. It reports deleted, skipped, and failed counts; deleted sessions cannot be resumed through `magi-code`. Storage selection, retention age, associated artifact cleanup, and writer-safety behavior are documented in [Sessions, context, and cache](sessions-context-cache.md).

`/help`, `/sessions`, `/skills`, `/tools`, `/subagents`, `/models`, `/usage`, `/mcp`, and `/system-prompt` are Mission Control-only modal commands. `/help` opens the same help overlay as `F1`.

`/sessions` opens an expanded switcher. Large terminals show a session list on the left and selected-session preview on the right. Preview shows first and most recent conversational user/assistant messages when found within bounded reads; metadata, hook, diagnostic, and tool-only events are ignored and preview text is sanitized/redacted before display. While modal is open, `Tab`/terminal-delivered `Shift-Tab` moves focus between list and preview, `Up`/`Down` moves list or scrolls preview by focus, mouse wheel scrolls hovered column, `Enter` switches, and `Esc` closes without switching.

`/skills`, `/tools`, `/subagents`, and `/models` open keyboard-only toggle modals in Mission Control. Rows show enabled checkboxes. `[Tab]` switches active settings scope between Global (`MC_HOME/settings.json` or `~/.magi-code/settings.json`) and Project (exact cwd `<cwd>/.magi-code/settings.json`; no parent search). `Enter` writes only active scope, creating project settings on first mutation. Project disabled lists replace global disabled lists for that cwd, so an explicit empty project list can re-enable globally disabled entries. `Esc` closes. `/models` stores canonical `provider/model` strings under `providers.catalog.disabled`; disabled models remain visible in `/setmodel` with `[disabled]`, but `/setmodel` rejects selection. Current active model is not auto-switched if later disabled. CLI `--model provider/model` remains explicit override.

`/mcp` opens a keyboard-only MCP server toggle modal in Mission Control. Rows show configured server name, stdio/http type, and enabled checkbox. `Up`/`Down` moves, `Enter` toggles and saves `capabilities.mcp.<name>.enabled` in `settings.json`, and `Esc` closes. Changes do not reconnect live MCP managers; the persisted setting takes effect on the next magi-code launch (the next Mission Control process), not after an in-process `/new`.

`/usage` runs `quota-axi --json` off the UI thread, parses schema v2 usage JSON, and shows providers/windows with percentage remaining gauge bars. Providers with no displayable quota window are omitted. Missing CLI shows `npm install -g quota-axi` instructions. `Esc`/`q` closes; `Up`/`Down`, `PgUp`/`PgDn`, `Home`, and `End` scroll.

Unknown slash commands return a clear error and are recorded as diagnostics when a session is active.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
