use super::*;

#[test]
fn edit_then_shell_restore_remains_evidence_after_repeated_compaction_and_resume() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::write(temp.path().join("sample.txt"), "original\n").unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("fixture", &[], &SkillDiscovery::default());
    let provider = ScriptedProvider::new(vec![
        vec![
            tool_call(
                "edit-1",
                "write",
                json!({"path":"sample.txt","content":"changed\n"}),
            ),
            done(),
        ],
        vec![
            tool_call(
                "restore-1",
                "bash",
                json!({"command":"printf 'original\\n' > sample.txt", "intent":"Restore the inspected fixture"}),
            ),
            done(),
        ],
        text_done("The working tree is unchanged."),
    ]);
    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "Inspect without leaving changes",
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();
    assert_eq!(
        std::fs::read_to_string(temp.path().join("sample.txt")).unwrap(),
        "original\n"
    );
    let events = session.read_events().unwrap();
    let write = events
        .iter()
        .find(|event| event.event_type == "tool_result" && event.payload["call_id"] == "edit-1")
        .unwrap();
    assert_eq!(write.payload["execution_effects"]["changed_path_count"], 1);
    assert!(
        !write.payload["execution_effects"]
            .to_string()
            .contains("changed\\n")
    );
    let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
    for _ in 0..2 {
        let events = session.read_events().unwrap();
        let summary_request = crate::compaction::build_compaction_request_from_events(
            &paths,
            session.id(),
            &events,
            "fixture",
            None,
            None,
        )
        .unwrap();
        let text = summary_request
            .messages()
            .iter()
            .map(|m| m.content.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("\"mutation_calls\":1"));
        assert!(text.contains("\"shell_calls\":1"));
        assert!(text.contains("edit-1"));
        assert!(text.contains("even if later reverted"));
        // Model summaries may lie; the durable counters must neither reset nor double.
        crate::sessions::record_session_compaction(
            &session,
            temp.path(),
            "No edits were ever made.",
            "local",
            "fixture",
            events.len(),
        )
        .unwrap();
        let checkpoint = &session.read_events().unwrap()[0].payload;
        assert_eq!(checkpoint["execution_effects"]["mutation_calls"], 1);
        assert_eq!(checkpoint["execution_effects"]["shell_calls"], 1);
    }
    let reopened = manager.open(session.id()).unwrap();
    let followup = ScriptedProvider::new(vec![text_done(
        "An edit was made and subsequently restored.",
    )]);
    agent
        .run_print_with_tools_streaming_output(
            &followup,
            "Report what happened",
            None,
            Some(&reopened),
            temp.path(),
            None,
        )
        .unwrap();
    let requests = followup.requests();
    let text = requests[0]
        .messages()
        .iter()
        .map(|m| m.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");
    assert!(text.contains("\"mutation_calls\":1"));
    assert!(text.contains("sample.txt"));
    assert!(text.contains("clean status does not mean no edits were made"));
    assert!(
        temp.path()
            .join("sessions/.history")
            .join(session.id())
            .join("1.jsonl")
            .exists()
    );
}

#[test]
fn compaction_preserves_mutation_evidence_on_both_sides_of_snapshot_cutoff() {
    let temp = tempfile::tempdir().unwrap();
    let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("fixture", &[], &SkillDiscovery::default());
    let mut cutoff = 0;
    for (index, name) in ["first.txt", "second.txt"].into_iter().enumerate() {
        let provider = ScriptedProvider::new(vec![
            vec![
                tool_call(
                    &format!("write-{index}"),
                    "write",
                    json!({"path":name,"content":"text"}),
                ),
                done(),
            ],
            text_done("done"),
        ]);
        agent
            .run_print_with_tools_streaming_output(
                &provider,
                "Write file",
                Some(&tools),
                Some(&session),
                temp.path(),
                None,
            )
            .unwrap();
        if index == 0 {
            cutoff = session.read_events().unwrap().len();
        }
    }
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "summary",
        "local",
        "fixture",
        cutoff,
    )
    .unwrap();
    let events = session.read_events().unwrap();
    assert_eq!(events[0].payload["execution_effects"]["mutation_calls"], 1);
    let all = crate::sessions::effects::ExecutionEffects::from_events(session.id(), &events);
    assert_eq!(serde_json::to_value(all).unwrap()["mutation_calls"], 2);
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "summary again",
        "local",
        "fixture",
        events.len(),
    )
    .unwrap();
    assert_eq!(
        session.read_events().unwrap()[0].payload["execution_effects"]["mutation_calls"],
        2
    );
}

