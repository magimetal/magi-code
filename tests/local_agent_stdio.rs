#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Read, Write},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

fn request(id: &str, method: &str, params: Value) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(&json!({
        "protocol": "magi-code.local-agent", "version": 1,
        "id": id, "method": method, "params": params,
    }))
    .unwrap();
    bytes.push(b'\n');
    bytes
}

fn launch(temp: &tempfile::TempDir) -> Child {
    launch_with_environment(temp, &[])
}

fn launch_with_environment(temp: &tempfile::TempDir, environment: &[(&str, &str)]) -> Child {
    let home = temp.path().join("absent-home");
    std::fs::create_dir_all(&home).unwrap();
    let settings = home.join("settings.json");
    if !settings.exists() {
        std::fs::write(settings, serde_json::to_vec(&json!({
            "providers": {
                "custom": {"fixture": {"label": "Synthetic provider", "base_url": "http://127.0.0.1:9/v1"}}},
            "agent": {"model": {"provider": "fixture", "model": "fixture-model"}, "session_titles": {"enabled": false}},
        })).unwrap()).unwrap();
    }
    Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .args(["serve", "--stdio"])
        .env_clear()
        .env("MC_HOME", temp.path().join("absent-home"))
        .env("HOME", temp.path())
        .envs(environment.iter().copied())
        .current_dir(temp.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap()
}

fn wait_bounded(child: &mut Child) -> std::process::ExitStatus {
    let deadline = Instant::now() + Duration::from_secs(8);
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            return status;
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("local-agent child exceeded cleanup deadline");
        }
        thread::sleep(Duration::from_millis(10));
    }
}

fn exchange(input: Vec<u8>) -> (std::process::ExitStatus, Vec<Value>, String) {
    let temp = tempfile::tempdir().unwrap();
    let mut child = launch(&temp);
    let mut stdin = child.stdin.take().unwrap();
    let (sent, received) = std::sync::mpsc::sync_channel(1);
    let writer = thread::spawn(move || {
        // Real consumer waits for initialization before later commands or EOF.
        for frame in input.split_inclusive(|byte| *byte == b'\n') {
            if stdin.write_all(frame).is_err() {
                break;
            }
            if frame.last() == Some(&b'\n')
                && received.recv_timeout(Duration::from_secs(7)).is_err()
            {
                break;
            }
        }
    });
    let stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        let mut output = Vec::new();
        loop {
            let mut line = Vec::new();
            if reader.read_until(b'\n', &mut line).unwrap() == 0 {
                break;
            }
            output.extend(line);
            let _ = sent.try_send(());
        }
        output
    });
    let status = wait_bounded(&mut child);
    writer.join().unwrap();
    let bytes = reader.join().unwrap();
    assert!(!bytes.contains(&0x1b));
    let frames = bytes
        .split(|byte| *byte == b'\n')
        .filter(|line| !line.is_empty())
        .map(|line| {
            assert!(line.len() < 65_536);
            serde_json::from_slice(line).unwrap()
        })
        .collect();
    let mut stderr = String::new();
    child
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(
        !std::fs::read_dir(temp.path().join("absent-home/sessions"))
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .any(|entry| entry
                .path()
                .extension()
                .is_some_and(|extension| extension == "jsonl")),
        "initialization must not create conversation history"
    );
    (status, frames, stderr)
}

