#![cfg(any(target_os = "macos", target_os = "linux"))]

#[path = "support/application_callback_process.rs"]
mod application_callback_process;

use serde_json::{Value, json};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::unix::{
        fs::{PermissionsExt, symlink},
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Output},
    time::Duration,
};
use tempfile::TempDir;

struct Fixture {
    temp: TempDir,
    workspace: PathBuf,
    root: PathBuf,
    executable: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let temp = TempDir::new().unwrap();
        let workspace = temp.path().join("workspace");
        let root = temp.path().join("state");
        fs::create_dir(&workspace).unwrap();
        fs::create_dir(&root).unwrap();
        let executable = temp
            .path()
            .canonicalize()
            .unwrap()
            .join("magi-code-immutable-test");
        fs::copy(env!("CARGO_BIN_EXE_magi-code"), &executable).unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o555)).unwrap();
        Self {
            temp,
            workspace,
            root,
            executable,
        }
    }
    fn command(&self, action: &str, workspace: &Path, root: &Path) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_magi-code"));
        command
            .env_clear()
            .env("HOME", self.temp.path())
            .env("MC_HOME", root)
            .arg("daemon")
            .arg(action)
            .arg("--workspace")
            .arg(workspace)
            .arg("--state-root")
            .arg(root);
        if action == "start-or-connect" {
            command.arg("--executable").arg(&self.executable);
        }
        command
    }
    fn run(&self, action: &str, workspace: &Path, root: &Path) -> Value {
        let output = self.command(action, workspace, root).output().unwrap();
        parse_success(output)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.command("stop", &self.workspace, &self.root).output();
    }
}
fn parse_success(output: Output) -> Value {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    serde_json::from_slice(&output.stdout).unwrap()
}
fn hello(
    socket: &Path,
    context: &Value,
    version: &str,
    action: &str,
) -> (BufReader<UnixStream>, Value) {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    writeln!(stream, "{}", json!({"version":version,"workspace":context["workspace"],"state_root":context["state_root"],"action":action})).unwrap();
    let mut reader = BufReader::new(stream);
    let reply = read_record(&mut reader);
    (reader, reply)
}

#[test]
fn aliases_long_paths_roots_and_concurrent_launchers() {
    let mut fixture = Fixture::new();
    for index in 0..8 {
        fixture.workspace = fixture.workspace.join(format!(
            "long-workspace-component-{index}-abcdefghijklmnopqrstuvwxyz"
        ));
    }
    fs::create_dir_all(&fixture.workspace).unwrap();
    let alias = fixture.temp.path().join("alias");
    symlink(&fixture.workspace, &alias).unwrap();
    let first = fixture
        .command("start-or-connect", &fixture.workspace, &fixture.root)
        .spawn()
        .unwrap();
    let second = fixture
        .command("start-or-connect", &alias, &fixture.root)
        .output()
        .unwrap();
    assert!(first.wait_with_output().unwrap().status.success());
    let second = parse_success(second);
    let status = fixture.run("status", &fixture.workspace, &fixture.root);
    assert_eq!(status["socket"], second["socket"]);
    assert_eq!(
        status["workspace"],
        json!(fixture.workspace.canonicalize().unwrap())
    );
    let socket = Path::new(status["socket"].as_str().unwrap());
    assert!(socket.as_os_str().len() < 104);
    assert_eq!(
        fs::metadata(socket).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(socket.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );
    let other_root = fixture.temp.path().join("other-state");
    let other = fixture.run("start-or-connect", &alias, &other_root);
    assert_ne!(status["socket"], other["socket"]);
    fixture.run("stop", &alias, &other_root);
    let (_, incompatible) = hello(socket, &status, "invented-incompatible-version", "stop");
    assert_eq!(incompatible["status"], "incompatible");
    assert_eq!(
        fixture.run("status", &alias, &fixture.root)["status"],
        "ready"
    );
    let (client, ready) = hello(socket, &status, env!("CARGO_PKG_VERSION"), "connect");
    assert_eq!(ready["status"], "ready");
    // Give connection admission time to complete before asking for idle stop.
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        !fixture
            .command("stop", &alias, &fixture.root)
            .output()
            .unwrap()
            .status
            .success()
    );
    drop(client);
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        fixture.run("stop", &alias, &fixture.root)["status"],
        "stopped"
    );
    std::thread::sleep(Duration::from_millis(100));
    assert!(
        socket.with_extension("lock").exists(),
        "lifetime lock inode must survive shutdown"
    );
}

