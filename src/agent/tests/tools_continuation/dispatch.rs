use super::*;

#[test]
fn optimization_harness_executes_large_synthetic_tool_set_before_continuation() {
    // Large count is fixture data for optimization measurement, not a runtime ceiling.
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "file text").unwrap();
    let tool_call_count = 128;
    let first_turn = (0..tool_call_count)
        .map(|index| read_call(&format!("call_{index}")))
        .chain(std::iter::once(done()))
        .collect::<Vec<_>>();
    let provider = ScriptedProvider::new(vec![first_turn, text_done("done")]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read many files",
            Some(&tools),
            None,
            temp.path(),
            None,
        )
        .unwrap();
    let requests = provider.requests();

    assert_eq!(output.tool_results.len(), tool_call_count);
    assert!(output.tool_results.iter().all(|result| result.success));
    assert_eq!(requests.len(), 2);
    assert_eq!(requests[1].tool_results().len(), tool_call_count);
    assert!(
        requests[1]
            .tool_results()
            .iter()
            .any(|result| result.call_id == format!("call_{}", tool_call_count - 1))
    );
}

#[test]
fn ast_grep_outline_repairs_incompatible_arguments_and_accepts_nullable_flat_schema() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(
        temp.path().join("fixture.rs"),
        "pub fn workflow_symbol() { println!(\"workflow needle\"); }\n",
    )
    .unwrap();
    let outline = json!({
        "operation":"outline",
        "pattern":null,
        "language":null,
        "path":null,
        "rewrite":null,
        "limit":null,
        "items":null,
        "view":null,
        "name":null,
        "symbol_type":null,
        "pub_members":null
    });
    let mut invalid_outline = outline.clone();
    invalid_outline["pattern"] = json!(".*");
    invalid_outline["rewrite"] = json!("");
    let mut search = outline.clone();
    search["operation"] = json!("search");
    search["pattern"] = json!("println!($ARG)");
    search["path"] = json!("fixture.rs");
    let provider = ScriptedProvider::new(vec![
        vec![
            tool_call("outline_invalid", "ast_grep", invalid_outline),
            done(),
        ],
        vec![
            tool_call("outline_repaired", "ast_grep", outline.clone()),
            done(),
        ],
        vec![
            tool_call("search_after_outline", "ast_grep", search.clone()),
            done(),
        ],
        text_done("final answer"),
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();

    let output = AgentSession::new("model", &[], &SkillDiscovery::default())
        .run_print_with_tools(
            &provider,
            "outline then structurally search the fixture",
            Some(&tools),
            None,
            temp.path(),
        )
        .unwrap();

    assert_eq!(output.text, "final answer");
    assert_eq!(output.tool_results.len(), 3);
    assert!(!output.tool_results[0].success);
    let repair = &output.tool_results[0].content;
    assert!(
        repair.contains("invalid outline arguments: pattern, rewrite"),
        "{repair}"
    );
    assert!(
        repair.contains("omit these fields or set them to null"),
        "{repair}"
    );
    assert!(
        repair.contains(r#"{"operation":"outline","pattern":null,"rewrite":null}"#),
        "{repair}"
    );
    assert!(
        output.tool_results[1].success,
        "{}",
        output.tool_results[1].content
    );
    assert!(
        output.tool_results[2].success,
        "{}",
        output.tool_results[2].content
    );
    assert!(
        output.tool_results[1].content.contains("workflow_symbol"),
        "{}",
        output.tool_results[1].content
    );
    assert!(
        output.tool_results[2]
            .content
            .contains("println!(\"workflow needle\")"),
        "{}",
        output.tool_results[2].content
    );

    let requests = provider.requests();
    assert_eq!(requests.len(), 4);
    for (request_index, call_id) in [
        (1, "outline_invalid"),
        (2, "outline_repaired"),
        (3, "search_after_outline"),
    ] {
        assert_eq!(
            requests[request_index]
                .tool_results()
                .last()
                .unwrap()
                .call_id,
            call_id
        );
    }
    assert_eq!(
        requests[1].tool_results().last().unwrap().output,
        repair.as_str()
    );

    let definitions = requests[0].tool_definitions_json();
    let ast_grep = definitions
        .as_array()
        .unwrap()
        .iter()
        .find(|definition| definition["name"] == "ast_grep")
        .expect("ast_grep provider definition");
    let validator = jsonschema::validator_for(&ast_grep["parameters"]).unwrap();
    // The successful, fully populated calls must also be legal for the provider to generate.
    for arguments in [&outline, &search] {
        validator.validate(arguments).unwrap();
    }
}

#[test]
fn duplicate_tool_call_is_blocked_before_second_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        read_done("call_1"),
        read_done("call_1"),
        vec![text("unreachable"), done()],
    ]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read twice",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap_err()
        .to_string();

    assert_eq!(error, "duplicate tool call suppressed");
    assert_eq!(provider.requests().len(), 2);
    assert_eq!(sink.activities.len(), 2);
    assert_eq!(sink.blocks.len(), 1);
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "tool_call")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "tool_result")
            .count(),
        1
    );
    assert!(!error.contains("file.txt"));
    assert!(!error.contains("hello"));
}

