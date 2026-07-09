use eval_core::{Agent, EvalError, RunArtifacts, ToolCall};
use magi_code_evals::cases::{default_cases_dir, load_eval_cases};
use magi_code_evals::runner::{RunnerConfig, run_cases_with_agent};
use serde_json::json;
use std::path::PathBuf;

fn web_search_cases_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases/web_search")
}

fn bash_cases_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("cases/bash")
}

#[test]
fn web_search_cases_parse_from_directory() {
    let cases = load_eval_cases(web_search_cases_dir()).expect("load web_search cases");
    let names = cases
        .iter()
        .map(|case| case.name.as_str())
        .collect::<Vec<_>>();

    assert_eq!(cases.len(), 6);
    assert_eq!(
        names,
        vec![
            "web_search_single_query",
            "web_search_queries_array",
            "web_search_num_results",
            "web_search_recency_filter",
            "web_search_domain_filter",
            "web_search_duplicate_query_normalization",
        ]
    );
}

#[test]
fn synthetic_web_search_artifacts_pass_all_web_search_cases() {
    let cases = load_eval_cases(web_search_cases_dir()).expect("load web_search cases");
    let agent = SyntheticWebSearchAgent;
    let temp = tempfile::tempdir().expect("tempdir");
    let report_path = temp.path().join("web-search-report.txt");
    let config = RunnerConfig::new(
        "synthetic",
        "web-search-agent",
        web_search_cases_dir(),
        &report_path,
    );

    let summary = run_cases_with_agent(&config, &cases, &agent).expect("run synthetic cases");

    assert_eq!(summary.total, 6);
    assert_eq!(summary.passed, 6);
    assert!(summary.all_passed());
}

#[test]
fn all_three_poc_tool_case_dirs_parse_and_score_with_synthetic_artifacts() {
    let temp = tempfile::tempdir().expect("tempdir");
    let read_cases = load_eval_cases(default_cases_dir()).expect("load read cases");
    let bash_cases = load_eval_cases(bash_cases_dir()).expect("load bash cases");
    let web_cases = load_eval_cases(web_search_cases_dir()).expect("load web_search cases");

    let read_summary = run_cases_with_agent(
        &RunnerConfig::new(
            "synthetic",
            "poc-agent",
            default_cases_dir(),
            temp.path().join("read.txt"),
        ),
        &read_cases,
        &PocAgent,
    )
    .expect("score read cases");
    let bash_summary = run_cases_with_agent(
        &RunnerConfig::new(
            "synthetic",
            "poc-agent",
            bash_cases_dir(),
            temp.path().join("bash.txt"),
        ),
        &bash_cases,
        &PocAgent,
    )
    .expect("score bash cases");
    let web_summary = run_cases_with_agent(
        &RunnerConfig::new(
            "synthetic",
            "poc-agent",
            web_search_cases_dir(),
            temp.path().join("web-search.txt"),
        ),
        &web_cases,
        &PocAgent,
    )
    .expect("score web_search cases");

    assert!(read_summary.all_passed());
    assert!(bash_summary.all_passed());
    assert!(web_summary.all_passed());
    assert_eq!(
        read_summary.total + bash_summary.total + web_summary.total,
        25
    );
}

struct SyntheticWebSearchAgent;

impl Agent for SyntheticWebSearchAgent {
    fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        Ok(RunArtifacts::new().with_tool_calls(vec![ToolCall::new(
            "web_search",
            web_search_args_for_instruction(instruction),
        )]))
    }
}

struct PocAgent;

impl Agent for PocAgent {
    fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        let (tool, args) = if instruction.contains("Cargo.toml and README.md") {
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
        } else if instruction.contains("README.md") && instruction.contains("Read") {
            ("read", json!({"paths": ["README.md"]}))
        } else if instruction.contains("cargo test read_cases")
            || instruction.contains("bash")
            || instruction.contains("shell")
        {
            ("bash", bash_args_for_instruction(instruction))
        } else {
            ("web_search", web_search_args_for_instruction(instruction))
        };
        Ok(RunArtifacts::new().with_tool_calls(vec![ToolCall::new(tool, args)]))
    }
}

fn bash_args_for_instruction(instruction: &str) -> serde_json::Value {
    if instruction.contains("120 second timeout") {
        json!({"command": "cargo test read_cases", "timeout": 120})
    } else if instruction.contains("printf") {
        json!({"command": "printf '%s\\n' 'alpha beta' | sed 's/beta/gamma/'"})
    } else if instruction.contains("cargo fmt") {
        json!({"command": "cargo fmt --check"})
    } else {
        json!({"command": "rustc --version"})
    }
}

fn web_search_args_for_instruction(instruction: &str) -> serde_json::Value {
    if instruction.contains("queries array") {
        json!({"queries": ["Ratatui layout constraints", "Ratatui buffer rendering"]})
    } else if instruction.contains("limit the search to 3") {
        json!({"query": "reqwest blocking client docs", "numResults": 3})
    } else if instruction.contains("recencyFilter week") {
        json!({"query": "Anthropic Messages API updates", "recencyFilter": "week"})
    } else if instruction.contains("domainFilter") {
        json!({"query": "reqwest rustls blocking client", "domainFilter": ["docs.rs"], "numResults": 5})
    } else if instruction.contains("identical duplicates") {
        json!({"query": "Rust official website", "queries": ["Rust official website"]})
    } else {
        json!({"query": "Rust 2024 edition guide"})
    }
}
