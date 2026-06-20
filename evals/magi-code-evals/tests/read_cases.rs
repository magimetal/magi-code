use eval_core::{Agent, EvalError, RunArtifacts, ToolCall};
use magi_code_evals::cases::{default_cases_dir, load_eval_cases};
use magi_code_evals::runner::{RunnerConfig, run_cases_with_agent};
use serde_json::json;

#[test]
fn read_cases_parse_from_default_directory() {
    let cases = load_eval_cases(default_cases_dir()).expect("load read cases");
    let names = cases
        .iter()
        .map(|case| case.name.as_str())
        .collect::<Vec<_>>();

    assert_eq!(cases.len(), 4);
    assert_eq!(
        names,
        vec![
            "read_single_file_selects_read",
            "read_single_file_uses_paths_array",
            "read_slice_includes_offset_and_limit",
            "read_multiple_files_in_one_call",
        ]
    );
}

#[test]
fn synthetic_read_artifacts_pass_all_read_cases() {
    let cases = load_eval_cases(default_cases_dir()).expect("load read cases");
    let agent = SyntheticReadAgent;
    let temp = tempfile::tempdir().expect("tempdir");
    let report_path = temp.path().join("read-report.txt");
    let config = RunnerConfig::new("synthetic", "read-agent", default_cases_dir(), &report_path);

    let summary = run_cases_with_agent(&config, &cases, &agent).expect("run synthetic cases");

    assert_eq!(summary.total, 4);
    assert_eq!(summary.passed, 4);
    assert!(summary.all_passed());
    assert_eq!(summary.report_path, report_path);
}

#[test]
fn synthetic_wrong_args_fail_read_case_scoring() {
    let cases = load_eval_cases(default_cases_dir()).expect("load read cases");
    let agent = WrongArgsAgent;
    let temp = tempfile::tempdir().expect("tempdir");
    let report_path = temp.path().join("read-report.txt");
    let config = RunnerConfig::new("synthetic", "wrong-agent", default_cases_dir(), report_path);

    let summary = run_cases_with_agent(&config, &cases, &agent).expect("run synthetic cases");

    assert_eq!(summary.total, 4);
    assert!(summary.passed < summary.total);
    assert!(!summary.all_passed());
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

struct WrongArgsAgent;

impl Agent for WrongArgsAgent {
    fn run(&self, _instruction: &str) -> Result<RunArtifacts, EvalError> {
        Ok(RunArtifacts::new()
            .with_tool_calls(vec![ToolCall::new("read", json!({"path": "README.md"}))]))
    }
}