#[test]
fn handshake_preflights_capabilities_then_shared_runtime_status_and_shutdown() {
    let mut input = request("early", "status", json!({}));
    input.extend(request(
        "unsupported",
        "initialize",
        json!({"required_capabilities": ["turn.steer"]}),
    ));
    input.extend(request(
        "init",
        "initialize",
        json!({"required_capabilities": ["status", "shutdown"]}),
    ));
    input.extend(request("state", "status", json!({})));
    input.extend(request("state", "status", json!({})));
    input.extend(request(
        "turn",
        "turn.start",
        json!({"prompt": "never execute"}),
    ));
    input.extend(request("bye", "shutdown", json!({})));
    input.extend(request("ignored", "status", json!({})));
    let (status, frames, stderr) = exchange(input);
    assert!(status.success(), "{stderr}");
    assert!(stderr.is_empty());
    assert_eq!(frames.len(), 7);
    assert_eq!(frames[0]["error"]["code"], "not_initialized");
    assert_eq!(frames[1]["error"]["code"], "unsupported_capability");
    assert_eq!(
        frames[2]["result"]["capabilities"],
        json!([
            "initialize",
            "status",
            "shutdown",
            "session.create",
            "session.open",
            "history.page",
            "turn.start",
            "turn.cancel",
            "approval.answer"
        ])
    );
    assert_eq!(frames[3]["result"]["readiness"], "ready");
    assert_eq!(frames[3]["result"]["provider"], "fixture");
    assert_eq!(frames[3]["result"]["model"], "fixture-model");
    assert_eq!(frames[4]["error"]["code"], "duplicate_id");
    assert_eq!(frames[5]["error"]["code"], "invalid_params");
    assert_eq!(frames[6]["result"]["state"], "stopping");
    for (index, frame) in frames.iter().enumerate() {
        assert_eq!(frame["seq"], index + 1);
        assert_eq!(frame["instance_id"], frames[0]["instance_id"]);
    }
    let (_, second, _) = exchange(request(
        "init",
        "initialize",
        json!({"required_capabilities": []}),
    ));
    assert_ne!(second[0]["instance_id"], frames[0]["instance_id"]);
}

