//! Persist global selection, not execution. Restart never queues interrupted prompts.
use super::*;

#[derive(Serialize, Deserialize)]
pub(super) struct SelectedInstance {
    pub(super) format_version: u32,
    pub(super) workspace_id: WorkspaceId,
    pub(super) instance_id: ActiveInstanceId,
}

impl WorkspaceStore {
    pub(crate) fn save_instance_setup(
        &self,
        context: &runtime::InstanceContext,
    ) -> anyhow::Result<()> {
        create_private_dir(&self.root)?;
        let _registry = CrossProcessFileLock::acquire(&self.root.join(REGISTRY_LOCK_TARGET))?;
        let _workspace =
            CrossProcessFileLock::acquire(&self.workspace_manifest_path(&context.workspace_id))?;
        let instance = self.read_instance(&context.workspace_id, &context.instance_id)?;
        anyhow::ensure!(
            instance.removed_at.is_none(),
            "cannot select a removed instance"
        );
        write_record(
            &self.root.join(".selected-v1.json"),
            &SelectedInstance {
                format_version: WORKSPACE_FORMAT_VERSION,
                workspace_id: context.workspace_id.clone(),
                instance_id: context.instance_id.clone(),
            },
        )
    }
}
