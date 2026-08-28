use super::support::*;

#[test]
fn dispatch_returns_structured_json() {
    let temp = tempfile::TempDir::new().unwrap();
    let provider = Arc::new(CountingProvider::new("never"));
    let result = dispatch_subagents(
        json!({"tasks":[{"intent":"one","identity":"frontend-dev"}],"concurrency":1}),
        {
            let mut cfg = config(provider, temp.path());
            cfg.profiles.insert(
                "frontend-dev".to_string(),
                profile("frontend-dev", "Frontend prompt"),
            );
            cfg
        },
    );
    assert!(result.success, "{}", result.content);
    assert!(result.content.contains("\"id\": \"g1\""));
    assert!(result.content.contains("\"identity\": \"frontend-dev\""));
}

#[test]
fn dispatch_truncates_large_result_fields_without_changing_json_schema() {
    let mut output = SubagentsOutput {
        summary: SubagentsSummary {
            total: 2,
            completed: 1,
            failed: 1,
            total_tokens: None,
        },
        results: vec![
            SubagentTaskResult {
                id: "g1".to_string(),
                status: SubagentStatus::Completed,
                intent: "large output".to_string(),
                agent: None,
                identity: None,
                cwd: PathBuf::from("/tmp"),
                session_id: Some("child-session-1".to_string()),
                session_path: Some(PathBuf::from("/tmp/subagents/child-session-1.jsonl")),
                total_tokens: None,
                changed_files: vec![PathBuf::from("src/lib.rs")],
                output: "x".repeat(SUBAGENT_RESULT_OUTPUT_CHAR_LIMIT + 100),
                structured_output: None,
                output_truncated: false,
                error: None,
            },
            SubagentTaskResult {
                id: "g2".to_string(),
                status: SubagentStatus::Failed,
                intent: "large error".to_string(),
                agent: None,
                identity: None,
                cwd: PathBuf::from("/tmp"),
                session_id: Some("child-session-2".to_string()),
                session_path: Some(PathBuf::from("/tmp/subagents/child-session-2.jsonl")),
                total_tokens: None,
                changed_files: vec![PathBuf::from("src/main.rs")],
                output: String::new(),
                structured_output: None,
                output_truncated: false,
                error: Some("e".repeat(SUBAGENT_RESULT_ERROR_CHAR_LIMIT + 100)),
            },
        ],
    };

    truncate_subagents_output(&mut output);
    let json = serde_json::to_string_pretty(&output).unwrap();
    let value: Value = serde_json::from_str(&json).unwrap();

    assert_eq!(value["summary"]["total"], 2);
    assert_eq!(value["results"].as_array().unwrap().len(), 2);
    assert_eq!(value["results"][0]["id"], "g1");
    assert_eq!(value["results"][0]["status"], "completed");
    assert_eq!(
        value["results"][0]["session_path"],
        "/tmp/subagents/child-session-1.jsonl"
    );
    assert_eq!(value["results"][0]["changed_files"][0], "src/lib.rs");
    assert_eq!(value["results"][0]["output_truncated"], true);
    assert!(value["results"][0]["error"].is_null());
    assert!(
        value["results"][0]["output"]
            .as_str()
            .unwrap()
            .contains(SUBAGENT_TRUNCATION_MARKER.trim_start())
    );
    assert_eq!(value["results"][1]["id"], "g2");
    assert_eq!(value["results"][1]["status"], "failed");
    assert_eq!(
        value["results"][1]["session_path"],
        "/tmp/subagents/child-session-2.jsonl"
    );
    assert_eq!(value["results"][1]["changed_files"][0], "src/main.rs");
    assert_eq!(value["results"][1]["output_truncated"], true);
    assert!(
        value["results"][1]["error"]
            .as_str()
            .unwrap()
            .contains(SUBAGENT_TRUNCATION_MARKER.trim_start())
    );
}

#[test]
fn subagents_structured_output_serializes() {
    let output = SubagentsOutput {
        summary: SubagentsSummary {
            total: 1,
            completed: 1,
            failed: 0,
            total_tokens: None,
        },
        results: vec![SubagentTaskResult {
            id: "g1".to_string(),
            status: SubagentStatus::Completed,
            intent: "structured".to_string(),
            agent: None,
            identity: Some("tars-code-writing-execution".to_string()),
            cwd: PathBuf::from("."),
            session_id: None,
            session_path: None,
            total_tokens: None,
            changed_files: Vec::new(),
            output: "{}".to_string(),
            structured_output: Some(json!({"phase": "IMPLEMENT"})),
            output_truncated: false,
            error: None,
        }],
    };

    let json = serde_json::to_string_pretty(&SerializableSubagentsOutput::from(&output)).unwrap();
    let value: Value = serde_json::from_str(&json).unwrap();

    assert_eq!(
        value["results"][0]["structured_output"]["phase"],
        "IMPLEMENT"
    );
}

#[cfg(unix)]
#[test]
fn subagents_output_serializes_non_utf8_paths_lossily() {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStringExt;

    let non_utf8 = PathBuf::from(OsString::from_vec(b"bad-\xFF-path".to_vec()));
    let output = SubagentsOutput {
        summary: SubagentsSummary {
            total: 1,
            completed: 1,
            failed: 0,
            total_tokens: None,
        },
        results: vec![SubagentTaskResult {
            id: "g1".to_string(),
            status: SubagentStatus::Completed,
            intent: "non utf8 paths".to_string(),
            agent: None,
            identity: None,
            cwd: non_utf8.clone(),
            session_id: Some("session".to_string()),
            session_path: Some(non_utf8.clone()),
            total_tokens: None,
            changed_files: vec![non_utf8],
            output: "done".to_string(),
            structured_output: None,
            output_truncated: false,
            error: None,
        }],
    };

    let json = serde_json::to_string_pretty(&SerializableSubagentsOutput::from(&output)).unwrap();
    let value: Value = serde_json::from_str(&json).unwrap();

    assert_ne!(json, "{}");
    assert_eq!(value["summary"]["total"], 1);
    assert!(value["results"][0]["cwd"].as_str().unwrap().contains('�'));
    assert!(
        value["results"][0]["session_path"]
            .as_str()
            .unwrap()
            .contains('�')
    );
    assert!(
        value["results"][0]["changed_files"][0]
            .as_str()
            .unwrap()
            .contains('�')
    );
}