#[test]
fn invalid_frames_cannot_echo_secrets_or_prevent_following_handshake() {
    let mut input = b"not-json synthetic-secret\n".to_vec();
    input.extend([0xff, b'\n']);
    input.extend(format!("{}0{}\n", "[".repeat(33), "]".repeat(33)).bytes());
    input.extend(br#"{"protocol":"magi-code.local-agent","version":1,"id":"duplicate-fields","method":"initialize","params":{"required_capabilities":["turn.start"],"required_capabilities":[]}}"#);
    input.push(b'\n');
    input.extend(br#"["magi-code.local-agent",1,"array-envelope","initialize",{"required_capabilities":[]}]"#);
    input.push(b'\n');
    input.extend(request("array-params", "initialize", json!([[]])));
    input.extend(request("array-shutdown", "shutdown", json!([])));
    input.extend(request(
        "init",
        "initialize",
        json!({"required_capabilities": []}),
    ));
    let (status, frames, stderr) = exchange(input);
    assert!(status.success());
    assert_eq!(frames.len(), 8);
    assert!(frames[..7].iter().all(|frame| frame.get("error").is_some()));
    assert_eq!(frames[3]["error"]["code"], "invalid_params");
    assert!(frames[7].get("result").is_some());
    assert!(
        !serde_json::to_string(&frames)
            .unwrap()
            .contains("synthetic-secret")
    );
    assert!(stderr.is_empty());
}

#[test]
fn oversized_mismatched_and_partial_frames_close_without_side_effects() {
    let mut boundary = request(
        "boundary",
        "initialize",
        json!({"required_capabilities": []}),
    );
    boundary.pop();
    boundary.resize(65_536, b' ');
    boundary.push(b'\n');
    let (status, accepted, _) = exchange(boundary);
    assert!(status.success());
    assert!(accepted[0].get("result").is_some());
    let (_, oversized, stderr) = exchange(vec![b'x'; 65_537]);
    assert_eq!(oversized[0]["error"]["code"], "frame_too_large");
    assert!(stderr.is_empty());
    let mut wrong: Value = serde_json::from_slice(&request(
        "version",
        "initialize",
        json!({"required_capabilities": []}),
    ))
    .unwrap();
    wrong["version"] = json!(2);
    let mut input = serde_json::to_vec(&wrong).unwrap();
    input.push(b'\n');
    input.extend(request(
        "ignored",
        "initialize",
        json!({"required_capabilities": []}),
    ));
    let (_, mismatch, _) = exchange(input);
    assert_eq!(mismatch.len(), 1);
    assert_eq!(mismatch[0]["error"]["code"], "protocol_mismatch");
    let (_, partial, _) = exchange(b"{\"id\":\"unfinished\"}".to_vec());
    assert_eq!(partial[0]["error"]["code"], "incomplete_frame");
    let (status, empty, stderr) = exchange(Vec::new());
    assert!(status.success());
    assert!(empty.is_empty() && stderr.is_empty());
}

#[test]
fn blocked_or_broken_output_terminates_child_without_blocking_cleanup() {
    for broken in [false, true] {
        let temp = tempfile::tempdir().unwrap();
        let mut child = launch(&temp);
        let stdout = child.stdout.take().unwrap();
        if broken {
            drop(stdout);
        }
        // For a stalled reader retain stdout, never read it. Flood exceeds all supported
        // Unix pipe capacities and the bounded output queue, with no provider activity.
        let mut stdin = child.stdin.take().unwrap();
        let writer = thread::spawn(move || {
            let mut input = request("init", "initialize", json!({"required_capabilities": []}));
            for index in 0..4000 {
                input.extend(request(&format!("s{index}"), "status", json!({})));
            }
            let _ = stdin.write_all(&input);
        });
        let started = Instant::now();
        let status = wait_bounded(&mut child);
        assert!(!status.success());
        assert!(started.elapsed() < Duration::from_secs(5));
        writer.join().unwrap();
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert!(stderr.is_empty());
    }
}

#[test]
fn idle_output_disconnect_exits_even_with_input_still_open() {
    let temp = tempfile::tempdir().unwrap();
    let mut child = launch(&temp);
    drop(child.stdout.take());
    assert!(!wait_bounded(&mut child).success());
}

#[test]
fn stalled_output_expires_without_request_flood_or_queue_overflow() {
    let temp = tempfile::tempdir().unwrap();
    let mut child = launch(&temp);
    // Keep stdout unread. Shrink Linux pipes to the minimum, avoiding assumptions
    // about that platform's configurable pipe capacity.
    #[cfg(target_os = "linux")]
    {
        use std::os::fd::AsRawFd;
        let fd = child.stdout.as_ref().unwrap().as_raw_fd();
        // SAFETY: fd is a live pipe; this operation changes only pipe capacity.
        assert!(unsafe { libc::fcntl(fd, libc::F_SETPIPE_SZ, 4096) } >= 4096);
    }
    let mut stdin = child.stdin.take().unwrap();
    let writer = thread::spawn(move || {
        if stdin
            .write_all(&request(
                "init",
                "initialize",
                json!({"required_capabilities": []}),
            ))
            .is_err()
        {
            return;
        }
        // At most 21 queued frames in a 2s deadline: cannot trigger 32-frame overflow.
        for index in 0..200 {
            thread::sleep(Duration::from_millis(100));
            if stdin
                .write_all(&request(&format!("s{index}"), "status", json!({})))
                .is_err()
            {
                return;
            }
        }
    });
    let started = Instant::now();
    assert!(!wait_bounded(&mut child).success());
    assert!(started.elapsed() >= Duration::from_millis(1900));
    writer.join().unwrap();
}

#[test]
fn request_identity_budget_closes_instead_of_growing_forever() {
    use std::io::{BufRead, BufReader};
    let temp = tempfile::tempdir().unwrap();
    let mut child = launch(&temp);
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap());
    let consumer = thread::spawn(move || {
        let mut final_response = Value::Null;
        for index in 0..=4096 {
            // One in flight avoids conflating identity budget with output pressure.
            stdin
                .write_all(&request(&format!("r{index}"), "status", json!({})))
                .unwrap();
            let mut response = String::new();
            assert!(stdout.read_line(&mut response).unwrap() > 0);
            final_response = serde_json::from_str(&response).unwrap();
        }
        final_response
    });
    assert!(wait_bounded(&mut child).success());
    let response = consumer.join().unwrap();
    assert_eq!(response["id"], "r4096");
    assert_eq!(response["error"]["code"], "request_limit");
}

#[test]
fn serve_rejects_other_launch_modes_before_state_setup() {
    for args in [
        vec!["serve"],
        vec!["--prompt", "hello", "serve", "--stdio"],
        vec!["--provider", "anthropic", "serve", "--stdio"],
        vec!["--resume", "session", "serve", "--stdio"],
        vec!["--update", "serve", "--stdio"],
    ] {
        let temp = tempfile::tempdir().unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
            .args(args)
            .env_clear()
            .env("MC_HOME", temp.path().join("absent-home"))
            .output()
            .unwrap();
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(!temp.path().join("absent-home").exists());
    }
}

fn configure_mcp(temp: &tempfile::TempDir, mode: &str, approved: bool) -> std::path::PathBuf {
    let home = temp.path().join("absent-home");
    std::fs::create_dir_all(&home).unwrap();
    let source = temp.path().join(".mcp.json");
    let log = temp.path().join("mcp.log");
    std::fs::write(&source, serde_json::to_vec(&json!({"mcpServers": {"fixture": {
        "command": "/usr/bin/python3", "args": [concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/local_agent_mcp.py"), log, mode],
        "timeout": 60, "enabled": true,
    }}})).unwrap()).unwrap();
    std::fs::write(home.join("settings.json"), serde_json::to_vec(&json!({
        "agent": {"model": {"provider": if mode == "provider-fail" { "anthropic" } else { "fixture" }, "model": "fixture-model"}},
        "providers": {"custom": {"fixture": {"label": "Synthetic", "base_url": "http://127.0.0.1:9/v1"}}},
        "capabilities": {"mcp_approvals": {(source.canonicalize().unwrap().to_str().unwrap()): {"fixture": approved}}},
    })).unwrap()).unwrap();
    log
}

fn read_response(reader: &mut BufReader<std::process::ChildStdout>) -> Value {
    let mut line = String::new();
    assert!(reader.read_line(&mut line).unwrap() > 0);
    serde_json::from_str(&line).unwrap()
}

fn assert_mcp_stopped(log: &std::path::Path) {
    let records = std::fs::read_to_string(log).unwrap();
    let pid = serde_json::from_str::<Value>(records.lines().next().unwrap()).unwrap()["pid"]
        .as_i64()
        .unwrap() as i32;
    // SAFETY: signal 0 only inspects process existence; never signals a reused pid.
    assert_eq!(
        unsafe { libc::kill(pid, 0) },
        -1,
        "MCP child {pid} survived cleanup"
    );
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
}

#[test]
fn strict_mcp_startup_retains_one_manager_and_cleans_success_or_failure() {
    for mode in ["ready", "fail", "unapproved", "provider-fail"] {
        let temp = tempfile::tempdir().unwrap();
        let log = configure_mcp(&temp, mode, mode != "unapproved");
        let mut child = launch(&temp);
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let consumer = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            stdin
                .write_all(&request(
                    "init",
                    "initialize",
                    json!({"required_capabilities": []}),
                ))
                .unwrap();
            let initialized = read_response(&mut reader);
            let startup_error = match mode {
                "fail" => Some("mcp_unavailable"),
                "provider-fail" => Some("provider_unavailable"),
                _ => None,
            };
            if let Some(code) = startup_error {
                assert_eq!(initialized["error"]["code"], code);
            } else {
                assert_eq!(initialized["result"]["status"]["readiness"], "ready");
            }
            stdin
                .write_all(&request(
                    "again",
                    "initialize",
                    json!({"required_capabilities": []}),
                ))
                .unwrap();
            assert_eq!(
                read_response(&mut reader)["error"]["code"],
                "already_initialized"
            );
            for index in 0..3 {
                stdin
                    .write_all(&request(&format!("s{index}"), "status", json!({})))
                    .unwrap();
                let response = read_response(&mut reader);
                assert_eq!(
                    response["result"]["readiness"],
                    startup_error.unwrap_or("ready")
                );
            }
            stdin
                .write_all(&request("bye", "shutdown", json!({})))
                .unwrap();
            assert_eq!(read_response(&mut reader)["result"]["state"], "stopping");
            let mut remaining = Vec::new();
            reader.read_to_end(&mut remaining).unwrap();
        });
        assert!(wait_bounded(&mut child).success());
        consumer.join().unwrap();
        if mode == "unapproved" {
            assert!(!log.exists(), "definition cannot grant itself approval");
        } else {
            assert_mcp_stopped(&log);
            let records = std::fs::read_to_string(&log).unwrap();
            assert_eq!(records.matches("initialize\"").count(), 1);
            assert_eq!(records.matches("tools/list").count(), 1);
            assert!(!records.contains("tools/call"));
        }
    }
}

