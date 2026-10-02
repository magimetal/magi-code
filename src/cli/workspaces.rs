use crate::{
    config::McPaths,
    sessions::SessionManager,
    workspaces::{ActiveInstanceId, WorkspaceId, WorkspaceStore},
};
use clap::Subcommand;

#[derive(Debug, Subcommand)]
pub enum WorkspaceCommand {
    #[command(about = "List workspace and session IDs, including retained histories")]
    List,
    #[command(
        about = "Rename session display name and its recorded local branches; stop session first"
    )]
    RenameSession {
        workspace: String,
        instance: String,
        name: String,
    },
    #[command(
        about = "Remove stopped session copies; retain histories (discards uncommitted and local-only work)"
    )]
    RemoveSession {
        workspace: String,
        instance: String,
        #[arg(long)]
        yes: bool,
    },
    #[command(about = "Recover interrupted local rename or copy removal; stop session first")]
    RecoverSession { workspace: String, instance: String },
    #[command(about = "Delete workspace and histories after removing every session's copies")]
    Delete {
        workspace: String,
        #[arg(long)]
        yes: bool,
    },
}

pub(super) fn run(command: &WorkspaceCommand) -> anyhow::Result<()> {
    let paths = McPaths::resolve()?;
    let store = WorkspaceStore::for_config_root(&paths.root);
    let manager = SessionManager::new(paths.sessions);
    match command {
        WorkspaceCommand::List => {
            let report = store.list_workspaces()?;
            for workspace in report.workspaces {
                println!("{} {}", workspace.id, workspace.name);
                let (instances, incompatible) = store.list_instances(&workspace.id)?;
                for instance in instances {
                    println!(
                        "  {} {} [{}] history={}",
                        instance.id,
                        instance.name,
                        if instance.removed_at.is_some() {
                            "removed"
                        } else {
                            "copies retained"
                        },
                        instance
                            .history_id
                            .as_ref()
                            .map(|id| id.as_str())
                            .unwrap_or("none")
                    );
                    for history in instance.previous_history_ids {
                        println!("    retained history={}", history.as_str());
                    }
                }
                for name in incompatible {
                    eprintln!("incompatible instance retained: {name}");
                }
            }
            for name in report.incompatible {
                eprintln!("incompatible workspace retained: {name}");
            }
        }
        WorkspaceCommand::RenameSession {
            workspace,
            instance,
            name,
        } => {
            store.rename_instance(
                &WorkspaceId::try_from(workspace.clone())?,
                &ActiveInstanceId::try_from(instance.clone())?,
                name,
                &manager,
            )?;
            println!("Session renamed; remote refs unchanged.");
        }
        WorkspaceCommand::RemoveSession {
            workspace,
            instance,
            yes,
        } => {
            if *yes {
                eprintln!(
                    "warning: removal discards uncommitted changes and local-only commits; histories retained"
                );
            }
            store.remove_instance_copies(
                &WorkspaceId::try_from(workspace.clone())?,
                &ActiveInstanceId::try_from(instance.clone())?,
                &manager,
                *yes,
            )?;
            println!("Session copies removed; workspace history retained.");
        }
        WorkspaceCommand::RecoverSession {
            workspace,
            instance,
        } => {
            store.recover_instance_lifecycle(
                &WorkspaceId::try_from(workspace.clone())?,
                &ActiveInstanceId::try_from(instance.clone())?,
                &manager,
            )?;
            println!("Session recovery complete.");
        }
        WorkspaceCommand::Delete { workspace, yes } => {
            store.delete_workspace(&WorkspaceId::try_from(workspace.clone())?, &manager, *yes)?;
            println!("Workspace and histories deleted.");
        }
    }
    Ok(())
}
