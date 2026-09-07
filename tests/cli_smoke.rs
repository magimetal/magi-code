#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

fn service_request(
    id: &str,
    method: &str,
    payload: serde_json::Value,
    session_id: Option<&str>,
) -> String {
    let mut value = serde_json::json!({
        "protocol_version": 1,
        "kind": "request",
        "request_id": id,
        "method": method,
        "payload": payload,
    });
    if let Some(session_id) = session_id {
        value["session_id"] = serde_json::json!(session_id);
    }
    serde_json::to_string(&value).expect("service request json")
}

fn receive_service_line(receiver: &mpsc::Receiver<String>, child: &mut Child) -> serde_json::Value {
    let line = match receiver.recv_timeout(Duration::from_secs(10)) {
        Ok(line) => line,
        Err(error) => {
            let _ = child.kill();
            let status = child.wait().ok();
            let mut stderr = Vec::new();
            if let Some(mut pipe) = child.stderr.take() {
                let _ = pipe.read_to_end(&mut stderr);
            }
            panic!(
                "service did not emit the expected line: {error}; status={status:?}; stderr={:?}",
                String::from_utf8_lossy(&stderr)
            );
        }
    };
    serde_json::from_str(line.trim()).unwrap_or_else(|error| {
        let _ = child.kill();
        let status = child.wait().ok();
        let mut stderr = Vec::new();
        if let Some(mut pipe) = child.stderr.take() {
            let _ = pipe.read_to_end(&mut stderr);
        }
        panic!(
            "service emitted invalid JSONL: {error}: {line}; status={status:?}; stderr={:?}",
            String::from_utf8_lossy(&stderr)
        );
    })
}

fn service_stdout_reader(child: &mut Child) -> (mpsc::Receiver<String>, thread::JoinHandle<()>) {
    let stdout = child.stdout.take().expect("service stdout");
    let (line_sender, line_receiver) = mpsc::channel();
    let handle = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => return,
                Ok(_) => {
                    if line_sender.send(line.trim_end().to_string()).is_err() {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    });
    (line_receiver, handle)
}

#[test]
fn service_streams_fresh_turn_through_full_runtime_and_persists_authoritative_text() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let workdir = temp.path().join("workdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&workdir).expect("create workdir");
    fs::create_dir_all(&mc_home).expect("create mc home");
    fs::write(workdir.join("fixture.txt"), "fixture contents\n").expect("write fixture");

    let server = start_local_sse_server();
    write_local_fixture_settings(&mc_home, &server.base_url);
    let input = format!(
        "{}\n{}\n",
        service_request(
            "init-1",
            "initialize",
            serde_json::json!({"supported_protocol_versions": [1]}),
            None,
        ),
        service_request(
            "turn-1",
            "turn.start",
            serde_json::json!({"prompt": "read fixture", "options": {}}),
            None,
        ),
    );
    let mut output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(&workdir)
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn service turn");
    let (line_receiver, stdout_handle) = service_stdout_reader(&mut output);
    let mut input_pipe = output.stdin.take().expect("service stdin");
    input_pipe
        .write_all(input.as_bytes())
        .expect("write service turn requests");
    input_pipe.flush().expect("flush service turn requests");

    let mut messages: Vec<serde_json::Value> = Vec::new();
    while messages
        .last()
        .is_none_or(|message| message["event"] != "turn.terminal")
    {
        messages.push(receive_service_line(&line_receiver, &mut output));
    }
    // A reconnecting frontend cannot replay display activity. Simulate losing
    // one event, detect its sequence hole, then rebuild durable conversation.
    let live = messages
        .iter()
        .filter(|message| message["kind"] == "event")
        .collect::<Vec<_>>();
    let missing = live
        .iter()
        .position(|message| message["event"] == "turn.activity")
        .unwrap();
    let received = live
        .iter()
        .enumerate()
        .filter(|(index, _)| *index != missing)
        .map(|(_, message)| message["payload"]["sequence"].as_u64().unwrap())
        .collect::<Vec<_>>();
    assert!(received.windows(2).any(|pair| pair[1] != pair[0] + 1));
    let replay_request = service_request(
        "replay-1",
        "session.replay",
        serde_json::json!({}),
        messages[1]["payload"]["session_id"].as_str(),
    );
    writeln!(input_pipe, "{replay_request}").unwrap();
    input_pipe.flush().unwrap();
    let replay = receive_service_line(&line_receiver, &mut output);
    assert_eq!(replay["request_id"], "replay-1");
    assert!(replay["error"].is_null(), "{replay}");
    let replay_events = replay["payload"]["events"].as_array().unwrap();
    assert!(replay_events.iter().any(|event| event["kind"] == "message"
        && event["role"] == "assistant"
        && event["text"] == "SMOKE_DONE"));
    assert!(
        replay_events
            .iter()
            .any(|event| event["kind"] == "terminal" && event["status"] == "completed")
    );
    assert!(!replay.to_string().contains("fixture contents"));
    assert_ne!(
        replay["payload"]["next_cursor"],
        messages.last().unwrap()["event_id"]
    );
    drop(input_pipe);
    let output = output.wait_with_output().expect("wait for service turn");
    stdout_handle
        .join()
        .expect("service stdout reader panicked");
    while let Ok(line) = line_receiver.try_recv() {
        messages.push(serde_json::from_str(&line).expect("service emitted valid trailing JSONL"));
    }
    server.join();

    assert!(output.status.success(), "status: {}", output.status);
    assert!(output.stderr.is_empty(), "stderr: {:?}", output.stderr);
    let activity = messages
        .iter()
        .filter(|message| message["event"] == "turn.activity")
        .collect::<Vec<_>>();
    let tool_events = activity
        .iter()
        .filter(|message| message["payload"]["activity"]["kind"] == "tool")
        .collect::<Vec<_>>();
    assert_eq!(tool_events.len(), 2, "{activity:?}");
    assert_eq!(tool_events[0]["payload"]["activity"]["status"], "running");
    assert_eq!(tool_events[1]["payload"]["activity"]["status"], "completed");
    assert_eq!(
        tool_events[0]["payload"]["activity"]["activity_id"],
        tool_events[1]["payload"]["activity"]["activity_id"]
    );
    let encoded = serde_json::to_string(&activity).unwrap();
    for private in ["fixture.txt", "fixture contents", "arguments", "metadata"] {
        assert!(!encoded.contains(private), "{encoded}");
    }
    let live = messages
        .iter()
        .filter(|message| message["kind"] == "event")
        .collect::<Vec<_>>();
    for (sequence, event) in live.iter().enumerate() {
        assert_eq!(event["payload"]["sequence"], sequence);
    }
    assert_eq!(live.last().unwrap()["payload"]["activity_dropped"], 0);
    assert_eq!(
        messages[0]["payload"]["capabilities"]["activity"]["approvals"],
        false
    );
    assert_eq!(
        messages[0]["payload"]["capabilities"]["activity"]["steering"],
        false
    );
    messages.retain(|message| message["event"] != "turn.activity");
    assert_eq!(messages.len(), 5, "messages: {messages:?}");
    assert_eq!(messages[0]["kind"], "response");
    assert_eq!(messages[0]["request_id"], "init-1");
    assert_eq!(messages[1]["kind"], "response");
    assert_eq!(messages[1]["request_id"], "turn-1");
    let session_id = messages[1]["payload"]["session_id"]
        .as_str()
        .expect("fresh session id");
    let turn_id = messages[1]["payload"]["turn_id"].as_str().expect("turn id");
    assert_eq!(messages[2]["kind"], "event");
    assert_eq!(messages[2]["event"], "turn.started");
    assert_eq!(messages[2]["request_id"], "turn-1");
    assert_eq!(messages[2]["payload"]["turn_id"], turn_id);
    assert_eq!(messages[3]["event"], "turn.assistant_delta");
    assert_eq!(messages[3]["payload"]["text"], "SMOKE_DONE");
    assert_eq!(messages[4]["event"], "turn.terminal");
    assert_eq!(messages[4]["payload"]["status"], "completed");
    assert_eq!(messages[4]["payload"]["assistant_text"], "SMOKE_DONE");
    assert_eq!(messages[4]["payload"]["turn_id"], turn_id);

    let session_text = fs::read_to_string(mc_home.join(format!("sessions/{session_id}.jsonl")))
        .expect("read fresh service session");
    let events = session_text
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("session JSONL line"))
        .collect::<Vec<_>>();
    assert!(events.iter().any(|event| {
        event["event_type"] == "user_input" && event["payload"]["text"] == "read fixture"
    }));
    assert!(
        events.iter().any(|event| {
            event["event_type"] == "tool_call" && event["payload"]["name"] == "read"
        })
    );
    assert!(events.iter().any(|event| {
        event["event_type"] == "tool_result" && event["payload"]["result"]["tool_name"] == "read"
    }));
    let terminal_statuses = events
        .iter()
        .filter(|event| {
            event["event_type"] == "turn_status"
                && matches!(
                    event["payload"]["status"].as_str(),
                    Some("complete" | "cancelled" | "failed")
                )
        })
        .collect::<Vec<_>>();
    assert_eq!(terminal_statuses.len(), 1, "events: {events:?}");
    assert_eq!(
        terminal_statuses[0]["payload"]["assistant_text"],
        "SMOKE_DONE"
    );
}

