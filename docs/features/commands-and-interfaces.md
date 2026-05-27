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
magi-code --api-key <KEY>         # process-local API-key override; do not use for openai-codex OAuth
magi-code --print "Prompt"        # one-shot prompt with plain streamed output
magi-code "Prompt"                # same one-shot behavior using a trailing prompt
magi-code --update                # update installed Cargo binary from authenticated SSH release source
magi-code --tui                   # opt-in Mission Control TUI; requires TTY stdin/stdout
```

Use `magi-code --print "Prompt"` or `magi-code "Prompt"` for scripts, logs, pipes, or command substitution. Print mode writes plain streamed assistant output and keeps visible tool blocks plain for parsing or archival.

Classic interactive shell output uses terminal styling only when stdout is a TTY. Set `NO_COLOR=1` or `"no_color": true` in `settings.json` to disable color and unicode styling. Non-TTY classic output and `--print` output use plain rendering.

Interactive slash commands:

| Command | Behavior |
| --- | --- |
| `/login` | List login providers in classic shell; open a login provider modal in Mission Control. |
| `/login openai-codex` | Start OpenAI Codex OAuth. |
| `/login custom-provider` | Configure a custom OpenAI-compatible provider. |
| `/logout` | List logout-capable providers in classic shell; open a logout provider modal in Mission Control. |
| `/logout openai-codex` | Remove local OpenAI Codex auth after confirmation/cancel handling. |
| `/logout <custom-provider-id>` | Remove local custom provider metadata from settings after confirmation. |
| `/compact [custom instructions]` | Run manual session compaction for the active persisted session. Older turns stay in JSONL history; future provider requests use the generated summary boundary plus later turns. Fails locally with no checkpoint when sessions are disabled, no active session exists, provider/auth/config fails, or the compaction request exceeds context budget. Mission Control rejects it while another provider run is active. |
| `/new` | Create and switch to a new session. |
| `/model <provider>/<model-name>` | Validate against discovered or cached provider catalog, switch active provider/model, and persist settings. |
| `/model` | Print provider-qualified usage in classic shell; open the TUI model picker in Mission Control. |
| `/sessions` | Open a Mission Control session switcher; classic shell reports that it is TUI-only. |
| `/skills` | Open the Mission Control skill enable/disable modal; classic shell reports that it is TUI-only. |
| `/system-prompt` | Open a read-only Mission Control modal showing the computed system prompt. |
| `/quit` | Exit the shell or TUI. |

`/compact` is maintenance command, not chat input. It uses the active provider/model unless `settings.json` contains both non-blank `compaction.provider` and `compaction.model`, loads summary instructions from bundled `prompts/compact.md` or `~/.mc/prompts/compact.md`, runs without tools/tool definitions, and preserves historical tool call/result replay inside the compaction request. `/new` starts a fresh session; `/compact` keeps current session file and appends one checkpoint event.

Unknown slash commands return a clear error and are recorded as diagnostics when a session is active.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
