# Mission Control TUI

[Feature docs index](README.md) · [Repository README](../../README.md)

## Purpose

Use the opt-in ratatui Mission Control interface, activity tree, transcript, modals, autocomplete, model/thinking controls, and keyboard shortcuts.

## Details

`magi-code --tui` launches the opt-in Mission Control interface. It cannot be combined with `--print` or trailing prompt arguments, and it requires both stdin and stdout to be TTYs. For non-interactive use, pipes, or automation, use `--print`.

Mission Control streams assistant text into a borderless transcript, tracks tool calls in an activity tree, and shows safe summarized context for the selected activity. The transcript title strip shows `Transcript [Alt-1] - 📝Session: <session>` plus `🗄️Context <percent>%/<limit>` when context usage is known. Context usage is projected live during streaming, uses tokenizer-backed projection for OpenAI Codex-supported models, falls back to estimates for unsupported providers/models, and settles to provider-reported usage when available. The transcript is a display-only card/timeline projection: prompts, provider reasoning summaries, normal tools, `parallel_subagents` batches, assistant output, session rows, diagnostics, cancellations, and errors render with distinct labels while preserving event order. During child `parallel_subagents` runs, provider-authored reasoning summaries become child rows under the related subagent task in the Activity Tree, with each non-empty summary line selectable for detail. Narrow transcript panes fall back to compact labels and indentation instead of wide decoration. Mouse selection and copy use plain card text from TUI state, not rendered buffer/effect output, so copied content keeps useful labels/body text and excludes borders or TachyonFX artifacts. The Activity pane remains authoritative for full tool/subagent lifecycle detail. The right column is tabbed: Activity remains the default pane, and Git shows local changed files plus the selected-file diff from bounded, redacted Git commands collected outside render code. The Git pane is display-only; it does not alter the index, create commits, reset, checkout, stash, mutate prompts, or persist Git pane state. The prompt border displays running status/cancel actions on the lower left and active provider/model/current effective `Thinking` level on the lower right. The footer left shows `📂cwd: <cwd> - branch: <branch>` when a branch is available, and the footer right shows `MAGI-CODE vX.Y.Z` unless an update is available.

```sh
magi-code --update
```

The update check is Mission Control-only, ignores prereleases and `main`, does not use provider credentials or API keys, and network/rate-limit/malformed-response failures are non-fatal and may be silent. `magi-code --update` remains a separate explicit user action that runs the authenticated SSH Cargo install path documented in the release guide. When a newer immutable release tag exists, the footer right shows ``Update available! run `--update` ``.

`write` calls appear in the transcript and activity tree as `writing` while running, then reconcile to success or failure when the tool completes. `edit` calls appear in the transcript and activity tree while running, then reconcile to success or failure when the tool completes. Completed successful `edit` activities show a readable applied unified-diff-style preview in the Selected Activity Detail pane only. When tool-call hooks are enabled and `hooks.show_in_tui` is `true`, matching before/after hooks appear as child activity rows under the related tool with running, success, or failure status plus sanitized phase/label/tool metadata; default `false` keeps successful hook runs quiet. Typing `/` as the first prompt character opens slash-command suggestions for `/help`, `/login`, `/logout`, `/model`, `/skills`, `/sessions`, `/system-prompt`, `/new`, and `/quit`. Typing `@` anywhere in the prompt opens fuzzy file-tag suggestions for regular files under the active working directory; accepted suggestions insert slash-normalized relative tags such as `@src/lib.rs`. Typing `$` anywhere in the prompt opens fuzzy skill-tag suggestions for enabled discovered skills; accepted suggestions insert literal tags such as `$rust-dev`. Skill tags are prompt text only: they do not auto-load skills or add provider/session metadata. Typing `#` anywhere in the prompt opens context-tag suggestions for `#tree` and `#git-status`; accepted suggestions insert literal tags and never execute commands or submit the prompt. Context tags expand only after prompt submission in top-level `--print`, classic shell, and Mission Control prompts: `#tree` injects bounded `tree` output, `#git-status` injects bounded `git status` output, commands run in the active working directory through guarded bash execution, and command failures appear as bounded context blocks.