#[test]
fn service_provider_failure_emits_failed_terminal_after_partial_text() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let workdir = temp.path().join("workdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&workdir).expect("create workdir");
    fs::create_dir_all(&mc_home).expect("create mc home");
    fs::write(workdir.join("fixture.txt"), "fixture contents\n").expect("write fixture");

    let server = start_provider_failure_server();
    write_local_fixture_settings(&mc_home, &server.base_url);
    let input = format!(
        "{}\n{}\n",
        service_request(
            "init-1",
            "initialize",
            serde_json::json!({"supported_protocol_versions": [1]}),
            None,
        ),
        service_request(
            "turn-1",
            "turn.start",
            serde_json::json!({"prompt": "run failure fixture", "options": {}}),
            None,
        ),
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(&workdir)
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn failing service turn");
    let (line_receiver, stdout_handle) = service_stdout_reader(&mut child);
    let mut input_pipe = child.stdin.take().expect("service stdin");
    input_pipe
        .write_all(input.as_bytes())
        .expect("write failing service requests");
    input_pipe.flush().expect("flush failing service requests");

    let mut messages = Vec::new();
    loop {
        let message = receive_service_line(&line_receiver, &mut child);
        let terminal = message["kind"] == "event" && message["event"] == "turn.terminal";
        messages.push(message);
        if terminal {
            break;
        }
    }
    drop(input_pipe);
    let output = child
        .wait_with_output()
        .expect("wait for failing service turn");
    stdout_handle
        .join()
        .expect("service stdout reader panicked");
    while let Ok(line) = line_receiver.try_recv() {
        messages.push(serde_json::from_str(&line).expect("service emitted valid trailing JSONL"));
    }
    server.join();

    assert!(output.status.success(), "status: {}", output.status);
    assert!(output.stderr.is_empty(), "stderr: {:?}", output.stderr);
    assert_eq!(messages[0]["kind"], "response");
    assert_eq!(messages[0]["request_id"], "init-1");

    let accepted_index = messages
        .iter()
        .position(|message| message["kind"] == "response" && message["request_id"] == "turn-1")
        .expect("turn.start acceptance response");
    let accepted = &messages[accepted_index];
    assert_eq!(accepted["payload"]["status"], "accepted");
    let session_id = accepted["payload"]["session_id"]
        .as_str()
        .expect("failed session id")
        .to_string();
    let turn_id = accepted["payload"]["turn_id"]
        .as_str()
        .expect("failed turn id")
        .to_string();

    let started_index = messages
        .iter()
        .position(|message| message["event"] == "turn.started")
        .expect("turn.started event");
    assert!(accepted_index < started_index, "messages: {messages:?}");
    assert_eq!(messages[started_index]["request_id"], "turn-1");
    assert_eq!(messages[started_index]["payload"]["turn_id"], turn_id);

    let deltas = messages
        .iter()
        .filter(|message| message["event"] == "turn.assistant_delta")
        .collect::<Vec<_>>();
    assert_eq!(deltas.len(), 1, "messages: {messages:?}");
    assert_eq!(deltas[0]["payload"]["turn_id"], turn_id);
    assert_eq!(deltas[0]["payload"]["text"], "PARTIAL");

    let terminal_indices = messages
        .iter()
        .enumerate()
        .filter(|(_, message)| message["event"] == "turn.terminal")
        .map(|(index, _)| index)
        .collect::<Vec<_>>();
    assert_eq!(terminal_indices.len(), 1, "messages: {messages:?}");
    let terminal_index = terminal_indices[0];
    let terminal = &messages[terminal_index];
    assert_eq!(terminal["payload"]["turn_id"], turn_id);
    assert_eq!(terminal["payload"]["status"], "failed");
    assert_eq!(terminal["payload"]["assistant_text"], "PARTIAL");
    assert!(
        messages[terminal_index + 1..]
            .iter()
            .all(|message| message["kind"] != "event"),
        "event appeared after terminal: {messages:?}"
    );

    let session_text = fs::read_to_string(mc_home.join(format!("sessions/{session_id}.jsonl")))
        .expect("read failed service session");
    let events = session_text
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("session JSONL line"))
        .collect::<Vec<_>>();
    let statuses = events
        .iter()
        .filter(|event| event["event_type"] == "turn_status")
        .collect::<Vec<_>>();
    assert_eq!(statuses.len(), 1, "events: {events:?}");
    assert_eq!(statuses[0]["payload"]["status"], "failed");
    assert_eq!(statuses[0]["payload"]["assistant_text"], "PARTIAL");
}

