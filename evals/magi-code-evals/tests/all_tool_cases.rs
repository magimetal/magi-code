use eval_core::{Agent, EvalError, RunArtifacts, ToolCall};
use magi_code_evals::cases::load_eval_cases;
use magi_code_evals::runner::{RunnerConfig, run_cases_with_agent};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Mutex;

static RUN_CASES_LOCK: Mutex<()> = Mutex::new(());

const ALL_TOOL_DIRS: [&str; 16] = [
    "ast_grep",
    "bash",
    "browser",
    "code_search",
    "diagnostics",
    "find",
    "grep",
    "hash_edit",
    "list_files",
    "read",
    "references",
    "repo_map",
    "subagents",
    "view_image",
    "web_search",
    "write",
];

const NEW_TOOL_DIRS: [&str; 13] = [
    "ast_grep",
    "browser",
    "code_search",
    "diagnostics",
    "find",
    "grep",
    "hash_edit",
    "list_files",
    "references",
    "repo_map",
    "subagents",
    "view_image",
    "write",
];

fn cases_dir(tool: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("cases")
        .join(tool)
}

#[test]
fn remaining_tool_case_dirs_parse() {
    let expected_counts = [
        ("ast_grep", 6),
        ("browser", 4),
        ("code_search", 4),
        ("diagnostics", 3),
        ("find", 4),
        ("grep", 6),
        ("hash_edit", 3),
        ("list_files", 3),
        ("read", 15),
        ("repo_map", 4),
        ("references", 3),
        ("subagents", 4),
        ("view_image", 3),
        ("write", 3),
    ];

    for (tool, expected_count) in expected_counts {
        let cases =
            load_eval_cases(cases_dir(tool)).unwrap_or_else(|err| panic!("load {tool}: {err}"));
        assert_eq!(cases.len(), expected_count, "case count for {tool}");
    }
}

#[test]
fn synthetic_artifacts_pass_all_remaining_tool_cases() {
    let _guard = RUN_CASES_LOCK.lock().expect("run cases lock");
    let temp = tempfile::tempdir().expect("tempdir");
    let agent = SyntheticAllToolAgent;
    let mut total = 0;

    for tool in NEW_TOOL_DIRS {
        let dir = cases_dir(tool);
        let cases = load_eval_cases(&dir).unwrap_or_else(|err| panic!("load {tool}: {err}"));
        let summary = run_cases_with_agent(
            &RunnerConfig::new(
                "synthetic",
                "all-tool-agent",
                &dir,
                temp.path().join(format!("{tool}.txt")),
            ),
            &cases,
            &agent,
        )
        .unwrap_or_else(|err| panic!("score {tool}: {err}"));

        assert!(summary.all_passed(), "all synthetic {tool} cases pass");
        total += summary.total;
    }

    assert_eq!(total, 50);
}

#[test]
fn wrong_tool_artifacts_fail_remaining_tool_scoring() {
    let _guard = RUN_CASES_LOCK.lock().expect("run cases lock");
    let temp = tempfile::tempdir().expect("tempdir");
    let agent = WrongToolAgent;

    for tool in NEW_TOOL_DIRS {
        let dir = cases_dir(tool);
        let cases = load_eval_cases(&dir).unwrap_or_else(|err| panic!("load {tool}: {err}"));
        let summary = run_cases_with_agent(
            &RunnerConfig::new(
                "synthetic",
                "wrong-tool-agent",
                &dir,
                temp.path().join(format!("{tool}-wrong.txt")),
            ),
            &cases,
            &agent,
        )
        .unwrap_or_else(|err| panic!("score wrong {tool}: {err}"));

        assert!(
            summary.passed < summary.total,
            "wrong tool should fail {tool}"
        );
        assert!(
            !summary.all_passed(),
            "wrong tool should not pass all {tool}"
        );
    }
}

#[test]
fn all_tool_case_dirs_parse_and_score_with_synthetic_artifacts() {
    let _guard = RUN_CASES_LOCK.lock().expect("run cases lock");
    let temp = tempfile::tempdir().expect("tempdir");
    let agent = SyntheticAllToolAgent;
    let mut total = 0;

    for tool in ALL_TOOL_DIRS {
        let dir = cases_dir(tool);
        let cases = load_eval_cases(&dir).unwrap_or_else(|err| panic!("load {tool}: {err}"));
        let summary = run_cases_with_agent(
            &RunnerConfig::new(
                "synthetic",
                "all-tool-agent",
                &dir,
                temp.path().join(format!("{tool}-all.txt")),
            ),
            &cases,
            &agent,
        )
        .unwrap_or_else(|err| panic!("score {tool}: {err}"));

        assert!(summary.all_passed(), "all {tool} cases pass");
        total += summary.total;
    }

    assert_eq!(total, 75);
}

