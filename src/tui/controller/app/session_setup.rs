use super::super::*;
use super::completion_worker::CompletionWorker;
use crate::workspaces::{WorkspaceStore, runtime::InstanceContext};

struct SelectedSetup {
    config_root: std::path::PathBuf,
    context: Arc<InstanceContext>,
}

impl SelectedSetup {
    fn save(self) -> Result<(), String> {
        WorkspaceStore::for_config_root(&self.config_root)
            .save_instance_setup(&self.context)
            .map_err(|error| format!("failed to save selected session: {error}"))
    }
}

/// One writer and one replaceable selection; latest visible session wins.
#[derive(Default)]
pub(super) struct SessionSetupPersistence {
    worker: Option<CompletionWorker<()>>,
    queued: Option<SelectedSetup>,
    failure: Option<String>,
}

impl SessionSetupPersistence {
    pub(super) fn queue(&mut self, config_root: std::path::PathBuf, context: Arc<InstanceContext>) {
        self.queued = Some(SelectedSetup {
            config_root,
            context,
        });
    }

    pub(super) fn is_pending(&self) -> bool {
        self.worker.is_some() || self.queued.is_some()
    }

    pub(super) fn poll(
        &mut self,
        events: Sender<TuiEvent>,
        ui: &mut state::MissionControlState,
    ) -> bool {
        if let Some(worker) = &self.worker {
            if !worker.is_finished() {
                return false;
            }
            self.failure = self
                .worker
                .take()
                .expect("finished selection worker")
                .join()
                .err();
        }
        if let Some(setup) = self.queued.take() {
            match CompletionWorker::spawn("session-setup-save", events, move || setup.save()) {
                Ok(worker) => self.worker = Some(worker),
                Err(error) => {
                    self.failure = Some(format!("failed to save selected session: {error}"))
                }
            }
        }
        if let Some(error) = &self.failure
            && ui.status != *error
        {
            ui.status = error.clone();
            return true;
        }
        false
    }

    pub(super) fn cleanup(&mut self) -> Option<String> {
        if let Some(worker) = self.worker.take() {
            self.failure = worker.join().err();
        }
        if let Some(setup) = self.queued.take() {
            self.failure = setup.save().err();
        }
        self.failure.take()
    }
}
