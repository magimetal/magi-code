//! Actual pipe client and local HTTP provider exercise the production runner.
use super::*;
use std::{
    collections::BTreeMap,
    net::{TcpListener, TcpStream},
    sync::mpsc,
};

pub(super) struct Client {
    child: Child,
    input: Option<std::process::ChildStdin>,
    frames: mpsc::Receiver<Value>,
    reader: Option<thread::JoinHandle<()>>,
    observed: Vec<Value>,
    trace: Vec<Value>,
    pub(super) trace_name: Option<&'static str>,
    sequence: usize,
}
impl Client {
    pub(super) fn new(temp: &tempfile::TempDir) -> Self {
        Self::from_child(launch(temp))
    }
    pub(super) fn from_child(mut child: Child) -> Self {
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (sender, frames) = mpsc::sync_channel(64);
        let reader = thread::spawn(move || {
            let mut reader = BufReader::new(output);
            loop {
                let mut line = Vec::new();
                if reader.read_until(b'\n', &mut line).unwrap() == 0 {
                    break;
                }
                assert!(line.len() <= 65_536);
                assert!(!line.contains(&0x1b));
                if sender.send(serde_json::from_slice(&line).unwrap()).is_err() {
                    break;
                }
            }
        });
        Self {
            child,
            input: Some(input),
            frames,
            reader: Some(reader),
            observed: Vec::new(),
            trace: Vec::new(),
            trace_name: None,
            sequence: 0,
        }
    }
    fn next(&mut self) -> Value {
        let frame = self
            .frames
            .recv_timeout(Duration::from_secs(10))
            .unwrap_or_else(|error| {
                panic!(
                    "bounded protocol delivery: {error:?}; observed: {:?}",
                    self.observed
                        .iter()
                        .map(|f| (&f["event"], &f["id"], &f["error"]))
                        .collect::<Vec<_>>()
                )
            });
        assert_eq!(frame["seq"], self.observed.len() + 1);
        self.observed.push(frame.clone());
        self.trace
            .push(json!({"direction":"backend", "frame":frame}));
        frame
    }
    pub(super) fn send(&mut self, method: &str, params: Value) -> Value {
        self.sequence += 1;
        let id = format!("r{}", self.sequence);
        let bytes = request(&id, method, params);
        self.input.as_mut().unwrap().write_all(&bytes).unwrap();
        self.trace.push(
            json!({"direction":"client", "frame":serde_json::from_slice::<Value>(&bytes).unwrap()}),
        );
        loop {
            let frame = self.next();
            if frame["id"] == id {
                return frame;
            }
        }
    }
    pub(super) fn event(&mut self, name: &str) -> Value {
        loop {
            let frame = self.next();
            if frame["event"] == name {
                return frame["data"].clone();
            }
        }
    }
    pub(super) fn initialize_create(&mut self) -> Value {
        assert!(
            self.send(
                "initialize",
                json!({"required_capabilities":["turn.start","turn.cancel","approval.answer"]})
            )
            .get("result")
            .is_some()
        );
        self.send("session.create", json!({}))["result"].clone()
    }
    pub(super) fn stop(mut self) -> Vec<Value> {
        assert!(self.send("shutdown", json!({})).get("result").is_some());
        self.finish()
    }
    pub(super) fn eof(mut self) -> Vec<Value> {
        self.input.take();
        self.finish()
    }
    fn finish(&mut self) -> Vec<Value> {
        assert!(wait_bounded(&mut self.child).success());
        self.reader.take().unwrap().join().unwrap();
        while let Ok(frame) = self.frames.try_recv() {
            assert_eq!(frame["seq"], self.observed.len() + 1);
            self.trace
                .push(json!({"direction":"backend", "frame":frame}));
            self.observed.push(frame);
        }
        let mut stderr = String::new();
        self.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert!(stderr.is_empty(), "{stderr}");
        if let Some(name) = self.trace_name {
            super::traces::save(name, &self.trace);
        }
        std::mem::take(&mut self.observed)
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
pub(super) fn settings(temp: &tempfile::TempDir, listener: &TcpListener) {
    let home = temp.path().join("absent-home");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(home.join("settings.json"), serde_json::to_vec(&json!({
        "providers":{"custom":{"fixture":{"label":"Synthetic", "base_url":format!("http://{}/v1",listener.local_addr().unwrap()), "use_responses_endpoint":false}}},
        "agent":{"model":{"provider":"fixture","model":"fixture-model"},"session_titles":{"enabled":false}},
        "capabilities":{"tools":{"code_mode":{"enabled":true}}},
    })).unwrap()).unwrap();
}
pub(super) fn receive_request(listener: &TcpListener) -> (TcpStream, Value) {
    receive_request_with_timeout(listener, Duration::from_secs(10))
}
pub(super) fn receive_request_with_timeout(
    listener: &TcpListener,
    timeout: Duration,
) -> (TcpStream, Value) {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + timeout;
    let mut stream = loop {
        match listener.accept() {
            Ok((stream, _)) => break stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(10));
            }
            Err(error) => panic!("{error}"),
        }
    };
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
    (stream, serde_json::from_slice(&bytes).unwrap())
}
pub(super) fn sse(stream: &mut TcpStream, deltas: Vec<Value>) {
    let body = deltas
        .into_iter()
        .map(|delta| format!("data: {delta}\n\n"))
        .collect::<String>()
        + "data: [DONE]\n\n";
    write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
}
pub(super) fn text_delta(text: &str, finish: Value) -> Value {
    json!({"choices":[{"index":0,"delta":{"content":text},"finish_reason":finish}]})
}

