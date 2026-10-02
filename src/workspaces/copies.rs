//! Independent working-copy creation. Manifests publish only after all roots succeed.
mod files;
mod git;
mod lifecycle;

use super::*;
use crate::cancellation::AgentCancellation;
use anyhow::Context;
use std::{
    fs, io,
    path::PathBuf,
    time::{Duration, Instant},
};

const COPIES_DIR: &str = "copies";
const COPY_STAGING_PREFIX: &str = ".copy-staging-v1-";

pub(super) struct CopyOperation<'a> {
    cancellation: &'a AgentCancellation,
    deadline: Instant,
}

impl CopyOperation<'_> {
    fn check(&self) -> anyhow::Result<()> {
        self.cancellation.check()?;
        anyhow::ensure!(Instant::now() < self.deadline, "workspace copy timed out");
        Ok(())
    }
}

impl WorkspaceStore {
    /// Creates independent roots and publishes the instance only after verification.
    /// Metadata-only instances from `create_instance` have no usable working-copy path.
    pub(crate) fn create_isolated_instance(
        &self,
        workspace_id: &WorkspaceId,
        name: &str,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        self.create_isolated_instance_with_progress(workspace_id, name, cancellation, |_| Ok(()))
    }

    /// Reports each staged root, not readiness. Reporter errors abort publication.
    pub(crate) fn create_isolated_instance_with_progress(
        &self,
        workspace_id: &WorkspaceId,
        name: &str,
        cancellation: &AgentCancellation,
        root_copied: impl FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        self.copy_instance_roots(workspace_id, name, cancellation, None, root_copied)
    }

    pub(crate) fn fork_isolated_instance(
        &self,
        context: &runtime::InstanceContext,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        self.copy_instance_roots(
            &context.workspace_id,
            "rewind",
            cancellation,
            Some(context),
            |_| Ok(()),
        )
    }

    fn copy_instance_roots(
        &self,
        workspace_id: &WorkspaceId,
        name: &str,
        cancellation: &AgentCancellation,
        fork: Option<&runtime::InstanceContext>,
        mut root_copied: impl FnMut(&str) -> anyhow::Result<()>,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        let name = required_name(name, "instance")?;
        let operation = CopyOperation {
            cancellation,
            deadline: Instant::now() + Duration::from_secs(300),
        };
        operation.check()?;
        self.read_workspace(workspace_id)?;
        let lock_deadline = operation
            .deadline
            .min(Instant::now() + Duration::from_secs(30));
        #[cfg(unix)]
        let lock = CrossProcessFileLock::acquire_until_cancellable(
            &self.workspace_manifest_path(workspace_id),
            lock_deadline,
            || cancellation.is_canceled(),
        );
        #[cfg(not(unix))]
        let lock = CrossProcessFileLock::acquire_until(
            &self.workspace_manifest_path(workspace_id),
            lock_deadline,
        );
        operation.check()?;
        let _lock = lock?;
        let mut workspace = self.read_workspace(workspace_id)?;
        let mut copy_roots = workspace.roots.roots.clone();
        if let Some(context) = fork {
            let parent = self.read_instance(workspace_id, &context.instance_id)?;
            anyhow::ensure!(
                self.instance_context(&parent)? == *context,
                "fork instance changed"
            );
            workspace.roots = parent.roots;
            copy_roots = workspace.roots.roots.clone();
            for root in &mut copy_roots {
                root.source_path = self
                    .instance_root_path(workspace_id, &context.instance_id, &root.alias)?
                    .canonicalize()?;
            }
        }
        crate::sessions::validate_session_root(
            &self.workspace_dir(workspace_id).join(INSTANCES_DIR),
        )?;
        let config_root =
            fs::canonicalize(self.root.parent().context("missing configuration root")?)?;
        for (index, root) in copy_roots.iter().enumerate() {
            let source = fs::canonicalize(&root.source_path).with_context(|| {
                format!(
                    "source root {} unavailable; repair root or edit workspace roots",
                    root.source_path.display()
                )
            })?;
            anyhow::ensure!(
                source == root.source_path && source.is_dir(),
                "source root changed: {}",
                root.source_path.display()
            );
            anyhow::ensure!(
                fork.is_some()
                    || (!source.starts_with(&config_root) && !config_root.starts_with(&source)),
                "source root overlaps CONFIG_DIR: {}",
                source.display()
            );
            for other in &copy_roots[..index] {
                anyhow::ensure!(
                    !source.starts_with(&other.source_path)
                        && !other.source_path.starts_with(&source),
                    "nested workspace roots are unsupported"
                );
            }
        }
        let now = Utc::now();
        let mut instance = ActiveInstanceManifest {
            format_version: WORKSPACE_FORMAT_VERSION,
            id: ActiveInstanceId::generate(),
            workspace_id: workspace.id,
            name,
            title: None,
            created_at: now,
            updated_at: now,
            roots: workspace.roots,
            copied_roots: Some(Vec::new()),
            history_id: None,
            removed_at: None,
            previous_history_ids: Vec::new(),
            history_loaded_at: None,
            unknown_fields: Map::new(),
        };
        let parent = self.workspace_dir(workspace_id).join(COPIES_DIR);
        create_private_dir(&parent)?;
        let staging = parent.join(format!("{COPY_STAGING_PREFIX}{}", instance.id));
        let destination = parent.join(instance.id.to_string());
        create_private_dir(&staging)?;
        let result = (|| {
            let mut snapshots = Vec::new();
            for root in &copy_roots {
                operation.check()?;
                let target = staging.join(&root.alias);
                let snapshot = files::Snapshot::capture(root, &operation)
                    .with_context(|| format!("capturing root {}", root.alias))?;
                let head = match root.kind {
                    WorkspaceRootKind::Git => Some(
                        git::copy_repository(root, &target, &instance.name, &snapshot, &operation)
                            .with_context(|| format!("copying Git root {}", root.alias))?,
                    ),
                    WorkspaceRootKind::Directory => {
                        create_private_dir(&target)?;
                        snapshot.copy_to(&root.source_path, &target, &operation)?;
                        None
                    }
                };
                instance.copied_roots.as_mut().unwrap().push(CopiedRoot {
                    alias: root.alias.clone(),
                    source_head: head,
                    owned_branch: (root.kind == WorkspaceRootKind::Git)
                        .then(|| instance.name.clone()),
                });
                snapshots.push(snapshot);
                root_copied(&root.alias)?;
            }
            files::sync_tree(&staging, &operation)?;
            // Recheck every source, including earlier roots changed while later ones copied.
            for (root, before) in copy_roots.iter().zip(snapshots) {
                let after = files::Snapshot::capture(root, &operation)?;
                anyhow::ensure!(
                    before == after,
                    "source changed during copy: {}",
                    root.alias
                );
            }
            operation.check()?;
            fs::rename(&staging, &destination)?;
            sync_parent_dir(&parent)?;
            write_record(&self.instance_path(workspace_id, &instance.id), &instance)?;
            Ok(())
        })();
        if let Err(error) = result {
            // An atomic-write sync error can mean the manifest is already visible. Never
            // remove its roots; report uncertain publication for caller reconciliation.
            if !fs::symlink_metadata(self.instance_path(workspace_id, &instance.id))
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            {
                anyhow::bail!(
                    "instance {} may be published; inspect before retrying: {error:#}",
                    instance.id
                );
            }
            for path in [&staging, &destination] {
                if let Err(cleanup) = files::remove_tree(path) {
                    anyhow::bail!(
                        "copy failed: {error:#}; cleanup failed at {}: {cleanup}; run workspace recovery",
                        path.display()
                    );
                }
            }
            return Err(error);
        }
        Ok(instance)
    }