#[test]
fn service_attaches_existing_session_through_full_runtime() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let workdir = temp.path().join("workdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&workdir).expect("create workdir");
    fs::create_dir_all(&mc_home).expect("create mc home");
    seed_session(&mc_home, "service-existing", "seed service history");

    let server = start_attachment_server("seed service history");
    write_local_fixture_settings(&mc_home, &server.base_url);
    let input = format!(
        "{}\n{}\n",
        service_request(
            "init-1",
            "initialize",
            serde_json::json!({"supported_protocol_versions": [1]}),
            None,
        ),
        service_request(
            "turn-1",
            "turn.start",
            serde_json::json!({"prompt": "attached service prompt", "options": {}}),
            Some("service-existing"),
        ),
    );
    let mut output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(&workdir)
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn attached service turn");
    let (line_receiver, stdout_handle) = service_stdout_reader(&mut output);
    let mut input_pipe = output.stdin.take().expect("service stdin");
    input_pipe
        .write_all(input.as_bytes())
        .expect("write attached service requests");
    input_pipe.flush().expect("flush attached service requests");

    let mut messages: Vec<serde_json::Value> = Vec::new();
    while messages
        .last()
        .is_none_or(|message| message["event"] != "turn.terminal")
    {
        messages.push(receive_service_line(&line_receiver, &mut output));
    }
    drop(input_pipe);
    let output = output
        .wait_with_output()
        .expect("wait for attached service turn");
    stdout_handle
        .join()
        .expect("service stdout reader panicked");
    while let Ok(line) = line_receiver.try_recv() {
        messages.push(serde_json::from_str(&line).expect("service emitted valid trailing JSONL"));
    }
    server.join();

    assert!(output.status.success(), "status: {}", output.status);
    assert!(output.stderr.is_empty(), "stderr: {:?}", output.stderr);
    messages.retain(|message| message["event"] != "turn.activity");
    assert_eq!(messages.len(), 5, "messages: {messages:?}");
    assert_eq!(messages[1]["payload"]["session_id"], "service-existing");
    assert_eq!(messages[2]["event"], "turn.started");
    assert_eq!(messages[3]["event"], "turn.assistant_delta");
    assert_eq!(messages[3]["payload"]["text"], "ATTACHED_DONE");
    assert_eq!(messages[4]["event"], "turn.terminal");
    assert_eq!(messages[4]["payload"]["status"], "completed");
    assert_eq!(messages[4]["payload"]["assistant_text"], "ATTACHED_DONE");

    let session_text = fs::read_to_string(mc_home.join("sessions/service-existing.jsonl"))
        .expect("read attached service session");
    assert!(session_text.contains("seed service history"));
    assert!(session_text.contains("attached service prompt"));
    assert!(session_text.contains("ATTACHED_DONE"));
    assert_eq!(
        session_text
            .lines()
            .filter(|line| line.contains("\"event_type\":\"turn_status\""))
            .count(),
        1
    );
}

#[test]
fn service_cancel_and_disconnect_emit_one_cancelled_terminal_with_partial_text() {
    for disconnect in [false, true] {
        let temp = tempfile::TempDir::new().expect("tempdir");
        let (messages, stderr, session_path) = run_stalled_service_turn(&temp, disconnect);
        assert!(stderr.is_empty(), "stderr: {stderr:?}");
        let terminals = messages
            .iter()
            .filter(|message| message["event"] == "turn.terminal")
            .collect::<Vec<_>>();
        assert_eq!(terminals.len(), 1, "disconnect={disconnect}: {messages:?}");
        assert_eq!(terminals[0]["payload"]["status"], "cancelled");
        assert_eq!(terminals[0]["payload"]["assistant_text"], "PARTIAL");
        assert_eq!(
            messages
                .iter()
                .filter(|message| message["event"] == "turn.assistant_delta")
                .count(),
            1
        );
        if disconnect {
            assert!(!messages.iter().any(|message| {
                message["kind"] == "response" && message["request_id"] == "cancel-1"
            }));
        } else {
            assert!(messages.iter().any(|message| {
                message["kind"] == "response"
                    && message["request_id"] == "cancel-1"
                    && message["payload"]["status"] == "cancellation_requested"
            }));
        }

        let session_text =
            fs::read_to_string(session_path).expect("read cancelled service session");
        let statuses = session_text
            .lines()
            .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
            .filter(|event| event["event_type"] == "turn_status")
            .collect::<Vec<_>>();
        assert_eq!(statuses.len(), 1, "disconnect={disconnect}: {statuses:?}");
        assert_eq!(statuses[0]["payload"]["status"], "cancelled");
        assert_eq!(statuses[0]["payload"]["assistant_text"], "PARTIAL");
    }
}