#[test]
fn startup_shutdown_eof_and_output_loss_cancel_stalled_mcp_without_waiting_for_timeout() {
    for ending in ["shutdown", "eof", "broken"] {
        let temp = tempfile::tempdir().unwrap();
        let log = configure_mcp(&temp, "stall", true);
        let mut child = launch(&temp);
        let mut stdin = child.stdin.take().unwrap();
        stdin
            .write_all(&request(
                "init",
                "initialize",
                json!({"required_capabilities": []}),
            ))
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while !log.exists() {
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        let started = Instant::now();
        if ending == "shutdown" {
            stdin
                .write_all(&request("state", "status", json!({})))
                .unwrap();
            stdin
                .write_all(&request("bye", "shutdown", json!({})))
                .unwrap();
        } else if ending == "broken" {
            drop(child.stdout.take());
        }
        drop(stdin);
        let status = wait_bounded(&mut child);
        assert_eq!(status.success(), ending != "broken");
        assert!(started.elapsed() < Duration::from_secs(3));
        assert_mcp_stopped(&log);
        if ending == "shutdown" {
            let mut output = String::new();
            child
                .stdout
                .take()
                .unwrap()
                .read_to_string(&mut output)
                .unwrap();
            let frames = output
                .lines()
                .map(|line| serde_json::from_str::<Value>(line).unwrap())
                .collect::<Vec<_>>();
            assert!(
                frames.iter().any(|frame| frame["id"] == "state"
                    && frame["result"]["readiness"] == "initializing")
            );
            assert!(frames.iter().any(
                |frame| frame["id"] == "init" && frame["error"]["code"] == "startup_cancelled"
            ));
            assert!(
                frames
                    .iter()
                    .any(|frame| frame["id"] == "bye" && frame["result"]["state"] == "stopping")
            );
        }
    }
}

#[test]
fn startup_reports_missing_auth_and_invalid_selected_profile_without_raw_errors() {
    for (settings, expected) in [
        (
            json!({"agent": {"model": {"provider": "anthropic", "model": "sk-synthetic-secret"}}}),
            "provider_unavailable",
        ),
        (
            json!({"agent": {"model": {"model": 3}}}),
            "configuration_invalid",
        ),
        (
            json!({"agent": {"primary_agent": "missing-profile"}}),
            "profile_invalid",
        ),
    ] {
        let temp = tempfile::tempdir().unwrap();
        let home = temp.path().join("absent-home");
        std::fs::create_dir_all(&home).unwrap();
        std::fs::write(
            home.join("settings.json"),
            serde_json::to_vec(&settings).unwrap(),
        )
        .unwrap();
        let mut child = launch(&temp);
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().unwrap();
        let consumer = thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            stdin
                .write_all(&request(
                    "init",
                    "initialize",
                    json!({"required_capabilities": []}),
                ))
                .unwrap();
            let response = read_response(&mut reader);
            assert_eq!(response["error"], json!({"code": expected}));
            stdin
                .write_all(&request("status", "status", json!({})))
                .unwrap();
            let response = read_response(&mut reader);
            assert_eq!(response["result"]["readiness"], expected);
            assert_eq!(response["result"]["state"], "failed");
            assert!(!response.to_string().contains("sk-synthetic-secret"));
            stdin
                .write_all(&request("bye", "shutdown", json!({})))
                .unwrap();
            assert_eq!(read_response(&mut reader)["result"]["state"], "stopping");
            let mut remaining = Vec::new();
            reader.read_to_end(&mut remaining).unwrap();
        });
        assert!(wait_bounded(&mut child).success());
        consumer.join().unwrap();
        let mut stderr = String::new();
        child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert!(stderr.is_empty());
    }
}

