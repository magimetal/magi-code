//! Synthetic production-process conformance; no live services or real credentials.
use super::{turns::*, *};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, net::TcpListener, sync::mpsc};

fn tool_response(name: &str, arguments: Value) -> Vec<Value> {
    vec![
        text_delta("Before tool. ", Value::Null),
        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"effect-call","type":"function","function":{"name":name,"arguments":arguments.to_string()}}]},"finish_reason":"tool_calls"}]}),
    ]
}

// Pinned request questions seed the existing local judgment cache, not a wire bypass.
// HTTPS is routed to a dead loopback proxy so cache drift cannot contact TypeSafe.
fn protected_client(temp: &tempfile::TempDir, listener: &TcpListener) -> Client {
    settings(temp, listener);
    let path = temp.path().join("absent-home/settings.json");
    let mut config: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    config["internal_tooling"] = json!({"jev":{"enabled":true,"bash_protection":{"enabled":true,"failure_policy":"auto_deny"}}});
    std::fs::write(path, serde_json::to_vec(&config).unwrap()).unwrap();
    #[derive(serde::Deserialize, serde::Serialize)]
    struct Question {
        r#type: String,
        instructions: Value,
        criteria: Value,
    }
    #[derive(serde::Serialize)]
    struct Assessment {
        state: Value,
        model: &'static str,
        questions: BTreeMap<String, Question>,
    }
    let questions =
        serde_json::from_str(include_str!("../fixtures/local_agent_bash_questions.json")).unwrap();
    let workspace = temp.path().canonicalize().unwrap();
    let assessment = Assessment {
        state: json!({"command":"printf x >> effect.txt", "working_directory":workspace,"workspace":workspace,
            "unobserved":["Script bodies not present in command","Environment variable values","Remote state"]}),
        model: "jev-1.13.0",
        questions,
    };
    let bytes = serde_json::to_vec(&assessment).unwrap();
    let cache = temp.path().join("absent-home/cache/jev");
    std::fs::create_dir_all(&cache).unwrap();
    let answers: BTreeMap<_, _> = assessment.questions.keys().map(|key| (key, json!({"type":"score","score":2.0,"confidence":1.0,"probabilities":{"0":0.0,"1":0.0,"2":1.0}}))).collect();
    let digest: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::fs::write(
        cache.join(format!("{digest}.json")),
        serde_json::to_vec(&json!({"model":"synthetic-cached-judgment","answers":answers}))
            .unwrap(),
    )
    .unwrap();
    Client::from_child(launch_with_environment(
        temp,
        &[
            ("TYPESAFE_API_KEY", "synthetic-not-a-credential"),
            ("HTTPS_PROXY", "http://127.0.0.1:1"),
            ("NO_PROXY", "127.0.0.1,localhost"),
        ],
    ))
}

#[test]
fn actual_approval_allow_deny_stop_eof_and_expiry_never_repeat_effects() {
    for action in ["allow", "deny", "stop", "eof", "expiry"] {
        let temp = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut client = protected_client(&temp, &listener);
        client.trace_name = match action {
            "allow" => Some("approval-allow"),
            "deny" => Some("approval-deny"),
            _ => None,
        };
        let (continue_tx, continue_rx) = mpsc::sync_channel(1);
        let server = thread::spawn(move || {
            let (mut stream, _) = receive_request(&listener);
            sse(
                &mut stream,
                tool_response(
                    "bash",
                    json!({"command":"printf x >> effect.txt","intent":"One controlled effect"}),
                ),
            );
            if continue_rx.recv_timeout(Duration::from_secs(75)).unwrap() {
                let (mut stream, request) =
                    receive_request_with_timeout(&listener, Duration::from_secs(70));
                sse(&mut stream, vec![text_delta("After tool.", json!("stop"))]);
                Some(request)
            } else {
                listener.set_nonblocking(true).unwrap();
                assert_eq!(
                    listener.accept().unwrap_err().kind(),
                    std::io::ErrorKind::WouldBlock
                );
                None
            }
        });
        let session = client.initialize_create();
        let id = session["session_id"].clone();
        let start = client.send(
            "turn.start",
            json!({"session_id":id,"prompt":"One protected command."}),
        );
        let run = start["result"]["run_id"].clone();
        client.event("input.persisted");
        let approval = client.event("approval.requested");
        assert_eq!(approval["expires_in_ms"], 60_000);
        assert!(!temp.path().join("effect.txt").exists());
        assert_eq!(
            client.send("status", json!({}))["result"]["state"],
            "running"
        );
        let answer = |approval_id: Value, allow| json!({"session_id":id,"run_id":run,"approval_id":approval_id,"allow":allow});
        assert_eq!(
            client.send(
                "approval.answer",
                answer(json!("00000000-0000-0000-0000-000000000000"), true)
            )["error"]["code"],
            "stale_approval"
        );
        if action == "eof" {
            let started = Instant::now();
            let frames = client.eof();
            assert!(started.elapsed() < Duration::from_secs(5));
            let terminal: Vec<_> = frames
                .iter()
                .filter(|f| f["event"] == "run.finished")
                .collect();
            assert_eq!(terminal.len(), 1);
            assert_eq!(terminal[0]["data"]["outcome"], "cancelled");
            continue_tx.send(false).unwrap();
        } else {
            if action == "stop" {
                assert_eq!(
                    client.send("turn.cancel", json!({"session_id":id,"run_id":run}))["result"]["cancellation_requested"],
                    true
                );
            } else if action == "expiry" {
                // Exercise the production 60-second deadline, not a shortened test clock.
                thread::sleep(Duration::from_secs(61));
            } else {
                assert_eq!(
                    client.send(
                        "approval.answer",
                        answer(approval["approval_id"].clone(), action == "allow")
                    )["result"]["recorded"],
                    true
                );
            }
            if matches!(action, "allow" | "deny") {
                assert_eq!(
                    client.send(
                        "approval.answer",
                        answer(approval["approval_id"].clone(), true)
                    )["error"]["code"],
                    "stale_approval"
                );
            }
            if action == "allow" {
                continue_tx.send(true).unwrap();
            }
            let finished = client.event("run.finished");
            assert_eq!(
                finished["outcome"],
                if action == "stop" {
                    "cancelled"
                } else if action == "allow" {
                    "completed"
                } else {
                    "failed"
                }
            );
            if action != "allow" {
                continue_tx.send(false).unwrap();
            }
            assert_eq!(finished["persistence"], "durable");
            assert_eq!(
                client.send(
                    "approval.answer",
                    answer(approval["approval_id"].clone(), true)
                )["error"]["code"],
                "stale_approval"
            );
            let history = client.send(
                "history.page",
                json!({"session_id":id,"revision":finished["revision"]}),
            );
            assert!(history.get("result").is_some());
            let frames = client.stop();
            assert_eq!(
                frames
                    .iter()
                    .filter(|f| f["event"] == "run.finished")
                    .count(),
                1
            );
        }
        let followup = server.join().unwrap();
        if let Some(request) = followup {
            assert!(request.to_string().contains("success"));
        }
        if action == "allow" {
            assert_eq!(
                std::fs::read_to_string(temp.path().join("effect.txt")).unwrap(),
                "x"
            );
        } else {
            assert!(!temp.path().join("effect.txt").exists(), "{action}");
        }
    }
}