#[test]
fn service_sends_configured_skill_visibility_to_the_real_provider_request() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let workdir = temp.path().join("workdir");
    let mc_home = temp.path().join("mc-home");
    let skill_root = temp.path().join("configured-skills");
    fs::create_dir_all(&workdir).expect("create workdir");
    fs::create_dir_all(skill_root.join("configured-service-skill"))
        .expect("create configured skill");
    fs::create_dir_all(&mc_home).expect("create mc home");
    fs::write(
        skill_root.join("configured-service-skill/SKILL.md"),
        "---\ndescription: CONFIGURED_SERVICE_SKILL_DESCRIPTION\n---\n# Configured service skill\n",
    )
    .expect("write configured skill");

    let server = start_skill_visibility_server(
        "configured-service-skill: CONFIGURED_SERVICE_SKILL_DESCRIPTION".to_string(),
    );
    write_local_fixture_settings_with_skill(&mc_home, &server.base_url, Some(&skill_root));
    let input = format!(
        "{}\n{}\n",
        service_request(
            "init-1",
            "initialize",
            serde_json::json!({"supported_protocol_versions": [1]}),
            None,
        ),
        service_request(
            "turn-1",
            "turn.start",
            serde_json::json!({"prompt": "use the configured skill", "options": {}}),
            None,
        ),
    );
    let mut child = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(&workdir)
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn skill service turn");
    let (line_receiver, stdout_handle) = service_stdout_reader(&mut child);
    let mut input_pipe = child.stdin.take().expect("service stdin");
    input_pipe
        .write_all(input.as_bytes())
        .expect("write skill service requests");
    input_pipe.flush().expect("flush skill service requests");

    let mut messages: Vec<serde_json::Value> = Vec::new();
    while messages
        .last()
        .is_none_or(|message| message["event"] != "turn.terminal")
    {
        messages.push(receive_service_line(&line_receiver, &mut child));
    }
    drop(input_pipe);
    let output = child
        .wait_with_output()
        .expect("wait for skill service turn");
    stdout_handle
        .join()
        .expect("service stdout reader panicked");
    while let Ok(line) = line_receiver.try_recv() {
        messages.push(serde_json::from_str(&line).expect("service emitted valid trailing JSONL"));
    }
    server.join();

    assert!(output.status.success(), "status: {}", output.status);
    assert!(output.stderr.is_empty(), "stderr: {:?}", output.stderr);
    messages.retain(|message| message["event"] != "turn.activity");
    assert_eq!(messages.len(), 5, "messages: {messages:?}");
    assert_eq!(messages[4]["event"], "turn.terminal");
    assert_eq!(messages[4]["payload"]["status"], "completed");
}

#[test]
fn help_lists_stable_cli_modes_and_session_flags() {
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .arg("--help")
        .output()
        .expect("failed to run magi-code --help");

    assert!(output.status.success(), "status: {}", output.status);
    assert!(
        output.stderr.is_empty(),
        "stderr should be empty for --help: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("help output should be utf-8");
    for expected in [
        "Coding agent with Mission Control",
        "Usage: magi-code [OPTIONS]",
        "--prompt <PROMPT>",
        "--app <MODE>",
        "service",
        "--model <MODEL>",
        "--provider <PROVIDER>",
        "--api-key <API_KEY>",
        "--no-session",
        "--continue",
        "--resume <SESSION_ID>",
        "--version",
    ] {
        assert!(
            stdout.contains(expected),
            "missing {expected:?} in help output"
        );
    }

    assert!(
        stdout.contains("/fast [on|off|status]"),
        "missing /fast usage in help output"
    );

    assert!(stdout.contains("--update"));
    assert!(stdout.contains("/update"));
    assert!(!stdout.contains("--tui-experimental"));
    assert!(!stdout.contains("--dump-prompt"));
    for removed in ["--print", "--tui", "--color", "[PROMPT]..."] {
        assert!(
            !stdout.contains(removed),
            "legacy option in help: {removed}"
        );
    }
}
#[test]
fn update_maintenance_rejects_uninstalled_binary_before_tty_or_runtime_initialization() {
    let temp = tempfile::tempdir().unwrap();
    let home = temp.path().join("must-not-be-created");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .arg("--update")
        .env("MC_HOME", &home)
        .env("PATH", "")
        .current_dir(temp.path())
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("not a Cargo installation"), "{error}");
    assert!(!error.contains("TTY"));
    assert!(output.stdout.is_empty());
    assert!(!home.exists());
}

