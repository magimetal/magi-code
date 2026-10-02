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
        anyhow::ensure!(
            instance.removed_at.is_none(),
            "session working directories were removed; load history into another idle session"
        );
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
        let mut found: Option<ActiveInstanceManifest> = None;
        for workspace in self.list_workspaces()?.workspaces {
            for instance in self.list_instances(&workspace.id)?.0 {
                if instance.removed_at.is_some() {
                    continue;
                }
                if instance
                    .history_id
                    .as_ref()
                    .is_some_and(|id| id.as_str() == history_id)
                    && found.as_ref().is_none_or(|previous| {
                        instance.history_loaded_at > previous.history_loaded_at
                    })
                {
                    found = Some(instance);
                }
            }
        }
        found
            .map(|instance| self.instance_context(&instance))
            .transpose()
    }

    /// Display-only mappings include removed copies; manifests retain their aliases.
    pub(crate) fn history_root_mappings(
        &self,
        destination: &InstanceContext,
    ) -> anyhow::Result<Vec<(PathBuf, PathBuf)>> {
        let copies = self
            .workspace_dir(&destination.workspace_id)
            .canonicalize()?
            .join("copies");
        let mut mappings = Vec::new();
        for instance in self.list_instances(&destination.workspace_id)?.0 {
            for root in &instance.roots.roots {
                if let Some(current) = destination
                    .roots
                    .iter()
                    .find(|current| current.alias == root.alias)
                {
                    mappings.push((
                        copies.join(instance.id.to_string()).join(&root.alias),
                        current.copy.clone(),
                    ));
                    mappings.push((root.source_path.clone(), current.copy.clone()));
                }
            }
        }
        mappings.sort_by_key(|(path, _)| std::cmp::Reverse(path.components().count()));
        mappings.dedup();
        Ok(mappings)
    }

    pub(crate) fn replace_instance_history(
        &self,
        context: &InstanceContext,
        history: HistoryId,
    ) -> anyhow::Result<ActiveInstanceManifest> {
        self.update_instance(&context.workspace_id, &context.instance_id, |instance| {
            anyhow::ensure!(
                self.instance_context(instance)? == *context,
                "destination instance changed; old history retained"
            );
            if let Some(old) = instance.history_id.replace(history)
                && !instance.previous_history_ids.contains(&old)
            {
                anyhow::ensure!(
                    instance.previous_history_ids.len() < 4096,
                    "retained history limit reached"
                );
                instance.previous_history_ids.push(old);
            }
            instance.history_loaded_at = Some(chrono::Utc::now());
            Ok(())
        })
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
