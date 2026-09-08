//! #556: shared runtime checks migrated from stdio smoke tests to actual Unix
//! daemon processes. No callback profile, live credentials or user stores.
use super::*;

fn configured_fixture(url: &str, skills: bool) -> Fixture {
    let fixture = Fixture::new();
    let mut settings = json!({"schema_version":2,
        "agent":{"model":{"provider":"local-fixture","model":"test-model"}},
        "providers":{"custom":{"local-fixture":{"label":"Fixture","base_url":url}}},
        "sessions":{"titles":{"enabled":false}}
    });
    if skills {
        let path = fixture.workspace.join("fixture-skills");
        fs::create_dir_all(path.join("fixture-skill")).unwrap();
        fs::write(path.join("fixture-skill/SKILL.md"),
            "---\nname: fixture-skill\ndescription: Synthetic skill visibility marker\n---\nSynthetic instructions.\n").unwrap();
        settings["knowledge"] = json!({"skills":{"additional_paths":[path]}});
    }
    fs::write(fixture.root.join("settings.json"), settings.to_string()).unwrap();
    fixture
}

fn claimed_session(fixture: &Fixture) -> (Client, Value, Value) {
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let mut client = Client::connect_v2(&context, &[]);
    assert_eq!(
        client.identity["payload"]["capabilities"]["transports"],
        json!(["unix"])
    );
    assert_eq!(
        client.identity["payload"]["capabilities"]["protocol_versions"],
        json!([2])
    );
    let created = client.call(
        "session.create",
        Value::Null,
        Value::Null,
        Some("create"),
        json!({}),
    );
    assert!(created["error"].is_null(), "{created}");
    let session = created["payload"]["session_id"].clone();
    let claimed = client.call(
        "session.claim",
        session.clone(),
        Value::Null,
        Some("claim"),
        json!({}),
    );
    assert!(claimed["error"].is_null(), "{claimed}");
    let control = json!({"grant_id":claimed["payload"]["grant_id"],"generation":claimed["payload"]["generation"]});
    (client, session, control)
}

fn assert_frontend_replay(client: &mut Client, session: &Value, terminal: &Value, prompt: &str) {
    let replay = client.call(
        "session.replay",
        session.clone(),
        Value::Null,
        None,
        json!({}),
    );
    assert!(replay["error"].is_null(), "{replay}");
    assert_eq!(replay["session_id"], *session);
    let events = replay["payload"]["events"].as_array().unwrap();
    for (role, text) in [
        ("user", json!(prompt)),
        ("assistant", terminal["payload"]["assistant_text"].clone()),
    ] {
        assert!(
            events.iter().any(|event| event["kind"] == "message"
                && event["role"] == role
                && event["text"] == text),
            "{replay}"
        );
    }
    assert!(
        events
            .iter()
            .any(|event| event["kind"] == "terminal"
                && event["status"] == terminal["payload"]["status"]),
        "{replay}"
    );
    assert!(!events.iter().any(|event| event["kind"] == "activity"));
    for private in [
        "fixture.txt",
        "Synthetic tool evidence",
        "arguments",
        "metadata",
    ] {
        assert!(!replay.to_string().contains(private), "{replay}");
    }
    assert!(replay["payload"]["next_cursor"].is_string());
    assert_ne!(replay["payload"]["next_cursor"], terminal["event_id"]);
    assert_eq!(replay["payload"]["truncated"], false);
}

