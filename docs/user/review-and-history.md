# Review changes

Mission Control can show current Git worktree changes and attach local review comments to specific lines.

## Open Changes

Click **Changes** on the right rail or press `Shift-Tab` from Transcript.

- Choose a file in the Files column.
- Move through original and changed lines with arrow keys.
- Press `Enter` on a line to add or edit a comment.
- Press `F5` to refresh after files change.

Original and Diff panes scroll together by corresponding source lines. `Shift` plus mouse wheel scrolls horizontally.

## Save review comments

In the comment editor:

- `Enter` inserts a newline.
- `Alt-S` saves.
- `Alt-R` resolves or reopens an existing comment.
- `Alt-D` deletes it.
- `Esc` cancels before saving starts.

Comments belong to the Git worktree, not one conversation. They remain available after switching sessions or restarting magi-code.

## Send comments to the agent

Saving a comment does not send it to a provider. Add `#diff-changes` to a prompt:

```text
Address these review comments and run relevant checks. #diff-changes
```

Only unresolved comments are added. The expansion includes comment text and line context, not the complete diff.

Once sent, that expanded text becomes part of session and provider history. Resolving or deleting the local comment does not remove earlier copies.

## Understand stale comments

Magi-code attempts to follow commented lines when files change. A comment becomes stale when its original location is missing or ambiguous. Check stale locations before asking the agent to act; delete and recreate a comment to establish a new anchor.

## Prompt-history suggestions

Mission Control also suggests previously submitted single-line prompts:

- `Right Arrow` accepts a visible suggestion at the end of the draft.
- `Esc` hides it until the draft changes.

Suggestions are scoped to the repository, shared across its sessions, and stored locally. Prompts detected as containing secrets or absolute paths are excluded, but detection cannot guarantee sensitive text will never be stored.

Start with `MC_PROMPT_HISTORY=0 magi-code` to disable loading and recording suggestions.

## Advanced reference

See [Diff review](../features/diff-review.md) and [Prompt-history suggestions](../features/prompt-history.md) for storage, privacy, reanchoring, and limits.
