//! Independent JSON consumer against the shipped daemon and a local HTTP provider.
use super::*;
use std::{net::TcpListener, thread, time::Instant};

#[path = "baseline_v2_process.rs"]
mod baseline_v2_process;

struct Client {
    reader: BufReader<UnixStream>,
    identity: Value,
    events: Vec<Value>,
}
impl Client {
    fn connect(context: &Value) -> Self {
        Self::connect_profile(context, "application_resources_v1")
    }
    fn connect_v2(context: &Value, profiles: &[&str]) -> Self {
        let (reader, _) = hello(
            Path::new(context["socket"].as_str().unwrap()),
            context,
            env!("CARGO_PKG_VERSION"),
            "connect",
        );
        let mut client = Self {
            reader,
            identity: Value::Null,
            events: vec![],
        };
        let init = client.call(
            "initialize",
            Value::Null,
            Value::Null,
            None,
            json!({"supported_protocol_versions":[2],"requested_capabilities":profiles}),
        );
        assert!(init["error"].is_null(), "{init}");
        client.identity = init;
        client
    }
    fn connect_profile(context: &Value, profile: &str) -> Self {
        let client = Self::connect_v2(context, &[profile]);
        let init = &client.identity;
        let capabilities = &init["payload"]["capabilities"];
        assert_eq!(capabilities["negotiated_capabilities"], json!([profile]));
        assert_eq!(
            capabilities["events"],
            json!([
                "turn.started",
                "turn.assistant_delta",
                "turn.activity",
                "turn.terminal",
                "auth.login.progress",
                "auth.login.terminal",
                "turn.application_tool_call",
                "turn.application_tool_cancel"
            ])
        );
        assert_eq!(capabilities["application_callbacks"]["redispatch"], false);
        client
    }
    fn call(
        &mut self,
        method: &str,
        session: Value,
        control: Value,
        operation: Option<&str>,
        payload: Value,
    ) -> Value {
        let id = uuid::Uuid::new_v4().to_string();
        writeln!(self.reader.get_mut(), "{}", json!({"protocol_version":2,"kind":"request","request_id":id,
            "instance_id":self.identity["instance_id"],"connection_id":self.identity["connection_id"],"session_id":session,
            "control":control,"operation_id":operation,"method":method,"payload":payload})).unwrap();
        loop {
            let value = read_record(&mut self.reader);
            if value["kind"] == "event" {
                self.events.push(value);
            } else {
                assert_eq!(value["request_id"], id);
                return value;
            }
        }
    }
    fn event(&mut self, name: &str) -> Value {
        loop {
            if let Some(index) = self.events.iter().position(|event| event["event"] == name) {
                return self.events.remove(index);
            }
            self.events.push(read_record(&mut self.reader));
        }
    }
}

fn assert_executor_operation_status(client: &mut Client, operation: &str, expected: Value) {
    let lookup = client.call(
        "operation.lookup",
        Value::Null,
        Value::Null,
        None,
        json!({"target_instance_id":client.identity["instance_id"],"operation_id":operation}),
    );
    assert!(lookup["error"].is_null(), "{lookup}");
    assert_eq!(lookup["payload"]["state"], "terminal", "{lookup}");
    assert_eq!(lookup["payload"]["result"], expected, "{lookup}");
}

fn mock_provider(request_count: usize) -> (String, thread::JoinHandle<Vec<Value>>) {
    mock_provider_responses(request_count, |index, _| {
        if index == 0 {
            concat!(
                "data: {\"choices\":[{\"delta\":{\"tool_calls\":[{\"index\":0,\"id\":\"provider-greeting\",\"function\":{\"name\":\"client_greeting\",\"arguments\":\"{\\\"name\\\":\\\"Ada\\\"}\"}}]}}]}\n\n",
                "data: {\"choices\":[{\"finish_reason\":\"tool_calls\"}]}\n\n",
                "data: [DONE]\n\n"
            ).to_owned()
        } else {
            "data: {\"choices\":[{\"delta\":{\"content\":\"greeting delivered\"}}]}\n\ndata: [DONE]\n\n".to_owned()
        }
    })
}

fn mock_provider_responses(
    request_count: usize,
    mut response: impl FnMut(usize, &Value) -> String + Send + 'static,
) -> (String, thread::JoinHandle<Vec<Value>>) {
    mock_provider_http_responses(request_count, move |index, request| {
        (200, response(index, request))
    })
}

fn mock_provider_http_responses(
    request_count: usize,
    mut response: impl FnMut(usize, &Value) -> (u16, String) + Send + 'static,
) -> (String, thread::JoinHandle<Vec<Value>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let worker = thread::spawn(move || {
        let mut requests = vec![];
        while requests.len() < request_count {
            let index = requests.len();
            let deadline = Instant::now() + Duration::from_secs(20);
            let stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
                    Err(error) => panic!("provider accept failed: {error}"),
                }
                assert!(
                    Instant::now() < deadline,
                    "provider request {index} missing (expected {request_count})"
                );
                thread::sleep(Duration::from_millis(10));
            };
            // macOS can inherit the listener's nonblocking mode. Accept readiness
            // does not mean the HTTP request bytes have arrived yet.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(10)))
                .unwrap();
            let mut reader = BufReader::new(stream);
            let mut request_line = String::new();
            assert!(
                reader.read_line(&mut request_line).unwrap_or_else(|error| {
                    panic!("provider request {index} line read failed: {error}")
                }) > 0,
                "provider request {index} closed before its request line"
            );
            let mut length = None;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some((key, value)) = line.split_once(':')
                    && key.eq_ignore_ascii_case("content-length")
                {
                    length = Some(value.trim().parse::<usize>().unwrap());
                }
            }
            if request_line.starts_with("GET ") {
                let body = r#"{"data":[{"id":"test-model"}]}"#;
                write!(reader.get_mut(), "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
                continue;
            }
            let mut body = vec![0; length.unwrap()];
            reader.read_exact(&mut body).unwrap();
            requests.push(serde_json::from_slice(&body).unwrap());
            let (status, payload) = response(index, &requests[index]);
            write!(reader.get_mut(), "HTTP/1.1 {status} Fixture\r\nContent-Type: text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", payload.len(), payload).unwrap();
        }
        if request_count == 1 {
            let deadline = Instant::now() + Duration::from_secs(4);
            while Instant::now() < deadline {
                assert!(
                    listener.accept().is_err(),
                    "provider continued after callback timeout"
                );
                thread::sleep(Duration::from_millis(10));
            }
        }
        requests
    });
    (format!("http://{address}/v1"), worker)
}