#[test]
fn baseline_v2_turns_replay_history_and_send_configured_skills() {
    let (url, provider) = mock_provider_responses(2, |index, _| {
        format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices":[{"delta":{"content":format!("Authoritative answer {index}")}}]}),
            json!({"choices":[{"finish_reason":"stop"}]})
        )
    });
    let fixture = configured_fixture(&url, true);
    let (mut client, session, control) = claimed_session(&fixture);
    for index in 0..2 {
        let operation = format!("start-{index}");
        let started = client.call(
            "turn.start",
            session.clone(),
            control.clone(),
            Some(&operation),
            json!({"prompt":format!("Synthetic prompt {index}")}),
        );
        assert!(started["error"].is_null(), "{started}");
        let terminal = client.event("turn.terminal");
        assert_eq!(terminal["operation_id"], operation);
        assert_eq!(terminal["session_id"], session);
        assert_eq!(
            terminal["payload"]["turn_id"],
            started["payload"]["turn_id"]
        );
        assert_eq!(terminal["payload"]["status"], "completed", "{terminal}");
        assert_eq!(
            terminal["payload"]["assistant_text"],
            format!("Authoritative answer {index}")
        );
        assert_eq!(terminal["payload"]["persistence"], "committed");
        assert!(terminal["payload"]["error"].is_null());
        assert_frontend_replay(
            &mut client,
            &session,
            &terminal,
            &format!("Synthetic prompt {index}"),
        );
    }
    let requests = provider.join().unwrap();
    assert!(
        requests[0]
            .to_string()
            .contains("Synthetic skill visibility marker")
    );
    assert!(requests[1].to_string().contains("Synthetic prompt 0"));
    assert!(requests[1].to_string().contains("Authoritative answer 0"));
    let mut records = String::new();
    collect_records(&fixture.root.join("sessions"), &mut records);
    assert!(records.contains("Authoritative answer 0"));
    assert!(records.contains("Authoritative answer 1"));
}

#[test]
fn baseline_v2_provider_failure_preserves_partial_text() {
    let (url, provider) = mock_provider_http_responses(2, |index, _| {
        if index == 0 {
            (
                200,
                format!(
                    "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
                    json!({"choices":[{"delta":{"content":"Synthetic partial answer"}}]}),
                    json!({"choices":[{"delta":{"tool_calls":[{"index":0,"id":"read-fixture","type":"function","function":{"name":"read","arguments":"{\"paths\":[\"fixture.txt\"]}"}}]}}]}),
                    json!({"choices":[{"finish_reason":"stop"}]})
                ),
            )
        } else {
            (
                400,
                json!({"error":{"message":"Synthetic provider failure"}}).to_string(),
            )
        }
    });
    let fixture = configured_fixture(&url, false);
    fs::write(
        fixture.workspace.join("fixture.txt"),
        "Synthetic tool evidence",
    )
    .unwrap();
    let (mut client, session, control) = claimed_session(&fixture);
    let started = client.call(
        "turn.start",
        session.clone(),
        control,
        Some("start"),
        json!({"prompt":"Synthetic failure prompt"}),
    );
    assert!(started["error"].is_null(), "{started}");
    let terminal = client.event("turn.terminal");
    assert_eq!(terminal["payload"]["status"], "failed", "{terminal}");
    assert_eq!(
        terminal["payload"]["assistant_text"],
        "Synthetic partial answer"
    );
    assert_eq!(terminal["payload"]["persistence"], "committed");
    assert!(!terminal["payload"]["error"].is_null());
    assert_eq!(terminal["operation_id"], "start");
    assert_eq!(terminal["session_id"], session);
    assert_frontend_replay(&mut client, &session, &terminal, "Synthetic failure prompt");
    let requests = provider.join().unwrap();
    assert_eq!(requests.len(), 2);
    assert!(requests[1].to_string().contains("Synthetic tool evidence"));
    let mut records = String::new();
    collect_records(&fixture.root.join("sessions"), &mut records);
    assert!(records.contains("Synthetic partial answer"));
    assert!(records.contains("turn_status"));
}

