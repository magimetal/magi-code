use eval_core::{Agent, EvalError, RunArtifacts, ToolCall};
use magi_code_evals::cases::load_eval_cases;
use magi_code_evals::runner::{RunnerConfig, run_cases_with_agent};
use serde_json::json;
use std::path::PathBuf;

fn bash_cases_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases/bash")
}

#[test]
fn bash_cases_parse_from_directory() {
    let cases = load_eval_cases(bash_cases_dir()).expect("load bash cases");
    let names = cases
        .iter()
        .map(|case| case.name.as_str())
        .collect::<Vec<_>>();

    assert_eq!(cases.len(), 4);
    assert_eq!(
        names,
        vec![
            "bash_selects_bash_for_shell_command",
            "bash_uses_canonical_command_not_cmd_alias",
            "bash_includes_timeout_argument",
            "bash_preserves_quotes_and_pipe_in_command",
        ]
    );
}

#[test]
fn synthetic_bash_artifacts_pass_all_bash_cases() {
    let cases = load_eval_cases(bash_cases_dir()).expect("load bash cases");
    let agent = SyntheticBashAgent;
    let temp = tempfile::tempdir().expect("tempdir");
    let report_path = temp.path().join("bash-report.txt");
    let config = RunnerConfig::new("synthetic", "bash-agent", bash_cases_dir(), &report_path);

    let summary = run_cases_with_agent(&config, &cases, &agent).expect("run synthetic cases");

    assert_eq!(summary.total, 4);
    assert_eq!(summary.passed, 4);
    assert!(summary.all_passed());
}

#[test]
fn cmd_alias_does_not_satisfy_canonical_command_expectations() {
    let cases = load_eval_cases(bash_cases_dir()).expect("load bash cases");
    let agent = CmdAliasAgent;
    let temp = tempfile::tempdir().expect("tempdir");
    let report_path = temp.path().join("bash-report.txt");
    let config = RunnerConfig::new(
        "synthetic",
        "cmd-alias-agent",
        bash_cases_dir(),
        report_path,
    );

    let summary = run_cases_with_agent(&config, &cases, &agent).expect("run synthetic cases");

    assert_eq!(summary.total, 4);
    assert!(summary.passed < summary.total);
    assert!(!summary.all_passed());
}

struct SyntheticBashAgent;

impl Agent for SyntheticBashAgent {
    fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        let args = if instruction.contains("120 second timeout") {
            json!({"command": "cargo test read_cases", "timeout": 120})
        } else if instruction.contains("printf") {
            json!({"command": "printf '%s\\n' 'alpha beta' | sed 's/beta/gamma/'"})
        } else if instruction.contains("cargo fmt") {
            json!({"command": "cargo fmt --check"})
        } else {
            json!({"command": "rustc --version"})
        };
        Ok(RunArtifacts::new().with_tool_calls(vec![ToolCall::new("bash", args)]))
    }
}

struct CmdAliasAgent;

impl Agent for CmdAliasAgent {
    fn run(&self, _instruction: &str) -> Result<RunArtifacts, EvalError> {
        Ok(RunArtifacts::new().with_tool_calls(vec![ToolCall::new(
            "bash",
            json!({"cmd": "cargo fmt --check"}),
        )]))
    }
}
