//! Independent, credential-free consumer reference; never imports service internals.
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Check<T = ()> = Result<T, &'static str>;
const EVENTS: &[&str] = &[
    "turn.started",
    "turn.assistant_delta",
    "turn.activity",
    "turn.terminal",
    "auth.login.progress",
    "auth.login.terminal",
];

fn require(ok: bool, error: &'static str) -> Check {
    if ok { Ok(()) } else { Err(error) }
}
fn text<'a>(v: &'a Value, key: &str) -> Check<&'a str> {
    v.get(key).and_then(Value::as_str).ok_or("type")
}
fn count(v: &Value, key: &str) -> Check<u64> {
    v.get(key).and_then(Value::as_u64).ok_or("type")
}
fn identity(v: &Value, key: &str) -> Check<String> {
    let value = text(v, key)?;
    require(!value.is_empty() && value.len() <= 128, "identity")?;
    Ok(value.into())
}
fn bound(limits: &Value, key: &str, local: u64) -> u64 {
    limits[key].as_u64().unwrap_or(local).min(local)
}
fn bounded(v: &Value, depth: u64, limits: &Value) -> Check {
    require(depth <= bound(limits, "max_json_depth", 32), "bounds")?;
    match v {
        Value::String(s) => require(
            s.len() as u64 <= bound(limits, "max_string_bytes", 65536),
            "bounds",
        ),
        Value::Array(a) => {
            require(
                a.len() as u64 <= bound(limits, "max_array_items", 128),
                "bounds",
            )?;
            a.iter().try_for_each(|v| bounded(v, depth + 1, limits))
        }
        Value::Object(o) => {
            require(
                o.len() as u64 <= bound(limits, "max_object_fields", 128),
                "bounds",
            )?;
            o.iter().try_for_each(|(k, v)| {
                require(
                    k.len() as u64 <= bound(limits, "max_string_bytes", 65536),
                    "bounds",
                )?;
                bounded(v, depth + 1, limits)
            })
        }
        _ => Ok(()),
    }
}