#[test]
fn streamed_code_mode_turn_durable_ack_reconciliation_history_and_independent_prompt() {
    let temp = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    settings(&temp, &listener);
    std::fs::write(
        temp.path().join("AGENTS.md"),
        "fixture workspace instruction",
    )
    .unwrap();
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for index in 0..3 {
            let (mut stream, request) = receive_request(&listener);
            requests.push(request);
            if index == 0 {
                let arguments = json!({"intent":"Persist one observable effect", "code":"return tools.call('write',{path:'effect.txt',content:'one effect'});"});
                sse(
                    &mut stream,
                    vec![
                        text_delta("Before tool. ", Value::Null),
                        json!({"choices":[{"index":0,"delta":{"tool_calls":[{"index":0,"id":"batch","type":"function","function":{"name":"code_mode","arguments":arguments.to_string()}}]},"finish_reason":"tool_calls"}]}),
                    ],
                );
            } else {
                // Secret split between live deltas must stay redacted in all projections.
                sse(
                    &mut stream,
                    vec![
                        json!({"choices":[{"delta":{"reasoning_content":"PRIVATE_CHAIN"}}]}),
                        json!({"type":"response.output_text.delta","delta":"After tool. sk-"}),
                        json!({"type":"response.output_text.delta","delta":"abcdefghijklmnopqrstuvwxyz1234567890 done."}),
                        json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]}),
                        json!({"choices":[],"usage":{"prompt_tokens":100,"completion_tokens":20,"total_tokens":120}}),
                    ],
                );
            }
        }
        requests
    });
    let mut client = Client::new(&temp);
    client.trace_name = Some("tool-turn");
    let session = client.initialize_create();
    let id = session["session_id"].clone();
    assert_eq!(session["durable"], false);
    let start = client.send(
        "turn.start",
        json!({"session_id":id,"prompt":"Execute the fixture tool, then answer."}),
    );
    assert_eq!(start["result"]["accepted"], true);
    let run_id = start["result"]["run_id"].clone();
    let persisted = client.event("input.persisted");
    assert_eq!(persisted["durable"], true);
    assert_eq!(persisted["run_id"], run_id);
    let finished = client.event("run.finished");
    assert_eq!(finished["outcome"], "completed");
    assert_eq!(finished["persistence"], "durable");
    assert!(finished["error_code"].is_null());
    let mut messages = BTreeMap::new();
    for frame in &client.observed {
        if frame["event"] == "message.reconcile" && frame["data"]["partial"] == false {
            messages.insert(
                frame["data"]["message_id"].as_str().unwrap().to_owned(),
                frame["data"]["text"].as_str().unwrap().to_owned(),
            );
        }
    }
    assert_eq!(messages.len(), 2);
    assert!(messages.values().any(|t| t == "Before tool. "));
    assert!(
        messages
            .values()
            .any(|t| t.contains("After tool. <redacted> done."))
    );
    assert_eq!(
        std::fs::read_to_string(temp.path().join("effect.txt")).unwrap(),
        "one effect"
    );
    let history = client.send(
        "history.page",
        json!({"session_id":id,"revision":finished["revision"],"cursor":null}),
    )["result"]
        .clone();
    assert_eq!(history["complete"], true);
    assert!(!history.to_string().contains("PRIVATE_CHAIN"));
    assert!(
        !history
            .to_string()
            .contains("sk-abcdefghijklmnopqrstuvwxyz")
    );
    assert_eq!(
        history["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|e| e["kind"] == "assistant")
            .count(),
        2
    );
    assert_eq!(
        client.send("turn.cancel", json!({"session_id":id,"run_id":run_id}))["error"]["code"],
        "stale_run"
    );
    assert_eq!(
        client.send(
            "approval.answer",
            json!({"session_id":id,"run_id":run_id,"approval_id":"old","allow":true})
        )["error"]["code"],
        "stale_approval"
    );
    assert!(
        client
            .send(
                "turn.start",
                json!({"session_id":id,"prompt":"Independent next prompt."})
            )
            .get("result")
            .is_some()
    );
    assert_eq!(client.event("run.finished")["outcome"], "completed");
    let frames = client.stop();
    assert!(
        !serde_json::to_string(&frames)
            .unwrap()
            .contains("PRIVATE_CHAIN")
    );
    assert!(
        !serde_json::to_string(&frames)
            .unwrap()
            .contains("sk-abcdefghijklmnopqrstuvwxyz")
    );
    let requests = server.join().unwrap();
    assert_eq!(requests.len(), 3);
    assert!(
        requests[0]
            .to_string()
            .contains("fixture workspace instruction")
    );
    assert!(requests[1].to_string().contains("code_mode"));
    let stored = std::fs::read_to_string(
        temp.path()
            .join("absent-home/sessions")
            .join(format!("{}.jsonl", id.as_str().unwrap())),
    )
    .unwrap();
    assert!(stored.contains("session_usage"));
    let mut resumed = Client::new(&temp);
    resumed.trace_name = Some("resume-history");
    assert!(
        resumed
            .send("initialize", json!({"required_capabilities":[]}))
            .get("result")
            .is_some()
    );
    let opened = resumed.send("session.open", json!({"session_id":id}))["result"].clone();
    assert_eq!(opened["durable"], true);
    let history = resumed.send(
        "history.page",
        json!({"session_id":id,"revision":opened["revision"]}),
    );
    assert!(history.get("result").is_some());
    assert!(!history.to_string().contains("PRIVATE_CHAIN"));
    assert!(
        !history
            .to_string()
            .contains("sk-abcdefghijklmnopqrstuvwxyz")
    );
    resumed.stop();
}

