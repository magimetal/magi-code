# Mission Control TUI

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Use the opt-in ratatui Mission Control interface, activity tree, transcript, modals, autocomplete, model/thinking controls, and keyboard shortcuts.

## Details

`magi-code --tui` launches the opt-in Mission Control interface. It cannot be combined with `--print` or trailing prompt arguments, and it requires both stdin and stdout to be TTYs. For non-interactive use, pipes, or automation, use `--print`.

Mission Control streams assistant text into a transcript, tracks tool calls in an activity tree, and shows safe summarized context for the selected activity. The prompt border displays the active provider/model and current effective `Thinking` level; the footer omits provider/model/thinking duplication. The header displays the running package version as `MAGI-CODE vX.Y.Z` before the focus indicator. On startup, Mission Control also launches one best-effort unauthenticated public GitHub stable-release check in the background. If a newer immutable release tag exists, it shows a non-modal update notice with this command form:

```sh
cargo install --git ssh://git@github.com/magimetal/magi-code.git --tag vX.Y.Z --locked --force
```

The update check is Mission Control-only, ignores prereleases and `main`, does not use provider credentials or API keys, and network/rate-limit/malformed-response failures are non-fatal and may be silent. `magi-code --update` remains a separate explicit user action that runs the authenticated SSH Cargo install path documented above.

`write` calls appear in the transcript and activity tree as `writing` while running, then reconcile to success or failure when the tool completes. `edit` calls appear in the transcript and activity tree while running, then reconcile to success or failure when the tool completes. Completed successful `edit` activities show a readable applied unified-diff-style preview in the Selected Activity Detail pane only. When tool-call hooks are enabled and `hooks.show_in_tui` is `true`, matching before/after hooks appear as child activity rows under the related tool with running, success, or failure status plus sanitized phase/label/tool metadata; default `false` keeps successful hook runs quiet. Typing `/` as the first prompt character opens slash-command suggestions for `/login`, `/logout`, `/model`, `/skills`, `/sessions`, `/system-prompt`, `/new`, and `/quit`. Typing `@` anywhere in the prompt opens fuzzy file-tag suggestions for regular files under the active working directory; accepted suggestions insert slash-normalized relative tags such as `@src/lib.rs`. Typing `$` anywhere in the prompt opens fuzzy skill-tag suggestions for enabled discovered skills; accepted suggestions insert literal tags such as `$rust-dev`. Skill tags are prompt text only: they do not auto-load skills or add provider/session metadata.

Useful controls:

| Control | Behavior |
| --- | --- |
| `Enter` | Submit prompt. |
| `Shift-Enter` | Insert newline. |
| `Ctrl-C` | Clear input, or exit when input is empty. |
| `Ctrl-D` | Exit. |
| `Tab` | Toggle prompt/activity focus. |
| `Shift-Tab` | Cycle primary-agent selection (`None`, then discovered profiles). |
| `Alt-T` | Cycle the active model's thinking level and persist it. Unsupported providers/models show a diagnostic and keep provider defaults. |
| `Ctrl-T` | Focus the activity tree. |
| `Ctrl-Shift-Right` / `Ctrl-Shift-Left` | Switch to activity-focused columns, or restore transcript-focused columns. `Alt-Right` / `Alt-Left` remain secondary aliases where terminals deliver them. |
| `Esc` | Focus prompt, close help/modal, or cancel active modal action. |
| `F1` | Toggle help. |
| `Up` / `Down` | Navigate prompt suggestions, model/session/skill/provider modals, or activity selection depending on focus. Prompt suggestions include slash commands at the first character, `@filename` file tags anywhere in the prompt, and `$skill-name` enabled skill tags anywhere in the prompt. File-tag autocomplete is cwd-scoped, bounded, includes non-ignored dotfiles, and respects `.gitignore` by default; set `"file_autocomplete_respects_gitignore": false` in `settings.json` to include ignored files. Skill-tag autocomplete uses the current enabled-skill set from `/skills` and inserts literal prompt text only. |
| `Alt-E` / `Alt-C` | Expand or collapse all activities. While a prompt is running, `Alt-C` instead requests cancellation of that active prompt and does not submit editor text. |
| `Alt-F` / `Alt-R` | Select the first failed or running activity. |

During a running prompt, the transcript bottom status border shows `(alt-c to cancel)` next to the activity/status label while cancellation is still actionable. Cancellation stops at the next safe runtime boundary; an already-started blocking provider request or tool may finish its current blocking call before Mission Control reports the run as settled and accepts the next prompt.

During OpenAI Codex login, Mission Control shows wrapped OAuth instructions in a modal. `Ctrl-Y` copies the URL, `Ctrl-O` opens it in the OS browser, and pasted fallback input is treated as transient/redacted.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
