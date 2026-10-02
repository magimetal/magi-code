//! Immutable runtime routing for a published active instance.
use super::{ActiveInstanceId, ActiveInstanceManifest, HistoryId, WorkspaceId, WorkspaceStore};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RuntimeRoot {
    pub(crate) alias: String,
    pub(crate) source: PathBuf,
    pub(crate) copy: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct InstanceContext {
    pub(crate) workspace_id: WorkspaceId,
    pub(crate) instance_id: ActiveInstanceId,
    pub(crate) history_id: Option<HistoryId>,
    pub(crate) roots: Vec<RuntimeRoot>,
    pub(crate) cwd: PathBuf,
    pub(crate) manifest_path: PathBuf,
}

impl WorkspaceStore {
    /// Admission under the instance lock prevents competing attachments from
    /// creating different histories for the same published copies.
    pub(crate) fn ensure_instance_history(
        &self,
        instance: &ActiveInstanceManifest,
        manager: &crate::sessions::SessionManager,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        self.update_instance(&instance.workspace_id, &instance.id, |instance| {
            let context = self.instance_context(instance)?;
            if instance.history_id.is_none() {
                let session = manager.create()?;
                crate::sessions::record_session_event(
                    Some(&session),
                    &context.cwd,
                    crate::sessions::SessionEventKind::Diagnostic,
                    serde_json::json!({"level":"info", "message":"workspace instance created"}),
                )?;
                instance.history_id = Some(session.id().to_owned().try_into()?);
            }
            Ok(())
        })
    }

    pub(crate) fn instance_context(
        &self,
        instance: &ActiveInstanceManifest,
    ) -> anyhow::Result<InstanceContext> {
        anyhow::ensure!(!instance.roots.roots.is_empty(), "instance has no roots");
        let roots = instance
            .roots
            .roots
            .iter()
            .map(|root| {
                Ok(RuntimeRoot {
                    alias: root.alias.clone(),
                    source: root.source_path.clone(),
                    copy: self
                        .instance_root_path(&instance.workspace_id, &instance.id, &root.alias)?
                        .canonicalize()?,
                })
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let cwd = roots[0]
            .copy
            .parent()
            .ok_or_else(|| anyhow::anyhow!("copied root has no parent"))?
            .to_path_buf();
        Ok(InstanceContext {
            workspace_id: instance.workspace_id.clone(),
            instance_id: instance.id.clone(),
            history_id: instance.history_id.clone(),
            roots,
            cwd,
            manifest_path: self.workspace_manifest_path(&instance.workspace_id),
        })
    }

    pub(crate) fn context_for_history(
        &self,
        history_id: &str,
    ) -> anyhow::Result<Option<InstanceContext>> {
        let mut found = None;
        for workspace in self.list_workspaces()?.workspaces {
            for instance in self.list_instances(&workspace.id)?.0 {
                if instance
                    .history_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == history_id)
                {
                    anyhow::ensure!(
                        found.is_none(),
                        "history is associated with multiple instances"
                    );
                    found = Some(self.instance_context(&instance)?);
                }
            }
        }
        Ok(found)
    }

    pub(crate) fn mutate_settings(
        &self,
        id: &WorkspaceId,
        mutate: impl FnOnce(&mut serde_json::Value) -> anyhow::Result<()>,
    ) -> anyhow::Result<bool> {
        let mut changed = false;
        self.update_workspace(id, |manifest| {
            let before = serde_json::Value::Object(manifest.settings.clone());
            let mut raw = before.clone();
            mutate(&mut raw)?;
            manifest.settings = raw
                .as_object()
                .ok_or_else(|| anyhow::anyhow!("workspace settings must be an object"))?
                .clone();
            changed = raw != before;
            Ok(())
        })?;
        Ok(changed)
    }
}

impl InstanceContext {
    pub(crate) fn root_for_path(&self, path: &Path) -> Option<&RuntimeRoot> {
        self.roots.iter().find(|root| path.starts_with(&root.copy))
    }
}

impl InstanceContext {
    pub(crate) fn map_source_path(&self, path: &Path) -> PathBuf {
        self.roots
            .iter()
            .find_map(|root| {
                path.strip_prefix(&root.source)
                    .ok()
                    .map(|relative| root.copy.join(relative))
            })
            .unwrap_or_else(|| path.to_path_buf())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod service_tests;