#[test]
fn stop_during_provider_preserves_partial_history_and_rejects_overlap() {
    let temp = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    settings(&temp, &listener);
    let (release, wait) = mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        let (mut stream, _) = receive_request(&listener);
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
        let body = format!(
            "data: {}\n\n:{}\n\n",
            json!({"type":"response.output_text.delta", "delta":"partial reply "}),
            "padding".repeat(2400)
        );
        write!(stream, "{:x}\r\n{body}\r\n", body.len()).unwrap();
        stream.flush().unwrap();
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
    });
    let mut client = Client::new(&temp);
    client.trace_name = Some("cancelled-turn");
    let session = client.initialize_create();
    let id = session["session_id"].clone();
    let started = client.send(
        "turn.start",
        json!({"session_id":id,"prompt":"Wait for Stop."}),
    );
    let run_id = started["result"]["run_id"].clone();
    client.event("message.delta");
    assert_eq!(
        client.send("session.create", json!({}))["error"]["code"],
        "busy"
    );
    assert_eq!(
        client.send("turn.start", json!({"session_id":id,"prompt":"overlap"}))["error"]["code"],
        "busy"
    );
    assert_eq!(
        client.send("status", json!({}))["result"]["state"],
        "running"
    );
    assert_eq!(
        client.send("turn.cancel", json!({"session_id":id,"run_id":run_id}))["result"]["cancellation_requested"],
        true
    );
    let finished = client.event("run.finished");
    assert_eq!(finished["outcome"], "cancelled");
    assert_eq!(finished["persistence"], "durable");
    let page = client.send(
        "history.page",
        json!({"session_id":id,"revision":finished["revision"]}),
    )["result"]
        .clone();
    assert!(
        page["entries"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "assistant"
                && e["partial"] == true
                && e["text"] == "partial reply ")
    );
    release.send(()).unwrap();
    server.join().unwrap();
    client.stop();
}

