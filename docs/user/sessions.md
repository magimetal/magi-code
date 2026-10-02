# Sessions and context

Sessions preserve conversations so you can leave, resume, branch, export, and manage context.

## Start or resume work

Running `magi-code` restores workspace sessions independently of launch directory. With no workspace, creation opens first: enter a name and absolute root paths to create one first session.

```sh
magi-code --continue
magi-code --resume <SESSION_ID>
```

- `--continue` opens the saved workspace selection.
- `--resume` opens an active workspace history.
- `--no-session` is unavailable; work requires a workspace session.

Inside Mission Control, `Alt-1` opens Workspaces; `Ctrl-W` creates a workspace, `Ctrl-N` creates a session, and `/new` opens the session-name form. `Ctrl-H` shows retained histories.

Switching with `/sessions` or starting `/new` leaves running conversations active. Return to a session to see its output or answer its pending approval. Exiting cancels and waits for provider workers; an in-flight request may finish before shutdown returns.

Explicit `/model` and thinking choices belong to the current saved session, not global defaults. Resume uses cached model availability. If restoration fails, the destination default model remains active, a warning explains why, and the saved preference remains intact. Unsupported requested thinking resolves to the active model's supported default.

## Isolated workspace sessions

For an existing logical workspace record:

```sh
magi-code --workspace <WORKSPACE_ID>
magi-code --workspace <WORKSPACE_ID> --instance <INSTANCE_ID>
```

The first command copies every workspace root into a new instance. The second attaches its saved copies and history. Create workspaces through Workspaces (`Alt-1`, then `Ctrl-W`).

Within a workspace, `/new` creates fresh copies without stopping another session. `/sessions` includes published empty instances. Tools use `<root_alias>/...` paths; Changes combines Git roots with alias-prefixed filenames. Project settings belong to the logical workspace record, not one copied root. Existing runtimes retain their settings snapshots; restart to apply edits consistently.

While a bash approval waits, `Ctrl-S` opens sessions and `Ctrl-N` starts another session without answering it. Return to the original session to approve its exact pending request. Working copies are not a security sandbox: shell commands and explicitly permitted external paths can still reach other files.

### Root snapshots and copied files

Each session keeps the roots and aliases recorded at creation. Editing workspace roots changes future sessions only. Moving or deleting a source does not move existing copies; creating fresh copies requires available sources.

Git roots preserve committed files, staged changes, unstaged changes, and untracked files that Git does not ignore. Ignored files such as `.env` and `node_modules` are omitted unless tracked. Ordinary folders copy their contents, including dotfiles. Supply required local dependencies or configuration inside each copy before running commands; do not assume ignored secrets were copied.

Unsupported Git layouts stop creation without publishing a usable session. See [workspace lifecycle](../features/workspace-sessions.md) for recovery and deletion rules.

### Integrate Git work

Each copied Git root has independent Git objects and a local session-name branch. Commits and edits stay there until you integrate them yourself. Source remote URLs retain their destination meaning; there is no added remote pointing back to the source. Renaming a session changes owned local branches, not remote refs.

Review and commit changes inside each copied root. To bring a committed branch into its source repository, use ordinary Git commands, for example:

```sh
git -C /path/to/source fetch /absolute/path/to/copied/root session-name
git -C /path/to/source merge FETCH_HEAD
```

Check the destination branch and handle conflicts before merging. Integrate each Git root separately. Copy ordinary-folder changes manually. Removing session copies discards uncommitted changes and commits that you have not saved elsewhere.

### Retained history and concurrency

Deleting a session's copies retains conversation history, compaction archives, and checkpoints. Deleting an entire workspace permanently deletes its retained histories after every copy has been removed. Neither operation deletes source roots.

To read retained history as an active conversation, choose an idle destination session in that workspace, open histories with `Ctrl-H`, then confirm `LOAD`. `/sessions --load HISTORY_ID` does the same. Destination files, branches, aliases, and instance ID stay unchanged; history is not a filesystem snapshot. Saved model and requested thinking choices restore when available. An attached history cannot be loaded by another runtime or process.

Concurrent sessions run only while this Mission Control process stays open. There is no background service. Exit cancels runs and waits for cleanup; restart restores sessions without resuming prompts, approvals, or steering. Run a new prompt when ready.

## Manage context

Long conversations eventually approach a model's context limit. `/compact` asks a provider to summarize earlier work, then continues from that summary. Local history remains available even though future provider requests use compacted context.

Automatic compaction can be configured under `/settings` → **Context**. Keep it enabled for long-running work unless you need manual control over every compaction.

Compaction uses a provider call and can consume quota.

## Rewind work

Enter `/changes` to inspect recorded change checkpoints. `/rewind` creates a new session from an earlier prompt and can restore tracked file state when a suitable checkpoint exists.

Rewind does not truncate the original session. Review the result: external changes, shell side effects, and unsupported files may not be recoverable.

Workspace conversation rewind creates another instance from the current copies. With file restoration enabled, only the fork's mapped roots change; the original copies remain intact.

## Export a session

Enter `/export` while idle. Magi-code writes a ZIP containing the raw session and related history.

Exports are unencrypted and may include prompts, responses, tool data, repository paths, and source content. Inspect an export before sharing it.

## Delete old sessions

```text
/prune-sessions
/prune-sessions 7
```

The default removes sessions older than 30 days. Supplying a number changes the cutoff. Active sessions remain. Deletion is permanent for resume purposes.

## Progress summaries

Open **Summary** or press `Alt-4`, then choose **Start**. The session summarizer turns recent activity into short progress entries.

Summarizing makes additional provider calls and sends recent session activity after redaction. It is a progress view, not a complete audit and not a replacement for compaction.

To enable it automatically, set:

```json
{
  "agent": {
    "summarizer": { "auto_start": true }
  }
}
```

You can select a separate summarizer provider, model, reasoning level, and replacement prompt in settings.

## Advanced reference

See [Sessions, context, and cache](../features/sessions-context-cache.md) and [Session summarizer](../features/session-summarizer.md) for retention, checkpoint, export, compaction, storage, and provider-call details.
