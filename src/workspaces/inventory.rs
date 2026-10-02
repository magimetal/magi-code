//! Cwd-independent inventory. Broken records remain visible beside healthy siblings.
use super::setup::SelectedInstance;
use super::*;

#[derive(Debug, Clone, Default)]
pub(crate) struct WorkspaceInventory {
    pub(crate) workspaces: Vec<WorkspaceManifest>,
    pub(crate) instances: Vec<ActiveInstanceManifest>,
    pub(crate) errors: Vec<String>,
    pub(crate) selected: Option<ActiveInstanceId>,
    pub(crate) histories: Vec<(WorkspaceId, String, String)>,
}

impl WorkspaceStore {
    pub(crate) fn inventory(&self) -> anyhow::Result<WorkspaceInventory> {
        let report = self.list_workspaces()?;
        let mut inventory = WorkspaceInventory {
            workspaces: report.workspaces,
            errors: report.diagnostics,
            ..Default::default()
        };
        inventory.errors.extend(
            report.incompatible.into_iter().map(|id| {
                format!("workspace {id}: incompatible record; restore supported manifest")
            }),
        );
        let mut seen_histories = std::collections::HashSet::new();
        for workspace in &inventory.workspaces {
            let (instances, diagnostics) = match self.list_instances(&workspace.id) {
                Ok(listing) => listing,
                Err(error) => {
                    inventory.errors.push(format!(
                        "{}: list instances: {error}; repair directory and retry",
                        workspace.name
                    ));
                    continue;
                }
            };
            inventory.errors.extend(
                diagnostics
                    .into_iter()
                    .map(|error| format!("{}: {error}; repair manifest and retry", workspace.name)),
            );
            for instance in instances {
                for history in instance
                    .history_id
                    .iter()
                    .chain(&instance.previous_history_ids)
                {
                    let id = history.as_str().to_owned();
                    if seen_histories.insert((workspace.id.clone(), id.clone())) {
                        inventory.histories.push((
                            workspace.id.clone(),
                            id,
                            format!("{} · {}", instance.name, history.as_str()),
                        ));
                    }
                }
                if instance.removed_at.is_none() {
                    inventory.instances.push(instance);
                }
            }
        }
        inventory
            .instances
            .sort_by_key(|instance| instance.created_at);
        let selection = self.root.join(".selected-v1.json");
        if selection.try_exists()? {
            match read_record::<SelectedInstance>(&selection) {
                Ok(selected) if selected.format_version != WORKSPACE_FORMAT_VERSION => {
                    inventory
                        .errors
                        .push("selection: unsupported format; select a session to repair".into());
                }
                Ok(selected)
                    if inventory.instances.iter().any(|instance| {
                        instance.id == selected.instance_id
                            && instance.workspace_id == selected.workspace_id
                    }) =>
                {
                    inventory.selected = Some(selected.instance_id)
                }
                Ok(_) => {}
                Err(error) => inventory
                    .errors
                    .push(format!("selection: {error}; select a session to repair")),
            }
        }
        Ok(inventory)
    }
}

impl WorkspaceStore {
    pub(crate) fn replace_roots(&self, id: &WorkspaceId, paths: &[PathBuf]) -> anyhow::Result<()> {
        anyhow::ensure!(!paths.is_empty(), "At least one root required");
        let mut roots = Vec::new();
        for path in paths {
            push_root(&mut roots, path).map_err(|error| {
                anyhow::anyhow!("root {}: {error}; repair root path", path.display())
            })?;
        }
        self.update_workspace(id, |manifest| {
            manifest.roots.roots = roots;
            manifest.roots.revision = manifest
                .roots
                .revision
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("workspace root revision exhausted"))?;
            Ok(())
        })?;
        Ok(())
    }
}
