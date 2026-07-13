use std::{
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    process::Command,
    thread,
    time::{Duration, Instant},
};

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
        "Local CLI coding agent MVP foundation",
        "Usage: magi-code [OPTIONS] [PROMPT]...",
        "--update",
        "--print",
        "--tui",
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
fn print_mode_streams_and_persists_session_with_local_provider() {
    let temp = tempfile::TempDir::new().expect("tempdir");
    let workdir = temp.path().join("workdir");
    let mc_home = temp.path().join("mc-home");
    fs::create_dir_all(&workdir).expect("create workdir");
    fs::create_dir_all(&mc_home).expect("create mc home");
    fs::write(workdir.join("fixture.txt"), "fixture contents\n").expect("write fixture");

    let server = start_local_sse_server();
    let settings = serde_json::json!({
        "provider": "local-fixture",
        "model": "smoke-model",
        "custom_providers": {
            "local-fixture": {
                "label": "Local Fixture",
                "base_url": server.base_url,
            }
        }
    });
    fs::write(
        mc_home.join("settings.json"),
        serde_json::to_string_pretty(&settings).expect("settings json"),
    )
    .expect("write settings");

    let output = Command::new(env!("CARGO_BIN_EXE_magi-code"))
        .current_dir(&workdir)
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["--print", "read fixture"])
        .output()
        .expect("failed to run magi-code --print");
    server.join();

    assert!(output.status.success(), "status: {}", output.status);
    assert!(
        output.stderr.is_empty(),
        "stderr should be empty for local print smoke: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).expect("print output should be utf-8");
    assert!(stdout.contains("STATUS: success"), "stdout: {stdout}");
    assert!(stdout.contains("PATHS: fixture.txt"), "stdout: {stdout}");
    assert!(
        stdout.contains("OUTPUT:\n--- FILE: fixture.txt ---\n["),
        "stdout: {stdout}"
    );
    assert!(stdout.contains("\n1:fixture contents"), "stdout: {stdout}");
    assert!(stdout.contains("SMOKE_DONE"), "stdout: {stdout}");
    let tool_index = stdout
        .find("OUTPUT:\n--- FILE: fixture.txt ---\n[")
        .unwrap();
    let assistant_index = stdout.find("SMOKE_DONE").unwrap();
    assert!(tool_index < assistant_index, "stdout: {stdout}");

    let session_files = fs::read_dir(mc_home.join("sessions"))
        .expect("read sessions dir")
        .map(|entry| entry.expect("session dir entry").path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "jsonl")
        })
        .collect::<Vec<_>>();
    assert_eq!(session_files.len(), 1, "sessions: {session_files:?}");
    let session_text = fs::read_to_string(&session_files[0]).expect("read session jsonl");
    let events = session_text
        .lines()
        .map(|line| serde_json::from_str::<serde_json::Value>(line).expect("valid session event"))
        .collect::<Vec<_>>();
    let event_types = events
        .iter()
        .map(|event| event["event_type"].as_str().expect("event_type"))
        .collect::<Vec<_>>();
    let user_index = event_types
        .iter()
        .position(|event_type| *event_type == "user_input")
        .expect("user_input event");
    let chunk_index = event_types
        .iter()
        .position(|event_type| *event_type == "assistant_chunk")
        .expect("assistant_chunk event");
    let output_index = event_types
        .iter()
        .position(|event_type| *event_type == "assistant_output")
        .expect("assistant_output event");
    assert!(
        user_index < chunk_index && chunk_index < output_index,
        "event order: {event_types:?}"
    );
    assert_eq!(events[user_index]["payload"]["text"], "read fixture");
    assert_eq!(events[chunk_index]["payload"]["text"], "SMOKE_DONE");
    assert_eq!(events[output_index]["payload"]["text"], "SMOKE_DONE");
    assert!(
        event_types.contains(&"tool_call"),
        "event order: {event_types:?}"
    );
    assert!(
        event_types.contains(&"tool_result"),
        "event order: {event_types:?}"
    );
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
        .set_read_timeout(Some(Duration::from_secs(2)))
        .expect("set request read timeout");
    let mut bytes = Vec::new();
    let mut buffer = [0_u8; 4096];
    let mut body_start = None;
    let mut content_length = 0_usize;

    loop {
        let read = stream
            .read(&mut buffer)
            .expect("read local provider request");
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

fn final_answer_sse() -> String {
    format!(
        "data: {}\n\ndata: [DONE]\n\n",
        serde_json::json!({"choices": [{"delta": {"content": "SMOKE_DONE"}}]})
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
    let settings = serde_json::json!({
        "mcp_servers": {
            "mock": {
                "type": "stdio",
                "command": "sh",
                "args": [mock],
                "env": {},
                "enabled": true,
                "timeout": 2
            },
            "off": {
                "type": "stdio",
                "command": "sh",
                "args": ["unused"],
                "enabled": false
            }
        }
    });
    fs::write(
        mc_home.join("settings.json"),
        serde_json::to_string_pretty(&settings).expect("settings json"),
    )
    .expect("write settings");

    let list = Command::new(env!("CARGO_BIN_EXE_magi-code"))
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
        .env_clear()
        .env("MC_HOME", &mc_home)
        .args(["mcp", "test", "nonexistent"])
        .output()
        .expect("run mcp test nonexistent");

    assert!(!output.status.success(), "status should fail");
    let stderr = String::from_utf8(output.stderr).expect("stderr utf8");
    assert!(stderr.contains("nonexistent"), "{stderr}");
}
