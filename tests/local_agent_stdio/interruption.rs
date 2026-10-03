//! Actual pipe loss/pressure during provider execution, followed by explicit replay.
use super::{turns::*, *};
use std::{net::TcpListener, os::fd::AsRawFd, sync::mpsc};

struct PipePeer {
    child: Child,
    input: Option<std::process::ChildStdin>,
    output: Option<std::process::ChildStdout>,
}
impl PipePeer {
    fn new(temp: &tempfile::TempDir) -> Self {
        let mut child = launch(temp);
        Self {
            input: child.stdin.take(),
            output: child.stdout.take(),
            child,
        }
    }
    fn send(&mut self, id: &str, method: &str, params: Value) {
        self.input
            .as_mut()
            .unwrap()
            .write_all(&request(id, method, params))
            .unwrap();
    }
    fn next(&mut self) -> Value {
        let output = self.output.as_mut().unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut bytes = Vec::new();
        loop {
            assert!(Instant::now() < deadline, "bounded fixture response");
            let mut fd = libc::pollfd {
                fd: output.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one live stdout descriptor; poll only checks readiness.
            let ready = unsafe { libc::poll(&mut fd, 1, 20) };
            assert!(ready >= 0);
            if ready == 0 {
                continue;
            }
            let mut byte = [0];
            assert_eq!(output.read(&mut byte).unwrap(), 1);
            bytes.push(byte[0]);
            assert!(bytes.len() <= 65_536);
            if byte[0] == b'\n' {
                return serde_json::from_slice(&bytes).unwrap();
            }
        }
    }
}
impl Drop for PipePeer {
    fn drop(&mut self) {
        if self.child.try_wait().ok().flatten().is_none() {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}

#[test]
fn provider_eof_broken_output_and_stalled_reader_preserve_partial_replay_without_retry() {
    for loss in ["eof", "broken-output", "stalled-output"] {
        let temp = tempfile::tempdir().unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        settings(&temp, &listener);
        let (sent, received) = mpsc::sync_channel(1);
        let (release, wait) = mpsc::sync_channel(1);
        let server = thread::spawn(move || {
            let (mut stream, _) = receive_request(&listener);
            let text = if loss == "stalled-output" {
                "partial reply ".repeat(16_000)
            } else {
                "partial reply ".into()
            };
            let body = format!(
                "data: {}\n\n:{}\n\n",
                json!({"type":"response.output_text.delta","delta":text}),
                "padding".repeat(2400)
            );
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nTransfer-Encoding: chunked\r\n\r\n{:x}\r\n{body}\r\n",body.len()).unwrap();
            stream.flush().unwrap();
            sent.send(()).unwrap();
            wait.recv_timeout(Duration::from_secs(20)).unwrap();
            listener.set_nonblocking(true).unwrap();
            assert_eq!(
                listener.accept().unwrap_err().kind(),
                std::io::ErrorKind::WouldBlock,
                "resume must not execute another request"
            );
        });
        let mut peer = PipePeer::new(&temp);
        peer.send(
            "init",
            "initialize",
            json!({"required_capabilities":["turn.start","turn.cancel"]}),
        );
        assert!(peer.next().get("result").is_some());
        peer.send("create", "session.create", json!({}));
        let id = peer.next()["result"]["session_id"].clone();
        peer.send(
            "start",
            "turn.start",
            json!({"session_id":id,"prompt":"Retain partial reply after pipe loss."}),
        );
        let run = peer.next()["result"]["run_id"].clone();
        assert!(run.is_string());
        assert_eq!(peer.next()["event"], "input.persisted");
        received.recv_timeout(Duration::from_secs(5)).unwrap();
        if loss != "stalled-output" {
            assert_eq!(peer.next()["event"], "message.delta");
        }
        let started = Instant::now();
        match loss {
            "eof" => {
                peer.input.take();
            }
            "broken-output" => {
                peer.output.take();
            }
            _ => {
                // Keep stdout open but unread. Stop must still be admitted while output stalls.
                let history = temp
                    .path()
                    .join("absent-home/sessions")
                    .join(format!("{}.jsonl", id.as_str().unwrap()));
                let deadline = Instant::now() + Duration::from_secs(5);
                while std::fs::metadata(&history).unwrap().len() < 128 * 1024 {
                    assert!(
                        Instant::now() < deadline,
                        "provider must persist accepted text before Stop"
                    );
                    thread::sleep(Duration::from_millis(10));
                }
                peer.send("stop", "turn.cancel", json!({"session_id":id,"run_id":run}));
            }
        }
        let status = wait_bounded(&mut peer.child);
        assert!(started.elapsed() < Duration::from_secs(6));
        assert_eq!(status.success(), loss == "eof");
        let mut stderr = String::new();
        peer.child
            .stderr
            .take()
            .unwrap()
            .read_to_string(&mut stderr)
            .unwrap();
        assert!(stderr.is_empty(), "{loss}: {stderr}");
        if let Some(mut output) = peer.output.take() {
            let mut bytes = Vec::new();
            output.read_to_end(&mut bytes).unwrap();
            assert!(bytes.len() <= 32 * 65_536);
            if loss == "eof" {
                assert_eq!(bytes.last(), Some(&b'\n'));
            }
            let frames: Vec<Value> = bytes
                .split_inclusive(|byte| *byte == b'\n')
                .filter(|line| line.last() == Some(&b'\n'))
                .map(|line| {
                    assert!(line.len() < 65_536);
                    serde_json::from_slice(line).unwrap()
                })
                .collect();
            assert!(
                frames
                    .iter()
                    .filter(|f| f["event"] == "run.finished")
                    .count()
                    <= 1
            );
            if loss == "eof" {
                let terminal: Vec<_> = frames
                    .iter()
                    .filter(|f| f["event"] == "run.finished")
                    .collect();
                assert_eq!(terminal.len(), 1);
                assert_eq!(terminal[0]["data"]["outcome"], "cancelled");
                assert_eq!(terminal[0]["data"]["persistence"], "durable");
            }
        }
        let mut resumed = Client::new(&temp);
        assert!(
            resumed
                .send("initialize", json!({"required_capabilities":[]}))
                .get("result")
                .is_some()
        );
        let opened = resumed.send("session.open", json!({"session_id":id}))["result"].clone();
        assert_eq!(opened["durable"], true);
        let mut cursor = Value::Null;
        let mut entries = Vec::new();
        loop {
            let page = resumed.send(
                "history.page",
                json!({"session_id":id,"revision":opened["revision"],"cursor":cursor}),
            )["result"]
                .clone();
            entries.extend(page["entries"].as_array().unwrap().iter().cloned());
            cursor = page["next_cursor"].clone();
            if cursor.is_null() {
                break;
            }
        }
        assert_eq!(
            entries
                .iter()
                .filter(|entry| entry["kind"] == "user" && entry["part"] == 0)
                .count(),
            1
        );
        let assistant: Vec<_> = entries
            .iter()
            .filter(|entry| entry["kind"] == "assistant")
            .collect();
        assert!(!assistant.is_empty(), "{loss}");
        assert!(assistant.iter().all(|entry| entry["partial"] == true));
        assert!(
            assistant[0]["text"]
                .as_str()
                .unwrap()
                .starts_with("partial reply")
        );
        resumed.stop();
        release.send(()).unwrap();
        server.join().unwrap();
    }
}
