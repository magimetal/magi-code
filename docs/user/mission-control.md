# Mission Control

Mission Control is magi-code's terminal interface. Use it to talk with the agent, follow its work, review changes, and manage sessions.

## Write and send prompts

Type in the prompt area and press `Enter` to submit.

For a new line, use `Ctrl-J`. `Shift-Enter` and `Ctrl-Enter` also work in terminals that preserve those key combinations.

Useful prompt habits:

- State the outcome you want.
- Name constraints that matter, such as files not to change.
- Ask for verification when a change should pass tests or checks.
- Start with a read-only request when exploring an unfamiliar repository.

Example:

```text
Find where configuration is loaded. Explain current precedence, then add support for PROJECT_TIMEOUT without changing existing defaults. Run relevant tests.
```

## Follow work

The transcript shows your prompts and the agent's responses. The right side has three views:

- Activity shows tools and subagents. Select an activity to inspect its captured output.
- Summary shows optional session progress summaries.
- Diff shows current worktree changes and review comments.

Use `Alt-1`, `Alt-2`, and `Alt-3` to switch views. `Tab` moves between visible panes. `Alt-A` hides or shows the right column.

## Add repository context

Type `@` to find a file and insert its path into your prompt. Type `$` to find an enabled skill.

These prompt tags add common repository context after submission:

```text
Summarize the repository structure. #tree
Explain the current branch state. #git-status
Address my unresolved review comments. #diff-changes
```

Use `!` as the first character to run a shell command directly without asking a provider:

```text
!git status
```

The command still uses magi-code's shell guardrails, but those guardrails are not an operating-system sandbox.

## Review changes

Select Diff on the right rail or press `Alt-3`. Choose a file to compare its current content with `HEAD`.

Select a changed line and press `Enter` to leave a review comment. Comments stay local until you include `#diff-changes` in a prompt. Review comments may contain source context, so do not put secrets in them.

## Guide work while it runs

Submit another message while work is active to queue guidance for the current run. Press `Alt-C` to bring queued guidance back into the editor. If nothing is queued, `Alt-C` requests cancellation.

Cancellation occurs at safe boundaries. A provider request or tool already in progress may finish first.

## Use slash commands

Common commands:

| Command | Action |
| --- | --- |
| `/help` | Open built-in help. |
| `/login` | Connect a provider. |
| `/model` | Choose a cached provider and model. |
| `/settings` | Edit and apply settings. |
| `/sessions` | Open or switch sessions. |
| `/new` | Start a new session. |
| `/compact` | Shorten provider context while retaining local history. |
| `/side` | Open a separate side conversation. |
| `/export` | Save the current session as a local ZIP. |
| `/theme` | Change colors. |
| `/update` | Update magi-code. |
| `/quit` | Exit. |

Run `/help` for the complete list.

## Essential keys

| Key | Action |
| --- | --- |
| `Enter` | Submit prompt. |
| `Ctrl-J` | Insert newline. |
| `Tab` / `Shift-Tab` | Move between panes. |
| `F1` | Open help. |
| `Alt-A` | Hide or show right column. |
| `Alt-C` | Recall queued guidance or request cancellation. |
| `Ctrl-D` | Exit. |
| `Esc` | Close modal or return focus to prompt. |

For every shortcut, display limit, startup state, and activity-card contract, see the [Mission Control technical reference](../features/mission-control-tui.md).