#[test]
fn service_stdio_keeps_stdout_protocol_only_and_processes_bounded_requests() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    let request = |id: &str, session_id: Option<&str>, method: &str, payload| {
        let mut value = serde_json::json!({
            "protocol_version": 1,
            "kind": "request",
            "request_id": id,
            "method": method,
            "payload": payload,
        });
        if let Some(session_id) = session_id {
            value["session_id"] = serde_json::json!(session_id);
        }
        serde_json::to_string(&value).expect("service request json")
    };
    let input = format!(
        "{}\nnot-json\n{}\n{}\n{}\n{}\n",
        request(
            "init-1",
            Some("session-1"),
            "initialize",
            serde_json::json!({"supported_protocol_versions": [1]}),
        ),
        "x".repeat(64 * 1024),
        request(
            "status-1",
            Some("session-1"),
            "status",
            serde_json::json!({})
        ),
        request(
            "capabilities-1",
            Some("session-1"),
            "capabilities",
            serde_json::json!({}),
        ),
        request("unknown-1", None, "future", serde_json::json!({})),
    );

    let mut child = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .arg("--app")
        .arg("service")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn service mode");
    child
        .stdin
        .take()
        .expect("service stdin")
        .write_all(input.as_bytes())
        .expect("write service requests");
    let output = child.wait_with_output().expect("wait for service mode");

    assert!(output.status.success(), "status: {}", output.status);
    assert!(output.stderr.is_empty(), "stderr: {:?}", output.stderr);
    assert!(output.stdout.ends_with(b"\n"));
    let responses = String::from_utf8(output.stdout)
        .expect("service stdout utf8")
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("protocol JSONL line"))
        .collect::<Vec<_>>();

    assert_eq!(responses.len(), 6);
    assert!(
        responses
            .iter()
            .all(|response| response["kind"] == "response")
    );
    assert_eq!(responses[0]["request_id"], "init-1");
    assert_eq!(responses[0]["session_id"], "session-1");
    assert_eq!(responses[1]["error"]["code"], "invalid_json");
    assert_eq!(responses[2]["error"]["code"], "record_too_large");
    assert_eq!(responses[3]["request_id"], "status-1");
    assert_eq!(responses[3]["payload"]["provider_auth_ready"], false);
    assert!(responses[3]["payload"].get("provider").is_none());
    assert!(responses[3]["payload"].get("model").is_none());
    assert_eq!(responses[4]["request_id"], "capabilities-1");
    assert_eq!(responses[5]["error"]["code"], "unsupported_operation");
}

#[test]
fn service_startup_failure_stays_on_stderr_without_protocol_output() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("not-a-directory");
    fs::write(&mc_home, "not a directory").expect("write invalid MC_HOME");

    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service"])
        .output()
        .expect("run service with invalid MC_HOME");

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).expect("stderr utf8");
    assert!(
        stderr.contains("application service startup failed"),
        "{stderr}"
    );
    assert!(!stderr.contains("not-a-directory"), "{stderr}");
}

#[test]
fn service_launch_validation_precedes_state_setup() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service", "--prompt", "hello"])
        .output()
        .expect("run conflicting service flags");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!mc_home.exists());
    assert!(
        String::from_utf8(output.stderr)
            .expect("stderr utf8")
            .contains("--app cannot be combined with --prompt")
    );
}

#[test]
fn removed_experimental_tui_flag_fails_without_creating_mc_home_state() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .arg("--tui-experimental")
        .output()
        .expect("failed to run removed experimental flag");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(
        !mc_home.exists(),
        "removed flag must fail before state setup"
    );
    let stderr = String::from_utf8(output.stderr).expect("stderr utf8");
    assert!(stderr.contains("unexpected argument") && stderr.contains("--tui-experimental"));
}

#[test]
fn removed_dump_prompt_flag_fails_without_creating_mc_home_state() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .arg("--dump-prompt")
        .output()
        .expect("failed to run removed prompt dump flag");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(
        !mc_home.exists(),
        "removed flag must fail before state setup"
    );
    let stderr = String::from_utf8(output.stderr).expect("stderr utf8");
    assert!(stderr.contains("unexpected argument"), "stderr: {stderr}");
    assert!(stderr.contains("--dump-prompt"), "stderr: {stderr}");
}

#[test]
fn legacy_launch_arguments_fail_before_state_setup() {
    for args in [
        vec!["--print"],
        vec!["--tui"],
        vec!["--color", "always"],
        vec!["hello"],
    ] {
        let temp = tempfile::TempDir::new().expect("tempdir");
        let mc_home = temp.path().join("mc-home");
        let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
            .env_clear()
            .env("MC_HOME", &mc_home)
            .args(&args)
            .output()
            .expect("run removed arguments");
        assert_eq!(output.status.code(), Some(2), "{args:?}");
        assert!(output.stdout.is_empty());
        assert!(!mc_home.exists());
    }
}

#[test]
fn default_launch_requires_terminal_before_state_setup() {
    for args in [
        vec![],
        vec!["--prompt", "hello"],
        vec!["--continue"],
        vec!["--resume", "existing"],
    ] {
        let temp = tempfile::TempDir::new().expect("tempdir");
        let mc_home = temp.path().join("mc-home");
        let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
            .env_clear()
            .env("MC_HOME", &mc_home)
            .args(args)
            .output()
            .expect("run without terminal");
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!mc_home.exists());
        let stderr = String::from_utf8(output.stderr).expect("stderr utf8");
        assert!(
            stderr.contains("Mission Control requires both stdin and stdout to be TTYs"),
            "{stderr}"
        );
        assert!(stderr.contains("--app service"));
    }
}

#[test]
fn version_flag_prints_package_version() {
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .arg("--version")
        .output()
        .expect("failed to run magi-code --version");

    assert!(output.status.success(), "status: {}", output.status);
    assert!(
        output.stderr.is_empty(),
        "stderr should be empty for --version: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8(output.stdout).expect("version output should be utf-8");
    assert_eq!(
        stdout.trim(),
        format!("magi-code {}", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn theme_with_subcommand_exits_with_usage_before_subcommand_work() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--theme", "missing-theme", "mcp", "list"])
        .output()
        .expect("run themed subcommand");

    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(!mc_home.exists(), "validation must precede MC_HOME access");
    let stderr = String::from_utf8(output.stderr).expect("stderr utf8");
    assert!(
        stderr.contains("subcommands cannot be combined with --theme"),
        "{stderr}"
    );
}

#[test]
fn subcommand_output_is_ansi_free() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&mc_home).expect("create mc home");
    fs::write(mc_home.join("settings.json"), "{}").expect("write settings");
    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["mcp", "list"])
        .output()
        .expect("run mcp list");

    assert!(output.status.success(), "status: {}", output.status);
    assert!(
        !output.stdout.contains(&0x1b),
        "stdout contains ANSI escape"
    );
    assert!(
        !output.stderr.contains(&0x1b),
        "stderr contains ANSI escape"
    );
    assert!(output.stdout.starts_with(b"MCP servers\n"));
}

struct LocalSseServer {
    base_url: String,
    handle: thread::JoinHandle<()>,
}

impl LocalSseServer {
    fn join(self) {
        self.handle.join().expect("local SSE server panicked");
    }
}

