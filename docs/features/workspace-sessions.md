# Workspace session lifecycle

Workspace manifests live under `$MC_HOME/workspaces`. Instance IDs identify working copies; history IDs identify JSONL conversations. Removing copies does not remove their histories, compaction archives, or checkpoints.

Roots and aliases are fixed per instance. Workspace root edits affect new instances only. Git copies preserve the committed tree, index, unstaged changes, and nonignored untracked files; ignored files are omitted unless tracked. Ordinary folders retain dotfiles and contents. Copies have independent Git objects and named remote destinations keep their original meaning, including relative local URLs. Session-name branches are local; integrate commits with ordinary Git fetch/merge/cherry-pick and copy non-Git changes manually. There is no automatic integration into source roots.

Working-copy isolation is not security sandboxing. Shell commands and explicitly permitted external paths can reach other files. Concurrency lasts only while Mission Control runs in the foreground; no daemon resumes work after exit.

## Workspaces pane

`Alt-1` opens Workspaces. Arrow keys select a row; `Enter` opens an active session without stopping other sessions. Status markers show running, idle, interrupted, error, and needs-input, including approvals waiting in an unselected session. Model and thinking controls remain in Prompt.

`Ctrl-W` creates a workspace from a name and absolute roots separated by `;`, then creates its first isolated session. `Ctrl-N` creates another session with a random-word name; names must be nonempty, printable, and at most 120 characters. `Ctrl-E` edits roots for new sessions only. `Ctrl-R` renames a session. `Ctrl-D` deletes selected session copies or an entire workspace after typing `DELETE`. Session deletion retains history; workspace deletion loses all retained history. Both discard uncommitted changes and local-only commits, never source roots.

`Ctrl-H` shows workspace histories separately from active instances. Select a destination session in that workspace first, then a history row; `Enter` opens a confirmation requiring `LOAD`. Loading keeps destination working directories and branches. `Ctrl-L` retries recovery. `Esc` cancels forms or requests cancellation of pending workspace work; already-published records remain visible.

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

Selection is saved globally, including switches back to parked sessions. Writes run off the UI thread; rapid switches keep the latest visible selection, and shutdown flushes it. Startup loads the registry before project settings, instructions, skills, MCP, and tools. Launch cwd never determines membership or selection. `--continue` restores the saved selection; without a saved selection, startup selects an available active instance. `--resume HISTORY_ID` requires an active workspace history. `--workspace WORKSPACE_ID --instance INSTANCE_ID` selects a particular setup; omitting `--instance` creates fresh copies.

When a history has been loaded into another instance, `--resume HISTORY_ID` selects its most recently recorded destination whose copies have not been removed, not its original copy or an unrelated saved workspace selection. Missing roots or busy attachment surface recovery rather than silently falling back.

Restart restores all active instances, including empty conversations, without queuing agent runs, approvals, or steering. Busy histories, missing roots, and damaged records remain recovery rows; startup never creates replacement sessions for them. An empty registry opens workspace creation. `--no-session` is rejected; `--prompt` requires an available workspace session. Updater restart attaches the exact active history without replaying the initial prompt.

## Delete workspace and history

Remove every instance's copies first, then confirm permanent deletion:

```bash
magi-code workspaces delete WORKSPACE_ID --yes
```

Deletion admits and validates associated primary histories and their compaction archives before removing them and their checkpoints. Attached histories, remaining copies, incompatible instance records, or histories referenced by another workspace block deletion. Manifests remain until history cleanup completes so a failed deletion can be retried.

## Format admission

Workspace manifests and history events require their supported `format_version`. Unversioned or unsupported records are rejected without migration. Discovery, permission repair, retention pruning, append, export, and compaction must leave their stored bytes unchanged. Incompatible manifests and associated temporary copy artifacts remain available for inspection rather than being treated as abandoned copies.

## Verification

Use the [risk-based testing guidance](risk-based-testing.md). These fixtures cover release-blocking isolation and data-retention risks at their owning boundaries; they do not claim exhaustive schedules, power-loss safety, or physical-terminal behavior.

