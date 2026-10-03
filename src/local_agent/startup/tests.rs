use super::*;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};

#[test]
fn admitted_headless_snapshot_runs_existing_provider_tool_continuation_and_history() {
    let env = crate::test_support::env::env_lock();
    let _home = env.save("HOME");
    let _provider = env.save("MC_PROVIDER");
    let _model = env.save("MC_MODEL");
    let temp = tempfile::tempdir().unwrap();
    env.set_var("HOME", temp.path());
    env.remove_var("MC_PROVIDER");
    env.remove_var("MC_MODEL");
    let cwd = temp.path().join("project");
    std::fs::create_dir_all(&cwd).unwrap();
    let paths = McPaths::from_root_and_project_dir(temp.path().join("agent-home"), cwd.clone());
    std::fs::create_dir_all(&paths.root).unwrap();
    std::fs::write(cwd.join("AGENTS.md"), "synthetic project instruction").unwrap();
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let url = format!("http://{}/v1", listener.local_addr().unwrap());
    let server = std::thread::spawn(move || {
        let mut requests = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(10);
        for index in 0..2 {
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        assert!(Instant::now() < deadline);
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(error) => panic!("{error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse().unwrap();
                }
            }
            let mut bytes = vec![0; length];
            reader.read_exact(&mut bytes).unwrap();
            requests.push(serde_json::from_slice::<Value>(&bytes).unwrap());
            let delta = if index == 0 {
                json!({"tool_calls": [{"index":0,"id":"blocked-write","type":"function",
                "function":{"name":"write","arguments":"{\"path\":\"blocked.txt\",\"content\":\"never write\"}"}}]})
            } else {
                json!({"content": "permissions respected"})
            };
            let body = format!(
                "data: {}\n\ndata: [DONE]\n\n",
                json!({"choices":[{"index":0,"delta":delta,"finish_reason":if index == 0 {"tool_calls"} else {"stop"}}]})
            );
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
        }
        requests
    });
    std::fs::write(
        &paths.settings_file,
        serde_json::to_vec(&json!({
            "providers":{"custom":{
                "fixture":{"label":"Synthetic","base_url":url,"use_responses_endpoint":false}}},
            "capabilities":{"tools":{"disabled":["write"],"code_mode":{"enabled":false}}},
            "agent":{"model":{"provider":"fixture","model":"fixture-model"},"session_titles":{"enabled":false}},
        }))
        .unwrap(),
    )
    .unwrap();
    let launch =
        LaunchContext::load(cwd.clone(), paths.clone(), CliConfigOverrides::default()).unwrap();
    let policy = StartupPolicy::load(
        &launch.settings,
        &launch.discovered_skills,
        &paths,
        &AgentCancellation::default(),
    )
    .unwrap();
    let context = RuntimeContext {
        launch,
        policy,
        attachment: None,
    };
    let session = crate::sessions::SessionManager::new(paths.sessions)
        .create()
        .unwrap();
    let options = context.run_options(
        "Exercise permission denial",
        Some(&session),
        None,
        Arc::new(AtomicBool::new(false)),
    );
    let output = crate::agent::runner::run_provider_once_streaming_with_steering(
        &context.launch.config,
        &context.launch.instructions,
        &context.policy.skills,
        options,
        crate::agent::steering::AgentSteering::default(),
    )
    .unwrap();
    assert!(output.text.contains("permissions respected"));
    assert!(!cwd.join("blocked.txt").exists());
    let requests = server.join().unwrap();
    assert!(
        requests[0]
            .to_string()
            .contains("synthetic project instruction")
    );
    assert!(
        requests[1]
            .to_string()
            .contains("tool disabled for this session")
    );
    let events = session.read_events().unwrap();
    assert!(events.iter().any(|event| event.event_type == "user_input"));
    assert!(events.iter().any(|event| event.event_type == "tool_result"));
}