## Controls

| Key | Behavior |
| --- | --- |
| `Enter` | Submit prompt when Prompt is focused. Accept autocomplete when suggestions are visible. |
| `Shift-Enter` | Insert newline in prompt. |
| `Ctrl-C` | Clear input, or exit when input is empty. |
| `Ctrl-D` | Exit. |
| `Alt-1` | Focus Transcript. Plain `Up` / `Down` scroll transcript. |
| `Alt-2` | Focus the right-column list: Activity Tree on Activity tab, Git changed-file list on Git tab. Plain `Up` / `Down` move the active list selection. |
| `Alt-3` | Focus the right-column detail: Selected Activity Detail on Activity tab, selected Git diff on Git tab. Plain `Up` / `Down` scroll active detail. |
| `Alt Alt` | Focus Prompt when the terminal delivers standalone Alt key events twice within the timing window. Terminal-dependent; `Esc` remains a compatibility prompt-focus alias. |
| `Tab` | Cycle the right column between Activity and Git when no autocomplete or modal is active. Accept autocomplete suggestions only when autocomplete is visible. In the `/sessions` modal, move focus between session list and preview. |
| `Shift-Tab` | Cycle primary-agent selection normally. In the `/sessions` modal, move focus back to the session list when the terminal delivers `BackTab`; terminal-dependent. |
| `Alt-T` | Cycle the active model's thinking level and persist it. Unsupported providers/models show a diagnostic and keep provider defaults. |
| `Ctrl-T` | Compatibility alias: focus Activity Tree. |
| `Ctrl-Shift-Right` / `Ctrl-Shift-Left` | Switch to activity-focused columns, or restore transcript-focused columns. `Alt-Right` / `Alt-Left` remain secondary aliases where terminals deliver them. |
| `Esc` | Focus prompt, close help/modal, or cancel active modal action. |
| `F1` or `/help` | Toggle/open help overlay. |
| `Up` / `Down` | Route by focused pane or active modal/autocomplete: prompt cursor, transcript scroll, Activity selection, Git file selection, selected detail/diff scroll, suggestions, or picker rows. |
| `Alt-E` / `Alt-C` | Expand or collapse all activities. While a prompt is running, `Alt-C` instead requests cancellation of that active prompt and does not submit editor text. |
| `Alt-F` / `Alt-R` | Select the first failed or running activity. |

During a running prompt, the prompt lower-left border shows `[Alt-C] to cancel` next to the activity/status label while cancellation is still actionable. Cancellation stops at the next safe runtime boundary; an already-started blocking provider request or tool may finish its current blocking call before Mission Control reports the run as settled and accepts the next prompt.

The right-column tab strip renders `[Tab] Activity N [Tab] Git M`. Click either label to switch panes. Git count is changed-file count from `git status --porcelain`; clean repositories show `No changed files`. Selecting a Git row shows index and worktree diff sections for that file. Untracked files show a no-diff message until tracked by Git.

During OpenAI Codex login, Mission Control shows wrapped OAuth instructions in a modal. `Ctrl-Y` copies the URL, `Ctrl-O` opens it in the OS browser, and pasted fallback input is treated as transient/redacted.

The `/sessions` modal opens as an expanded session switcher. When terminal space permits, left column lists sessions newest-first and marks current session; right column previews selected session with first and most recent user/assistant conversational messages. Preview ignores tool-only, hook, context-cache, title, and diagnostic events, and displayed text is sanitized/redacted. Controls: `Tab`/terminal-delivered `Shift-Tab` changes modal focus, `Up`/`Down` moves list or scrolls preview by focus, mouse wheel scrolls hovered column, `Enter` switches from either focus, and `Esc` closes without switching.

---

[Back to feature docs](README.md) · [Back to repository README](../../README.md)