#[test]
fn application_callback_executes_in_client_and_original_result_survives_reconnect() {
    callback_process_scenario(true);
}

#[test]
fn application_callback_timeout_persists_failure_without_provider_continuation() {
    callback_process_scenario(false);
}

fn callback_process_scenario(return_result: bool) {
    let fixture = Fixture::new();
    let (url, provider) = mock_provider(if return_result { 2 } else { 1 });
    fs::write(
        fixture.root.join("settings.json"),
        json!({"schema_version":2,
            "agent":{"model":{"provider":"local-fixture","model":"test-model"}},
            "providers":{"custom":{"local-fixture":{"label":"Fixture","base_url":url}}},
            "sessions":{"titles":{"enabled":false}}
        })
        .to_string(),
    )
    .unwrap();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let mut first = Client::connect(&context);
    let issued = first.call(
        "executor.create",
        Value::Null,
        Value::Null,
        Some("issue"),
        json!({}),
    );
    assert!(issued["error"].is_null(), "{issued}");
    let executor = issued["payload"]["executor_id"].clone();
    let secret = issued["payload"]["resume_secret"].clone();
    let confirmed = first.call(
        "executor.confirm",
        Value::Null,
        Value::Null,
        Some("confirm"),
        json!({"executor_id":executor,"resume_secret":secret}),
    );
    assert!(confirmed["error"].is_null(), "{confirmed}");
    let rotated = first.call(
        "executor.rotate",
        Value::Null,
        Value::Null,
        Some("rotate"),
        json!({"executor_id":executor,"executor_generation":1}),
    );
    assert!(rotated["error"].is_null());
    let secret = rotated["payload"]["resume_secret"].clone();
    let confirmed = first.call(
        "executor.rotate_confirm",
        Value::Null,
        Value::Null,
        Some("rotate-confirm"),
        json!({"executor_id":executor,"executor_generation":1,"resume_secret":secret}),
    );
    assert!(confirmed["error"].is_null());
    let created = first.call(
        "session.create",
        Value::Null,
        Value::Null,
        Some("create"),
        json!({}),
    );
    let session = created["payload"]["session_id"].clone();
    let claim = first.call(
        "session.claim",
        session.clone(),
        Value::Null,
        Some("claim"),
        json!({}),
    );
    let control = json!({"grant_id":claim["payload"]["grant_id"],"generation":claim["payload"]["generation"]});
    let schema = json!({"type":"object","properties":{"name":{"type":"string","maxLength":100}},"required":["name"],"additionalProperties":false});
    let retired = first.call("turn.start", session.clone(), control.clone(), Some("retired-inline"), json!({"prompt":"Reject inline tool.","application":{"executor_id":executor,"executor_generation":1,"tool":{}}}));
    assert_eq!(retired["error"]["code"], "invalid_payload");
    let registered = first.call("session.resources.register", session.clone(), control.clone(), Some("register-tool"), json!({"expected_revision":null,
        "resource":{"kind":"tool","name":"client_greeting","description":"Return the application's greeting","source":{"kind":"inline","content":json!({"input_schema":schema,"output_schema":schema,"timeout_ms":if return_result {10000} else {2000}}).to_string()}}}));
    assert!(registered["error"].is_null(), "{registered}");
    let entry = &registered["payload"]["entry"];
    let skill = first.call("session.resources.register", session.clone(), control.clone(), Some("register-skill"), json!({"expected_revision":null,
        "resource":{"kind":"skill","name":"greeting_instructions","description":"Instructions","source":{"kind":"inline","content":"Use the client_greeting tool for every greeting. Do not invent a greeting."}}}));
    assert!(skill["error"].is_null(), "{skill}");
    let accepted = first.call("turn.start", session.clone(), control, Some("start"), json!({"prompt":"Call client_greeting for Ada.","application":{
        "executor_id":executor,"executor_generation":1,"expected_registry_revision":skill["payload"]["registry_revision"],
        "tool_authorizations":[{"resource_id":entry["resource_id"],"revision_id":entry["revision_id"],"revision_sha256":entry["revision_sha256"]}]
    }}));
    assert!(accepted["error"].is_null(), "{accepted}");
    assert_eq!(accepted["payload"]["status"], "accepted");
    let call = first.event("turn.application_tool_call");
    assert_eq!(call["payload"]["arguments"], json!({"name":"Ada"}));
    let mut before_execution = String::new();
    collect_records(&fixture.root.join("sessions"), &mut before_execution);
    assert!(before_execution.contains("application_binding"));
    assert!(before_execution.contains(call["payload"]["call_id"].as_str().unwrap()));
    assert!(!before_execution.contains("Hello Ada from the application"));
    if !return_result {
        let cancel = first.event("turn.application_tool_cancel");
        assert_eq!(cancel["payload"]["reason"], "tool_timeout");
        let terminal = first.event("turn.terminal");
        assert_eq!(terminal["payload"]["status"], "failed");
        assert_eq!(provider.join().unwrap().len(), 1);
        let mut records = String::new();
        collect_records(&fixture.root.join("sessions"), &mut records);
        assert!(records.contains("tool_timeout"));
        assert!(records.contains("uncertain"));
        assert!(!records.contains(secret.as_str().unwrap()));
        return;
    }
    // This action is performed only by the independent application, after dispatch.
    let marker = fixture.workspace.join("application-action");
    fs::write(&marker, "one external greeting").unwrap();
    let greeting = format!(
        "Hello {} from the application",
        call["payload"]["arguments"]["name"].as_str().unwrap()
    );
    drop(first);
    let mut second = Client::connect(&context);
    let forged = second.call(
        "executor.resume",
        Value::Null,
        Value::Null,
        Some("forged"),
        json!({"executor_id":executor,"resume_secret":"wrong"}),
    );
    assert_eq!(forged["error"]["code"], "stale_connection");
    let resumed = second.call(
        "executor.resume",
        Value::Null,
        Value::Null,
        Some("resume"),
        json!({"executor_id":executor,"resume_secret":secret}),
    );
    assert!(resumed["error"].is_null(), "{resumed}");
    assert_eq!(resumed["payload"]["executor_generation"], 2);
    assert_eq!(
        resumed["payload"]["pending_calls"][0]["call_id"],
        call["payload"]["call_id"]
    );
    assert!(
        resumed["payload"]["pending_calls"][0]
            .get("arguments")
            .is_none()
    );
    let mut observer = Client::connect_v2(&context, &[]);
    assert!(
        observer.identity["payload"]["capabilities"]
            .get("negotiated_capabilities")
            .is_none()
    );
    // This socket has neither the resource profile nor executor authority.
    // A real pending callback remains visible only to the authorized resume above.
    for (operation, expected) in [
        (
            "issue",
            json!({"status":"completed","executor_id":executor,"executor_generation":1}),
        ),
        (
            "confirm",
            json!({"status":"completed","executor_id":executor,"executor_generation":1}),
        ),
        (
            "rotate",
            json!({"status":"rotation_pending","executor_id":executor,"executor_generation":1,"pending_timeout_ms":60000}),
        ),
        (
            "rotate-confirm",
            json!({"status":"rotation_confirmed","executor_id":executor,"executor_generation":1}),
        ),
        (
            "resume",
            json!({"status":"completed","executor_id":executor,"executor_generation":2}),
        ),
    ] {
        assert_executor_operation_status(&mut observer, operation, expected);
    }
    let result = json!({"executor_id":executor,"executor_generation":2,"turn_id":call["payload"]["turn_id"],"call_id":call["payload"]["call_id"],"resource_id":call["payload"]["resource_id"],"revision_id":call["payload"]["revision_id"],"revision_sha256":call["payload"]["revision_sha256"],"outcome":{"status":"success","value":{"name":greeting}}});
    let invalid = second.call(
        "turn.application_tool_result",
        session.clone(),
        Value::Null,
        Some("invalid"),
        {
            let mut invalid = result.clone();
            invalid["outcome"]["value"] = json!({"other":true});
            invalid
        },
    );
    assert_eq!(invalid["error"]["code"], "invalid_payload");
    let submitted = second.call(
        "turn.application_tool_result",
        session.clone(),
        Value::Null,
        Some("result"),
        result,
    );
    assert!(submitted["error"].is_null(), "{submitted}");
    assert_eq!(submitted["payload"]["status"], "accepted");
    let requests = provider.join().unwrap();
    assert!(requests[0].to_string().contains("Do not invent a greeting"));
    assert!(requests[0].to_string().contains("client_greeting"));
    assert!(
        requests[1]
            .to_string()
            .contains("Hello Ada from the application")
    );
    let claim = second.call(
        "session.claim",
        session.clone(),
        Value::Null,
        Some("reclaim"),
        json!({}),
    );
    assert!(claim["error"].is_null(), "{claim}");
    if claim["payload"]["snapshot"]["terminal"].is_null() {
        let terminal = second.event("turn.terminal");
        assert_eq!(terminal["payload"]["status"], "completed");
    } else {
        assert_eq!(
            claim["payload"]["snapshot"]["terminal"]["status"],
            "completed"
        );
    }
    assert!(
        !second
            .events
            .iter()
            .any(|event| event["event"] == "turn.application_tool_call")
    );
    let released = second.call(
        "executor.release",
        Value::Null,
        Value::Null,
        Some("release"),
        json!({"executor_id":executor,"executor_generation":2}),
    );
    assert!(released["error"].is_null(), "{released}");
    assert_executor_operation_status(&mut observer, "release", json!({"status":"released"}));
    let mut records = String::new();
    collect_records(&fixture.root.join("sessions"), &mut records);
    assert!(!records.contains(secret.as_str().unwrap()));
    assert!(records.contains("application_manifest"));
    assert!(records.contains(call["payload"]["call_id"].as_str().unwrap()));
    assert!(records.contains("Hello Ada from the application"));
    assert!(
        records.find("application_binding").unwrap()
            < records.find("Hello Ada from the application").unwrap()
    );
    assert!(!records.contains("Do not invent a greeting"));
}