| Contract | Executable fixture (Rust test name) |
| --- | --- |
| Two workspaces, two instances each, two Git roots plus one ordinary folder; independent concurrent history writes; process contention; root edits; rename; reload mappings; restart; removal and deletion | `workspace_lifecycle_matrix_keeps_roots_histories_and_writer_ownership_independent` in `src/workspaces/copies/lifecycle/tests.rs` |
| Four simultaneously waiting shell children across two workspaces and three folder roots; distinct output and exact approval replies; per-session provider/model/thinking; unchanged global settings; restart without runs or approvals | `concurrent_workspace_runs_route_output_and_approvals_then_restart_without_replay` in `src/tui/controller/app/workspaces/tests.rs` (Unix; approval events injected, provider calls not made) |
| Loaded history resumes newest destination across workspaces and conflicting launch directories | `reloaded_histories_resume_latest_destination_across_workspaces_and_launch_directories` in `src/cli/runtime_context/tests.rs` |
| Default, continue, updater restart, resume and explicit workspace/instance entry points ignore launch-directory project settings | `conflicting_launch_directories_restore_same_workspace_identity_and_roots` in `src/cli/runtime_context/tests.rs` |
| Later-root copy failure cleans unpublished copies; unsupported Git states never publish; source deletion does not invalidate objects or named remotes | `injected_io_failure_at_root_n_cleans_read_only_copies_and_allows_retry`, `unsupported_git_layouts_and_branch_collisions_never_publish_instances`, `alternates_and_linked_worktrees_become_self_contained`, `relative_named_fetch_and_push_destinations_keep_original_meaning` in `src/workspaces/copies/tests.rs` |
| Interrupted multi-root rename keeps unresolved journal; removal recovers before/after publication; live writer clones block path deletion | `interrupted_rename_rolls_back_and_keeps_journal_when_owned_ref_changed`, `removal_recovers_both_publication_boundaries_and_workspace_delete_requires_no_active_copies`, `removal_waits_for_writer_clones_and_preserves_compaction_archives_and_sources` in `src/workspaces/copies/lifecycle/tests.rs` |
| Legacy/future data remains unchanged during discovery, append, export, compaction, repair and pruning, including orphan archives and sidecars | `incompatible_sessions_are_never_listed_loaded_appended_or_pruned`, `incompatible_orphan_archives_keep_sidecars_and_checkpoint_ledgers`, `permission_repair_refuses_incompatible_history_without_changing_any_object` in `src/sessions/format.rs` |
| Same-process runtime contention and exclusive history reload; destination roots and historical evidence stay distinct | `reload_preserves_destination_identity_files_history_evidence_and_rejects_live_clones` in `src/tui/controller/app/history_reload/tests.rs` |
| Wrong-instance, retired-worker and stale-generation events denied; copied tools, instructions, skills, MCP, LSP and checkpoints retain their roots | `workspace_new_switches_copies_without_canceling_run_and_rejects_retired_events` in `src/tui/controller/app/session_runtime/workspace_tests.rs`; fixtures in `src/workspaces/runtime/` |
| Saved preference fallback and compaction do not change global defaults; ordinary single-project behavior remains covered | `startup_restores_session_preferences_without_a_turn_or_global_write_after_compaction` in `src/tui/controller/app/preferences/tests.rs`; `concurrent_shell_runs_keep_roots_models_output_and_settings_when_selection_changes` in `src/tui/controller/app/session_runtime/tests.rs` |
| Four-pane focus, stack, resize and narrow pinned layouts | `four_header_shortcuts_and_clicks_select_same_panels`, `header_modals_stack_in_opening_order_and_keep_independent_focus`, `stacked_header_modals_share_height_in_opening_order_after_resize`, `workspace_rows_remain_selectable_across_small_stacked_and_pinned_layouts` under `src/tui/input/` and `src/tui/render/` |

The cwd/model/session audit traced startup through `src/cli/runtime_context.rs`, workspace maintenance through `src/cli/workspaces.rs`, concurrent ownership through `src/tui/controller/app/session_runtime.rs`, and alias mapping through `src/workspaces/runtime.rs`. Startup's process cwd is not a workspace identity. Runtime cwd and model state travel with each session. Histories use separate writer admission from instance attachment. The resume fixture reproduced original-copy selection after reload; selecting the greatest `history_loaded_at` corrected it.

Executed locally on macOS arm64 with Rust/Cargo 1.98.1 and Apple Git 2.54.0:

```sh
cargo test --locked --lib workspace --quiet
cargo test --locked --quiet
cargo fmt --check
cargo check --locked --quiet
cargo clippy --locked --all-targets --all-features -- -D warnings
```

Workspace filter: 60 passed. Full suite: 4,297 library tests, 9 CLI smoke tests and 1 foundation test passed; 43 library tests ignored; binary and doc partitions contained no tests. Build, format and lint passed. Ignored tests were not executed. Linux, Windows, Rust 1.88, live providers and real-terminal checks have no local passing evidence here.

### Manual release checks

Use disposable repositories and a separate `MC_HOME`, never production histories. Record OS, terminal, Rust/Git versions, commands, observed outcomes, unresolved artifacts, and screenshots where useful. Do not mark a check passed from source inspection.

1. Repeat the lifecycle matrix on Linux and Windows and build with Rust 1.88. Include a single-root workspace, same-source roots in different workspaces, a moved source, and a missing source. Existing copies must work; new-copy failures must preserve existing sessions.
2. In a real terminal, open all four panels with `Alt-1/2/3/4`, pin with `Alt-A`, cycle focus, type into Prompt, switch sessions, resize wide/narrow, and close/reopen panels. Verify painted rows remain selectable, approvals stay with their sessions, and input reaches the focused pane. Test each supported terminal; Ratatui tests are layout evidence only.
3. With a configured provider and bash protection, run two sessions concurrently and trigger real approvals in both. Switch away and back; approve one and deny the other. Verify exact commands, output, model and thinking remain session-local. The offline routing fixture injects approval events and does not validate a live classifier or provider transport.
4. Terminate a disposable process during copy publication, between multi-root rename steps, and during copy removal. Restart and retry recovery. Verify either complete publication or rollback, unchanged sources/histories, and preserved journals when recovery cannot verify a ref. Injected fixture boundaries do not prove filesystem behavior after power loss.
5. Restart while a provider/tool is active and another session waits for approval. Confirm interrupted status and retained history; no prompt, steering or approval is replayed. Check a second process cannot attach either the history or copies until the first process's workers and writer clones retire. Measure memory/process usage with the intended session count; four-session tests do not establish scaling limits.
6. In a disposable installation, place unversioned and unsupported histories, manifests, archives, metadata and checkpoint ledgers beside supported records. Hash artifacts and record modes, then list, try to load, repair permissions, recover and prune. Confirm clear refusal, unchanged incompatible bytes/modes, no migration, and supported records still usable.

These manual checks remain required evidence before claiming platform, terminal, crash-safety, resource-scaling or live-provider coverage.
