use std::fs;
use std::path::{Path, PathBuf};

use eval_core::{Agent, EvalError, RunMeta, run_suite_with_meta};

use crate::agent::MagiCodeAgent;
use crate::cases::{MagiCodeEvalCase, load_eval_cases};
use crate::upload::apply_upload_config;

#[derive(Clone, Debug)]
pub struct RunnerConfig {
    pub provider: String,
    pub model: String,
    pub cases_dir: PathBuf,
    pub report_path: PathBuf,
    pub results_dir: Option<PathBuf>,
    pub upload_project_id: Option<String>,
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
            upload_project_id: None,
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
    let system_prompt = agent.effective_system_prompt();
    run_cases_with_agent_and_prompt(config, &cases, &agent, system_prompt.as_ref())
}

pub fn run_cases_with_agent(
    config: &RunnerConfig,
    cases: &[MagiCodeEvalCase],
    agent: &impl Agent,
) -> Result<RunnerSummary, EvalError> {
    run_cases_with_agent_and_prompt(config, cases, agent, "synthetic system prompt")
}

fn run_cases_with_agent_and_prompt(
    config: &RunnerConfig,
    cases: &[MagiCodeEvalCase],
    agent: &impl Agent,
    system_prompt: &str,
) -> Result<RunnerSummary, EvalError> {
    let label = format!("{}/{}", config.provider, config.model);
    let meta = RunMeta::new(config.temperature, label.clone(), system_prompt);
    let meta = match &config.results_dir {
        Some(results_dir) => meta
            .persist_to(results_dir, label.clone())
            .cases_dir(config.cases_dir.to_string_lossy().into_owned()),
        None => meta,
    };
    let meta = apply_upload_config(
        meta,
        config.upload_project_id.as_deref(),
        &label,
        &config.cases_dir,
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

#[cfg(test)]
mod tests {
    use eval_core::{RunArtifacts, ToolCall};
    use serde_json::json;
    use tempfile::tempdir;

    use crate::providers::transcript::provider_transcript;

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

        assert_eq!(summary.total, 15);
        assert_eq!(summary.passed, 15);
        assert!(report_path.exists());
        assert_eq!(json_file_count(&results_dir), 1);
        assert!(results_dir.join("report.html").exists());

        let record: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(first_json_file(&results_dir)).expect("read persisted json"),
        )
        .expect("parse persisted json");
        assert_eq!(record["system_prompt"], "synthetic system prompt");
        assert_eq!(record["report"]["system_prompt"], "synthetic system prompt");
        assert_ne!(
            record["system_prompt"],
            "system prompt omitted from magi-code-evals report"
        );
        assert_eq!(
            record["cases_dir"],
            config.cases_dir.to_string_lossy().as_ref()
        );
        assert!(!record["cases_dir"].as_str().unwrap_or_default().is_empty());
        let transcript = record["report"]["outcomes"][0]["transcript"]
            .as_array()
            .expect("case transcript");
        assert!(transcript.iter().all(|entry| entry.get("role").is_some()));
        assert_eq!(transcript[0]["role"], "user");
        assert_eq!(transcript[1]["role"], "assistant");
        assert!(transcript.iter().all(|entry| entry["role"] != "system"));
    }

    #[test]
    fn runner_meta_upload_stays_disabled_without_project_id() {
        let meta = apply_upload_config(
            RunMeta::new(0.0, "synthetic/read-agent", "synthetic system prompt"),
            None,
            "synthetic/read-agent",
            Path::new("cases/read"),
        );

        assert!(meta.upload.is_none());
    }

    struct SyntheticReadAgent;

    impl Agent for SyntheticReadAgent {
        fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
            let args = if instruction.contains("Cargo.toml and README.md") {
                json!({"paths": ["Cargo.toml", "README.md"]})
            } else if instruction.contains("selector suffix path src/lib.rs:10-34") {
                json!({"paths": ["src/lib.rs:10-34"]})
            } else if instruction.contains("offset 10 and limit 25") {
                json!({"paths": ["src/lib.rs"], "offset": 10, "limit": 25})
            } else if instruction.contains("Open Cargo.toml") {
                json!({"paths": ["Cargo.toml"]})
            } else if instruction.contains("doc.rust-lang.org/book/ch04-00-understanding-ownership")
            {
                json!({"paths": ["https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html"]})
            } else if instruction.contains("serde.rs/derive.html") {
                json!({"paths": ["https://serde.rs/derive.html"]})
            } else if instruction
                .contains("docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw")
            {
                json!({"paths": ["https://docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw"]})
            } else if instruction.contains("skill://rust-dev") {
                json!({"paths": ["skill://rust-dev"]})
            } else if instruction.contains("skill://cli-github") {
                json!({"paths": ["skill://cli-github"]})
            } else if instruction.contains("skill://writer-optimize/examples.md") {
                json!({"paths": ["skill://writer-optimize/examples.md"]})
            } else if instruction.contains("session://550e8400-e29b-41d4-a716-446655440000") {
                json!({"paths": ["session://550e8400-e29b-41d4-a716-446655440000"]})
            } else if instruction.contains("issue://107") {
                json!({"paths": ["issue://107"]})
            } else if instruction.contains("pr://42") {
                json!({"paths": ["pr://42"]})
            } else if instruction.contains("selector suffix path README.md:raw") {
                json!({"paths": ["README.md:raw"]})
            } else {
                json!({"paths": ["README.md"]})
            };
            let tool_calls = vec![ToolCall::new("read", args)];
            Ok(RunArtifacts::new()
                .with_tool_calls(tool_calls.clone())
                .with_transcript(provider_transcript(
                    instruction,
                    Some("synthetic read response"),
                    &tool_calls,
                    json!({"provider": "synthetic"}),
                )))
        }
    }

    fn first_json_file(dir: &Path) -> PathBuf {
        fs::read_dir(dir)
            .expect("read results dir")
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .find(|path| {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
            })
            .expect("persisted json file")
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
