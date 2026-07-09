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

    assert_eq!(cases.len(), 15);
    assert_eq!(
        names,
        vec![
            "read_single_file_selects_read",
            "read_single_file_uses_paths_array",
            "read_slice_includes_offset_and_limit",
            "read_multiple_files_in_one_call",
            "read_url_rust_book_uses_paths_array",
            "read_url_serde_docs_exact_path",
            "read_url_docs_rs_raw_selector",
            "read_skill_root_rust_dev",
            "read_skill_cli_github_root",
            "read_skill_reference_path",
            "read_session_resource_by_id",
            "read_github_issue_resource",
            "read_github_pr_resource",
            "read_file_line_range_selector",
            "read_file_raw_selector",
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

    assert_eq!(summary.total, 15);
    assert_eq!(summary.passed, 15);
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

    assert_eq!(summary.total, 15);
    assert!(summary.passed < summary.total);
    assert!(!summary.all_passed());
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
        } else if instruction.contains("doc.rust-lang.org/book/ch04-00-understanding-ownership") {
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