#[derive(Default)]
struct Turn {
    operation: String,
    request: String,
    session: String,
    sequence: Option<u64>,
    gaps: u64,
    terminal: bool,
    text: String,
}
#[derive(Default)]
struct Consumer {
    ready: bool,
    instance: String,
    connection: String,
    claim: Value,
    live_sequence: u64,
    operations: BTreeMap<String, Value>,
    limits: Value,
    advertised: BTreeSet<String>,
    pending: BTreeMap<String, (String, Value, Value, Value)>,
    turns: BTreeMap<String, Turn>,
    logins: BTreeMap<String, (String, String, String, bool)>,
    event_ids: BTreeSet<String>,
    mutations_sent: usize,
    errors: usize,
}
impl Consumer {
    fn preflight(&mut self, p: &Value) -> Check {
        require(p["protocol_version"] == 2, "version")?;
        self.instance = identity(p, "instance_id")?;
        self.connection = identity(p, "connection_id")?;
        identity(p, "workspace_id")?;
        identity(p, "state_root_id")?;
        text(p, "server_name")?;
        text(p, "server_version")?; // Package versions are not protocol versions.
        let caps = &p["capabilities"];
        require(
            caps["protocol_versions"]
                .as_array()
                .is_some_and(|a| a == &[Value::from(2)]),
            "version",
        )?;
        for key in ["operations", "events", "transports"] {
            let list = caps[key].as_array().ok_or("type")?;
            require(!list.is_empty(), "type")?;
            for item in list {
                require(item.as_str().is_some_and(|s| !s.is_empty()), "type")?;
            }
        }
        require(
            caps["transports"]
                .as_array()
                .ok_or("type")?
                .contains(&Value::from("unix")),
            "unsupported_transport",
        )?;
        for operation in [
            "initialize",
            "status",
            "turn.start",
            "turn.cancel",
            "auth.login.start",
        ] {
            require(
                caps["operations"]
                    .as_array()
                    .ok_or("type")?
                    .contains(&Value::from(operation)),
                "unsupported_operation",
            )?;
        }
        for event in caps["events"].as_array().ok_or("type")? {
            let event = event.as_str().ok_or("type")?;
            require(EVENTS.contains(&event), "unsupported_event")?;
            self.advertised.insert(event.into());
        }
        let limits = &p["limits"];
        require(limits.is_object() && caps["limits"].is_object(), "limits")?;
        for map in [limits, &caps["limits"]] {
            for value in map.as_object().ok_or("type")?.values() {
                let value = value.as_u64().ok_or("type")?;
                require(value > 0 && value <= i64::MAX as u64, "limits")?;
            }
        }
        for key in [
            "max_record_bytes",
            "max_payload_bytes",
            "max_error_message_bytes",
            "max_id_bytes",
            "max_name_bytes",
            "max_string_bytes",
            "max_json_depth",
            "max_array_items",
            "max_object_fields",
            "max_negotiation_items",
            "max_session_attachments",
            "max_session_page_items",
            "max_session_replay_page_bytes",
            "max_session_replay_window_bytes",
            "max_session_list_scan_entries",
            "max_catalog_page_items",
            "max_connections",
            "handshake_timeout_ms",
            "max_inflight_requests",
            "request_timeout_ms",
            "max_active_turns",
            "max_operation_entries",
            "operation_retention_ms",
            "operation_tombstone_ms",
            "max_snapshot_bytes",
            "max_queued_records",
            "max_queued_bytes",
            "write_timeout_ms",
            "max_auth_operations",
            "max_config_operations",
            "idle_shutdown_ms",
            "startup_grace_ms",
        ] {
            require(count(limits, key)? > 0, "limits")?;
            require(
                count(&caps["limits"], key)? == count(limits, key)?,
                "limits",
            )?;
        }
        for (key, value) in limits.as_object().ok_or("type")? {
            if let Some(other) = caps["limits"].get(key) {
                require(value == other, "limits")?;
            }
        }
        for (key, local) in [
            ("max_record_bytes", 1048576),
            ("max_string_bytes", 65536),
            ("max_json_depth", 32),
            ("max_array_items", 128),
            ("max_object_fields", 128),
        ] {
            require(count(limits, key)? <= local, "local_limit")?;
        }
        if self.advertised.contains("turn.activity") {
            require(caps["activity"].is_object(), "type")?;
            require(caps["activity"]["events"] == true, "type")?;
        }
        if let Some(activity) = caps.get("activity") {
            for key in [
                "events",
                "approvals",
                "steering",
                "mcp_server_lifecycle",
                "mcp_tool_activity",
                "subagents",
                "raw_tool_output",
                "activity_replay",
            ] {
                require(activity[key].is_boolean(), "type")?;
            }
            require(
                count(activity, "max_summary_bytes")? <= 65536,
                "local_limit",
            )?;
        }
        self.limits = limits.clone();
        self.ready = true;
        Ok(())
    }
    fn request(&mut self, v: &Value) -> Check {
        let id = identity(v, "request_id")?;
        let method = text(v, "method")?;
        require(
            !self.pending.contains_key(&id)
                && !self.turns.values().any(|t| t.request == id && !t.terminal)
                && !self
                    .logins
                    .values()
                    .any(|(r, _, _, done)| r == &id && !done),
            "reserved_request",
        )?;
        if method != "initialize" {
            require(self.ready, "not_ready")?;
            validate_request(v, &self.claim)?;
            if !v["operation_id"].is_null() {
                let operation = identity(v, "operation_id")?;
                require(
                    !self.operations.contains_key(&operation),
                    "reserved_operation",
                )?;
                self.operations.insert(operation, v.clone());
            }
            if !matches!(method, "status" | "capabilities" | "auth.status") {
                self.mutations_sent += 1;
            }
        }
        self.pending.insert(
            id,
            (
                method.into(),
                v["session_id"].clone(),
                v["payload"]["turn_id"].clone(),
                v["operation_id"].clone(),
            ),
        );
        Ok(())
    }
    fn response(&mut self, v: &Value) -> Check {
        require(
            v.get("error").is_some()
                && v.get("payload").is_some()
                && v.get("session_id").is_some()
                && v.get("operation_id").is_some(),
            "type",
        )?;
        let error = &v["error"];
        if !error.is_null() {
            text(error, "code")?;
            text(error, "message")?;
            require(v["payload"].is_null(), "error_shape")?;
            self.errors += 1;
            // Unsafe input can produce an uncorrelated error; never guess its request.
            if v["request_id"].is_null() {
                require(
                    v.get("request_id").is_some() && v.get("method").is_some(),
                    "type",
                )?;
                return Ok(());
            }
            if error["code"] == "duplicate_request_id" {
                let id = text(v, "request_id")?;
                return require(
                    self.pending.contains_key(id)
                        || self.turns.values().any(|t| t.request == id && !t.terminal)
                        || self.logins.values().any(|(r, _, _, done)| r == id && !done),
                    "correlation",
                );
            }
        }
        let id = identity(v, "request_id")?;
        let (method, session, requested_turn, operation) =
            self.pending.remove(&id).ok_or("correlation")?;
        require(v["operation_id"] == operation, "correlation")?;
        require(text(v, "method")? == method, "correlation")?;
        if !session.is_null() {
            require(v["session_id"] == session, "correlation")?;
        }
        if !error.is_null() {
            return Ok(());
        }
        let p = &v["payload"];
        require(p.is_object(), "type")?;
        match method.as_str() {
            "initialize" => {
                self.preflight(p)?;
                require(
                    v["instance_id"] == self.instance && v["connection_id"] == self.connection,
                    "correlation",
                )
            }
            "turn.start" => {
                require(p["status"] == "accepted", "enum")?;
                let turn = identity(p, "turn_id")?;
                let session = identity(v, "session_id")?;
                require(!self.turns.contains_key(&turn), "correlation")?;
                self.turns.insert(
                    turn,
                    Turn {
                        request: id,
                        operation: identity(v, "operation_id")?,
                        session,
                        ..Turn::default()
                    },
                );
                Ok(())
            }
            "auth.login.start" => {
                require(
                    p["status"] == "started" && v["session_id"].is_null(),
                    "correlation",
                )?;
                let login = identity(p, "login_id")?;
                require(!self.logins.contains_key(&login), "correlation")?;
                self.logins.insert(
                    login,
                    (
                        id,
                        identity(v, "operation_id")?,
                        identity(p, "provider_id")?,
                        false,
                    ),
                );
                Ok(())
            }
            "turn.cancel" => {
                require(p["status"] == "cancellation_requested", "enum")?;
                let turn_id = identity(p, "turn_id")?;
                require(requested_turn == turn_id, "correlation")?;
                let turn = self.turns.get(&turn_id).ok_or("correlation")?;
                require(
                    identity(p, "session_id")? == turn.session && v["session_id"] == turn.session,
                    "correlation",
                )
            }
            "auth.login.cancel" => require(p["status"] == "cancellation_requested", "enum"),
            "status" => {
                text(p, "service")?;
                require(p["provider_auth_ready"].is_boolean(), "type")
            }
            _ => Err("unsupported_method"),
        }
    }
    fn event(&mut self, v: &Value) -> Check {
        let event = text(v, "event")?;
        require(
            EVENTS.contains(&event) && self.advertised.contains(event),
            "unexpected_event",
        )?;
        require(
            self.event_ids.insert(identity(v, "event_id")?),
            "duplicate_event",
        )?;
        let p = &v["payload"];
        if event.starts_with("auth.") {
            let login = text(p, "login_id")?;
            let (_, operation, provider, done) = self.logins.get_mut(login).ok_or("correlation")?;
            require(!*done, "late_event")?;
            require(
                v["operation_id"] == *operation
                    && v.get("session_id") == Some(&Value::Null)
                    && v.get("grant_generation") == Some(&Value::Null)
                    && v.get("live_sequence") == Some(&Value::Null)
                    && p["provider_id"] == *provider,
                "correlation",
            )?;
            let state = text(p, "state")?;
            if event == "auth.login.terminal" {
                require(
                    [
                        "exchange_succeeded",
                        "cancelled",
                        "callback_timeout",
                        "callback_failed",
                        "exchange_failed",
                        "auth_changed",
                        "storage_failed",
                        "internal_error",
                    ]
                    .contains(&state),
                    "enum",
                )?;
                require(p["cleanup_complete"] == true, "cleanup")?;
                *done = true;
            } else {
                require(
                    [
                        "authorization_url",
                        "waiting",
                        "callback_received",
                        "callback_accepted",
                    ]
                    .contains(&state),
                    "enum",
                )?;
                if state == "authorization_url" {
                    text(p, "url")?;
                    require(p["open_browser"] == true, "type")?;
                }
            }
            return Ok(());
        }
        let turn = self
            .turns
            .get_mut(text(p, "turn_id")?)
            .ok_or("correlation")?;
        require(!turn.terminal, "late_event")?;
        require(
            v["operation_id"] == turn.operation && v["session_id"] == turn.session,
            "correlation",
        )?;
        require(
            v["grant_generation"] == self.claim["generation"],
            "correlation",
        )?;
        let live_sequence = count(v, "live_sequence")?;
        require(
            live_sequence > self.live_sequence && live_sequence <= 9_007_199_254_740_991,
            "sequence",
        )?;
        self.live_sequence = live_sequence;
        let seq = count(p, "sequence")?;
        if event == "turn.started" {
            require(turn.sequence.is_none() && seq == 0, "sequence")?;
            require(
                p["session_id"] == turn.session && p["status"] == "started",
                "correlation",
            )?;
        } else {
            let previous = turn.sequence.ok_or("sequence")?;
            require(seq > previous, "sequence")?;
            turn.gaps += seq - previous - 1;
            match event {
                "turn.assistant_delta" => turn.text.push_str(text(p, "text")?),
                "turn.activity" => {
                    let activity = &p["activity"];
                    identity(activity, "activity_id")?;
                    if let Some(parent) = activity.get("parent_activity_id") {
                        require(parent.as_str().is_some(), "type")?;
                    }
                    // This compact reference renders lifecycle only. Other kinds need an adapter.
                    require(text(activity, "kind")? == "lifecycle", "enum")?;
                    require(
                        [
                            "tool",
                            "hook",
                            "context_injection",
                            "subagent_batch",
                            "subagent_task",
                            "assistant",
                            "diagnostic",
                            "compaction",
                            "activity",
                        ]
                        .contains(&text(activity, "category")?),
                        "enum",
                    )?;
                    require(
                        [
                            "queued",
                            "running",
                            "writing",
                            "completed",
                            "failed",
                            "cancelled",
                        ]
                        .contains(&text(activity, "status")?),
                        "enum",
                    )?;
                    require(activity["details_omitted"] == true, "type")?;
                }
                "turn.terminal" => {
                    require(p["session_id"] == turn.session, "correlation")?;
                    require(p.get("error").is_some(), "type")?;
                    if !p["error"].is_null() {
                        text(&p["error"], "code")?;
                        text(&p["error"], "message")?;
                    }
                    require(
                        ["committed", "failed"].contains(&text(p, "persistence")?),
                        "enum",
                    )?;
                    require(
                        ["completed", "cancelled", "failed"].contains(&text(p, "status")?),
                        "enum",
                    )?;
                    require(count(p, "activity_dropped")? == turn.gaps, "drops")?;
                    require(
                        p["activity_replay_available"] == false && p["replay_required"] == true,
                        "type",
                    )?;
                    turn.text = text(p, "assistant_text")?.into();
                    turn.terminal = true;
                }
                _ => return Err("unexpected_event"),
            }
        }
        turn.sequence = Some(seq);
        Ok(())
    }
    fn consume(&mut self, v: &Value) -> Check {
        require(
            v.to_string().len() as u64 <= bound(&self.limits, "max_record_bytes", 1048576),
            "bounds",
        )?;
        bounded(v, 0, &Value::Null)?;
        if !self.limits.is_null() {
            require(
                v["payload"].to_string().len() as u64
                    <= bound(&self.limits, "max_payload_bytes", 1048576),
                "bounds",
            )?;
            bounded(&v["payload"], 0, &self.limits)?;
        }
        require(v["protocol_version"] == 2, "version")?;
        if self.ready {
            require(
                v["instance_id"] == self.instance && v["connection_id"] == self.connection,
                "correlation",
            )?;
        }
        match text(v, "kind")? {
            "request" => self.request(v),
            "response" => self.response(v),
            "event" => self.event(v),
            _ => Err("enum"),
        }
    }
    fn finish(&self) -> Check {
        require(
            self.pending.is_empty()
                && self.turns.values().all(|t| t.terminal)
                && self.logins.values().all(|(_, _, _, done)| *done),
            "incomplete",
        )
    }
}