#[test]
fn application_callback_session_snapshot_survives_unregister_and_later_turn_changes() {
    let fixture = Fixture::new();
    let (observed_tx, observed_rx) = std::sync::mpsc::sync_channel(1);
    let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
    let (url, provider) = mock_provider_responses(4, move |index, _| {
        if index == 0 {
            observed_tx.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(10)).unwrap();
            let calls = json!({"choices":[{"delta":{"tool_calls":[
                {"index":0,"id":"first-provider-call","function":{"name":"client_first","arguments":"{\"name\":\"Ada\"}"}},
                {"index":1,"id":"second-provider-call","function":{"name":"client_second","arguments":"{\"name\":\"Ada\"}"}}
            ]}}]});
            format!(
                "data: {calls}\n\ndata: {{\"choices\":[{{\"finish_reason\":\"tool_calls\"}}]}}\n\ndata: [DONE]\n\n"
            )
        } else {
            "data: {\"choices\":[{\"delta\":{\"content\":\"completed\"}}]}\n\ndata: [DONE]\n\n"
                .to_owned()
        }
    });
    fs::write(
        fixture.root.join("settings.json"),
        json!({"schema_version":2,
            "agent":{"model":{"provider":"local-fixture","model":"test-model"}},
            "providers":{"custom":{"local-fixture":{"label":"Fixture","base_url":url,"use_responses_endpoint":false}}},
            "sessions":{"titles":{"enabled":false}}
        })
        .to_string(),
    )
    .unwrap();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let mut client = Client::connect(&context);
    let issued = client.call(
        "executor.create",
        Value::Null,
        Value::Null,
        Some("issue"),
        json!({}),
    );
    let executor = issued["payload"]["executor_id"].clone();
    let confirmed = client.call(
        "executor.confirm",
        Value::Null,
        Value::Null,
        Some("confirm"),
        json!({"executor_id":executor,"resume_secret":issued["payload"]["resume_secret"]}),
    );
    assert!(confirmed["error"].is_null(), "{confirmed}");
    let created = client.call(
        "session.create",
        Value::Null,
        Value::Null,
        Some("create"),
        json!({}),
    );
    let session = created["payload"]["session_id"].clone();
    let claim = client.call(
        "session.claim",
        session.clone(),
        Value::Null,
        Some("claim"),
        json!({}),
    );
    let control = json!({"grant_id":claim["payload"]["grant_id"],"generation":claim["payload"]["generation"]});
    let schema = json!({"type":"object","properties":{"name":{"type":"string","maxLength":100}},"required":["name"],"additionalProperties":false});
    let mut authorizations = Vec::new();
    let source = json!({"input_schema":schema,"output_schema":schema}).to_string();
    fs::write(
        fixture.workspace.join("private-source-contract.json"),
        &source,
    )
    .unwrap();
    fs::write(
        fixture.workspace.join("private-source-instructions.txt"),
        "ORIGINAL_CAPTURED_INSTRUCTIONS",
    )
    .unwrap();
    for name in ["client_first", "client_second"] {
        let response = client.call("session.resources.register", session.clone(), control.clone(), Some(name), json!({"expected_revision":null,
            "resource":{"kind":"tool","name":name,"description":"captured original contract","source":{"kind":"workspace_file","path":"private-source-contract.json"}}}));
        assert!(response["error"].is_null(), "{response}");
        let entry = &response["payload"]["entry"];
        use sha2::{Digest, Sha256};
        assert_eq!(
            entry["content_sha256"],
            hex_digest(Sha256::digest(source.as_bytes()))
        );
        assert_eq!(entry["registered_by"]["operation_id"], name);
        assert_eq!(
            entry["registered_by"]["grant_generation"],
            control["generation"]
        );
        authorizations.push(json!({"resource_id":entry["resource_id"],"revision_id":entry["revision_id"],"revision_sha256":entry["revision_sha256"]}));
    }
    let registered = client.call("session.resources.register", session.clone(), control.clone(), Some("skill"), json!({"expected_revision":null,
        "resource":{"kind":"skill","name":"captured_instructions","description":"Instructions","source":{"kind":"workspace_file","path":"private-source-instructions.txt"}}}));
    assert!(registered["error"].is_null(), "{registered}");
    let mut revision = registered["payload"]["registry_revision"].clone();
    let mut foreign = Client::connect(&context);
    for (method, operation, payload) in [
        ("session.resources.list", None, json!({})),
        (
            "turn.application_evidence",
            None,
            json!({"turn_id":"unknown"}),
        ),
        (
            "session.resources.clear",
            Some("foreign-clear"),
            json!({"expected_registry_revision":revision}),
        ),
    ] {
        let rejected = foreign.call(method, session.clone(), control.clone(), operation, payload);
        assert_eq!(rejected["error"]["code"], "stale_grant", "{rejected}");
    }
    let omitted = client.call(
        "turn.start",
        session.clone(),
        control.clone(),
        Some("omitted"),
        json!({"prompt":"Do not silently omit resources."}),
    );
    assert_eq!(omitted["error"]["code"], "unsupported_capability");
    let stale = client.call(
        "turn.start",
        session.clone(),
        control.clone(),
        Some("stale"),
        json!({"prompt":"Reject stale selection.","application":{
        "expected_registry_revision":"stale","executor_id":executor,"executor_generation":1}}),
    );
    assert_eq!(stale["error"]["code"], "invalid_payload");
    for (operation, authorization) in [
        ("missing-authorization", json!(null)),
        ("empty-authorization", json!([])),
        (
            "duplicate-authorization",
            json!([authorizations[0], authorizations[0]]),
        ),
    ] {
        let rejected = client.call("turn.start", session.clone(), control.clone(), Some(operation), json!({"prompt":"Reject unauthorized tools.","application":{
            "expected_registry_revision":revision,"executor_id":executor,"executor_generation":1,"tool_authorizations":authorization}}));
        assert_eq!(rejected["error"]["code"], "invalid_payload", "{rejected}");
    }
    let accepted = client.call(
        "turn.start",
        session.clone(),
        control.clone(),
        Some("start"),
        json!({"prompt":"Use both application tools.","application":{
        "expected_registry_revision":revision,"executor_id":executor,"executor_generation":1,"tool_authorizations":authorizations}}),
    );
    assert!(accepted["error"].is_null(), "{accepted}");
    let manifest = &accepted["payload"]["application_manifest"];
    assert_eq!(
        manifest["accepted_controller"],
        json!({
            "instance_id":accepted["instance_id"], "connection_id":accepted["connection_id"],
            "operation_id":"start", "grant_generation":control["generation"]
        })
    );
    assert_eq!(
        manifest["accepted_executor"],
        json!({"executor_id":executor,"executor_generation":1})
    );
    assert_eq!(
        accepted["payload"]["application_manifest"]["tools"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    let lookup = client.call("operation.lookup", Value::Null, Value::Null, None,
        json!({"target_instance_id":accepted["instance_id"],"operation_id":accepted["operation_id"]}));
    assert_eq!(lookup["payload"]["state"], "accepted");
    assert_eq!(
        lookup["payload"]["result"]["application_manifest"],
        *manifest
    );
    observed_rx.recv_timeout(Duration::from_secs(10)).unwrap();
    fs::write(
        fixture.workspace.join("private-source-contract.json"),
        "not JSON any more",
    )
    .unwrap();
    fs::write(
        fixture.workspace.join("private-source-instructions.txt"),
        "MUTATED_FILE_INSTRUCTIONS",
    )
    .unwrap();
    for (name, entry) in [
        ("client_first", &authorizations[0]),
        ("client_second", &authorizations[1]),
        ("captured_instructions", &registered["payload"]["entry"]),
    ] {
        let removed = client.call(
            "session.resources.unregister",
            session.clone(),
            control.clone(),
            Some(&format!("remove-{name}")),
            json!({"resource_id":entry["resource_id"],"expected_revision":entry["revision_id"]}),
        );
        assert!(removed["error"].is_null(), "{removed}");
        revision = removed["payload"]["registry_revision"].clone();
    }
    let new_schema = json!({"type":"object","properties":{"changed":{"type":"boolean"}},"required":["changed"],"additionalProperties":false});
    let mut replacement_tool = Value::Null;
    for (operation, resource) in [
        (
            "new-tool",
            json!({"kind":"tool","name":"client_second","description":"replacement contract","source":{"kind":"inline","content":json!({"input_schema":new_schema,"output_schema":new_schema}).to_string()}}),
        ),
        (
            "new-skill",
            json!({"kind":"skill","name":"captured_instructions","description":"Instructions","source":{"kind":"inline","content":"REPLACEMENT_CAPTURED_INSTRUCTIONS"}}),
        ),
    ] {
        let response = client.call(
            "session.resources.register",
            session.clone(),
            control.clone(),
            Some(operation),
            json!({"expected_revision":null,"resource":resource}),
        );
        assert!(response["error"].is_null(), "{response}");
        revision = response["payload"]["registry_revision"].clone();
        if operation == "new-tool" {
            let entry = &response["payload"]["entry"];
            replacement_tool = json!({"resource_id":entry["resource_id"],"revision_id":entry["revision_id"],"revision_sha256":entry["revision_sha256"]});
        }
    }
    release_tx.send(()).unwrap();
    let mut names = Vec::new();
    for _ in 0..2 {
        let call = client.event("turn.application_tool_call");
        names.push(call["payload"]["name"].as_str().unwrap().to_owned());
        assert_eq!(call["payload"]["arguments"], json!({"name":"Ada"}));
        let evidence = client.call(
            "turn.application_evidence",
            session.clone(),
            control.clone(),
            None,
            json!({"turn_id":accepted["payload"]["turn_id"]}),
        );
        assert!(evidence["error"].is_null(), "{evidence}");
        assert_eq!(
            evidence["payload"]["application_manifest"],
            accepted["payload"]["application_manifest"]
        );
        let pending = evidence["payload"]["calls"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["call_id"] == call["payload"]["call_id"])
            .unwrap();
        assert_eq!(pending["status"], "pending");
        assert_eq!(pending["external_effects"], "uncertain");
        assert!(authorizations.iter().any(|entry| entry["resource_id"]
            == call["payload"]["resource_id"]
            && entry["revision_id"] == call["payload"]["revision_id"]
            && entry["revision_sha256"] == call["payload"]["revision_sha256"]));
        let wrong_revision = client.call("turn.application_tool_result", session.clone(), Value::Null, Some(&format!("wrong-revision-{}", names.len())), json!({
            "executor_id":executor,"executor_generation":1,"turn_id":call["payload"]["turn_id"],"call_id":call["payload"]["call_id"],
            "resource_id":call["payload"]["resource_id"],"revision_id":"not-the-accepted-revision",
            "revision_sha256":call["payload"]["revision_sha256"],"outcome":{"status":"success","value":{"name":"must not settle"}}}));
        assert_eq!(wrong_revision["error"]["code"], "invalid_payload");
        let result = client.call("turn.application_tool_result", session.clone(), Value::Null, Some(&format!("result-{}", names.len())), json!({
            "executor_id":executor,"executor_generation":1,"turn_id":call["payload"]["turn_id"],"call_id":call["payload"]["call_id"],
            "resource_id":call["payload"]["resource_id"],"revision_id":call["payload"]["revision_id"],
            "revision_sha256":call["payload"]["revision_sha256"],"outcome":{"status":"success","value":{"name":"original-schema-result"}}}));
        assert!(result["error"].is_null(), "{result}");
    }
    names.sort();
    assert_eq!(names, ["client_first", "client_second"]);
    let terminal = client.event("turn.terminal");
    assert_eq!(terminal["payload"]["status"], "completed", "{terminal}");
    assert_eq!(terminal["payload"]["application_manifest"], *manifest);
    let lookup = client.call("operation.lookup", Value::Null, Value::Null, None,
        json!({"target_instance_id":accepted["instance_id"],"operation_id":accepted["operation_id"]}));
    assert_eq!(lookup["payload"]["state"], "terminal");
    assert_eq!(
        lookup["payload"]["result"]["application_manifest"],
        *manifest
    );
    let evidence = client.call(
        "turn.application_evidence",
        session.clone(),
        control.clone(),
        None,
        json!({"turn_id":accepted["payload"]["turn_id"]}),
    );
    assert!(evidence["error"].is_null(), "{evidence}");
    assert_eq!(
        evidence["payload"]["application_manifest"],
        accepted["payload"]["application_manifest"]
    );
    assert_eq!(evidence["payload"]["calls"].as_array().unwrap().len(), 2);
    for call in evidence["payload"]["calls"].as_array().unwrap() {
        assert_eq!(call["status"], "succeeded");
        assert_eq!(call["external_effects"], "reported");
        assert_eq!(call["executor_generation"], 1);
        assert_eq!(call.as_object().unwrap().len(), 12);
        assert!(call["wait_kind"].is_null());
        assert!(call["remaining_ms"].is_null());
    }
    for secret in [
        "original-schema-result",
        "ORIGINAL_CAPTURED_INSTRUCTIONS",
        "resume_secret",
        "arguments",
    ] {
        assert!(!evidence.to_string().contains(secret));
    }
    let later = client.call(
        "turn.start",
        session.clone(),
        control.clone(),
        Some("later"),
        json!({"prompt":"Describe the current resources.","application":{
        "expected_registry_revision":revision,"executor_id":executor,"executor_generation":1,"tool_authorizations":[replacement_tool]}}),
    );
    assert!(later["error"].is_null(), "{later}");
    let terminal = client.event("turn.terminal");
    assert_eq!(terminal["payload"]["status"], "completed", "{terminal}");
    let removed = client.call(
        "session.resources.unregister",
        session.clone(),
        control.clone(),
        Some("remove-replacement"),
        json!({"resource_id":replacement_tool["resource_id"],"expected_revision":replacement_tool["revision_id"]}),
    );
    assert!(removed["error"].is_null(), "{removed}");
    revision = removed["payload"]["registry_revision"].clone();
    let skill_only = client.call(
        "turn.start",
        session.clone(),
        control.clone(),
        Some("skill-only"),
        json!({"prompt":"Use only the instructions.","application":{
        "expected_registry_revision":revision,"executor_id":null,"executor_generation":null,"tool_authorizations":[]}}),
    );
    assert!(skill_only["error"].is_null(), "{skill_only}");
    let terminal = client.event("turn.terminal");
    assert_eq!(terminal["payload"]["status"], "completed", "{terminal}");
    let cleared = client.call(
        "session.resources.clear",
        session.clone(),
        control.clone(),
        Some("clear"),
        json!({"expected_registry_revision":revision}),
    );
    assert!(cleared["error"].is_null(), "{cleared}");
    let rotated = client.call(
        "executor.rotate",
        Value::Null,
        Value::Null,
        Some("rotate-evidence"),
        json!({"executor_id":executor,"executor_generation":1}),
    );
    assert!(rotated["error"].is_null(), "{rotated}");
    let confirmed = client.call("executor.rotate_confirm", Value::Null, Value::Null, Some("confirm-evidence"),
        json!({"executor_id":executor,"executor_generation":1,"resume_secret":rotated["payload"]["resume_secret"]}));
    assert!(confirmed["error"].is_null(), "{confirmed}");
    let detached = client.call(
        "session.detach",
        session.clone(),
        control.clone(),
        Some("detach-evidence"),
        json!({}),
    );
    assert!(detached["error"].is_null(), "{detached}");
    drop(client);
    let mut client = Client::connect(&context);
    let reclaimed = client.call(
        "session.claim",
        session.clone(),
        Value::Null,
        Some("reclaim-evidence"),
        json!({}),
    );
    assert!(reclaimed["error"].is_null(), "{reclaimed}");
    assert_eq!(
        reclaimed["payload"]["snapshot"]["terminal"]["application_manifest"],
        skill_only["payload"]["application_manifest"]
    );
    let control = json!({"grant_id":reclaimed["payload"]["grant_id"],"generation":reclaimed["payload"]["generation"]});
    // Controller-only reconnect reads the original turn without resuming its executor.
    let reconnected = client.call(
        "turn.application_evidence",
        session.clone(),
        control.clone(),
        None,
        json!({"turn_id":accepted["payload"]["turn_id"]}),
    );
    assert!(reconnected["error"].is_null(), "{reconnected}");
    assert_eq!(reconnected["payload"], evidence["payload"]);
    let listed = client.call("session.resources.list", session, control, None, json!({}));
    assert_eq!(listed["payload"]["entries"], json!([]));
    let requests = provider.join().unwrap();
    for request in &requests[..2] {
        let text = request.to_string();
        assert!(text.contains("ORIGINAL_CAPTURED_INSTRUCTIONS"));
        assert!(!text.contains("REPLACEMENT_CAPTURED_INSTRUCTIONS"));
        assert!(!text.contains("MUTATED_FILE_INSTRUCTIONS"));
        assert!(!text.contains("private-source-"));
        for name in ["client_first", "client_second"] {
            let tool = request["tools"]
                .as_array()
                .unwrap()
                .iter()
                .find(|tool| tool["function"]["name"] == name)
                .unwrap();
            assert_eq!(tool["function"]["parameters"], schema);
        }
    }
    let later_tools = requests[2]["tools"].as_array().unwrap();
    assert!(
        !later_tools
            .iter()
            .any(|tool| tool["function"]["name"] == "client_first")
    );
    assert_eq!(
        later_tools
            .iter()
            .find(|tool| tool["function"]["name"] == "client_second")
            .unwrap()["function"]["parameters"],
        new_schema
    );
    assert!(
        requests[2]
            .to_string()
            .contains("REPLACEMENT_CAPTURED_INSTRUCTIONS")
    );
    assert!(
        !requests[3]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["function"]["name"] == "client_second")
    );
    assert!(
        requests[3]
            .to_string()
            .contains("REPLACEMENT_CAPTURED_INSTRUCTIONS")
    );
    let mut records = String::new();
    collect_records(&fixture.root.join("sessions"), &mut records);
    let durable: Vec<Value> = records
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    assert!(
        durable
            .iter()
            .any(|record| record.to_string().contains(&manifest.to_string()))
    );
    assert!(!records.contains("ORIGINAL_CAPTURED_INSTRUCTIONS"));
    assert!(!records.contains("REPLACEMENT_CAPTURED_INSTRUCTIONS"));
    assert!(!records.contains(issued["payload"]["resume_secret"].as_str().unwrap()));
    assert!(!records.contains("private-source-"));
    assert!(!records.contains("MUTATED_FILE_INSTRUCTIONS"));
    assert!(records.contains("registered_by"));
    assert!(records.contains("original-schema-result"));
}