#[test]
fn stale_socket_is_recovered_but_symlink_and_wrong_mode_are_rejected() {
    let fixture = Fixture::new();
    let status = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = PathBuf::from(status["socket"].as_str().unwrap());
    fixture.run("stop", &fixture.workspace, &fixture.root);
    for _ in 0..100 {
        if !socket.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let listener = UnixListener::bind(&socket).unwrap();
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
    drop(listener);
    fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    fixture.run("stop", &fixture.workspace, &fixture.root);
    for _ in 0..100 {
        if !socket.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let target = fixture.temp.path().join("never-delete");
    fs::write(&target, "synthetic sentinel").unwrap();
    symlink(&target, &socket).unwrap();
    assert!(
        !fixture
            .command("start-or-connect", &fixture.workspace, &fixture.root)
            .output()
            .unwrap()
            .status
            .success()
    );
    assert_eq!(fs::read_to_string(&target).unwrap(), "synthetic sentinel");
    fs::remove_file(&socket).unwrap();
    let listener = UnixListener::bind(&socket).unwrap();
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o666)).unwrap();
    assert!(
        !fixture
            .command("status", &fixture.workspace, &fixture.root)
            .output()
            .unwrap()
            .status
            .success()
    );
    drop(listener);
    fs::remove_file(socket).unwrap();
}

fn read_record(reader: &mut BufReader<UnixStream>) -> Value {
    let mut line = String::new();
    assert!(reader.read_line(&mut line).unwrap() > 0);
    assert_ne!(line, "\n", "JSONL transport emitted an empty record");
    serde_json::from_str(&line).unwrap()
}

fn protocol_request(
    stream: &mut BufReader<UnixStream>,
    context: &Value,
    method: &str,
    operation: Option<&str>,
) -> Value {
    protocol_request_with_payload(
        stream,
        context,
        method,
        operation,
        if method == "initialize" {
            json!({"supported_protocol_versions":[2]})
        } else {
            json!({})
        },
    )
}

fn protocol_request_with_payload(
    stream: &mut BufReader<UnixStream>,
    context: &Value,
    method: &str,
    operation: Option<&str>,
    payload: Value,
) -> Value {
    writeln!(
        stream.get_mut(),
        "{}",
        json!({"protocol_version":2,"kind":"request","request_id":"same-id",
        "instance_id":context["instance_id"],"connection_id":context["connection_id"],
        "session_id":null,"operation_id":operation,"control":null,"method":method,
        "payload":payload})
    )
    .unwrap();
    loop {
        let response = read_record(stream);
        if response["kind"] == "response" {
            assert!(response["error"].is_null(), "{response}");
            return response;
        }
    }
}

#[test]
fn wire_v2_preflight_rejects_legacy_before_session_mutation_and_allows_recovery() {
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut stream, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    for (version, method, payload, operation, expected) in [
        (
            1,
            "initialize",
            json!({"supported_protocol_versions":[1]}),
            Value::Null,
            "unsupported_version",
        ),
        (
            2,
            "initialize",
            json!({"supported_protocol_versions":[1]}),
            Value::Null,
            "unsupported_version",
        ),
        (
            2,
            "initialize",
            json!({"supported_protocol_versions":[2],"future":true}),
            Value::Null,
            "invalid_payload",
        ),
        (
            2,
            "session.create",
            json!({}),
            json!("must-not-run"),
            "not_initialized",
        ),
    ] {
        writeln!(
            stream.get_mut(),
            "{}",
            json!({"protocol_version":version,"kind":"request",
            "request_id":"preflight","instance_id":null,"connection_id":null,"session_id":null,
            "operation_id":operation,"control":null,"method":method,"payload":payload})
        )
        .unwrap();
        let rejected = read_record(&mut stream);
        assert_eq!(rejected["protocol_version"], 2);
        assert_eq!(rejected["request_id"], "preflight");
        assert_eq!(rejected["error"]["code"], expected, "{rejected}");
        assert!(rejected["payload"].is_null());
    }
    let initialized = protocol_request(&mut stream, &Value::Null, "initialize", None);
    assert_eq!(
        initialized["payload"]["capabilities"]["protocol_versions"],
        json!([2])
    );
    assert_eq!(
        initialized["payload"]["capabilities"]["transports"],
        json!(["unix"])
    );
    let sessions = protocol_request(&mut stream, &initialized, "session.list", None);
    assert_eq!(sessions["payload"]["sessions"], json!([]));
}

