//! Recoverable local-only ref changes and retirement of disposable copies.
use super::*;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct RenameRoot {
    alias: String,
    branch: String,
    head: String,
}

#[derive(Serialize, Deserialize)]
struct RenameJournal {
    format_version: u32,
    instance: ActiveInstanceManifest,
    name: String,
    roots: Vec<RenameRoot>,
}

impl WorkspaceStore {
    pub(crate) fn instance_writer_target(
        &self,
        workspace: &WorkspaceId,
        id: &ActiveInstanceId,
    ) -> PathBuf {
        self.instance_path(workspace, id).with_extension("attached")
    }

    pub(crate) fn rename_instance(
        &self,
        workspace: &WorkspaceId,
        id: &ActiveInstanceId,
        name: &str,
        manager: &crate::sessions::SessionManager,
    ) -> anyhow::Result<()> {
        self.read_instance(workspace, id)?;
        let _workspace = CrossProcessFileLock::acquire(&self.workspace_manifest_path(workspace))?;
        let _instance = self.lock_retired_instance(workspace, id)?;
        let instance = self.read_instance(workspace, id)?;
        let _history = self.lock_instance_history(&instance, manager)?;
        self.recover_rename(workspace, id)?;
        let instance = self.read_instance(workspace, id)?;
        anyhow::ensure!(
            instance.removed_at.is_none(),
            "session working directories were removed"
        );
        let name = required_name(name, "instance")?;
        if name == instance.name {
            return Ok(());
        }
        let cancellation = AgentCancellation::default();
        let operation = CopyOperation {
            cancellation: &cancellation,
            deadline: Instant::now() + Duration::from_secs(60),
        };
        let mut journal = RenameJournal {
            format_version: WORKSPACE_FORMAT_VERSION,
            instance: instance.clone(),
            name,
            roots: Vec::new(),
        };
        // Preflight every root before changing any ref.
        for copy in instance
            .copied_roots
            .as_ref()
            .context("instance has no copies")?
        {
            if copy.source_head.is_none() {
                continue;
            }
            let path = self.instance_root_path(workspace, id, &copy.alias)?;
            validate_owned_git_metadata(&path, &operation)?;
            let branch = copy.owned_branch.as_deref().unwrap_or(&instance.name);
            git::run(
                &path,
                &["check-ref-format", "--branch", &journal.name],
                &operation,
            )?;
            let refs = git::run(&path, &["for-each-ref", "--format=%(refname)"], &operation)?;
            anyhow::ensure!(
                !refs
                    .lines()
                    .any(|reference| reference == format!("refs/heads/{}", journal.name)),
                "session branch already exists in {}: {}",
                copy.alias,
                journal.name
            );
            let head = git::run(
                &path,
                &["rev-parse", "--verify", &format!("refs/heads/{branch}")],
                &operation,
            )?;
            journal.roots.push(RenameRoot {
                alias: copy.alias.clone(),
                branch: branch.to_owned(),
                head: head.trim().to_owned(),
            });
        }
        let journal_path = self.rename_journal_path(workspace, id);
        write_record(&journal_path, &journal)?;
        let result = (|| -> anyhow::Result<()> {
            for root in &journal.roots {
                self.rename_owned_ref(&journal, root, false, &operation)?;
            }
            let mut renamed = instance;
            renamed.name = journal.name.clone();
            renamed.updated_at = Utc::now();
            for copy in renamed.copied_roots.as_mut().unwrap() {
                if copy.source_head.is_some() {
                    copy.owned_branch = Some(journal.name.clone());
                }
            }
            write_record(&self.instance_path(workspace, id), &renamed)?;
            Ok(())
        })();
        if let Err(error) = result {
            // Publication may have succeeded despite a durability error. Recovery reads
            // the manifest before deciding whether to finish or roll back.
            if let Err(rollback) = self.recover_rename(workspace, id) {
                anyhow::bail!(
                    "rename failed: {error:#}; recovery blocked: {rollback:#}; journal retained"
                );
            }
            return Err(error);
        }
        fs::remove_file(&journal_path)?;
        sync_parent_dir(journal_path.parent().context("missing parent directory")?)?;
        Ok(())
    }

