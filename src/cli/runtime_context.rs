use super::{AppError, AppResult, CliArgs, runtime};
use crate::{
    config::McPaths,
    sessions::SessionManager,
    workspaces::{ActiveInstanceId, WorkspaceId, WorkspaceStore},
};
use std::path::PathBuf;

/// Bind roots before reading project settings; never change process cwd.
pub(super) fn bind(
    args: &mut CliArgs,
    paths: McPaths,
    cwd: PathBuf,
) -> AppResult<(McPaths, PathBuf)> {
    let store = WorkspaceStore::for_config_root(&paths.root);
    let manager = SessionManager::new(paths.sessions.clone());
    if let Some(workspace) = &args.workspace {
        let workspace = WorkspaceId::try_from(workspace.clone()).map_err(AppError::usage)?;
        let instance = if let Some(instance) = &args.instance {
            let instance = ActiveInstanceId::try_from(instance.clone()).map_err(AppError::usage)?;
            runtime(store.read_instance(&workspace, &instance))?
        } else {
            runtime(store.create_isolated_instance(&workspace, "session", &Default::default()))?
        };
        let instance = runtime(store.ensure_instance_history(&instance, &manager))?;
        args.resume = instance
            .history_id
            .as_ref()
            .map(|id| id.as_str().to_owned());
        let context = runtime(store.instance_context(&instance))?;
        let cwd = context.cwd.clone();
        return Ok((paths.with_instance(context), cwd));
    }
    let history = if let Some(id) = &args.resume {
        Some(id.clone())
    } else if args.continue_session {
        runtime(manager.most_recent())?.map(|session| session.id().to_owned())
    } else {
        None
    };
    if args.continue_session && history.is_some() {
        args.resume = history.clone();
        args.continue_session = false;
    }
    if let Some(history) = history
        && let Some(context) = runtime(store.context_for_history(&history))?
    {
        let cwd = context.cwd.clone();
        return Ok((paths.with_instance(context), cwd));
    }
    Ok((paths, cwd))
}

#[cfg(test)]
mod tests;