fn collect_records(path: &Path, records: &mut String) {
    for entry in fs::read_dir(path).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            collect_records(&path, records);
        } else if path
            .extension()
            .is_some_and(|extension| extension == "jsonl")
        {
            records.push_str(&fs::read_to_string(path).unwrap());
        }
    }
}

#[test]
fn executor_rotation_reconnect_and_secret_free_reconciliation() {
    let profile = "application_resources_v1";
    let fixture = Fixture::new();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let mut first = Client::connect_profile(&context, profile);
    assert_eq!(
        first.identity["payload"]["capabilities"]["application_callbacks"]["rotation"],
        true
    );
    let issued = first.call(
        "executor.create",
        Value::Null,
        Value::Null,
        Some("issue"),
        json!({}),
    );
    let executor = issued["payload"]["executor_id"].clone();
    let old_secret = issued["payload"]["resume_secret"].clone();
    assert!(
        first.call(
            "executor.confirm",
            Value::Null,
            Value::Null,
            Some("confirm"),
            json!({"executor_id":executor,"resume_secret":old_secret})
        )["error"]
            .is_null()
    );
    let attachment = json!({"executor_id":executor,"executor_generation":1});
    let rotated = first.call(
        "executor.rotate",
        Value::Null,
        Value::Null,
        Some("rotate"),
        attachment.clone(),
    );
    assert!(rotated["error"].is_null());
    let secret = rotated["payload"]["resume_secret"].clone();
    assert!(secret.is_string());
    let replay = first.call(
        "executor.rotate",
        Value::Null,
        Value::Null,
        Some("rotate"),
        attachment,
    );
    assert_eq!(replay["error"]["code"], "operation_already_known");
    assert!(!replay.to_string().contains(secret.as_str().unwrap()));
    let confirmation =
        json!({"executor_id":executor,"executor_generation":1,"resume_secret":secret});
    let confirmed = first.call(
        "executor.rotate_confirm",
        Value::Null,
        Value::Null,
        Some("rotate-confirm"),
        confirmation.clone(),
    );
    assert_eq!(confirmed["payload"]["status"], "rotation_confirmed");
    let replay = first.call(
        "executor.rotate_confirm",
        Value::Null,
        Value::Null,
        Some("rotate-confirm"),
        confirmation,
    );
    assert_eq!(replay["error"]["code"], "operation_already_known");
    assert!(!replay.to_string().contains(secret.as_str().unwrap()));
    let lookup = first.call(
        "operation.lookup",
        Value::Null,
        Value::Null,
        None,
        json!({"target_instance_id":first.identity["instance_id"],"operation_id":"rotate"}),
    );
    assert!(lookup["error"].is_null());
    assert!(!lookup.to_string().contains(secret.as_str().unwrap()));
    drop(first);
    let mut second = Client::connect_profile(&context, profile);
    let rejected = second.call(
        "executor.resume",
        Value::Null,
        Value::Null,
        Some("old-proof"),
        json!({"executor_id":executor,"resume_secret":old_secret}),
    );
    assert_eq!(rejected["error"]["code"], "stale_connection");
    let resumed = second.call(
        "executor.resume",
        Value::Null,
        Value::Null,
        Some("new-proof"),
        json!({"executor_id":executor,"resume_secret":secret}),
    );
    assert!(resumed["error"].is_null());
    assert_eq!(resumed["payload"]["executor_generation"], 2);
    assert!(
        !serde_json::to_string(&second.events)
            .unwrap()
            .contains(secret.as_str().unwrap())
    );
}