#[test]
fn same_turn_duplicate_tool_call_is_blocked() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider =
        ScriptedProvider::new(vec![vec![read_call("call_1"), read_call("call_1"), done()]]);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());
    let mut sink = CapturingOutputSink::default();

    let error = agent
        .run_print_with_tools_streaming_output(
            &provider,
            "read twice",
            Some(&tools),
            Some(&session),
            temp.path(),
            Some(&mut sink),
        )
        .unwrap_err()
        .to_string();

    assert_eq!(error, "duplicate tool call suppressed");
    assert_eq!(provider.requests().len(), 1);
    assert_eq!(sink.activities.len(), 2);
    let events = session.read_events().unwrap();
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "tool_call")
            .count(),
        1
    );
    assert_eq!(
        events
            .iter()
            .filter(|event| event.event_type == "tool_result")
            .count(),
        1
    );
}

#[test]
fn tool_calls_with_different_ids_are_not_duplicates() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ToolCall(ToolCall {
                id: "call_1".to_string(),
                name: "read".to_string(),
                arguments: json!({"path":"file.txt","offset":0}),
            }),
            done(),
        ],
        vec![
            ProviderEvent::ToolCall(ToolCall {
                id: "call_2".to_string(),
                name: "read".to_string(),
                arguments: json!({"path":"file.txt","offset":1}),
            }),
            done(),
        ],
        vec![done()],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools(&provider, "read offsets", Some(&tools), None, temp.path())
        .unwrap();

    assert_eq!(output.tool_results.len(), 2);
    assert_eq!(provider.requests().len(), 3);
}

#[test]
fn conflicting_duplicate_tool_call_id_stops_before_second_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let provider = ScriptedProvider::new(vec![
        vec![
            ProviderEvent::ToolCall(ToolCall {
                id: "same_id".to_string(),
                name: "read".to_string(),
                arguments: json!({"path":"file.txt","offset":0}),
            }),
            done(),
        ],
        vec![
            ProviderEvent::ToolCall(ToolCall {
                id: "same_id".to_string(),
                name: "read".to_string(),
                arguments: json!({"path":"file.txt","offset":1}),
            }),
            done(),
        ],
    ]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let error = agent
        .run_print_with_tools(&provider, "read offsets", Some(&tools), None, temp.path())
        .unwrap_err()
        .to_string();

    assert!(error.contains("conflicting duplicate tool call id"));
    assert_eq!(provider.requests().len(), 2);
}

#[test]
fn agent_continues_past_eight_tool_iterations() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "hello").unwrap();
    let mut responses = (0..9)
        .map(|index| vec![read_call(&format!("call_{index}")), done()])
        .collect::<Vec<_>>();
    responses.push(text_done("done"));
    let provider = ScriptedProvider::new(responses);
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default());

    let output = agent
        .run_print_with_tools(&provider, "loop", Some(&tools), Some(&session), temp.path())
        .unwrap();

    assert_eq!(output.text, "done");
    assert_eq!(output.tool_results.len(), 9);
    assert_eq!(provider.requests().len(), 10);
    let events = session.read_events().unwrap();
    assert!(!events.iter().any(|event| event.event_type == "diagnostic"));
}

#[test]
fn continuation_over_window_fails_before_provider_dispatch() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::write(temp.path().join("file.txt"), "x".repeat(60_000)).unwrap();
    let provider = ScriptedProvider::new(vec![read_done("call_1"), vec![done()]]);
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("model", &[], &SkillDiscovery::default()).with_context_budget(
        crate::context::ContextBudget {
            max_tokens: 20_000,
            reserve_tokens: 10_000,
            ..crate::context::ContextBudget::default()
        },
    );

    let error = agent
        .run_print_with_tools(&provider, "read", Some(&tools), None, temp.path())
        .unwrap_err()
        .to_string();

    assert!(error.contains("no history was omitted"));
    assert_eq!(provider.requests().len(), 1);
}
