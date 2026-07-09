use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use eval_core::{Agent, EvalError, RunMeta, run_suite_with_meta};
use serde::Deserialize;

use crate::agent::MagiCodeAgent;
use crate::cases::{MagiCodeEvalCase, load_eval_cases};
use crate::upload::apply_upload_config;

#[derive(Clone, Debug, Deserialize)]
pub struct MatrixConfig {
    pub models: Vec<MatrixModel>,
}

#[derive(Clone, Debug, Deserialize)]
pub struct MatrixModel {
    pub provider: String,
    pub model: String,
    #[serde(default)]
    pub base_url: Option<String>,
}

impl MatrixModel {
    pub fn report_label(&self) -> String {
        if self.provider == "openai-compatible" && self.base_url.is_some() {
            let short_model = self.model.rsplit('/').next().unwrap_or(&self.model);
            return format!("foundry/{short_model}");
        }
        format!("{}/{}", self.provider, self.model)
    }
}

#[derive(Clone, Debug)]
pub struct MatrixRunnerConfig {
    pub config_path: PathBuf,
    pub cases_root: PathBuf,
    pub report_path: PathBuf,
    pub results_dir: Option<PathBuf>,
    pub upload_project_id: Option<String>,
    pub temperature: f32,
}

impl MatrixRunnerConfig {
    pub fn new(
        config_path: impl Into<PathBuf>,
        cases_root: impl Into<PathBuf>,
        report_path: impl Into<PathBuf>,
    ) -> Self {
        Self {
            config_path: config_path.into(),
            cases_root: cases_root.into(),
            report_path: report_path.into(),
            results_dir: None,
            upload_project_id: None,
            temperature: 0.0,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ToolScore {
    pub tool: String,
    pub passed: usize,
    pub total: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelScore {
    pub label: String,
    pub tool_scores: Vec<ToolScore>,
    pub skipped: Option<String>,
}

impl ModelScore {
    pub fn total_passed(&self) -> usize {
        self.tool_scores.iter().map(|score| score.passed).sum()
    }

    pub fn total_cases(&self) -> usize {
        self.tool_scores.iter().map(|score| score.total).sum()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MatrixReport {
    pub models: Vec<ModelScore>,
    pub tools: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum MatrixError {
    #[error("failed to read matrix config {path}: {source}")]
    ReadConfig {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("failed to parse matrix config {path}: {source}")]
    ParseConfig {
        path: PathBuf,
        #[source]
        source: toml::de::Error,
    },
    #[error("matrix config {path} must define at least one [[models]] entry")]
    EmptyModels { path: PathBuf },
    #[error("failed to discover case suites in {path}: {source}")]
    DiscoverCases {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("duplicate eval case name `{name}` appears in both `{first_tool}` and `{second_tool}`")]
    DuplicateCaseName {
        name: String,
        first_tool: String,
        second_tool: String,
    },
    #[error("failed to run eval matrix: {0}")]
    Eval(#[from] EvalError),
    #[error("failed to write comparison report {path}: {source}")]
    WriteReport {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

pub fn run_matrix(config: &MatrixRunnerConfig) -> Result<MatrixReport, MatrixError> {
    let matrix = load_matrix_config(&config.config_path)?;
    let case_dirs = discover_case_dirs(&config.cases_root)?;
    let report = run_matrix_with_agent_factory(config, &matrix, &case_dirs, |model| {
        let agent = MagiCodeAgent::for_provider_with_base_url(
            &model.provider,
            &model.model,
            model.base_url.as_deref(),
        )?;
        let system_prompt = agent.effective_system_prompt().into_owned();
        Ok((agent, system_prompt))
    })?;
    write_text(&config.report_path, &report.to_string())?;
    Ok(report)
}

pub fn load_matrix_config(path: &Path) -> Result<MatrixConfig, MatrixError> {
    let text = fs::read_to_string(path).map_err(|source| MatrixError::ReadConfig {
        path: path.to_path_buf(),
        source,
    })?;
    let config: MatrixConfig =
        toml::from_str(&text).map_err(|source| MatrixError::ParseConfig {
            path: path.to_path_buf(),
            source,
        })?;
    if config.models.is_empty() {
        return Err(MatrixError::EmptyModels {
            path: path.to_path_buf(),
        });
    }
    Ok(config)
}

pub fn discover_case_dirs(root: &Path) -> Result<Vec<PathBuf>, MatrixError> {
    let mut dirs = fs::read_dir(root)
        .map_err(|source| MatrixError::DiscoverCases {
            path: root.to_path_buf(),
            source,
        })?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .filter(|path| contains_ron_case(path))
        .collect::<Vec<_>>();
    dirs.sort();
    Ok(dirs)
}

pub fn run_matrix_with_agent_factory<A, F>(
    config: &MatrixRunnerConfig,
    matrix: &MatrixConfig,
    case_dirs: &[PathBuf],
    mut agent_for: F,
) -> Result<MatrixReport, MatrixError>
where
    A: Agent,
    F: FnMut(&MatrixModel) -> Result<(A, String), EvalError>,
{
    let tools = case_dirs
        .iter()
        .map(|dir| suite_name(dir))
        .collect::<Vec<_>>();
    let (combined_cases, case_name_to_tool) = load_combined_cases_by_tool(case_dirs)?;
    let mut models = Vec::with_capacity(matrix.models.len());

    for model in &matrix.models {
        let label = model.report_label();
        let (agent, system_prompt) = match agent_for(model) {
            Ok(agent) => agent,
            Err(error) => {
                models.push(ModelScore {
                    label,
                    tool_scores: Vec::new(),
                    skipped: Some(error.to_string()),
                });
                continue;
            }
        };

        let meta = matrix_run_meta(config, &label, &system_prompt);
        let report = run_suite_with_meta(&agent, &combined_cases, meta);
        let mut tool_scores = tools
            .iter()
            .map(|tool| ToolScore {
                tool: tool.clone(),
                passed: 0,
                total: 0,
            })
            .collect::<Vec<_>>();

        for outcome in &report.outcomes {
            if let Some(tool) = case_name_to_tool.get(&outcome.name)
                && let Some(score) = tool_scores.iter_mut().find(|score| score.tool == *tool)
            {
                score.total += 1;
                if outcome.passed {
                    score.passed += 1;
                }
            }
        }

        models.push(ModelScore {
            label,
            tool_scores,
            skipped: None,
        });
    }

    Ok(MatrixReport { models, tools })
}

fn load_combined_cases_by_tool(
    case_dirs: &[PathBuf],
) -> Result<(Vec<MagiCodeEvalCase>, HashMap<String, String>), MatrixError> {
    let mut combined_cases = Vec::new();
    let mut case_name_to_tool = HashMap::new();

    for dir in case_dirs {
        let tool = suite_name(dir);
        let cases = load_eval_cases(dir)?;
        for case in cases {
            if let Some(first_tool) = case_name_to_tool.insert(case.name.clone(), tool.clone()) {
                return Err(MatrixError::DuplicateCaseName {
                    name: case.name,
                    first_tool,
                    second_tool: tool,
                });
            }
            combined_cases.push(case);
        }
    }

    Ok((combined_cases, case_name_to_tool))
}

fn matrix_run_meta(config: &MatrixRunnerConfig, label: &str, system_prompt: &str) -> RunMeta {
    let meta = RunMeta::new(config.temperature, label.to_owned(), system_prompt);
    let meta = match &config.results_dir {
        Some(results_dir) => meta
            .persist_to(results_dir, label.to_owned())
            .cases_dir(config.cases_root.to_string_lossy().into_owned()),
        None => meta,
    };
    apply_upload_config(
        meta,
        config.upload_project_id.as_deref(),
        label,
        &config.cases_root,
    )
}

impl std::fmt::Display for MatrixReport {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "Model Comparison Report")?;
        writeln!(f, "{}", "═".repeat(52))?;

        let tool_width = self.tool_width();
        write!(f, "{:<tool_width$}", "Tool")?;
        for model in &self.models {
            write!(f, "  {:<18}", model.label)?;
        }
        writeln!(f)?;
        writeln!(f, "{}", "─".repeat(52))?;

        for tool in &self.tools {
            write!(f, "{tool:<tool_width$}")?;
            for model in &self.models {
                write!(f, "  {:<18}", model.cell_for(tool))?;
            }
            writeln!(f)?;
        }

        writeln!(f, "{}", "─".repeat(52))?;
        write!(f, "{:<tool_width$}", "TOTAL")?;
        for model in &self.models {
            write!(f, "  {:<18}", model.total_cell())?;
        }
        writeln!(f)?;

        for model in self.models.iter().filter(|model| model.skipped.is_some()) {
            writeln!(
                f,
                "SKIPPED {}: {}",
                model.label,
                model.skipped.as_deref().unwrap_or_default()
            )?;
        }

        writeln!(f, "{}", "═".repeat(52))
    }
}

impl MatrixReport {
    fn tool_width(&self) -> usize {
        self.tools.iter().map(String::len).max().unwrap_or(4).max(4)
    }
}

impl ModelScore {
    fn cell_for(&self, tool: &str) -> String {
        if self.skipped.is_some() {
            return "SKIPPED".to_owned();
        }
        self.tool_scores
            .iter()
            .find(|score| score.tool == tool)
            .map(format_score)
            .unwrap_or_else(|| "0/0 (0%)".to_owned())
    }

    fn total_cell(&self) -> String {
        if self.skipped.is_some() {
            return "SKIPPED".to_owned();
        }
        format_count(self.total_passed(), self.total_cases())
    }
}

fn format_score(score: &ToolScore) -> String {
    format_count(score.passed, score.total)
}

fn format_count(passed: usize, total: usize) -> String {
    let percent = if total == 0 {
        0
    } else {
        ((passed as f64 / total as f64) * 100.0).round() as usize
    };
    format!("{passed}/{total} ({percent}%)")
}

fn suite_name(dir: &Path) -> String {
    dir.file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("unknown")
        .to_owned()
}

fn contains_ron_case(dir: &Path) -> bool {
    fs::read_dir(dir).is_ok_and(|entries| {
        entries.filter_map(Result::ok).any(|entry| {
            entry
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("ron"))
        })
    })
}

fn write_text(path: &Path, contents: &str) -> Result<(), MatrixError> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        fs::create_dir_all(parent).map_err(|source| MatrixError::WriteReport {
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(path, contents).map_err(|source| MatrixError::WriteReport {
        path: path.to_path_buf(),
        source,
    })
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Mutex;

    use eval_core::{RunArtifacts, ToolCall};
    use serde_json::json;
    use tempfile::tempdir;

    use crate::providers::transcript::provider_transcript;

    use super::*;

    static MATRIX_RUN_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn parses_matrix_toml_with_base_url() {
        let dir = tempdir().expect("tempdir");
        let path = dir.path().join("matrix.toml");
        fs::write(
            &path,
            r#"
[[models]]
provider = "openai-codex"
model = "gpt-5.5"

[[models]]
provider = "openai-compatible"
model = "Qwen/Qwen3.6-35B-A3B-FP8"
base_url = "https://foundry.teragontechnologies.com/api/v1"
"#,
        )
        .expect("write config");

        let config = load_matrix_config(&path).expect("load config");

        assert_eq!(config.models.len(), 2);
        assert_eq!(config.models[0].report_label(), "openai-codex/gpt-5.5");
        assert_eq!(
            config.models[1].report_label(),
            "foundry/Qwen3.6-35B-A3B-FP8"
        );
        assert_eq!(
            config.models[1].base_url.as_deref(),
            Some("https://foundry.teragontechnologies.com/api/v1")
        );
    }

    #[test]
    fn mocked_matrix_run_generates_per_tool_comparison_report() {
        let _guard = MATRIX_RUN_LOCK.lock().expect("matrix run lock");
        let temp = tempdir().expect("tempdir");
        let case_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases");
        let case_dirs = vec![case_root.join("read"), case_root.join("bash")];
        let config = MatrixRunnerConfig::new(
            temp.path().join("matrix.toml"),
            &case_root,
            temp.path().join("comparison.txt"),
        );
        let matrix = MatrixConfig {
            models: vec![
                MatrixModel {
                    provider: "openai-codex".to_owned(),
                    model: "gpt-5.5".to_owned(),
                    base_url: None,
                },
                MatrixModel {
                    provider: "openai-compatible".to_owned(),
                    model: "Qwen/Qwen3.6-35B-A3B-FP8".to_owned(),
                    base_url: Some("https://foundry.teragontechnologies.com/api/v1".to_owned()),
                },
            ],
        };

        let report = run_matrix_with_agent_factory(&config, &matrix, &case_dirs, |model| {
            Ok((
                SyntheticMatrixAgent {
                    model: model.report_label(),
                },
                "synthetic matrix system prompt".to_owned(),
            ))
        })
        .expect("run matrix");
        let text = report.to_string();

        assert!(text.contains("Model Comparison Report"));
        assert!(text.contains("openai-codex/gpt-5.5"));
        assert!(text.contains("foundry/Qwen3.6-35B-A3B-FP8"));
        assert!(text.contains("read"));
        assert!(text.contains("15/15 (100%)"));
        assert!(text.contains("bash"));
        assert!(text.contains("3/4 (75%)"));
        assert!(text.contains("TOTAL"));
        assert!(text.contains("18/19 (95%)"));
    }

    #[test]
    fn matrix_report_notes_skipped_model() {
        let _guard = MATRIX_RUN_LOCK.lock().expect("matrix run lock");
        let temp = tempdir().expect("tempdir");
        let case_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases");
        let case_dirs = vec![case_root.join("read")];
        let config = MatrixRunnerConfig::new(
            temp.path().join("matrix.toml"),
            &case_root,
            temp.path().join("comparison.txt"),
        );
        let matrix = MatrixConfig {
            models: vec![MatrixModel {
                provider: "openai-codex".to_owned(),
                model: "gpt-5.5".to_owned(),
                base_url: None,
            }],
        };

        let report: MatrixReport =
            run_matrix_with_agent_factory(&config, &matrix, &case_dirs, |_model| {
                Err::<(SyntheticMatrixAgent, String), EvalError>(EvalError::agent(
                    "missing credentials",
                ))
            })
            .expect("run matrix");
        let text = report.to_string();

        assert!(text.contains("SKIPPED"));
        assert!(text.contains("missing credentials"));
    }

    #[test]
    fn combined_matrix_results_dir_writes_one_json_per_successful_model() {
        let _guard = MATRIX_RUN_LOCK.lock().expect("matrix run lock");
        let temp = tempdir().expect("tempdir");
        let case_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases");
        let case_dirs = vec![case_root.join("read"), case_root.join("bash")];
        let results_dir = temp.path().join("results");
        let mut config = MatrixRunnerConfig::new(
            temp.path().join("matrix.toml"),
            &case_root,
            temp.path().join("comparison.txt"),
        );
        config.results_dir = Some(results_dir.clone());
        let matrix = MatrixConfig {
            models: vec![
                MatrixModel {
                    provider: "openai-codex".to_owned(),
                    model: "gpt-5.5".to_owned(),
                    base_url: None,
                },
                MatrixModel {
                    provider: "openai-compatible".to_owned(),
                    model: "Qwen/Qwen3.6-35B-A3B-FP8".to_owned(),
                    base_url: Some("https://foundry.teragontechnologies.com/api/v1".to_owned()),
                },
                MatrixModel {
                    provider: "missing".to_owned(),
                    model: "skipped".to_owned(),
                    base_url: None,
                },
            ],
        };

        let report = run_matrix_with_agent_factory(&config, &matrix, &case_dirs, |model| {
            if model.provider == "missing" {
                return Err(EvalError::agent("missing credentials"));
            }
            Ok((
                SyntheticMatrixAgent {
                    model: model.report_label(),
                },
                "synthetic matrix system prompt".to_owned(),
            ))
        })
        .expect("run matrix");

        assert_eq!(report.models.len(), 3);
        assert_eq!(json_file_count(&results_dir), 2);
        assert!(results_dir.join("report.html").exists());

        let record: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(first_json_file(&results_dir)).expect("read persisted json"),
        )
        .expect("parse persisted json");
        assert_eq!(record["system_prompt"], "synthetic matrix system prompt");
        assert_eq!(
            record["report"]["system_prompt"],
            "synthetic matrix system prompt"
        );
        assert_ne!(
            record["system_prompt"],
            "system prompt omitted from magi-code-evals matrix report"
        );
        assert_eq!(
            record["cases_dir"],
            config.cases_root.to_string_lossy().as_ref()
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
    fn duplicate_case_names_across_dirs_fail_before_agent_creation() {
        let temp = tempdir().expect("tempdir");
        let first = temp.path().join("alpha");
        let second = temp.path().join("beta");
        fs::create_dir(&first).expect("create first");
        fs::create_dir(&second).expect("create second");
        let case = r#"(
            name: "duplicate_case",
            instruction: "Open Cargo.toml",
            expect: [CalledTool(tool: "read")],
        )"#;
        fs::write(first.join("basic.ron"), case).expect("write first case");
        fs::write(second.join("basic.ron"), case).expect("write second case");
        let config = MatrixRunnerConfig::new(
            temp.path().join("matrix.toml"),
            temp.path(),
            temp.path().join("comparison.txt"),
        );
        let matrix = MatrixConfig {
            models: vec![MatrixModel {
                provider: "synthetic".to_owned(),
                model: "agent".to_owned(),
                base_url: None,
            }],
        };

        let agent_created = Cell::new(false);
        let error: MatrixError =
            run_matrix_with_agent_factory(&config, &matrix, &[first, second], |_model| {
                agent_created.set(true);
                Err::<(SyntheticMatrixAgent, String), EvalError>(EvalError::agent(
                    "agent should not be created after duplicate case detection",
                ))
            })
            .expect_err("duplicate case names should fail");

        assert!(!agent_created.get());
        assert!(matches!(
            error,
            MatrixError::DuplicateCaseName {
                name,
                first_tool,
                second_tool
            } if name == "duplicate_case" && first_tool == "alpha" && second_tool == "beta"
        ));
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

    struct SyntheticMatrixAgent {
        model: String,
    }

    impl Agent for SyntheticMatrixAgent {
        fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
            let (tool, args) = synthetic_call_for_instruction(instruction);
            let actual_tool =
                if self.model == "foundry/Qwen3.6-35B-A3B-FP8" && instruction.contains("printf") {
                    "read"
                } else {
                    tool
                };
            let tool_calls = vec![ToolCall::new(actual_tool, args)];
            Ok(RunArtifacts::new()
                .with_tool_calls(tool_calls.clone())
                .with_transcript(provider_transcript(
                    instruction,
                    Some("synthetic matrix response"),
                    &tool_calls,
                    json!({"provider": "synthetic", "model": self.model.as_str()}),
                )))
        }
    }

    fn synthetic_call_for_instruction(instruction: &str) -> (&'static str, serde_json::Value) {
        if instruction.contains("Cargo.toml and README.md") {
            ("read", json!({"paths": ["Cargo.toml", "README.md"]}))
        } else if instruction.contains("selector suffix path src/lib.rs:10-34") {
            ("read", json!({"paths": ["src/lib.rs:10-34"]}))
        } else if instruction.contains("offset 10 and limit 25") {
            (
                "read",
                json!({"paths": ["src/lib.rs"], "offset": 10, "limit": 25}),
            )
        } else if instruction.contains("Open Cargo.toml") {
            ("read", json!({"paths": ["Cargo.toml"]}))
        } else if instruction.contains("doc.rust-lang.org/book/ch04-00-understanding-ownership") {
            (
                "read",
                json!({"paths": ["https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html"]}),
            )
        } else if instruction.contains("serde.rs/derive.html") {
            ("read", json!({"paths": ["https://serde.rs/derive.html"]}))
        } else if instruction
            .contains("docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw")
        {
            (
                "read",
                json!({"paths": ["https://docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw"]}),
            )
        } else if instruction.contains("skill://rust-dev") {
            ("read", json!({"paths": ["skill://rust-dev"]}))
        } else if instruction.contains("skill://cli-github") {
            ("read", json!({"paths": ["skill://cli-github"]}))
        } else if instruction.contains("skill://writer-optimize/examples.md") {
            (
                "read",
                json!({"paths": ["skill://writer-optimize/examples.md"]}),
            )
        } else if instruction.contains("session://550e8400-e29b-41d4-a716-446655440000") {
            (
                "read",
                json!({"paths": ["session://550e8400-e29b-41d4-a716-446655440000"]}),
            )
        } else if instruction.contains("issue://107") {
            ("read", json!({"paths": ["issue://107"]}))
        } else if instruction.contains("pr://42") {
            ("read", json!({"paths": ["pr://42"]}))
        } else if instruction.contains("selector suffix path README.md:raw") {
            ("read", json!({"paths": ["README.md:raw"]}))
        } else if instruction.contains("README.md") && instruction.contains("file-reading") {
            ("read", json!({"paths": ["README.md"]}))
        } else if instruction.contains("120 second timeout") {
            (
                "bash",
                json!({"command": "cargo test read_cases", "timeout": 120}),
            )
        } else if instruction.contains("printf") {
            (
                "bash",
                json!({"command": "printf '%s\\n' 'alpha beta' | sed 's/beta/gamma/'"}),
            )
        } else if instruction.contains("cargo fmt") {
            ("bash", json!({"command": "cargo fmt --check"}))
        } else {
            ("bash", json!({"command": "rustc --version"}))
        }
    }

    #[test]
    fn matrix_meta_upload_stays_disabled_without_project_id() {
        let temp = tempdir().expect("tempdir");
        let config = MatrixRunnerConfig::new(
            temp.path().join("matrix.toml"),
            temp.path().join("cases"),
            temp.path().join("comparison.txt"),
        );

        let meta = matrix_run_meta(&config, "synthetic/model", "synthetic system prompt");

        assert!(meta.upload.is_none());
    }

    #[test]
    fn report_cell_formatting_is_deterministic() {
        let report = MatrixReport {
            tools: vec!["read".to_owned(), "bash".to_owned()],
            models: vec![ModelScore {
                label: "model/a".to_owned(),
                tool_scores: vec![
                    ToolScore {
                        tool: "read".to_owned(),
                        passed: 3,
                        total: 4,
                    },
                    ToolScore {
                        tool: "bash".to_owned(),
                        passed: 2,
                        total: 3,
                    },
                ],
                skipped: None,
            }],
        };

        let text = report.to_string();
        assert!(text.contains("read  3/4 (75%)"));
        assert!(text.contains("bash  2/3 (67%)"));
        assert!(text.contains("TOTAL  5/7 (71%)"));
    }

    #[test]
    fn model_totals_sum_tool_scores() {
        let model = ModelScore {
            label: "model/a".to_owned(),
            tool_scores: vec![
                ToolScore {
                    tool: "read".to_owned(),
                    passed: 3,
                    total: 4,
                },
                ToolScore {
                    tool: "bash".to_owned(),
                    passed: 2,
                    total: 3,
                },
            ],
            skipped: None,
        };

        assert_eq!(model.total_passed(), 5);
        assert_eq!(model.total_cases(), 7);
    }

    #[test]
    fn discover_case_dirs_returns_sorted_tool_suites() {
        let dir = tempdir().expect("tempdir");
        fs::create_dir(dir.path().join("z_tool")).expect("create z");
        fs::write(dir.path().join("z_tool/basic.ron"), "()").expect("write z");
        fs::create_dir(dir.path().join("a_tool")).expect("create a");
        fs::write(dir.path().join("a_tool/basic.ron"), "()").expect("write a");
        fs::create_dir(dir.path().join("empty")).expect("create empty");

        let dirs = discover_case_dirs(dir.path()).expect("discover dirs");
        let names = dirs.iter().map(|dir| suite_name(dir)).collect::<Vec<_>>();

        assert_eq!(names, vec!["a_tool", "z_tool"]);
    }

    #[test]
    fn write_matrix_report_to_disk_from_config() {
        let _guard = MATRIX_RUN_LOCK.lock().expect("matrix run lock");
        let temp = tempdir().expect("tempdir");
        let case_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases");
        let case_dirs = vec![case_root.join("read")];
        let matrix = MatrixConfig {
            models: vec![MatrixModel {
                provider: "openai-codex".to_owned(),
                model: "gpt-5.5".to_owned(),
                base_url: None,
            }],
        };
        let config = MatrixRunnerConfig::new(
            temp.path().join("matrix.toml"),
            &case_root,
            temp.path().join("reports/comparison.txt"),
        );

        let report = run_matrix_with_agent_factory(&config, &matrix, &case_dirs, |_model| {
            Ok((
                SyntheticMatrixAgent {
                    model: "openai-codex/gpt-5.5".to_owned(),
                },
                "synthetic matrix system prompt".to_owned(),
            ))
        })
        .expect("run matrix");
        write_text(&config.report_path, &report.to_string()).expect("write report");

        let text = fs::read_to_string(&config.report_path).expect("read report");
        assert!(text.contains("Model Comparison Report"));
        assert!(text.contains("15/15 (100%)"));
    }
}
