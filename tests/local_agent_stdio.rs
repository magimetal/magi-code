#![cfg(unix)]

use serde_json::{Value, json};
use std::{
    io::{Read, Write},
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
    Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .args(["serve", "--stdio"])
        .env_clear()
        .env("MC_HOME", temp.path().join("absent-home"))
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
    let writer = thread::spawn(move || {
        let _ = stdin.write_all(&input);
    });
    let mut stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        stdout.read_to_end(&mut output).unwrap();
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
        !temp.path().join("absent-home").exists(),
        "B1 must not create state"
    );
    (status, frames, stderr)
}

#[test]
fn handshake_preflights_capabilities_then_status_and_shutdown_without_runtime() {
    let mut input = request("early", "status", json!({}));
    input.extend(request(
        "unsupported",
        "initialize",
        json!({"required_capabilities": ["turn.start"]}),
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
        json!(["initialize", "status", "shutdown"])
    );
    assert_eq!(frames[3]["result"]["readiness"], "runtime_unavailable");
    assert!(frames[3]["result"]["provider"].is_null());
    assert_eq!(frames[4]["error"]["code"], "duplicate_id");
    assert_eq!(frames[5]["error"]["code"], "unsupported_method");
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