    fn rename_journal_path(&self, workspace: &WorkspaceId, id: &ActiveInstanceId) -> PathBuf {
        self.workspace_dir(workspace)
            .join(format!(".rename-v1-{id}.json"))
    }

    fn rename_owned_ref(
        &self,
        journal: &RenameJournal,
        root: &RenameRoot,
        rollback: bool,
        operation: &CopyOperation<'_>,
    ) -> anyhow::Result<()> {
        let path = self.instance_root_path(
            &journal.instance.workspace_id,
            &journal.instance.id,
            &root.alias,
        )?;
        validate_owned_git_metadata(&path, operation)?;
        git::run(
            &path,
            &["check-ref-format", "--branch", &root.branch],
            operation,
        )?;
        git::run(
            &path,
            &["check-ref-format", "--branch", &journal.name],
            operation,
        )?;
        let (old, new) = if rollback {
            (&journal.name, &root.branch)
        } else {
            (&root.branch, &journal.name)
        };
        let refs = git::run(
            &path,
            &["for-each-ref", "--format=%(objectname) %(refname)"],
            operation,
        )?;
        let old_ref = format!("refs/heads/{old}");
        let new_ref = format!("refs/heads/{new}");
        let head = |reference: &str| {
            refs.lines().find_map(|line| {
                let (head, name) = line.split_once(' ')?;
                (name == reference).then_some(head)
            })
        };
        if head(&old_ref).is_none() && head(&new_ref) == Some(root.head.as_str()) {
            return Ok(());
        }
        anyhow::ensure!(
            head(&old_ref) == Some(root.head.as_str()) && head(&new_ref).is_none(),
            "owned ref changed or destination collided in {}; recovery requires inspection",
            root.alias
        );
        // Explicit old ref: an unrelated checked-out branch is never renamed.
        git::run(&path, &["branch", "-m", old, new], operation)?;
        Ok(())
    }

    fn recover_rename(&self, workspace: &WorkspaceId, id: &ActiveInstanceId) -> anyhow::Result<()> {
        let path = self.rename_journal_path(workspace, id);
        if !path.try_exists()? {
            return Ok(());
        }
        let journal: RenameJournal = read_record(&path)?;
        anyhow::ensure!(
            &journal.instance.id == id && &journal.instance.workspace_id == workspace,
            "rename journal identity mismatch"
        );
        let instance = self.read_instance(workspace, id)?;
        anyhow::ensure!(
            instance.roots == journal.instance.roots,
            "rename root snapshot changed"
        );
        let published = instance.name == journal.name;
        anyhow::ensure!(
            published || instance.name == journal.instance.name,
            "rename manifest changed"
        );
        let cancellation = AgentCancellation::default();
        let operation = CopyOperation {
            cancellation: &cancellation,
            deadline: Instant::now() + Duration::from_secs(60),
        };
        for root in journal.roots.iter().rev() {
            self.rename_owned_ref(&journal, root, !published, &operation)?;
        }
        fs::remove_file(&path)?;
        sync_parent_dir(path.parent().context("missing parent directory")?)?;
        Ok(())
    }

    fn lock_retired_instance(
        &self,
        workspace: &WorkspaceId,
        id: &ActiveInstanceId,
    ) -> anyhow::Result<CrossProcessFileLock> {
        CrossProcessFileLock::try_acquire(&self.instance_writer_target(workspace, id))?
            .context("cleanup blocked: session is attached or workers have not retired; directories retained")
    }

    fn lock_instance_history(
        &self,
        instance: &ActiveInstanceManifest,
        manager: &crate::sessions::SessionManager,
    ) -> anyhow::Result<Option<crate::sessions::Session>> {
        instance
            .history_id
            .as_ref()
            .map(|history| {
                manager
                    .open(history.as_str().to_owned())?
                    .admit_standalone_writer()
            })
            .transpose()
    }