fn run_stalled_service_turn(
    temp: &tempfile::TempDir,
    disconnect: bool,
) -> (Vec<serde_json::Value>, String, std::path::PathBuf) {
    let workdir = temp.path().join("workdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&workdir).expect("create stalled workdir");
    fs::create_dir_all(&mc_home).expect("create stalled mc home");

    let server = start_stalled_server();
    write_local_fixture_settings(&mc_home, &server.base_url);
    let mut child = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(&workdir)
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--app", "service"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn stalled service turn");
    let stdout = child.stdout.take().expect("service stdout");
    let (line_sender, line_receiver) = mpsc::channel();
    let stdout_handle = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => return,
                Ok(_) => {
                    if line_sender.send(line.trim_end().to_string()).is_err() {
                        return;
                    }
                }
                Err(_) => return,
            }
        }
    });
    let mut stdin = Some(child.stdin.take().expect("service stdin"));
    let initialize = service_request(
        "init-1",
        "initialize",
        serde_json::json!({"supported_protocol_versions": [1]}),
        None,
    );
    let start = service_request(
        "turn-1",
        "turn.start",
        serde_json::json!({"prompt": "stall after partial", "options": {}}),
        None,
    );
    write!(stdin.as_mut().unwrap(), "{initialize}\n{start}\n")
        .expect("write stalled service requests");
    stdin
        .as_mut()
        .unwrap()
        .flush()
        .expect("flush stalled service requests");

    let mut messages = vec![
        receive_service_line(&line_receiver, &mut child),
        receive_service_line(&line_receiver, &mut child),
        receive_service_line(&line_receiver, &mut child),
    ];
    let partial = loop {
        let message = receive_service_line(&line_receiver, &mut child);
        if message["event"] != "turn.activity" {
            break message;
        }
        messages.push(message);
    };
    assert_eq!(
        partial["event"], "turn.assistant_delta",
        "messages: {messages:?}"
    );
    messages.push(partial);
    let turn_id = messages[1]["payload"]["turn_id"]
        .as_str()
        .expect("stalled turn id")
        .to_string();

    if disconnect {
        drop(stdin.take());
    } else {
        let cancel = service_request(
            "cancel-1",
            "turn.cancel",
            serde_json::json!({"turn_id": turn_id}),
            None,
        );
        writeln!(stdin.as_mut().unwrap(), "{cancel}").expect("write cancellation request");
        stdin
            .as_mut()
            .unwrap()
            .flush()
            .expect("flush cancellation request");
    }

    let mut saw_cancel_response = disconnect;
    loop {
        let message = receive_service_line(&line_receiver, &mut child);
        saw_cancel_response |= message["kind"] == "response" && message["request_id"] == "cancel-1";
        let terminal = message["event"] == "turn.terminal";
        messages.push(message);
        if terminal && saw_cancel_response {
            break;
        }
    }
    server.finish();
    drop(stdin);

    let output = child
        .wait_with_output()
        .expect("wait for stalled service turn");
    stdout_handle
        .join()
        .expect("service stdout reader panicked");
    while let Ok(line) = line_receiver.try_recv() {
        messages.push(serde_json::from_str(&line).expect("service emitted valid trailing JSONL"));
    }

    let session_id = messages[1]["payload"]["session_id"]
        .as_str()
        .expect("stalled session id")
        .to_string();
    (
        messages,
        String::from_utf8(output.stderr).expect("service stderr utf8"),
        mc_home.join(format!("sessions/{session_id}.jsonl")),
    )
}

struct StalledSseServer {
    base_url: String,
    release: mpsc::Sender<()>,
    handle: thread::JoinHandle<()>,
}

impl StalledSseServer {
    fn finish(self) {
        let _ = self.release.send(());
        self.handle.join().expect("stalled SSE fixture panicked");
    }
}

fn start_stalled_server() -> StalledSseServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind stalled SSE fixture");
    listener
        .set_nonblocking(true)
        .expect("set nonblocking listener");
    let base_url = format!("http://{}/v1", listener.local_addr().expect("local addr"));
    let (release, released) = mpsc::channel();
    let handle = thread::spawn(move || {
        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("GET /v1/models "),
            "unexpected provider request: {request}"
        );
        write_models_response(&mut stream);

        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("POST /v1/chat/completions "),
            "unexpected provider request: {request}"
        );
        write_stalled_sse_response(&mut stream);
        let _ = released.recv_timeout(Duration::from_secs(10));
        let _ = stream.write_all(b"0\r\n\r\n");
        let _ = stream.flush();
    });

    StalledSseServer {
        base_url,
        release,
        handle,
    }
}

fn write_stalled_sse_response(stream: &mut TcpStream) {
    let body = format!(
        "data: {}\n\n",
        // The visible suffix is emitted before the response ends, so cancellation can preserve it.
        serde_json::json!({"choices": [{"delta": {"content": "</think>PARTIAL"}}]})
    );
    let headers = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ntransfer-encoding: chunked\r\nconnection: keep-alive\r\n\r\n";
    stream
        .write_all(headers.as_bytes())
        .expect("write stalled SSE headers");
    stream.flush().expect("write stalled SSE headers");
    let chunk = format!("{:X}\r\n{body}\r\n", body.len());
    stream
        .write_all(chunk.as_bytes())
        .expect("write stalled SSE body");
    stream.flush().expect("write stalled SSE response");
}

fn start_skill_visibility_server(expected_fragment: String) -> LocalSseServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind skill visibility fixture");
    listener
        .set_nonblocking(true)
        .expect("set nonblocking listener");
    let base_url = format!("http://{}/v1", listener.local_addr().expect("local addr"));
    let handle = thread::spawn(move || {
        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("GET /v1/models "),
            "unexpected provider request: {request}"
        );
        write_models_response(&mut stream);

        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("POST /v1/chat/completions "),
            "unexpected provider request: {request}"
        );
        assert!(
            request.contains(&expected_fragment),
            "configured skill was not visible in provider request: {request}"
        );
        write_sse_response(&mut stream, &final_answer_sse_text("SKILL_REQUEST_DONE"));
    });

    LocalSseServer { base_url, handle }
}

