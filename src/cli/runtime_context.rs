use super::{AppError, AppResult, CliArgs, runtime};
use crate::{
    config::McPaths,
    sessions::SessionManager,
    workspaces::{ActiveInstanceId, WorkspaceId, WorkspaceStore},
};
use std::path::PathBuf;

/// Resolve registry before project settings. Launch cwd never determines membership.
pub(super) fn bind(
    args: &mut CliArgs,
    mut paths: McPaths,
    _cwd: PathBuf,
) -> AppResult<(McPaths, PathBuf)> {
    if args.no_session {
        return Err(AppError::usage(anyhow::anyhow!(
            "--no-session is unavailable: work requires a workspace session"
        )));
    }
    paths.workspace_required = true;
    let store = WorkspaceStore::for_config_root(&paths.root);
    let inventory = runtime(store.inventory())?;
    let manager = SessionManager::new(paths.sessions.clone());
    let instance = if let Some(workspace) = &args.workspace {
        let workspace = WorkspaceId::try_from(workspace.clone()).map_err(AppError::usage)?;
        Some(if let Some(instance) = &args.instance {
            let instance = ActiveInstanceId::try_from(instance.clone()).map_err(AppError::usage)?;
            runtime(store.read_instance(&workspace, &instance))?
        } else {
            runtime(store.create_isolated_instance(
                &workspace,
                &crate::workspaces::random_session_name(),
                &Default::default(),
            ))?
        })
    } else if let Some(history) = &args.resume {
        let history =
            crate::sessions::validate_session_id(history.clone()).map_err(AppError::usage)?;
        Some(
            inventory.instances.iter().filter(|instance| {
                instance.history_id.as_ref().is_some_and(|id| id.as_str() == history)
            }).max_by_key(|instance| instance.history_loaded_at).cloned().ok_or_else(|| {
                AppError::usage(anyhow::anyhow!(
                    "--resume requires an active workspace history; load retained history through Workspaces"
                ))
            })?
        )
    } else {
        inventory
            .selected
            .as_ref()
            .and_then(|id| {
                inventory
                    .instances
                    .iter()
                    .find(|instance| &instance.id == id)
            })
            .or_else(|| inventory.instances.first())
            .cloned()
    };
    args.continue_session = false;
    if let Some(instance) = instance {
        let admission = (|| -> anyhow::Result<_> {
            let instance = store.ensure_instance_history(&instance, &manager)?;
            let context = store.instance_context(&instance)?;
            let session = manager
                .open_existing(
                    instance
                        .history_id
                        .as_ref()
                        .expect("history admitted")
                        .as_str(),
                )?
                .admit_standalone_writer()?
                .admit_instance_writer(
                    &store.instance_writer_target(&context.workspace_id, &context.instance_id),
                )?;
            Ok((context, session))
        })();
        match admission {
            Ok((context, session)) => {
                runtime(store.save_instance_setup(&context))?;
                args.resume = Some(session.id().to_owned());
                args.startup_session = Some(session);
                let cwd = context.cwd.clone();
                return Ok((paths.with_instance(context), cwd));
            }
            Err(error) => eprintln!(
                "warning: workspace {} / {}: {error}; use Workspaces to retry or repair",
                instance.workspace_id, instance.id
            ),
        }
    }
    args.resume = None;
    if args.initial_prompt.is_some() {
        return Err(AppError::usage(anyhow::anyhow!(
            "--prompt requires an available workspace session; create or select one in Workspaces first"
        )));
    }
    // Neutral context loads global settings only, never launch-directory settings.
    let cwd = paths.state.join("workspace-startup");
    let mut neutral = McPaths::from_root_and_project_dir(paths.root.clone(), cwd.clone());
    neutral.local_settings_file = None;
    neutral.workspace_required = true;
    Ok((neutral, cwd))
}

#[cfg(test)]
mod tests;