#[test]
fn application_callback_source_capture_rejects_unsafe_files_and_keeps_exact_identity() {
    use sha2::{Digest, Sha256};
    let fixture = Fixture::new();
    let skill = fixture.workspace.join(".agents/skills/catalog_skill");
    fs::create_dir_all(&skill).unwrap();
    fs::write(
        skill.join("SKILL.md"),
        "---\ndescription: Disabled fixture\n---\nDo not inject",
    )
    .unwrap();
    fs::write(
        fixture.root.join("settings.json"),
        json!({"schema_version":2,
        "knowledge":{"skills":{"disabled":["catalog_skill", "absent_skill"]}}})
        .to_string(),
    )
    .unwrap();
    let context = fixture.run("start-or-connect", &fixture.workspace, &fixture.root);
    let mut client = Client::connect(&context);
    let created = client.call(
        "session.create",
        Value::Null,
        Value::Null,
        Some("create"),
        json!({}),
    );
    let session = created["payload"]["session_id"].clone();
    let claim = client.call(
        "session.claim",
        session.clone(),
        Value::Null,
        Some("claim"),
        json!({}),
    );
    let control = json!({"grant_id":claim["payload"]["grant_id"],"generation":claim["payload"]["generation"]});
    for name in ["catalog_skill", "absent_skill", "bash", "mcp_disabled_tool"] {
        let rejected = client.call(
            "session.resources.register",
            session.clone(),
            control.clone(),
            Some(&format!("collision-{name}")),
            json!({"expected_revision":null,
            "resource":{"kind":"skill","name":name,"description":"collision",
                "source":{"kind":"inline","content":"instructions"}}}),
        );
        assert_eq!(rejected["error"]["code"], "invalid_payload", "{rejected}");
    }
    fs::write(fixture.workspace.join("instructions.txt"), "exact bytes\n").unwrap();
    std::os::unix::fs::symlink("instructions.txt", fixture.workspace.join("linked.txt")).unwrap();
    std::os::unix::fs::symlink(
        &fixture.workspace,
        fixture.workspace.join("linked-directory"),
    )
    .unwrap();
    fs::write(fixture.workspace.join("hard-original.txt"), "hard linked").unwrap();
    fs::hard_link(
        fixture.workspace.join("hard-original.txt"),
        fixture.workspace.join("hard.txt"),
    )
    .unwrap();
    fs::write(fixture.workspace.join("invalid.txt"), [0xff]).unwrap();
    fs::write(fixture.workspace.join("nul.txt"), b"before\0after").unwrap();
    fs::write(fixture.workspace.join("large.txt"), vec![b'x'; 16385]).unwrap();
    fs::write(fixture.workspace.join(".env"), "synthetic secret").unwrap();
    fs::create_dir(fixture.workspace.join("directory")).unwrap();
    for (index, path) in [
        "linked.txt",
        "linked-directory/instructions.txt",
        "hard.txt",
        "invalid.txt",
        "nul.txt",
        "large.txt",
        ".env",
        "directory",
        "./instructions.txt",
        "directory/../instructions.txt",
        "/etc/passwd",
        "instructions.txt/",
        "missing.txt",
    ]
    .iter()
    .enumerate()
    {
        let rejected = client.call("session.resources.register", session.clone(), control.clone(), Some(&format!("unsafe-{index}")), json!({"expected_revision":null,
            "resource":{"kind":"skill","name":"instructions","description":"captured","source":{"kind":"workspace_file","path":path}}}));
        assert!(!rejected["error"].is_null(), "{path}: {rejected}");
        assert!(!rejected.to_string().contains(path), "source path leaked");
    }
    let schema = r#"{"type":"object","properties":{},"required":[],"additionalProperties":false}"#;
    for (index, content) in [
        format!(r#"{{"input_schema":{schema},"input_schema":{schema},"output_schema":{schema}}}"#),
        format!(r#"{{"input_schema":{schema},"output_schema":{schema},"timeout_ms":null}}"#),
        format!(r#"{{"input_schema":{schema},"output_schema":{schema},"unknown":true}}"#),
    ]
    .into_iter()
    .enumerate()
    {
        let rejected = client.call("session.resources.register", session.clone(), control.clone(), Some(&format!("invalid-source-{index}")), json!({"expected_revision":null,
            "resource":{"kind":"tool","name":"client_tool","description":"captured","source":{"kind":"inline","content":content}}}));
        assert_eq!(rejected["error"]["code"], "invalid_payload", "{rejected}");
    }
    let mut previous = Value::Null;
    for index in 0..2 {
        let description = format!("captured {index}");
        let registered = client.call("session.resources.register", session.clone(), control.clone(), Some(&format!("register-{index}")), json!({"expected_revision":previous["revision_id"],
            "resource":{"kind":"skill","name":"instructions","description":description,"source":{"kind":"workspace_file","path":"instructions.txt"}}}));
        assert!(registered["error"].is_null(), "{registered}");
        let entry = &registered["payload"]["entry"];
        assert_eq!(
            entry["content_sha256"],
            hex_digest(Sha256::digest(b"exact bytes\n"))
        );
        let mut hash = Sha256::new();
        hash.update(b"magi-application-resource-v1");
        for value in ["skill", "instructions", &description, "exact bytes\n"] {
            hash.update((value.len() as u64).to_be_bytes());
            hash.update(value.as_bytes());
        }
        assert_eq!(entry["revision_sha256"], hex_digest(hash.finalize()));
        assert_eq!(
            entry["registered_by"]["connection_id"],
            client.identity["connection_id"]
        );
        assert_eq!(
            entry["registered_by"]["instance_id"],
            client.identity["instance_id"]
        );
        if index != 0 {
            assert_eq!(entry["resource_id"], previous["resource_id"]);
            assert_ne!(entry["revision_id"], previous["revision_id"]);
            assert_ne!(entry["revision_sha256"], previous["revision_sha256"]);
            assert_eq!(entry["content_sha256"], previous["content_sha256"]);
        }
        previous = entry.clone();
    }
    let listed = client.call("session.resources.list", session, control, None, json!({}));
    assert_eq!(listed["payload"]["entries"], json!([previous]));
    assert!(!listed.to_string().contains("exact bytes"));
    assert!(!listed.to_string().contains("instructions.txt"));
}

fn hex_digest(bytes: impl AsRef<[u8]>) -> String {
    bytes
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}