#[test]
fn approved_mcp_tool_continues_once_and_eof_during_call_cleans_child() {
    for mode in ["ok", "call-stall"] {
        let temp = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let log = configure_mcp(&temp, mode, true);
        let path = temp.path().join("absent-home/settings.json");
        let mut config: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
        config["providers"]["custom"]["fixture"]["base_url"] =
            json!(format!("http://{}/v1", listener.local_addr().unwrap()));
        config["providers"]["custom"]["fixture"]["use_responses_endpoint"] = json!(false);
        config["agent"]["session_titles"] = json!({"enabled":false});
        std::fs::write(path, serde_json::to_vec(&config).unwrap()).unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = receive_request(&listener);
            sse(
                &mut stream,
                tool_response("mcp__fixture__echo", json!({"text":"controlled"})),
            );
            if mode == "ok" {
                let (mut stream, request) = receive_request(&listener);
                assert!(request.to_string().contains("synthetic echo"));
                sse(&mut stream, vec![text_delta("After MCP.", json!("stop"))]);
            }
        });
        let mut client = Client::new(&temp);
        client.trace_name = (mode == "ok").then_some("mcp-turn");
        let session = client.initialize_create();
        let id = session["session_id"].clone();
        client.send(
            "turn.start",
            json!({"session_id":id,"prompt":"Use approved MCP once."}),
        );
        client.event("input.persisted");
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let records = std::fs::read_to_string(&log).unwrap();
            if records
                .lines()
                .any(|line| serde_json::from_str::<Value>(line).unwrap()["method"] == "tools/call")
            {
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let finished = if mode == "ok" {
            let finished = client.event("run.finished");
            assert_eq!(finished["outcome"], "completed");
            let history = client.send(
                "history.page",
                json!({"session_id":id,"revision":finished["revision"]}),
            );
            assert!(history.to_string().contains("After MCP."));
            assert!(!history.to_string().contains("synthetic echo"));
            client.stop()
        } else {
            let started = Instant::now();
            let frames = client.eof();
            assert!(started.elapsed() < Duration::from_secs(5));
            assert!(frames.iter().any(|f| f["event"] == "run.finished"
                && f["data"]["outcome"] == "cancelled"
                && f["data"]["persistence"] == "durable"));
            assert_eq!(
                frames
                    .iter()
                    .filter(|f| f["event"] == "run.finished")
                    .count(),
                1
            );
            frames
        };
        assert!(
            finished
                .iter()
                .any(|f| f["event"] == "activity" && f["data"]["kind"] == "tool")
        );
        server.join().unwrap();
        assert_mcp_stopped(&log);
        let records = std::fs::read_to_string(&log).unwrap();
        assert_eq!(
            records
                .lines()
                .filter(
                    |line| serde_json::from_str::<Value>(line).unwrap()["method"] == "tools/call"
                )
                .count(),
            1
        );
        let mut resumed = Client::new(&temp);
        assert!(
            resumed
                .send("initialize", json!({"required_capabilities":[]}))
                .get("result")
                .is_some()
        );
        let opened = resumed.send("session.open", json!({"session_id":id}))["result"].clone();
        let history = resumed.send(
            "history.page",
            json!({"session_id":id,"revision":opened["revision"]}),
        );
        assert!(history.get("result").is_some());
        resumed.stop();
        assert_eq!(
            std::fs::read_to_string(log)
                .unwrap()
                .lines()
                .filter(
                    |line| serde_json::from_str::<Value>(line).unwrap()["method"] == "tools/call"
                )
                .count(),
            1
        );
    }
}