#[test]
fn session_protocol_owns_lazy_handles_exact_resume_and_cross_process_writers() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let mut owner = launch(&temp);
    let home = temp.path().join("absent-home");
    let root = home.join("sessions");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    let text = "🙂\n\t\"\\".repeat(20_000);
    let id = "durable-wire-fixture";
    let path = root.join(format!("{id}.jsonl"));
    let events = [
        ("user_input", text.clone()),
        ("assistant_chunk", "one copy".into()),
        ("assistant_output", "one copy".into()),
    ];
    let bytes = events
        .into_iter()
        .map(|(kind, text)| {
            serde_json::to_string(&json!({
                "event_type":kind,"timestamp":"2026-01-01T00:00:00Z", "session_id":id,
                "cwd":temp.path().canonicalize().unwrap(), "payload":{"text":text}
            }))
            .unwrap()
                + "\n"
        })
        .collect::<String>();
    std::fs::write(&path, bytes).unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();
    let mut follower = launch(&temp);
    let mut restarted = launch(&temp);
    let pipes = [&mut owner, &mut follower, &mut restarted]
        .into_iter()
        .map(|child| {
            (
                child.stdin.take().unwrap(),
                BufReader::new(child.stdout.take().unwrap()),
            )
        })
        .collect::<Vec<_>>();
    let consumer = thread::spawn(move || {
        let mut clients = pipes;
        let mut sequence = 0;
        let mut send = |index: usize, method: &str, params: Value| {
            sequence += 1;
            let (stdin, stdout) = &mut clients[index];
            stdin
                .write_all(&request(&format!("r{sequence}"), method, params))
                .unwrap();
            read_response(stdout)
        };
        for index in 0..3 {
            assert_eq!(
                send(index, "session.create", json!({}))["error"]["code"],
                "not_initialized"
            );
            assert_eq!(
                send(
                    index,
                    "initialize",
                    json!({"required_capabilities":["session.create","session.open","history.page"]})
                )["result"]["status"]["readiness"],
                "ready"
            );
        }
        let lazy = send(0, "session.create", json!({}))["result"].clone();
        assert_eq!(lazy["durable"], false);
        assert!(
            !root
                .join(format!("{}.jsonl", lazy["session_id"].as_str().unwrap()))
                .exists()
        );
        let again =
            send(0, "session.open", json!({"session_id":lazy["session_id"]}))["result"].clone();
        assert_eq!(again["durable"], false);
        assert_eq!(
            send(1, "session.open", json!({"session_id":lazy["session_id"]}))["error"]["code"],
            "session_missing"
        );
        assert_eq!(
            send(
                0,
                "history.page",
                json!({"session_id":lazy["session_id"],"revision":lazy["revision"],"cursor":null})
            )["error"]["code"],
            "stale_revision"
        );
        let opened = send(0, "session.open", json!({"session_id":id}))["result"].clone();
        assert_eq!(opened["durable"], true);
        assert_eq!(send(0, "status", json!({}))["result"]["session_id"], id);
        assert_eq!(
            send(1, "session.open", json!({"session_id":id}))["error"]["code"],
            "session_busy"
        );
        assert_eq!(
            send(0, "session.open", json!({"session_id":"missing"}))["error"]["code"],
            "session_missing"
        );
        assert_eq!(
            send(0, "session.open", json!({"session_id":"../escape"}))["error"]["code"],
            "invalid_params"
        );
        let mut cursor = Value::Null;
        let mut reconstructed = String::new();
        let mut assistant_copies = 0;
        loop {
            let response = send(
                0,
                "history.page",
                json!({"session_id":id,"revision":opened["revision"],"cursor":cursor}),
            );
            assert!(serde_json::to_vec(&response).unwrap().len() <= 65_536);
            let page = &response["result"];
            assert!(serde_json::to_vec(page).unwrap().len() <= 32_768);
            for entry in page["entries"].as_array().unwrap() {
                if entry["kind"] == "user" {
                    reconstructed.push_str(entry["text"].as_str().unwrap());
                }
                if entry["kind"] == "assistant" {
                    assistant_copies += 1;
                    assert_eq!(entry["text"], "one copy");
                }
            }
            cursor = page["next_cursor"].clone();
            if cursor.is_null() {
                assert_eq!(page["complete"], true);
                break;
            }
        }
        assert_eq!(reconstructed, text);
        assert_eq!(assistant_copies, 1);
        assert!(send(0, "session.create", json!({})).get("result").is_some());
        assert_eq!(
            send(1, "session.open", json!({"session_id":id}))["result"]["durable"],
            true
        );
        assert_eq!(
            send(1, "shutdown", json!({}))["result"]["state"],
            "stopping"
        );
        // Drain through EOF so cleanup releases writer before another process opens.
        clients[1].1.read_to_end(&mut Vec::new()).unwrap();
        let (stdin, stdout) = &mut clients[2];
        stdin
            .write_all(&request("resume", "session.open", json!({"session_id":id})))
            .unwrap();
        assert_eq!(read_response(stdout)["result"]["durable"], true);
        stdin
            .write_all(&request(
                "lazy-gone",
                "session.open",
                json!({"session_id":lazy["session_id"]}),
            ))
            .unwrap();
        assert_eq!(read_response(stdout)["error"]["code"], "session_missing");
        for index in [0, 2] {
            let (stdin, stdout) = &mut clients[index];
            stdin
                .write_all(&request("bye", "shutdown", json!({})))
                .unwrap();
            assert_eq!(read_response(stdout)["result"]["state"], "stopping");
            stdout.read_to_end(&mut Vec::new()).unwrap();
        }
    });
    for child in [&mut owner, &mut follower, &mut restarted] {
        assert!(wait_bounded(child).success());
    }
    consumer.join().unwrap();
}