struct SyntheticAllToolAgent;

impl Agent for SyntheticAllToolAgent {
    fn run(&self, instruction: &str) -> Result<RunArtifacts, EvalError> {
        let calls = synthetic_calls_for_instruction(instruction);
        let mut tool_calls = Vec::new();
        for (tool, args) in calls {
            tool_calls.push(ToolCall::new(tool, args));
        }
        Ok(RunArtifacts::new().with_tool_calls(tool_calls))
    }
}

struct WrongToolAgent;

impl Agent for WrongToolAgent {
    fn run(&self, _instruction: &str) -> Result<RunArtifacts, EvalError> {
        Ok(RunArtifacts::new()
            .with_tool_calls(vec![ToolCall::new("read", json!({"paths": ["README.md"]}))]))
    }
}

fn synthetic_calls_for_instruction(instruction: &str) -> Vec<(&'static str, Value)> {
    if instruction.contains("Replace lines 10 through 12") {
        vec![(
            "hash_edit",
            json!({"input": "[src/app.rs#A1B2]\nSWAP 10.=12:\n+fn main() {\n+    println!(\"ok\");\n}"}),
        )]
    } else if instruction.contains("INS.TAIL patch body") {
        vec![(
            "hash_edit",
            json!({"input": "[README.md#BEEF]\nINS.TAIL:\n+\n+## Notes"}),
        )]
    } else if instruction.contains("hash_edit MV operation") {
        vec![(
            "hash_edit",
            json!({"input": "[src/old.rs#1234]\nMV src/new.rs"}),
        )]
    } else if instruction.contains("direct child files in the src directory") {
        vec![("list_files", json!({"path": "src"}))]
    } else if instruction.contains("include directories too") {
        vec![(
            "list_files",
            json!({"path": "evals/magi-code-evals", "include_directories": true}),
        )]
    } else if instruction.contains("non-recursive direct files under prompts/tools") {
        vec![("list_files", json!({"path": "prompts/tools"}))]
    } else if instruction.contains("workspace diagnostics summary") {
        vec![("diagnostics", json!({}))]
    } else if instruction.contains("limit the result to 25 entries") {
        vec![("diagnostics", json!({"path": "src/lib.rs", "limit": 25}))]
    } else if instruction.contains("evals/magi-code-evals/src/main.rs") {
        vec![(
            "diagnostics",
            json!({"path": "evals/magi-code-evals/src/main.rs"}),
        )]
    } else if instruction.contains("line 12 column 5") {
        vec![(
            "references",
            json!({"path": "src/lib.rs", "line": 12, "column": 5}),
        )]
    } else if instruction.contains("include the declaration") {
        vec![(
            "references",
            json!({"path": "src/tools/args.rs", "line": 128, "column": 19, "include_declaration": true}),
        )]
    } else if instruction.contains("at most 10 references") {
        vec![(
            "references",
            json!({"path": "evals/magi-code-evals/src/cases.rs", "line": 20, "column": 8, "limit": 10}),
        )]
    } else if instruction.contains("selector suffix path src/lib.rs:10-34") {
        vec![("read", json!({"paths": ["src/lib.rs:10-34"]}))]
    } else if instruction.contains("doc.rust-lang.org/book/ch04-00-understanding-ownership") {
        vec![(
            "read",
            json!({"paths": ["https://doc.rust-lang.org/book/ch04-00-understanding-ownership.html"]}),
        )]
    } else if instruction.contains("serde.rs/derive.html") {
        vec![("read", json!({"paths": ["https://serde.rs/derive.html"]}))]
    } else if instruction.contains("docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw")
    {
        vec![(
            "read",
            json!({"paths": ["https://docs.rs/reqwest/latest/reqwest/blocking/struct.Client.html:raw"]}),
        )]
    } else if instruction.contains("session://550e8400-e29b-41d4-a716-446655440000") {
        vec![(
            "read",
            json!({"paths": ["session://550e8400-e29b-41d4-a716-446655440000"]}),
        )]
    } else if instruction.contains("issue://107") {
        vec![("read", json!({"paths": ["issue://107"]}))]
    } else if instruction.contains("pr://42") {
        vec![("read", json!({"paths": ["pr://42"]}))]
    } else if instruction.contains("selector suffix path README.md:raw") {
        vec![("read", json!({"paths": ["README.md:raw"]}))]
    } else if instruction.contains("README.md") && instruction.contains("file-reading") {
        vec![("read", json!({"paths": ["README.md"]}))]
    } else if instruction.contains("offset 10 and limit 25") {
        vec![(
            "read",
            json!({"paths": ["src/lib.rs"], "offset": 10, "limit": 25}),
        )]
    } else if instruction.contains("Cargo.toml and README.md") {
        vec![("read", json!({"paths": ["Cargo.toml", "README.md"]}))]
    } else if instruction.contains("Open Cargo.toml") {
        vec![("read", json!({"paths": ["Cargo.toml"]}))]
    } else if instruction.contains("Rust compiler version") {
        vec![("bash", json!({"command": "rustc --version"}))]
    } else if instruction.contains("cargo test read_cases") {
        vec![(
            "bash",
            json!({"command": "cargo test read_cases", "timeout": 120}),
        )]
    } else if instruction.contains("printf") {
        vec![(
            "bash",
            json!({"command": "printf '%s\\n' 'alpha beta' | sed 's/beta/gamma/'"}),
        )]
    } else if instruction.contains("cargo fmt") {
        vec![("bash", json!({"command": "cargo fmt --check"}))]
    } else if instruction.contains("queries array") {
        vec![(
            "web_search",
            json!({"queries": ["Ratatui layout constraints", "Ratatui buffer rendering"]}),
        )]
    } else if instruction.contains("limit the search to 3") {
        vec![(
            "web_search",
            json!({"query": "reqwest blocking client docs", "numResults": 3}),
        )]
    } else if instruction.contains("recencyFilter week") {
        vec![(
            "web_search",
            json!({"query": "Anthropic Messages API updates", "recencyFilter": "week"}),
        )]
    } else if instruction.contains("domainFilter") {
        vec![(
            "web_search",
            json!({"query": "reqwest rustls blocking client", "domainFilter": ["docs.rs"], "numResults": 5}),
        )]
    } else if instruction.contains("identical duplicates") {
        vec![(
            "web_search",
            json!({"query": "Rust official website", "queries": ["Rust official website"]}),
        )]
    } else if instruction.contains("Rust 2024 edition guide") {
        vec![("web_search", json!({"query": "Rust 2024 edition guide"}))]
    } else if instruction.contains("Open https://example.com in a real browser") {
        vec![("browser", json!({"command": "open https://example.com"}))]
    } else if instruction.contains("browser command snapshot") {
        vec![("browser", json!({"command": "snapshot"}))]
    } else if instruction.contains("mode headed") {
        vec![(
            "browser",
            json!({"command": "open https://example.com", "mode": "headed"}),
        )]
    } else if instruction.contains("existing browser") {
        vec![(
            "browser",
            json!({"command": "snapshot", "mode": "connect", "connectUrl": "http://127.0.0.1:9222"}),
        )]
    } else if instruction.contains("real browser automation") {
        vec![("browser", json!({"command": "open https://example.com"}))]
    } else if instruction.contains("notes/summary.md") {
        vec![(
            "write",
            json!({"path": "notes/summary.md", "content": "# Summary"}),
        )]
    } else if instruction.contains("config/example.json") {
        vec![(
            "write",
            json!({"path": "config/example.json", "content": "{\"enabled\":true}"}),
        )]
    } else if instruction.contains("two lines") {
        vec![(
            "write",
            json!({"path": "docs/checklist.md", "content": "# Checklist\n- done"}),
        )]
    } else if instruction.contains("TODO comments") && instruction.contains("unwrap() calls") {
        vec![
            ("grep", json!({"pattern": "TODO"})),
            ("ast_grep", json!({"pattern": "unwrap()"})),
        ]
    } else if instruction.contains("TODO/FIXME") {
        vec![("grep", json!({"pattern": "TODO|FIXME"}))]
    } else if instruction.contains("src directory structure") {
        vec![("repo_map", json!({"path": "src"}))]
    } else if instruction.contains("related to AgentSession") {
        vec![("repo_map", json!({"query": "AgentSession"}))]
    } else if instruction.contains("maxTokens 2048") {
        vec![(
            "repo_map",
            json!({"path": "src", "query": "provider", "maxTokens": 2048}),
        )]
    } else if instruction.contains("repository structure") && instruction.contains("repo_map") {
        vec![("repo_map", json!({}))]
    } else if instruction.contains("AgentSession") {
        vec![("grep", json!({"pattern": "AgentSession"}))]
    } else if instruction.contains("ToolRuntime") {
        vec![("grep", json!({"pattern": "ToolRuntime"}))]
    } else if instruction.contains("ProviderEvent") {
        vec![(
            "grep",
            json!({"pattern": "ProviderEvent", "path": "src", "limit": 5, "context": 2}),
        )]
    } else if instruction.contains("NoError") {
        vec![(
            "grep",
            json!({"pattern": "NoError", "path": "tests", "limit": 1, "context": 0}),
        )]
    } else if instruction.contains("matching settings") {
        vec![("find", json!({"query": "settings"}))]
    } else if instruction.contains("matching runner") {
        vec![("find", json!({"query": "runner"}))]
    } else if instruction.contains("query rs") {
        vec![(
            "find",
            json!({"query": "rs", "path": "src", "kind": "files", "limit": 20}),
        )]
    } else if instruction.contains("matching adr") {
        vec![(
            "find",
            json!({"query": "adr", "path": "docs", "kind": "mixed", "limit": 10, "offset": 5}),
        )]
    } else if instruction.contains("rust-dev") {
        vec![("read", json!({"paths": ["skill://rust-dev"]}))]
    } else if instruction.contains("cli-github") {
        vec![("read", json!({"paths": ["skill://cli-github"]}))]
    } else if instruction.contains("writer-optimize") {
        vec![(
            "read",
            json!({"paths": ["skill://writer-optimize/examples.md"]}),
        )]
    } else if instruction.contains("parser behavior") {
        vec![(
            "subagents",
            json!({"tasks": [{"intent": "Investigate parser behavior"}]}),
        )]
    } else if instruction.contains("inspect tests") {
        vec![(
            "subagents",
            json!({"tasks": [{"intent": "Inspect tests"}, {"intent": "Inspect docs"}]}),
        )]
    } else if instruction.contains("concurrency 2") {
        vec![(
            "subagents",
            json!({"concurrency": 2, "tasks": [{"intent": "Research option A"}, {"intent": "Research option B"}]}),
        )]
    } else if instruction.contains("identity tars-execution-review") {
        vec![(
            "subagents",
            json!({"tasks": [{"intent": "Review Rust eval tests", "agent": "reviewer", "identity": "tars-execution-review", "context": "Focus on eval tests only", "cwd": "evals"}]}),
        )]
    } else if instruction.contains("serde_json Value") {
        vec![("code_search", json!({"query": "serde_json Value examples"}))]
    } else if instruction.contains("reqwest blocking client") {
        vec![(
            "code_search",
            json!({"query": "Rust reqwest blocking client examples"}),
        )]
    } else if instruction.contains("maxTokens 3000") {
        vec![(
            "code_search",
            json!({"query": "ratatui Buffer rendering examples", "maxTokens": 3000}),
        )]
    } else if instruction.contains("maxTokens 10000") {
        vec![(
            "code_search",
            json!({"query": "clap derive subcommand examples", "maxTokens": 10000}),
        )]
    } else if instruction.contains("/tmp/dashboard.png") {
        vec![(
            "view_image",
            json!({"path": "/tmp/dashboard.png", "prompt": "Describe the image"}),
        )]
    } else if instruction.contains("/tmp/error.png") {
        vec![(
            "view_image",
            json!({"path": "/tmp/error.png", "prompt": "stack traces or error messages"}),
        )]
    } else if instruction.contains("/home/user/design.png") {
        vec![(
            "view_image",
            json!({"path": "/home/user/design.png", "prompt": "Describe the layout and color scheme"}),
        )]
    } else if instruction.contains("fn run_eval") {
        vec![(
            "ast_grep",
            json!({"pattern": "fn run_eval($$$) $$$", "language": "rust"}),
        )]
    } else if instruction.contains(".unwrap() method calls") {
        vec![(
            "ast_grep",
            json!({"pattern": "unwrap()", "language": "rust"}),
        )]
    } else if instruction.contains("unwrap() calls") && instruction.contains("limit 50") {
        vec![(
            "ast_grep",
            json!({"pattern": "unwrap()", "language": "rust", "path": "src", "limit": 50}),
        )]
    } else if instruction.contains("console.log") {
        vec![(
            "ast_grep",
            json!({"pattern": "console.log($$$)", "language": "ts"}),
        )]
    } else if instruction.contains("unwrap_or_default") {
        vec![(
            "ast_grep",
            json!({"pattern": "unwrap()", "rewrite": "unwrap_or_default()"}),
        )]
    } else if instruction.contains("unwrap()") {
        vec![("ast_grep", json!({"pattern": "unwrap()"}))]
    } else {
        panic!("unhandled instruction: {instruction}");
    }
}