fn start_local_sse_server() -> LocalSseServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local SSE fixture");
    listener
        .set_nonblocking(true)
        .expect("set nonblocking listener");
    let base_url = format!("http://{}/v1", listener.local_addr().expect("local addr"));
    let requests = vec![
        ("GET /v1/models ", None),
        ("POST /v1/chat/completions ", Some(tool_call_sse())),
        ("POST /v1/chat/completions ", Some(final_answer_sse())),
    ];
    let handle = thread::spawn(move || {
        for (expected_prefix, body) in requests {
            let mut stream = accept_with_deadline(&listener);
            let request = read_http_request(&mut stream);
            assert!(
                request.starts_with(expected_prefix),
                "unexpected provider request: {request}"
            );
            match body {
                Some(body) => write_sse_response(&mut stream, &body),
                None => write_models_response(&mut stream),
            }
        }
    });

    LocalSseServer { base_url, handle }
}

fn start_provider_failure_server() -> LocalSseServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind provider failure fixture");
    listener
        .set_nonblocking(true)
        .expect("set nonblocking listener");
    let base_url = format!("http://{}/v1", listener.local_addr().expect("local addr"));
    let handle = thread::spawn(move || {
        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("GET /v1/models "),
            "unexpected provider request: {request}"
        );
        write_models_response(&mut stream);

        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("POST /v1/chat/completions "),
            "unexpected provider request: {request}"
        );
        write_sse_response(&mut stream, &partial_tool_call_sse());

        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("POST /v1/chat/completions "),
            "unexpected provider request: {request}"
        );
        write_provider_failure_response(&mut stream);
    });

    LocalSseServer { base_url, handle }
}

fn start_attachment_server(expected_history: &'static str) -> LocalSseServer {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind local attachment fixture");
    listener
        .set_nonblocking(true)
        .expect("set nonblocking listener");
    let base_url = format!("http://{}/v1", listener.local_addr().expect("local addr"));
    let handle = thread::spawn(move || {
        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("GET /v1/models "),
            "unexpected provider request: {request}"
        );
        write_models_response(&mut stream);

        let mut stream = accept_with_deadline(&listener);
        let request = read_http_request(&mut stream);
        assert!(
            request.starts_with("POST /v1/chat/completions "),
            "unexpected provider request: {request}"
        );
        assert!(
            request.contains(expected_history),
            "history missing from provider request: {request}"
        );
        write_sse_response(&mut stream, &final_answer_sse_text("ATTACHED_DONE"));
    });

    LocalSseServer { base_url, handle }
}

fn write_local_fixture_settings(mc_home: &std::path::Path, base_url: &str) {
    write_local_fixture_settings_with_skill(mc_home, base_url, None);
}

fn write_local_fixture_settings_with_skill(
    mc_home: &std::path::Path,
    base_url: &str,
    additional_skill_path: Option<&std::path::Path>,
) {
    let mut settings = serde_json::json!({
        "schema_version": 2,
        "agent": {
            "model": {
                "provider": "local-fixture",
                "model": "smoke-model"
            }
        },
        "providers": {
            "custom": {
                "local-fixture": {
                    "label": "Local Fixture",
                    "base_url": base_url,
                }
            }
        }
    });
    if let Some(path) = additional_skill_path {
        settings["knowledge"] = serde_json::json!({
            "skills": {
                "additional_paths": [path.to_string_lossy().to_string()]
            }
        });
    }
    fs::write(
        mc_home.join("settings.json"),
        serde_json::to_string_pretty(&settings).expect("settings json"),
    )
    .expect("write settings");
}

fn seed_session(mc_home: &std::path::Path, id: &str, text: &str) {
    for directory in ["cache", "state", "sessions", "checkpoints"] {
        let path = mc_home.join(directory);
        fs::create_dir_all(&path).expect("create secure runtime directory");
        #[cfg(unix)]
        {
            fs::set_permissions(&path, fs::Permissions::from_mode(0o700))
                .expect("secure runtime directory");
        }
    }
    let cwd = mc_home.to_string_lossy();
    let event = |event_type: &str, payload| {
        serde_json::json!({
            "event_type": event_type,
            "timestamp": "2026-01-01T00:00:00Z",
            "session_id": id,
            "cwd": cwd,
            "payload": payload,
        })
    };
    let lines = [
        event("user_input", serde_json::json!({"text": text})),
        event(
            "assistant_output",
            serde_json::json!({"text": "seed answer"}),
        ),
    ]
    .into_iter()
    .map(|event| serde_json::to_string(&event).expect("session event json"))
    .collect::<Vec<_>>();
    let path = mc_home.join(format!("sessions/{id}.jsonl"));
    fs::write(path, format!("{}\n", lines.join("\n"))).expect("write seed session");
    #[cfg(unix)]
    fs::set_permissions(
        mc_home.join(format!("sessions/{id}.jsonl")),
        fs::Permissions::from_mode(0o600),
    )
    .expect("secure seed session");
}

fn write_provider_failure_response(stream: &mut TcpStream) {
    let body = serde_json::json!({
        "error": {"message": "deterministic fixture failure"}
    })
    .to_string();
    let headers = format!(
        "HTTP/1.1 400 Bad Request\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(headers.as_bytes())
        .expect("write provider failure headers");
    stream
        .write_all(body.as_bytes())
        .expect("write provider failure body");
    stream.flush().expect("flush provider failure response");
}

fn write_models_response(stream: &mut TcpStream) {
    let body = serde_json::json!({
        "data": [{"id": "smoke-model", "object": "model"}]
    })
    .to_string();
    let headers = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(headers.as_bytes())
        .expect("write models headers");
    stream
        .write_all(body.as_bytes())
        .expect("write models body");
    stream.flush().expect("flush models response");
}

fn accept_with_deadline(listener: &TcpListener) -> TcpStream {
    let started = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => return stream,
            Err(error)
                if error.kind() == std::io::ErrorKind::WouldBlock
                    && started.elapsed() < Duration::from_secs(10) =>
            {
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("local SSE fixture accept failed: {error}"),
        }
    }
}