#[test]
fn required_input_append_failure_does_not_acknowledge_or_contact_provider() {
    use std::os::unix::fs::PermissionsExt;
    let temp = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    settings(&temp, &listener);
    let mut client = Client::new(&temp);
    let session = client.initialize_create();
    let root = temp.path().join("absent-home/sessions");
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o500)).unwrap();
    assert!(
        client
            .send(
                "turn.start",
                json!({"session_id":session["session_id"],"prompt":"Never sent."})
            )
            .get("result")
            .is_some()
    );
    let finished = client.event("run.finished");
    std::fs::set_permissions(&root, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(finished["outcome"], "failed");
    assert_eq!(finished["persistence"], "not_started");
    assert_eq!(finished["error_code"], "persistence_failed");
    assert!(
        !client
            .observed
            .iter()
            .any(|f| f["event"] == "input.persisted")
    );
    listener.set_nonblocking(true).unwrap();
    assert_eq!(
        listener.accept().unwrap_err().kind(),
        std::io::ErrorKind::WouldBlock
    );
    client.stop();
}

#[test]
fn displayed_completion_with_later_append_failure_reports_degraded_not_durable() {
    let temp = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    settings(&temp, &listener);
    let (release, wait) = mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        let (mut stream, _) = receive_request(&listener);
        write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n").unwrap();
        let first = format!(
            "data: {}\n\n:{}\n\n",
            json!({"type":"response.output_text.delta","delta":"visible reply "}),
            "padding".repeat(2400)
        );
        write!(stream, "{:x}\r\n{first}\r\n", first.len()).unwrap();
        stream.flush().unwrap();
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
        let last = format!(
            "data: {}\n\ndata: [DONE]\n\n",
            json!({"choices":[{"index":0,"delta":{},"finish_reason":"stop"}]})
        );
        write!(stream, "{:x}\r\n{last}\r\n0\r\n\r\n", last.len()).unwrap();
    });
    let mut client = Client::new(&temp);
    client.trace_name = Some("degraded-turn");
    let session = client.initialize_create();
    assert!(
        client
            .send(
                "turn.start",
                json!({"session_id":session["session_id"],"prompt":"Wait for filesystem failure."})
            )
            .get("result")
            .is_some()
    );
    client.event("message.delta");
    let path = temp
        .path()
        .join("absent-home/sessions")
        .join(format!("{}.jsonl", session["session_id"].as_str().unwrap()));
    std::fs::rename(&path, path.with_extension("retained")).unwrap();
    std::fs::create_dir(&path).unwrap();
    release.send(()).unwrap();
    let finished = client.event("run.finished");
    assert_eq!(finished["outcome"], "completed");
    assert_eq!(finished["persistence"], "degraded");
    assert!(finished["revision"].is_null());
    assert!(
        client
            .observed
            .iter()
            .any(|f| f["event"] == "message.reconcile" && f["data"]["text"] == "visible reply ")
    );
    client.stop();
    server.join().unwrap();
}

#[test]
fn shutdown_during_stalled_provider_cancels_and_drains_terminal_within_bound() {
    let temp = tempfile::tempdir().unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    settings(&temp, &listener);
    let (accepted, requested) = mpsc::sync_channel(1);
    let (release, wait) = mpsc::sync_channel(1);
    let server = thread::spawn(move || {
        let (_stream, _) = receive_request(&listener);
        accepted.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(10)).unwrap();
    });
    let mut client = Client::new(&temp);
    let session = client.initialize_create();
    assert!(
        client
            .send(
                "turn.start",
                json!({"session_id":session["session_id"],"prompt":"Wait for shutdown."})
            )
            .get("result")
            .is_some()
    );
    client.event("input.persisted");
    requested.recv_timeout(Duration::from_secs(5)).unwrap();
    let started = Instant::now();
    let frames = client.stop();
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(
        frames
            .iter()
            .filter(|f| f["event"] == "run.finished")
            .count(),
        1
    );
    assert_eq!(
        frames
            .iter()
            .find(|f| f["event"] == "run.finished")
            .unwrap()["data"]["outcome"],
        "cancelled"
    );
    release.send(()).unwrap();
    server.join().unwrap();
}
