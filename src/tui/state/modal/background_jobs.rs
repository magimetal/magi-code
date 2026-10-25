use crate::tools::bash_jobs::BackgroundJob;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct BackgroundJobsModal {
    pub(crate) jobs: Vec<BackgroundJob>,
    pub(crate) loaded: bool,
    pub(crate) selected: usize,
    pub(crate) notice: String,
}