#[test]
fn baseline_v2_tool_activity_is_ordered_private_and_recoverable_by_replay() {
    let (url, provider) = mock_provider_responses(2, |index, _| {
        let delta = if index == 0 {
            json!({"tool_calls":[{"index":0,"id":"read-fixture","type":"function","function":{"name":"read","arguments":"{\"paths\":[\"fixture.txt\"]}"}}]})
        } else {
            json!({"content":"Authoritative tool answer"})
        };
        format!(
            "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
            json!({"choices":[{"delta":delta}]}),
            json!({"choices":[{"finish_reason":if index == 0 { "tool_calls" } else { "stop" }}]})
        )
    });
    let fixture = configured_fixture(&url, false);
    fs::write(
        fixture.workspace.join("fixture.txt"),
        "Synthetic tool evidence",
    )
    .unwrap();
    let (mut client, session, control) = claimed_session(&fixture);
    let started = client.call(
        "turn.start",
        session.clone(),
        control.clone(),
        Some("start"),
        json!({"prompt":"Read the synthetic fixture"}),
    );
    assert!(started["error"].is_null(), "{started}");
    assert_eq!(started["session_id"], session);
    assert!(started["payload"].get("session_id").is_none());
    let terminal = client.event("turn.terminal");
    assert_eq!(terminal["payload"]["status"], "completed", "{terminal}");
    assert_eq!(
        terminal["payload"]["assistant_text"],
        "Authoritative tool answer"
    );
    let mut live = std::mem::take(&mut client.events);
    live.push(terminal.clone());
    assert_eq!(live[0]["event"], "turn.started");
    for (sequence, event) in live.iter().enumerate() {
        assert_eq!(event["payload"]["sequence"], sequence);
        assert_eq!(event["live_sequence"], sequence + 1);
        assert_eq!(event["session_id"], session);
        assert_eq!(event["operation_id"], "start");
        assert_eq!(event["grant_generation"], control["generation"]);
        assert_eq!(event["payload"]["turn_id"], started["payload"]["turn_id"]);
    }
    let streamed_text = live
        .iter()
        .filter(|event| event["event"] == "turn.assistant_delta")
        .map(|event| event["payload"]["text"].as_str().unwrap())
        .collect::<String>();
    assert_eq!(streamed_text, "Authoritative tool answer");
    let activity = live
        .iter()
        .filter(|event| event["event"] == "turn.activity")
        .collect::<Vec<_>>();
    let tools = activity
        .iter()
        .filter(|event| event["payload"]["activity"]["kind"] == "tool")
        .collect::<Vec<_>>();
    assert_eq!(tools.len(), 2, "{activity:?}");
    assert_eq!(tools[0]["payload"]["activity"]["status"], "running");
    assert_eq!(tools[1]["payload"]["activity"]["status"], "completed");
    assert!(tools[0]["payload"]["activity"]["activity_id"].is_string());
    assert_eq!(
        tools[0]["payload"]["activity"]["activity_id"],
        tools[1]["payload"]["activity"]["activity_id"]
    );
    let encoded = serde_json::to_string(&activity).unwrap();
    for private in [
        "fixture.txt",
        "Synthetic tool evidence",
        "arguments",
        "metadata",
    ] {
        assert!(!encoded.contains(private), "{encoded}");
    }
    assert_eq!(terminal["payload"]["activity_dropped"], 0);
    for capability in [
        "approvals",
        "steering",
        "raw_tool_output",
        "activity_replay",
    ] {
        assert_eq!(
            client.identity["payload"]["capabilities"]["activity"][capability],
            false
        );
    }
    // Losing display activity leaves a detectable hole; durable replay rebuilds the conversation.
    let missing = live
        .iter()
        .position(|event| event["event"] == "turn.activity")
        .unwrap();
    let received = live
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != missing)
        .map(|(_, event)| event["live_sequence"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert!(received.windows(2).any(|pair| pair[1] != pair[0] + 1));
    assert_frontend_replay(
        &mut client,
        &session,
        &terminal,
        "Read the synthetic fixture",
    );
    let requests = provider.join().unwrap();
    assert!(requests[1].to_string().contains("Synthetic tool evidence"));
    let records = fs::read_to_string(
        fixture
            .root
            .join(format!("sessions/{}.jsonl", session.as_str().unwrap())),
    )
    .unwrap();
    let records = records
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .collect::<Vec<_>>();
    let call = records
        .iter()
        .position(|record| {
            record["event_type"] == "tool_call" && record["payload"]["name"] == "read"
        })
        .unwrap();
    let result = records
        .iter()
        .position(|record| {
            record["event_type"] == "tool_result"
                && record["payload"]["result"]["tool_name"] == "read"
        })
        .unwrap();
    assert!(call < result);
    let terminal_records = records
        .iter()
        .filter(|record| {
            record["event_type"] == "turn_status" && record["payload"]["status"] == "complete"
        })
        .collect::<Vec<_>>();
    assert_eq!(terminal_records.len(), 1);
    assert_eq!(
        terminal_records[0]["payload"]["assistant_text"],
        "Authoritative tool answer"
    );
}