fn read_http_request(stream: &mut TcpStream) -> String {
    stream
        .set_read_timeout(Some(Duration::from_millis(100)))
        .expect("set request read timeout");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    let mut body_start = None;
    let mut content_length = 0_usize;

    loop {
        let read = match stream.read(&mut buffer) {
            Ok(read) => read,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) && Instant::now() < deadline =>
            {
                continue;
            }
            Err(error) => panic!("read local provider request: {error}"),
        };
        if read == 0 {
            break;
        }
        bytes.extend_from_slice(&buffer[..read]);
        if body_start.is_none()
            && let Some(header_end) = find_header_end(&bytes)
        {
            if request_expects_continue(&bytes[..header_end]) {
                stream
                    .write_all(b"HTTP/1.1 100 Continue\r\n\r\n")
                    .expect("write continue response");
            }
            body_start = Some(header_end + 4);
            content_length = parse_content_length(&bytes[..header_end]);
        }
        if let Some(start) = body_start
            && bytes.len() >= start.saturating_add(content_length)
        {
            break;
        }
    }

    String::from_utf8_lossy(&bytes).into_owned()
}

fn find_header_end(bytes: &[u8]) -> Option<usize> {
    bytes.windows(4).position(|window| window == b"\r\n\r\n")
}

fn request_expects_continue(headers: &[u8]) -> bool {
    String::from_utf8_lossy(headers)
        .lines()
        .any(|line| line.eq_ignore_ascii_case("expect: 100-continue"))
}

fn parse_content_length(headers: &[u8]) -> usize {
    String::from_utf8_lossy(headers)
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(name, value)| {
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0)
}

fn write_sse_response(stream: &mut TcpStream, body: &str) {
    let headers = format!(
        "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\ncontent-length: {}\r\nconnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(headers.as_bytes())
        .expect("write SSE headers");
    stream.write_all(body.as_bytes()).expect("write SSE body");
    stream.flush().expect("flush SSE response");
}

fn tool_call_sse() -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({
            "choices": [{
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_read_fixture",
                        "type": "function",
                        "function": {
                            "name": "read",
                            "arguments": "{\"paths\":[\"fixture.txt\"]}"
                        }
                    }]
                }
            }]
        }),
        serde_json::json!({"choices": [{"finish_reason": "stop"}]})
    )
}

fn partial_tool_call_sse() -> String {
    format!(
        "data: {}\n\ndata: {}\n\ndata: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices": [{"delta": {"content": "PARTIAL"}}]}),
        serde_json::json!({
            "choices": [{
                "delta": {
                    "tool_calls": [{
                        "index": 0,
                        "id": "call_read_fixture",
                        "type": "function",
                        "function": {
                            "name": "read",
                            "arguments": "{\"paths\":[\"fixture.txt\"]}"
                        }
                    }]
                }
            }]
        }),
        serde_json::json!({"choices": [{"finish_reason": "stop"}]}),
    )
}

fn final_answer_sse() -> String {
    final_answer_sse_text("SMOKE_DONE")
}

fn final_answer_sse_text(text: &str) -> String {
    format!(
        "data: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices": [{"delta": {"content": text}}]})
    )
}

#[test]
fn mcp_diagnostics_list_and_test_use_mock_server_without_provider_auth() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&mc_home).expect("create mc home");
    let mock = format!(
        "{}/tests/fixtures/mcp/mock_stdio_server.sh",
        env!("CARGO_MANIFEST_DIR")
    );
    let servers = serde_json::json!({
        "mcpServers": {
            "mock": {
                "type": "stdio",
                "command": "sh",
                "args": [mock],
                "env": {},
                "timeout": 2
            },
            "off": {
                "type": "stdio",
                "command": "sh",
                "args": ["unused"]
            }
        }
    });
    let source = mc_home.join(".mcp.json");
    fs::write(
        &source,
        serde_json::to_string_pretty(&servers).expect("MCP json"),
    )
    .expect("write MCP definitions");
    let source = source.canonicalize().expect("canonical MCP source");
    let settings = serde_json::json!({
        "schema_version": 2,
        "capabilities": {
            "mcp_approvals": {
                source.to_str().expect("UTF-8 source path"): { "mock": true }
            }
        }
    });
    fs::write(
        mc_home.join("settings.json"),
        serde_json::to_string_pretty(&settings).expect("settings json"),
    )
    .expect("write settings");

    let list = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(temp.path())
        .env_clear()
        .env("MC_HOME", &mc_home)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["mcp", "list"])
        .output()
        .expect("run mcp list");
    assert!(list.status.success(), "status: {}", list.status);
    let stdout = String::from_utf8(list.stdout).expect("stdout utf8");
    assert!(
        stdout.contains("mock (stdio): connected (2 tools)"),
        "{stdout}"
    );
    assert!(stdout.contains("off (stdio): disabled"), "{stdout}");
    assert!(
        String::from_utf8(list.stderr).unwrap().is_empty(),
        "stderr should be empty for healthy list"
    );

    let test = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(temp.path())
        .env_clear()
        .env("MC_HOME", &mc_home)
        .env("PATH", std::env::var_os("PATH").unwrap_or_default())
        .args(["mcp", "test", "mock"])
        .output()
        .expect("run mcp test");
    assert!(test.status.success(), "status: {}", test.status);
    let stdout = String::from_utf8(test.stdout).expect("stdout utf8");
    assert!(stdout.contains("server: mock-mcp"), "{stdout}");
    assert!(stdout.contains("- echo: Echo input text"), "{stdout}");
}

#[test]
fn mcp_test_nonexistent_fails_cleanly() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&mc_home).expect("create mc home");
    fs::write(mc_home.join("settings.json"), "{}").expect("write settings");

    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(temp.path())
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["mcp", "test", "nonexistent"])
        .output()
        .expect("run mcp test nonexistent");

    assert!(!output.status.success(), "status should fail");
    let stderr = String::from_utf8(output.stderr).expect("stderr utf8");
    assert!(stderr.contains("nonexistent"), "{stderr}");
}