fn consumer_for_trace(trace: &Value) -> Consumer {
    let claim = trace["trusted_claim"].clone();
    Consumer {
        live_sequence: count(&claim, "live_sequence").unwrap(),
        claim,
        ..Consumer::default()
    }
}

fn validate_request(v: &Value, claim: &Value) -> Check {
    let fields = [
        "protocol_version",
        "kind",
        "request_id",
        "instance_id",
        "connection_id",
        "session_id",
        "operation_id",
        "control",
        "method",
        "payload",
    ];
    require(
        v.as_object()
            .ok_or("type")?
            .keys()
            .all(|k| fields.contains(&k.as_str())),
        "request_shape",
    )?;
    let method = text(v, "method")?;
    let payload = v["payload"].as_object().ok_or("type")?;
    let expected = match method {
        "status" => &[][..],
        "turn.start" => &["prompt"][..],
        "turn.cancel" => &["turn_id"][..],
        "auth.login.start" => &["provider_id"][..],
        _ => return Err("unsupported_method"),
    };
    require(
        payload.len() == expected.len() && payload.keys().all(|k| expected.contains(&k.as_str())),
        "request_shape",
    )?;
    for key in expected {
        require(
            !text(&v["payload"], key)?.trim().is_empty(),
            "request_shape",
        )?;
    }
    if method.starts_with("turn.") {
        require(
            v["session_id"] == claim["session_id"]
                && v["control"]
                    == serde_json::json!({"grant_id":claim["grant_id"], "generation":claim["generation"]}),
            "correlation",
        )?;
    } else {
        require(
            v["session_id"].is_null() && v["control"].is_null(),
            "request_shape",
        )?;
    }
    if method == "status" {
        require(v["operation_id"].is_null(), "request_shape")
    } else {
        identity(v, "operation_id").map(|_| ())
    }
}

