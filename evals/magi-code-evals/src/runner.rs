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
    pub results_dir: Option<PathBuf>,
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
            results_dir: None,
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
    let label = format!("{}/{}", config.provider, config.model);
    let meta = RunMeta::new(
        config.temperature,
        label.clone(),
        "system prompt omitted from magi-code-evals report",
    );
    let meta = match &config.results_dir {
        Some(results_dir) => meta.persist_to(results_dir, label),
        None => meta,
    };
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

#[cfg(test)]
mod tests {
    use eval_core::{RunArtifacts, ToolCall};
    use serde_json::json;
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn runner_persists_results_when_configured() {
        let cases_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases/read");
        let cases = load_eval_cases(&cases_dir).expect("load read cases");
        let temp = tempdir().expect("tempdir");
        let results_dir = temp.path().join("results");
        let report_path = temp.path().join("read-report.txt");
        let mut config = RunnerConfig::new("synthetic", "read-agent", cases_dir, &report_path);
        config.results_dir = Some(results_dir.clone());

        let summary = run_cases_with_agent(&config, &cases, &SyntheticReadAgent)
            .expect("run synthetic cases");

        assert_eq!(summary.total, 4);
        assert_eq!(summary.passed, 4);
        assert!(report_path.exists());
        assert_eq!(json_file_count(&results_dir), 1);
        assert!(results_dir.join("report.html").exists());
    }

    struct SyntheticReadAgent;

    impl Agent for SyntheticReadAgent {
        fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
            let args = if instruction.contains("Cargo.toml and README.md") {
                json!({"paths": ["Cargo.toml", "README.md"]})
            } else if instruction.contains("offset 10 and limit 25") {
                json!({"paths": ["src/lib.rs"], "offset": 10, "limit": 25})
            } else if instruction.contains("Cargo.toml") {
                json!({"paths": ["Cargo.toml"]})
            } else {
                json!({"paths": ["README.md"]})
            };
            Ok(RunArtifacts::new().with_tool_calls(vec![ToolCall::new("read", args)]))
        }
    }

    fn json_file_count(dir: &Path) -> usize {
        fs::read_dir(dir)
            .expect("read results dir")
            .filter_map(Result::ok)
            .filter(|entry| {
                entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
            })
            .count()
    }
}