    /// Requires release of both runtime and clone-shared history admission. A live
    /// provider, tool or title job retains these leases, including during cleanup.
    pub(crate) fn remove_instance_copies(
        &self,
        workspace: &WorkspaceId,
        id: &ActiveInstanceId,
        manager: &crate::sessions::SessionManager,
        confirmed: bool,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            confirmed,
            "removal discards uncommitted and local-only work; confirm with --yes; history is retained"
        );
        self.read_instance(workspace, id)?;
        let _workspace = CrossProcessFileLock::acquire(&self.workspace_manifest_path(workspace))?;
        let _instance = self.lock_retired_instance(workspace, id)?;
        let mut instance = self.read_instance(workspace, id)?;
        let _history = self.lock_instance_history(&instance, manager)?;
        self.recover_rename(workspace, id)?;
        let parent = self.workspace_dir(workspace).join(COPIES_DIR);
        crate::sessions::validate_session_root(&parent)?;
        let copies = parent.join(id.to_string());
        let retired = parent.join(format!(".deleted-v1-{id}"));
        if instance.removed_at.is_none() {
            if copies.try_exists()? {
                crate::sessions::validate_session_root(&copies)?;
                let canonical = copies.canonicalize()?;
                for root in &instance.roots.roots {
                    let source = root
                        .source_path
                        .canonicalize()
                        .unwrap_or_else(|_| root.source_path.clone());
                    anyhow::ensure!(
                        !source.starts_with(&canonical) && !canonical.starts_with(&source),
                        "copy removal overlaps a source root"
                    );
                }
                anyhow::ensure!(!retired.try_exists()?, "pending removal requires recovery");
                fs::rename(&copies, &retired)?;
                sync_parent_dir(copies.parent().context("missing parent directory")?)?;
            }
            instance.removed_at = Some(Utc::now());
            instance.updated_at = Utc::now();
            write_record(&self.instance_path(workspace, id), &instance)?;
        }
        if retired.try_exists()? {
            crate::sessions::validate_session_root(&retired)?;
        }
        files::remove_tree(&retired)?;
        sync_parent_dir(retired.parent().context("missing parent directory")?)?;
        Ok(())
    }

    pub(crate) fn recover_instance_lifecycle(
        &self,
        workspace: &WorkspaceId,
        id: &ActiveInstanceId,
        manager: &crate::sessions::SessionManager,
    ) -> anyhow::Result<()> {
        self.read_instance(workspace, id)?;
        let _workspace = CrossProcessFileLock::acquire(&self.workspace_manifest_path(workspace))?;
        let _instance = self.lock_retired_instance(workspace, id)?;
        let instance = self.read_instance(workspace, id)?;
        let _history = self.lock_instance_history(&instance, manager)?;
        self.recover_rename(workspace, id)?;
        let parent = self.workspace_dir(workspace).join(COPIES_DIR);
        crate::sessions::validate_session_root(&parent)?;
        let retired = parent.join(format!(".deleted-v1-{id}"));
        if instance.removed_at.is_some() {
            if retired.try_exists()? {
                crate::sessions::validate_session_root(&retired)?;
            }
            files::remove_tree(&retired)?;
        } else if retired.try_exists()? {
            crate::sessions::validate_session_root(&retired)?;
            let copies = parent.join(id.to_string());
            anyhow::ensure!(
                !copies.try_exists()?,
                "both live and retired copies exist; inspect before recovery"
            );
            fs::rename(&retired, copies)?;
        }
        sync_parent_dir(retired.parent().context("missing parent directory")?)?;
        Ok(())
    }

    pub(crate) fn delete_workspace(
        &self,
        workspace: &WorkspaceId,
        manager: &crate::sessions::SessionManager,
        confirmed: bool,
    ) -> anyhow::Result<()> {
        anyhow::ensure!(
            confirmed,
            "workspace deletion permanently removes histories; confirm with --yes after removing active sessions"
        );
        self.read_workspace(workspace)?;
        let _registry = CrossProcessFileLock::acquire(&self.root.join(REGISTRY_LOCK_TARGET))?;
        let _workspace = CrossProcessFileLock::acquire(&self.workspace_manifest_path(workspace))?;
        let (instances, incompatible) = self.list_instances(workspace)?;
        let path = self.workspace_dir(workspace);
        crate::sessions::validate_session_root(&path)?;
        let canonical = path.canonicalize()?;
        for root in self
            .read_workspace(workspace)?
            .roots
            .roots
            .iter()
            .chain(instances.iter().flat_map(|instance| &instance.roots.roots))
        {
            let source = root
                .source_path
                .canonicalize()
                .unwrap_or_else(|_| root.source_path.clone());
            anyhow::ensure!(
                !source.starts_with(&canonical) && !canonical.starts_with(&source),
                "workspace deletion overlaps a source root"
            );
        }
        anyhow::ensure!(
            incompatible.is_empty(),
            "incompatible instances retained; workspace cannot be deleted"
        );
        let mut leases = Vec::new();
        let mut histories = std::collections::BTreeSet::new();
        for instance in &instances {
            anyhow::ensure!(
                instance.removed_at.is_some() || instance.copied_roots.is_none(),
                "remove every active session's working directories before deleting workspace/history"
            );
            leases.push(self.lock_retired_instance(workspace, &instance.id)?);
            anyhow::ensure!(
                !self
                    .rename_journal_path(workspace, &instance.id)
                    .try_exists()?,
                "pending rename requires recovery"
            );
            histories.extend(
                instance
                    .history_id
                    .iter()
                    .chain(&instance.previous_history_ids)
                    .map(|id| id.as_str().to_owned()),
            );
        }
        for other in self.list_workspaces()?.workspaces {
            if &other.id == workspace {
                continue;
            }
            let (other_instances, incompatible) = self.list_instances(&other.id)?;
            anyhow::ensure!(
                incompatible.is_empty(),
                "cannot verify history references in an incompatible workspace"
            );
            anyhow::ensure!(
                !other_instances.iter().any(|instance| instance
                    .history_id
                    .iter()
                    .chain(&instance.previous_history_ids)
                    .any(|id| histories.contains(id.as_str()))),
                "history is referenced by another workspace; retained"
            );
        }
        let sessions = histories
            .into_iter()
            .map(|id| {
                let session = manager.open(id)?.admit_standalone_writer()?;
                session.validate_history_deletion()?;
                Ok(session)
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        for session in &sessions {
            session.delete_history_artifacts()?;
        }
        files::remove_tree(&path)?;
        sync_parent_dir(path.parent().context("missing parent directory")?)?;
        Ok(())
    }
}

fn validate_owned_git_metadata(path: &Path, operation: &CopyOperation<'_>) -> anyhow::Result<()> {
    let git_dir = path.join(".git");
    anyhow::ensure!(
        fs::symlink_metadata(&git_dir)?.is_dir(),
        "Git metadata is no longer an independent directory"
    );
    for unsupported in ["commondir", "worktrees"] {
        anyhow::ensure!(
            !git_dir.join(unsupported).try_exists()?,
            "shared Git metadata is unsupported for session rename"
        );
    }
    anyhow::ensure!(
        fs::canonicalize(Path::new(
            git::run(path, &["rev-parse", "--absolute-git-dir"], operation)?.trim()
        ))? == fs::canonicalize(&git_dir)?,
        "Git metadata points outside owned copy"
    );
    fn check(
        path: &Path,
        operation: &CopyOperation<'_>,
        depth: usize,
        count: &mut usize,
    ) -> anyhow::Result<()> {
        operation.check()?;
        *count += 1;
        anyhow::ensure!(
            depth <= 128 && *count <= 32768,
            "Git metadata inspection limit exceeded"
        );
        let metadata = match fs::symlink_metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        anyhow::ensure!(
            !metadata.file_type().is_symlink(),
            "Git metadata contains a link: {}",
            path.display()
        );
        if metadata.is_dir() {
            for entry in fs::read_dir(path)? {
                check(&entry?.path(), operation, depth + 1, count)?;
            }
        } else {
            anyhow::ensure!(metadata.is_file(), "Git metadata is not a regular file");
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                anyhow::ensure!(
                    metadata.nlink() == 1,
                    "Git metadata contains a shared hardlink"
                );
            }
        }
        Ok(())
    }
    let mut count = 0;
    for name in ["HEAD", "config", "packed-refs", "refs", "logs"] {
        check(&git_dir.join(name), operation, 0, &mut count)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
