# Workspace session lifecycle

Workspace manifests live under `$MC_HOME/workspaces`. Instance IDs identify working copies; history IDs identify JSONL conversations. Removing copies does not remove their histories, compaction archives, or checkpoints.

## Rename or remove copies

Find IDs with `magi-code workspaces list`. Quit processes attached to the instance before rename, removal, or recovery. Idle attachment still holds exclusive admission; a running tool, provider, title, or summary worker can keep cleanup blocked after cancellation.

```bash
magi-code workspaces rename-session WORKSPACE_ID INSTANCE_ID new-name
magi-code workspaces remove-session WORKSPACE_ID INSTANCE_ID --yes
magi-code workspaces recover-session WORKSPACE_ID INSTANCE_ID
```

Rename changes the instance display name and recorded owned local branches across Git roots. It never pushes, changes remote refs, or renames an unrelated checked-out branch. Non-Git roots retain their files. Every root is checked before the first rename. Collisions, missing owned refs, shared Git metadata, or changed refs during the operation block publication.

Rename journals survive interruption. Recovery rolls back an unpublished rename or finishes one whose manifest was published. If rollback cannot verify a ref, the journal stays and the command reports blocked recovery; inspect the repository before retrying.

**Copy removal discards uncommitted changes and local-only commits.** `--yes` confirms that loss. Source roots and other instances are not removal targets. Copies are moved aside before the removal marker is published. Recovery restores them if publication was interrupted, or finishes removal after publication. Failed cleanup remains retryable and never reports success.

## Load retained history

Inside another idle session in the same workspace:

```text
/sessions --load HISTORY_ID
```

This changes history, not the destination instance ID, aliases, files, branches, instructions, or tool roots. The previous history remains listed by `magi-code workspaces list`. The ordinary `/sessions` picker lists instances whose copies remain available.

The source history must not be attached elsewhere. Replacement checks actual worker ownership and pending approvals, retires summary observation off-thread, waits for retained writer/tool/title clones, and records the old model preference before detach. Final retirement and exclusive runtime admission must succeed before the instance manifest changes. Rejected loads keep the old attachment and selection; a retirement timeout also reports blocked cleanup. A published attachment is applied even if cancellation arrives afterward; a directory-sync failure reports uncertain durability without reverting the live attachment.

Recorded cwd and tool evidence stay unchanged. Files display maps recorded working-copy and source paths to destination roots by alias, including paths from removed copies. Tool execution keeps destination roots. A provider-visible filesystem-change note tells the next turn to inspect current roots rather than assume earlier contents still exist.

Saved model selection is restored only when cached, enabled, and ready. Otherwise the destination model stays and a warning explains the fallback. Unsupported requested thinking uses effective default thinking; the saved request stays in history.

## Restart

Selection is saved per workspace, including switches back to parked sessions. Writes run off the UI thread; rapid switches keep the latest visible selection, and shutdown flushes it. Launching without session flags from an unambiguous matching source root or copy restores its selected setup and history. An unrelated cwd is unaffected. Explicit `--workspace WORKSPACE_ID --instance INSTANCE_ID` selects a particular setup.

Restart never queues an interrupted prompt. If automatic restoration finds a busy or unavailable history, it preserves that instance and creates a new idle isolated session in the workspace, with a warning. Explicit resume still rejects contention.

## Delete workspace and history

Remove every instance's copies first, then confirm permanent deletion:

```bash
magi-code workspaces delete WORKSPACE_ID --yes
```

Deletion admits and validates associated primary histories and their compaction archives before removing them and their checkpoints. Attached histories, remaining copies, incompatible instance records, or histories referenced by another workspace block deletion. Manifests remain until history cleanup completes so a failed deletion can be retried.
