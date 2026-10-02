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
        runtime(store.save_instance_setup(&context))?;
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
        runtime(store.save_instance_setup(&context))?;
        return Ok((paths.with_instance(context), cwd));
    }
    if !args.no_session
        && args.resume.is_none()
        && !args.continue_session
        && let Some(mut instance) = runtime(store.setup_for_cwd(&cwd))?
    {
        let mut context = runtime(store.instance_context(&instance))?;
        let admission = instance
            .history_id
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("saved setup has no history"))
            .and_then(|history| {
                manager
                    .open_existing(history.as_str())?
                    .admit_standalone_writer()
            })
            .and_then(|session| {
                session.admit_instance_writer(
                    &store.instance_writer_target(&context.workspace_id, &context.instance_id),
                )
            });
        let session = match admission {
            Ok(session) => session,
            Err(_) => {
                eprintln!(
                    "warning: saved session is unavailable or attached elsewhere; preserving its history and copies, starting a new idle workspace session"
                );
                instance = runtime(store.create_isolated_instance(
                    &instance.workspace_id,
                    "session",
                    &Default::default(),
                ))?;
                instance = runtime(store.ensure_instance_history(&instance, &manager))?;
                context = runtime(store.instance_context(&instance))?;
                let history = instance.history_id.as_ref().expect("history admitted");
                runtime(
                    manager
                        .open_existing(history.as_str())?
                        .admit_standalone_writer()
                        .and_then(|session| {
                            session.admit_instance_writer(&store.instance_writer_target(
                                &context.workspace_id,
                                &context.instance_id,
                            ))
                        }),
                )?
            }
        };
        args.resume = Some(session.id().to_owned());
        args.startup_session = Some(session);
        runtime(store.save_instance_setup(&context))?;
        let cwd = context.cwd.clone();
        return Ok((paths.with_instance(context), cwd));
    }
    Ok((paths, cwd))
}

#[cfg(test)]
mod tests;