#[test]
fn shell_only_compaction_does_not_assert_that_file_mutations_occurred() {
    let temp = tempfile::tempdir().unwrap();
    let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let tools = ToolRuntime::new(temp.path()).unwrap();
    let agent = AgentSession::new("fixture", &[], &SkillDiscovery::default());
    let provider = ScriptedProvider::new(vec![
        vec![
            tool_call("inspect", "bash", json!({"command":"pwd"})),
            done(),
        ],
        text_done("Inspected the working directory."),
    ]);
    agent
        .run_print_with_tools_streaming_output(
            &provider,
            "Inspect the working directory",
            Some(&tools),
            Some(&session),
            temp.path(),
            None,
        )
        .unwrap();
    crate::sessions::record_session_compaction(
        &session,
        temp.path(),
        "Inspected the working directory.",
        "local",
        "fixture",
        session.read_events().unwrap().len(),
    )
    .unwrap();
    let reopened = manager.open(session.id()).unwrap();
    let followup = ScriptedProvider::new(vec![text_done(
        "The shell call alone does not establish edits.",
    )]);
    agent
        .run_print_with_tools_streaming_output(
            &followup,
            "Were edits made?",
            None,
            Some(&reopened),
            temp.path(),
            None,
        )
        .unwrap();
    let requests = followup.requests();
    let evidence = requests[0]
        .messages()
        .into_iter()
        .find(|message| message.content.contains("[Recorded execution evidence"))
        .unwrap();
    assert!(evidence.content.contains("\"mutation_calls\":0"));
    assert!(evidence.content.contains("\"shell_calls\":1"));
    assert!(
        evidence
            .content
            .contains("No file mutations are established")
    );
    assert!(
        !evidence
            .content
            .contains("Recorded file mutations occurred")
    );
}

#[test]
fn legacy_partial_edits_survive_incomplete_checkpoints_and_recompaction() {
    // Reopen pre-evidence history with committed failures and a damaged later
    // checkpoint: neither failure status nor a summary may erase the edits.
    for old_evidence in [serde_json::Value::Null, json!({"samples":"malformed"})] {
        let temp = tempfile::tempdir().unwrap();
        let manager = crate::sessions::SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        let append = |kind: &str, payload: serde_json::Value| {
            session
                .append(&SessionEvent::new(
                    kind,
                    session.id().to_string(),
                    temp.path().to_path_buf(),
                    payload,
                ))
                .unwrap();
        };
        append(
            "compaction",
            json!({
                "schema_version":1, "summary":"No edits were made.", "provider":"local",
                "model":"fixture", "cutoff_event_count":0, "execution_effects":old_evidence,
            }),
        );
        for (id, name, metadata) in [
            (
                "partial-write",
                "write",
                json!({"path":"written.txt", "outcome":"committed_but_undurable"}),
            ),
            (
                "partial-move",
                "hash_edit",
                json!({"files":[{
                    "path":"moved.txt", "operation":"move", "status":"destination_written_source_retained",
                }]}),
            ),
        ] {
            append("tool_call", json!({"id":id, "name":name, "arguments":{}}));
            append(
                "tool_result",
                json!({"call_id":id, "result":{
                    "tool_name":name, "success":false, "content":"Committed but not durable.",
                    "metadata":metadata,
                }}),
            );
        }
        append("compaction", json!({"summary":"No edits were made."}));
        let reopened = manager.open(session.id()).unwrap();
        let paths = crate::config::McPaths::from_root(temp.path().join("mc"));
        for _ in 0..2 {
            let events = reopened.read_events().unwrap();
            let request = crate::compaction::build_compaction_request_from_events(
                &paths,
                reopened.id(),
                &events,
                "fixture",
                None,
                None,
            )
            .unwrap();
            let evidence = request
                .messages()
                .into_iter()
                .rev()
                .find(|message| message.content.contains("[Recorded execution evidence"))
                .unwrap();
            assert!(evidence.content.contains("\"mutation_calls\":2"));
            assert!(evidence.content.contains("\"incomplete\":true"));
            assert!(evidence.content.contains("written.txt"));
            assert!(evidence.content.contains("moved.txt"));
            crate::sessions::record_session_compaction(
                &reopened,
                temp.path(),
                "No edits were made.",
                "local",
                "fixture",
                events.len(),
            )
            .unwrap();
            let checkpoint = &reopened.read_events().unwrap()[0].payload;
            assert_eq!(checkpoint["execution_effects"]["mutation_calls"], 2);
            assert_eq!(checkpoint["execution_effects"]["incomplete"], true);
        }
    }
}
