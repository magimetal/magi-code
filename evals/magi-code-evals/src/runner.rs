use std::fs;
use std::path::{Path, PathBuf};

use eval_core::{Agent, EvalError, RunMeta, run_suite_with_meta};

use crate::agent::MagiCodeAgent;
use crate::cases::{MagiCodeEvalCase, load_eval_cases};

#[derive(Clone, Debug)]
pub struct RunnerConfig {
    pub provider: String,
    pub model: String,
    pub cases_dir: PathBuf,
    pub report_path: PathBuf,
    pub temperature: f32,
}

impl RunnerConfig {
    pub fn new(
        provider: impl Into<String>,
        model: impl Into<String>,
        cases_dir: impl Into<PathBuf>,
        report_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            provider: provider.into(),
            model: model.into(),
            cases_dir: cases_dir.into(),
            report_path: report_path.into(),
            temperature: 0.0,
        }
    }
}

#[derive(Clone, Debug)]
pub struct RunnerSummary {
    pub report_path: PathBuf,
    pub total: usize,
    pub passed: usize,
}

impl RunnerSummary {
    pub fn all_passed(&self) -> bool {
        self.total == self.passed
    }
}

pub fn run_eval(config: &RunnerConfig) -> Result<RunnerSummary, EvalError> {
    let cases = load_eval_cases(&config.cases_dir)?;
    let agent = agent_for(config)?;
    run_cases_with_agent(config, &cases, &agent)
}

pub fn run_cases_with_agent(
    config: &RunnerConfig,
    cases: &[MagiCodeEvalCase],
    agent: &impl Agent,
) -> Result<RunnerSummary, EvalError> {
    let meta = RunMeta::new(
        config.temperature,
        format!("{}/{}", config.provider, config.model),
        "system prompt omitted from magi-code-evals report",
    );
    let report = run_suite_with_meta(agent, cases, meta);
    write_report(&config.report_path, &report.to_string())?;
    Ok(RunnerSummary {
        report_path: config.report_path.clone(),
        total: report.total(),
        passed: report.passed(),
    })
}

fn agent_for(config: &RunnerConfig) -> Result<MagiCodeAgent, EvalError> {
    MagiCodeAgent::for_provider(&config.provider, &config.model)
}

fn write_report(path: &Path, contents: &str) -> Result<(), EvalError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| EvalError::Io {
            path: Some(parent.to_path_buf()),
            source,
        })?;
    }
    fs::write(path, contents).map_err(|source| EvalError::Io {
        path: Some(path.to_path_buf()),
        source,
    })
}