#[test]
fn independent_clients_create_sessions_and_release_correlation_after_delivery() {
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut first, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let (mut second, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let first_context = protocol_request(&mut first, &Value::Null, "initialize", None);
    let second_context = protocol_request(&mut second, &Value::Null, "initialize", None);
    assert_ne!(
        first_context["connection_id"],
        second_context["connection_id"]
    );
    assert_eq!(first_context["instance_id"], second_context["instance_id"]);
    let first_session = protocol_request(
        &mut first,
        &first_context,
        "session.create",
        Some("first-operation"),
    );
    let second_session = protocol_request(
        &mut second,
        &second_context,
        "session.create",
        Some("second-operation"),
    );
    assert_ne!(
        first_session["payload"]["session_id"],
        second_session["payload"]["session_id"]
    );
    assert!(first_session["payload"]["session_id"].is_string());
    // Keep one reader across responses: discarded read-ahead used to hide extra newlines.
    for _ in 0..3 {
        protocol_request(&mut first, &first_context, "status", None);
        protocol_request(&mut second, &second_context, "status", None);
    }
    drop(first);
    drop(second);
    std::thread::sleep(Duration::from_millis(100));
}

#[test]
fn idle_socket_controller_holds_lease_until_disconnect() {
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut first, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let (mut second, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let first_context = protocol_request(&mut first, &Value::Null, "initialize", None);
    let second_context = protocol_request(&mut second, &Value::Null, "initialize", None);
    let created = protocol_request(&mut first, &first_context, "session.create", Some("create"));
    let session = &created["payload"]["session_id"];
    let claim = |stream: &mut BufReader<UnixStream>, client: &Value| {
        writeln!(
            stream.get_mut(),
            "{}",
            json!({
                "protocol_version":2,"kind":"request","request_id":"claim",
                "instance_id":client["instance_id"],"connection_id":client["connection_id"],
                "session_id":session,"operation_id":uuid::Uuid::new_v4().to_string(),
                "control":null,"method":"session.claim","payload":{}
            })
        )
        .unwrap();
        read_record(stream)
    };
    let claimed = claim(&mut first, &first_context);
    assert!(claimed["error"].is_null(), "{claimed}");
    assert_eq!(claimed["payload"]["snapshot"]["phase"], "idle");
    let listed = protocol_request(&mut second, &second_context, "session.list", None);
    assert_eq!(
        listed["payload"]["sessions"][0]["ownership_hint"],
        "daemon-owned"
    );
    let blocked = claim(&mut second, &second_context);
    assert_eq!(blocked["error"]["code"], "session_controlled", "{blocked}");
    drop(first);
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let handed_off = claim(&mut second, &second_context);
        if handed_off["error"].is_null() {
            assert_eq!(handed_off["payload"]["snapshot"]["phase"], "idle");
            break;
        }
        assert_eq!(
            handed_off["error"]["code"], "session_controlled",
            "{handed_off}"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "lease was not released"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
#[ignore = "subprocess helper, invoked by frontend_process_death_does_not_stop_daemon"]
fn frontend_process_helper() {
    let context: Value =
        serde_json::from_str(&std::env::var("TEST_DAEMON_CONTEXT").unwrap()).unwrap();
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut stream, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    protocol_request(&mut stream, &Value::Null, "initialize", None);
    fs::write(std::env::var_os("TEST_FRONTEND_READY").unwrap(), "ready").unwrap();
    std::thread::sleep(Duration::from_secs(30));
}

#[test]
fn frontend_process_death_does_not_stop_daemon() {
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let marker = fixture.temp.path().join("frontend-ready");
    let mut frontend = Command::new(std::env::current_exe().unwrap())
        .args(["--ignored", "--exact", "frontend_process_helper"])
        .env_clear()
        .env("TEST_DAEMON_CONTEXT", context.to_string())
        .env("TEST_FRONTEND_READY", &marker)
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    for _ in 0..200 {
        if marker.exists() {
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let ready = marker.exists();
    frontend.kill().unwrap();
    frontend.wait().unwrap();
    assert!(ready, "frontend failed to initialize");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(
        fixture.run("status", &fixture.workspace, &fixture.root)["status"],
        "ready"
    );
    assert_eq!(
        fixture.run("stop", &fixture.workspace, &fixture.root)["status"],
        "stopped"
    );
}

#[test]
fn descriptor_exhaustion_preserves_existing_client_and_recovers_accepts() {
    let fixture = Fixture::new();
    let mut launcher = fixture.command("start-or-connect", &fixture.workspace, &fixture.root);
    // SAFETY: the post-fork hook only calls async-signal-safe setrlimit; no shared
    // state, allocation or locks. The daemon inherits this subprocess-only limit.
    unsafe {
        launcher.pre_exec(|| {
            let limit = libc::rlimit {
                rlim_cur: 32,
                rlim_max: 32,
            };
            if libc::setrlimit(libc::RLIMIT_NOFILE, &limit) != 0 {
                return Err(std::io::Error::last_os_error());
            }
            Ok(())
        });
    }
    let context = parse_success(launcher.output().unwrap());
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut client, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let initialized = protocol_request(&mut client, &Value::Null, "initialize", None);
    // More sockets than the child descriptor limit, below the listen backlog.
    // Incomplete handshakes retain accepted descriptors until timeout or EOF.
    let pending: Vec<_> = (0..32)
        .map(|_| UnixStream::connect(socket).unwrap())
        .collect();
    std::thread::sleep(Duration::from_millis(400));
    protocol_request(&mut client, &initialized, "session.active", None);
    drop(pending);
    // Existing initialized connection and instance must survive, not restart.
    let (mut reconnected, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let after = protocol_request(&mut reconnected, &Value::Null, "initialize", None);
    assert_eq!(initialized["instance_id"], after["instance_id"]);
    protocol_request(&mut client, &initialized, "status", None);
}

struct TestChild(std::process::Child);
impl Drop for TestChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn crashed_daemon_recovers_durable_sessions_without_replaying_operations() {
    let fixture = Fixture::new();
    let mut daemon = TestChild(
        fixture
            .command("foreground", &fixture.workspace, &fixture.root)
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap(),
    );
    let deadline = std::time::Instant::now() + Duration::from_secs(15);
    let context = loop {
        let output = fixture
            .command("status", &fixture.workspace, &fixture.root)
            .output()
            .unwrap();
        if output.status.success() {
            break parse_success(output);
        }
        assert!(
            daemon.0.try_wait().unwrap().is_none(),
            "daemon exited before readiness"
        );
        assert!(
            std::time::Instant::now() < deadline,
            "daemon did not become ready"
        );
        std::thread::sleep(Duration::from_millis(10));
    };
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut client, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let before = protocol_request(&mut client, &Value::Null, "initialize", None);
    let created = protocol_request(
        &mut client,
        &before,
        "session.create",
        Some("durable-create"),
    );
    let session = created["payload"]["session_id"].clone();
    assert!(session.is_string());
    let lookup =
        json!({"target_instance_id":before["instance_id"],"operation_id":"durable-create"});
    let completed = protocol_request_with_payload(
        &mut client,
        &before,
        "operation.lookup",
        None,
        lookup.clone(),
    );
    assert_eq!(completed["payload"]["state"], "terminal");

    daemon.0.kill().unwrap();
    assert!(!daemon.0.wait().unwrap().success());
    drop(client);
    assert!(
        socket.exists(),
        "crash must leave a stale endpoint to recover"
    );
    let restarted = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    assert_eq!(restarted["socket"], context["socket"]);
    let (mut client, _) = hello(socket, &restarted, env!("CARGO_PKG_VERSION"), "connect");
    let after = protocol_request(&mut client, &Value::Null, "initialize", None);
    assert_ne!(before["instance_id"], after["instance_id"]);
    let outcome =
        protocol_request_with_payload(&mut client, &after, "operation.lookup", None, lookup);
    assert_eq!(outcome["payload"]["state"], "unknown");
    let active = protocol_request(&mut client, &after, "session.active", None);
    assert_eq!(active["payload"]["sessions"], json!([]));
    let listed = protocol_request(&mut client, &after, "session.list", None);
    let sessions = listed["payload"]["sessions"].as_array().unwrap();
    assert_eq!(
        sessions.len(),
        1,
        "recovery must not repeat session creation"
    );
    assert_eq!(sessions[0]["session_id"], session);
}

#[test]
fn busy_daemon_is_reused_and_incompatible_stop_cannot_replace_it() {
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut client, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let before = protocol_request(&mut client, &Value::Null, "initialize", None);
    // Initialization acknowledges admission; no sleep is needed to establish busy state.
    assert_eq!(
        hello(socket, &context, env!("CARGO_PKG_VERSION"), "stop").1["status"],
        "busy"
    );
    let reused = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    assert_eq!(reused["socket"], context["socket"]);
    assert_eq!(
        hello(socket, &context, "incompatible-upgrade", "stop").1["status"],
        "incompatible"
    );
    let (mut other, _) = hello(socket, &reused, env!("CARGO_PKG_VERSION"), "connect");
    let after = protocol_request(&mut other, &Value::Null, "initialize", None);
    assert_eq!(before["instance_id"], after["instance_id"]);
    protocol_request(&mut client, &before, "session.create", Some("still-usable"));
}

#[test]
fn stalled_handshake_expires_without_blocking_other_clients() {
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut client, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let before = protocol_request(&mut client, &Value::Null, "initialize", None);
    let mut stalled = UnixStream::connect(socket).unwrap();
    stalled
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    stalled.write_all(b"{\"version\":").unwrap();
    protocol_request(&mut client, &before, "session.create", Some("during-stall"));
    let mut byte = [0];
    match stalled.read(&mut byte) {
        Ok(0) => {}
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
        result => panic!("stalled handshake was not disconnected: {result:?}"),
    }
    let (mut reconnected, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let after = protocol_request(&mut reconnected, &Value::Null, "initialize", None);
    assert_eq!(before["instance_id"], after["instance_id"]);
    protocol_request(&mut client, &before, "session.active", None);
}

fn stop_when_idle(context: &Value) {
    let socket = Path::new(context["socket"].as_str().unwrap());
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    loop {
        let (_, reply) = hello(socket, context, env!("CARGO_PKG_VERSION"), "stop");
        if reply["status"] == "stopped" {
            break;
        }
        assert_eq!(reply["status"], "busy", "{reply}");
        assert!(std::time::Instant::now() < deadline, "daemon remained busy");
        std::thread::sleep(Duration::from_millis(20));
    }
    while socket.exists() {
        assert!(std::time::Instant::now() < deadline, "daemon did not stop");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(socket.with_extension("lock").exists());
}

#[test]
fn staged_executable_activates_only_after_explicit_idle_stop() {
    use std::os::unix::fs::MetadataExt;

    let fixture = Fixture::new();
    let original = fs::metadata(&fixture.executable).unwrap();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut client, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let before = protocol_request(&mut client, &Value::Null, "initialize", None);

    let stage = fixture.executable.parent().unwrap().join("staged");
    fs::create_dir(&stage).unwrap();
    let staged_binary = stage.join("magi-code");
    fs::copy(&fixture.executable, &staged_binary).unwrap();
    fs::set_permissions(&staged_binary, fs::Permissions::from_mode(0o555)).unwrap();
    // An immutable launcher records actual activation, not merely a new instance ID.
    let launcher = stage.join("launch");
    let activated = stage.join("activated");
    fs::write(
        &launcher,
        "#!/bin/sh\nprintf activated > \"$TEST_STAGED_MARKER\"\nexec \"$TEST_STAGED_BINARY\" \"$@\"\n",
    )
    .unwrap();
    fs::set_permissions(&launcher, fs::Permissions::from_mode(0o555)).unwrap();
    let launch_staged = || {
        let mut command = Command::new(env!("CARGO_BIN_EXE_magi-code"));
        command
            .env_clear()
            .env("HOME", fixture.temp.path())
            .env("MC_HOME", &fixture.root)
            .args(["daemon", "start-or-connect", "--workspace"])
            .arg(&fixture.workspace)
            .arg("--state-root")
            .arg(&fixture.root)
            .arg("--executable")
            .arg(&launcher)
            .env("TEST_STAGED_MARKER", &activated)
            .env("TEST_STAGED_BINARY", &staged_binary);
        parse_success(command.output().unwrap())
    };
    assert_eq!(launch_staged()["socket"], context["socket"]);
    assert!(!activated.exists(), "staging restarted the busy daemon");
    assert_eq!(
        hello(socket, &context, env!("CARGO_PKG_VERSION"), "stop").1["status"],
        "busy"
    );
    let (mut other, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    let reused = protocol_request(&mut other, &Value::Null, "initialize", None);
    assert_eq!(before["instance_id"], reused["instance_id"]);
    protocol_request(&mut client, &before, "session.active", None);
    let unchanged = fs::metadata(&fixture.executable).unwrap();
    assert_eq!(original.ino(), unchanged.ino());
    assert_eq!(original.len(), unchanged.len());
    assert_eq!(original.modified().unwrap(), unchanged.modified().unwrap());
    assert_eq!(unchanged.permissions().mode() & 0o777, 0o555);

    drop(other);
    drop(client);
    stop_when_idle(&context);
    assert!(!activated.exists());
    let restarted = launch_staged();
    assert_eq!(fs::read_to_string(&activated).unwrap(), "activated");
    assert_eq!(restarted["socket"], context["socket"]);
    let (mut client, _) = hello(socket, &restarted, env!("CARGO_PKG_VERSION"), "connect");
    let after = protocol_request(&mut client, &Value::Null, "initialize", None);
    assert_ne!(before["instance_id"], after["instance_id"]);
    protocol_request(&mut client, &after, "session.active", None);
}

#[test]
fn uninitialized_socket_blocks_idle_stop_only_until_admission_expires() {
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let socket = Path::new(context["socket"].as_str().unwrap());
    let (mut client, _) = hello(socket, &context, env!("CARGO_PKG_VERSION"), "connect");
    // A rejected service request acknowledges admission without initializing it.
    writeln!(
        client.get_mut(),
        "{}",
        json!({"protocol_version":2,"kind":"request","request_id":"before-init",
            "instance_id":null,"connection_id":null,"session_id":null,
            "operation_id":null,"control":null,"method":"session.active","payload":{}})
    )
    .unwrap();
    let reply = read_record(&mut client);
    assert_eq!(reply["error"]["code"], "not_initialized", "{reply}");
    assert_eq!(
        hello(socket, &context, env!("CARGO_PKG_VERSION"), "stop").1["status"],
        "busy"
    );
    // Wait on bounded socket I/O rather than sleeping through the five-second grace.
    let mut byte = [0];
    match client.read(&mut byte) {
        Ok(0) => {}
        Err(error) if error.kind() == std::io::ErrorKind::ConnectionReset => {}
        result => panic!("uninitialized socket was not disconnected: {result:?}"),
    }
    assert_eq!(
        fixture.run("status", &fixture.workspace, &fixture.root)["status"],
        "ready"
    );
    // Keep the client handle alive: server expiry, not client drop, must release admission.
    stop_when_idle(&context);
}