#[test]
fn concurrent_session_commands_reject_busy_and_shutdown_resolves_pending_operation() {
    let temp = tempfile::tempdir().unwrap();
    let mut child = launch(&temp);
    let mut stdin = child.stdin.take().unwrap();
    let stdout = child.stdout.take().unwrap();
    let consumer = thread::spawn(move || {
        let mut reader = BufReader::new(stdout);
        stdin
            .write_all(&request(
                "init",
                "initialize",
                json!({"required_capabilities":[]}),
            ))
            .unwrap();
        assert!(read_response(&mut reader).get("result").is_some());
        let commands = [
            request("create", "session.create", json!({})),
            request("overlap", "session.create", json!({})),
            request("bye", "shutdown", json!({})),
        ]
        .concat();
        stdin.write_all(&commands).unwrap();
        let frames = (0..3)
            .map(|_| read_response(&mut reader))
            .collect::<Vec<_>>();
        let response = |id| frames.iter().find(|f| f["id"] == id).unwrap();
        assert_eq!(response("overlap")["error"]["code"], "busy");
        assert_eq!(response("bye")["result"]["state"], "stopping");
        assert_eq!(response("create")["error"]["code"], "operation_cancelled");
        reader.read_to_end(&mut Vec::new()).unwrap();
    });
    assert!(wait_bounded(&mut child).success());
    consumer.join().unwrap();
    assert!(
        !std::fs::read_dir(temp.path().join("absent-home/sessions"))
            .unwrap()
            .any(|e| e
                .unwrap()
                .path()
                .extension()
                .is_some_and(|extension| extension == "jsonl"))
    );
}

mod local_agent_stdio {
    use super::*;
    mod conformance;
    mod interruption;
    mod traces;
    mod turns;
}