fn lines(source: &str) -> Vec<Value> {
    source
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str(line).expect("fixture JSON"))
        .collect()
}

#[test]
fn consumer_scenarios() {
    let traces: BTreeMap<String, Value> =
        lines(include_str!("fixtures/application_service/traces.jsonl"))
            .into_iter()
            .map(|v| {
                assert_eq!(v["fixture_schema"], 1);
                (v["id"].as_str().unwrap().into(), v)
            })
            .collect();
    for case in lines(include_str!("fixtures/application_service/cases.jsonl")) {
        assert_eq!(case["fixture_schema"], 1);
        let id = case["id"].as_str().unwrap();
        let trace = &traces[case["trace"].as_str().unwrap()];
        let mut records = trace["records"].clone();
        for edit in case["edits"].as_array().unwrap() {
            let path = edit["path"].as_str().unwrap();
            if edit["remove"] == true {
                let (parent, key) = path.rsplit_once('/').unwrap();
                let target = records.pointer_mut(parent).unwrap();
                if let Some(object) = target.as_object_mut() {
                    assert!(object.remove(key).is_some());
                } else {
                    target
                        .as_array_mut()
                        .unwrap()
                        .remove(key.parse::<usize>().unwrap());
                }
            } else if let Some(target) = records.pointer_mut(path) {
                *target = edit["value"].clone();
            } else {
                let (parent, key) = path.rsplit_once('/').unwrap();
                records
                    .pointer_mut(parent)
                    .unwrap()
                    .as_object_mut()
                    .unwrap()
                    .insert(key.into(), edit["value"].clone());
            }
        }
        let mut consumer = consumer_for_trace(trace);
        let result = records
            .as_array()
            .unwrap()
            .iter()
            .try_for_each(|v| consumer.consume(v))
            .and_then(|()| consumer.finish());
        assert_eq!(
            result.err().unwrap_or("accept"),
            case["outcome"].as_str().unwrap(),
            "{id}"
        );
        if let Some(expected) = case.get("mutations_sent") {
            assert_eq!(
                consumer.mutations_sent,
                expected.as_u64().unwrap() as usize,
                "{id}"
            );
        }
        if let Some(expected) = case.get("assistant_text") {
            assert_eq!(
                consumer.turns.values().next().unwrap().text,
                expected.as_str().unwrap(),
                "{id}"
            );
        }
        if let Some(expected) = case.get("errors") {
            assert_eq!(consumer.errors, expected.as_u64().unwrap() as usize, "{id}");
        }
    }
}

