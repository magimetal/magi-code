//! Persist selection, not execution. Restart never queues interrupted prompts.
use super::*;

#[derive(Serialize, Deserialize)]
struct SelectedInstance {
    format_version: u32,
    workspace_id: WorkspaceId,
    instance_id: ActiveInstanceId,
}

impl WorkspaceStore {
    pub(crate) fn save_instance_setup(
        &self,
        context: &runtime::InstanceContext,
    ) -> anyhow::Result<()> {
        let _lock =
            CrossProcessFileLock::acquire(&self.workspace_manifest_path(&context.workspace_id))?;
        let instance = self.read_instance(&context.workspace_id, &context.instance_id)?;
        anyhow::ensure!(
            instance.removed_at.is_none(),
            "cannot select a removed instance"
        );
        write_record(
            &self
                .workspace_dir(&context.workspace_id)
                .join(".selected-v1.json"),
            &SelectedInstance {
                format_version: WORKSPACE_FORMAT_VERSION,
                workspace_id: context.workspace_id.clone(),
                instance_id: context.instance_id.clone(),
            },
        )
    }

    /// Only an unambiguous workspace containing cwd can override a fresh launch.
    pub(crate) fn setup_for_cwd(
        &self,
        cwd: &Path,
    ) -> anyhow::Result<Option<ActiveInstanceManifest>> {
        let cwd = cwd.canonicalize()?;
        let mut selected = Vec::new();
        for workspace in self.list_workspaces()?.workspaces {
            let path = self.workspace_dir(&workspace.id).join(".selected-v1.json");
            if !path.try_exists()? {
                continue;
            }
            let setup: SelectedInstance = read_record(&path)?;
            anyhow::ensure!(
                setup.workspace_id == workspace.id,
                "saved setup identity mismatch"
            );
            let instance = self.read_instance(&workspace.id, &setup.instance_id)?;
            if instance.removed_at.is_some() {
                continue;
            }
            let copies = self
                .workspace_dir(&workspace.id)
                .join("copies")
                .join(instance.id.to_string());
            let belongs = instance
                .roots
                .roots
                .iter()
                .any(|root| cwd.starts_with(&root.source_path))
                || copies
                    .canonicalize()
                    .is_ok_and(|copies| cwd.starts_with(copies));
            if !belongs {
                continue;
            }
            let context = self.instance_context(&instance)?;
            if context
                .roots
                .iter()
                .any(|root| cwd.starts_with(&root.source) || cwd.starts_with(&root.copy))
                || cwd == context.cwd
            {
                selected.push(instance);
            }
        }
        Ok(if selected.len() == 1 {
            selected.pop()
        } else {
            None
        })
    }
}