    /// Alias routing uses the persisted copy, never cwd or the original source directory.
    pub(crate) fn instance_root_path(
        &self,
        workspace_id: &WorkspaceId,
        instance_id: &ActiveInstanceId,
        alias: &str,
    ) -> anyhow::Result<PathBuf> {
        let instance = self.read_instance(workspace_id, instance_id)?;
        let copies = instance
            .copied_roots
            .context("instance has no published working copies")?;
        anyhow::ensure!(
            instance.roots.roots.iter().any(|root| root.alias == alias)
                && copies.iter().any(|root| root.alias == alias),
            "instance has no copied root {alias}"
        );
        let parent = self.workspace_dir(workspace_id).join(COPIES_DIR);
        let directory = parent.join(instance_id.to_string());
        for path in [&parent, &directory] {
            crate::sessions::validate_session_root(path)?;
        }
        let path = directory.join(alias);
        anyhow::ensure!(
            fs::symlink_metadata(&path)?.is_dir(),
            "copied root is not a directory"
        );
        Ok(path)
    }

    // Called with the workspace lock held, so no in-flight creation can be removed.
    pub(super) fn recover_copies(&self, workspace_id: &WorkspaceId) -> anyhow::Result<usize> {
        let parent = self.workspace_dir(workspace_id).join(COPIES_DIR);
        match fs::symlink_metadata(&parent) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(error) => return Err(error.into()),
            Ok(_) => {}
        }
        crate::sessions::validate_session_root(&parent)?;
        let mut removed = 0;
        for entry in fs::read_dir(&parent)? {
            let entry = entry?;
            if !entry.file_type()?.is_dir() {
                continue;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            let staging = name.strip_prefix(COPY_STAGING_PREFIX);
            let Ok(id) = ActiveInstanceId::try_from(staging.unwrap_or(&name).to_string()) else {
                continue;
            };
            let manifest = self.instance_path(workspace_id, &id);
            if fs::symlink_metadata(&manifest)
                .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            {
                files::remove_tree(&entry.path())?;
                removed += 1;
            }
        }
        sync_parent_dir(&parent)?;
        Ok(removed)
    }
}

#[cfg(test)]
mod tests;