#[test]
fn cancellation_requires_matching_payload_session() {
    let trace = lines(include_str!("fixtures/application_service/traces.jsonl")).remove(0);
    let records = trace["records"].as_array().unwrap();
    for session in [
        None,
        Some(Value::Null),
        Some(serde_json::json!("session-B")),
    ] {
        let mut consumer = consumer_for_trace(&trace);
        for record in &records[..10] {
            consumer.consume(record).unwrap();
        }
        let mut cancelled = records[10].clone();
        if let Some(session) = session {
            cancelled["payload"]["session_id"] = session;
        } else {
            cancelled["payload"]
                .as_object_mut()
                .unwrap()
                .remove("session_id");
        }
        assert!(consumer.consume(&cancelled).is_err(), "{cancelled}");
    }
}

#[test]
fn optional_extensions_remain_bounded() {
    let trace = lines(include_str!("fixtures/application_service/traces.jsonl")).remove(0);
    let records = trace["records"].as_array().unwrap();
    let mut nested = Value::Null;
    for _ in 0..33 {
        nested = serde_json::json!({"next": nested});
    }
    let too_many_fields: serde_json::Map<String, Value> = (0..129)
        .map(|n| (format!("field{n}"), Value::Null))
        .collect();
    for extension in [
        Value::String("é".repeat(32769)),
        Value::Array(vec![Value::Null; 129]),
        Value::Object(too_many_fields),
        nested,
    ] {
        let mut consumer = consumer_for_trace(&trace);
        consumer.consume(&records[0]).unwrap();
        let mut initialize = records[1].clone();
        initialize["future"] = extension;
        assert_eq!(consumer.consume(&initialize), Err("bounds"));
        assert!(!consumer.ready);
        assert_eq!(consumer.mutations_sent, 0);
    }
    let mut consumer = consumer_for_trace(&trace);
    for record in &records[..9] {
        consumer.consume(record).unwrap();
    }
    let string_limit = count(&consumer.limits, "max_string_bytes").unwrap() as usize;
    // Keys obey the advertised byte bound, not just the larger local ceiling.
    let mut next = records[8].clone();
    next["payload"]["future"] = serde_json::json!({"é".repeat(string_limit / 2): null});
    bounded(&next["payload"], 0, &consumer.limits).unwrap();
    next["payload"]["future"] = serde_json::json!({"é".repeat(string_limit / 2 + 1): null});
    assert!(
        next["payload"].to_string().len() as u64
            <= count(&consumer.limits, "max_payload_bytes").unwrap()
    );
    assert_eq!(consumer.consume(&next), Err("bounds"));

    // Each string is valid; only their combined serialized payload is oversized.
    let mut next = records[8].clone();
    next["payload"]["future"] =
        serde_json::json!(["x".repeat(string_limit), "y".repeat(string_limit)]);
    bounded(&next["payload"], 0, &consumer.limits).unwrap();
    assert!(next.to_string().len() as u64 <= count(&consumer.limits, "max_record_bytes").unwrap());
    assert!(
        next["payload"].to_string().len() as u64
            > count(&consumer.limits, "max_payload_bytes").unwrap()
    );
    assert_eq!(consumer.consume(&next), Err("bounds"));
}
