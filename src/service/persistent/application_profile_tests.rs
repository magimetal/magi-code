use super::*;

#[test]
fn callback_profile_is_unix_only_and_full_rfc_profile_remains_unadvertised() {
    for unix_transport in [false, true] {
        let temp = TempDir::new().unwrap();
        let mut coordinator = Coordinator::new(runtime(&temp)).unwrap();
        coordinator.unix_transport = unix_transport;
        let connection = coordinator.connect(Instant::now()).unwrap();
        let full = request(
            &coordinator,
            &connection,
            "initialize",
            None,
            None,
            None,
            json!({"supported_protocol_versions":[2],"requested_capabilities":["application_resources_v1"]}),
        );
        assert_eq!(
            invoke(&mut coordinator, &connection, full)["error"]["code"],
            "unsupported_capability"
        );
        let selected = request(
            &coordinator,
            &connection,
            "initialize",
            None,
            None,
            None,
            json!({"supported_protocol_versions":[2],"requested_capabilities":["application_callbacks_inline_v1"]}),
        );
        let selected = invoke(&mut coordinator, &connection, selected);
        if unix_transport {
            assert!(selected["error"].is_null());
            assert_eq!(
                selected["payload"]["capabilities"]["application_callbacks"]["registry"],
                false
            );
        } else {
            assert_eq!(selected["error"]["code"], "unsupported_capability");
        }
    }
}

#[test]
fn ordinary_v2_cannot_create_executors_or_submit_injected_turns() {
    let temp = TempDir::new().unwrap();
    let mut coordinator = Coordinator::new(runtime(&temp)).unwrap();
    coordinator.unix_transport = true;
    let connection = connect(&mut coordinator);
    let create_executor = request(
        &coordinator,
        &connection,
        "executor.create",
        None,
        None,
        Some("executor"),
        json!({}),
    );
    assert_eq!(
        invoke(&mut coordinator, &connection, create_executor)["error"]["code"],
        "unsupported_capability"
    );
    for method in ["executor.rotate", "executor.rotate_confirm"] {
        let rotation = request(
            &coordinator,
            &connection,
            method,
            None,
            None,
            Some(method),
            json!({}),
        );
        assert_eq!(
            invoke(&mut coordinator, &connection, rotation)["error"]["code"],
            "unsupported_capability"
        );
    }
    let capabilities = request(
        &coordinator,
        &connection,
        "capabilities",
        None,
        None,
        None,
        json!({}),
    );
    let capabilities = invoke(&mut coordinator, &connection, capabilities);
    assert!(
        capabilities["payload"]
            .get("application_callbacks")
            .is_none()
    );
    for method in ["executor.rotate", "executor.rotate_confirm"] {
        assert!(
            !capabilities["payload"]["operations"]
                .as_array()
                .unwrap()
                .contains(&json!(method))
        );
    }
    assert!(
        !capabilities["payload"]["events"]
            .as_array()
            .unwrap()
            .contains(&json!("turn.application_tool_call"))
    );
    let session = create(&mut coordinator, &connection);
    let grant = claim(&mut coordinator, &connection, &session);
    let start = request(
        &coordinator,
        &connection,
        "turn.start",
        Some(&session),
        Some(grant),
        Some("turn"),
        json!({"prompt":"do not start","application":{}}),
    );
    assert_eq!(
        invoke(&mut coordinator, &connection, start)["error"]["code"],
        "unsupported_capability"
    );
    assert!(coordinator.turn_preparation.is_none());
    assert_eq!(coordinator.actors[&session].phase, "idle");
}

#[test]
fn session_registry_retains_admitted_snapshots_and_releases_capacity_on_drop() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime(&temp);
    let mut state = super::super::super::application::ApplicationState::default();
    let mut revision = Value::Null;
    let mut pins = Vec::new();
    for index in 0..256 {
        let registered = state.registry.route("session", "session.resources.register", &json!({
            "expected_registry_revision":revision,"resource":{"kind":"skill","name":"instructions","description":"Captured","content":format!("revision {index}")}
        }), &runtime).unwrap();
        revision = registered["registry_revision"].clone();
        pins.push(state.capture_session("connection", "session", &json!({"expected_registry_revision":revision,"executor_id":null,"executor_generation":null})).unwrap());
    }
    let replacement = json!({"expected_registry_revision":revision,"resource":{"kind":"skill","name":"instructions","description":"Captured","content":"replacement"}});
    assert_eq!(
        state.registry.route(
            "session",
            "session.resources.register",
            &replacement,
            &runtime
        ),
        Err(Code::LimitExceeded)
    );
    state
        .registry
        .route(
            "session",
            "session.resources.clear",
            &json!({"expected_registry_revision":revision}),
            &runtime,
        )
        .unwrap();
    assert_eq!(pins[0].skill.as_deref(), Some("revision 0"));
    let fresh = json!({"expected_registry_revision":null,"resource":{"kind":"skill","name":"instructions","description":"Captured","content":"fresh"}});
    assert_eq!(
        state
            .registry
            .route("other", "session.resources.register", &fresh, &runtime),
        Err(Code::LimitExceeded)
    );
    drop(pins);
    let registered = state
        .registry
        .route("other", "session.resources.register", &fresh, &runtime)
        .unwrap();
    let captured = state.capture_session("connection", "other", &json!({"expected_registry_revision":registered["registry_revision"],"executor_id":null,"executor_generation":null})).unwrap();
    assert_eq!(captured.skill.as_deref(), Some("fresh"));
}

#[test]
fn maximum_multi_tool_captures_share_instructions_until_callback_cleanup() {
    use super::super::super::application::ApplicationState;
    use std::sync::Mutex;

    let temp = TempDir::new().unwrap();
    let runtime = runtime(&temp);
    let state = Arc::new(Mutex::new(ApplicationState::default()));
    let mut locked = state.lock().unwrap();
    let issued = locked
        .route(
            "connection",
            "executor.create",
            None,
            &json!({}),
            Instant::now(),
        )
        .unwrap();
    locked
        .route(
            "connection",
            "executor.confirm",
            None,
            &json!({
                "executor_id":issued["executor_id"],"resume_secret":issued["resume_secret"]
            }),
            Instant::now(),
        )
        .unwrap();
    let schema =
        json!({"type":"object","properties":{},"required":[],"additionalProperties":false});
    let mut revision = Value::Null;
    for index in 0..16 {
        let registered = locked
            .registry
            .route(
                "session",
                "session.resources.register",
                &json!({
                    "expected_registry_revision":revision,"resource":{"kind":"tool","contract":{
                        "name":format!("client_tool_{index}"),"description":"Captured callback",
                        "input_schema":schema,"output_schema":schema
                    }}
                }),
                &runtime,
            )
            .unwrap();
        revision = registered["registry_revision"].clone();
    }
    let mut callbacks = Vec::new();
    let mut instruction_allocations = Vec::new();
    // 60 pinned revisions consume 1,020 of the 1,024 retained resource slots.
    for index in 0..60 {
        let registered = locked.registry.route("session", "session.resources.register", &json!({
            "expected_registry_revision":revision,"resource":{"kind":"skill","name":"instructions",
                "description":"Captured","content":"x".repeat(16_383)}
        }), &runtime).unwrap();
        revision = registered["registry_revision"].clone();
        let captured = locked.capture_session("connection", "session", &json!({
            "expected_registry_revision":revision,"executor_id":issued["executor_id"],"executor_generation":1
        })).unwrap();
        let skill = captured.skill.as_ref().unwrap();
        // One snapshot, one capture, and sixteen tools reference the same allocation.
        assert_eq!(Arc::strong_count(skill), 18);
        instruction_allocations.push(Arc::downgrade(skill));
        drop(locked);
        let tools = captured.tools(
            Arc::clone(&state),
            "session".into(),
            format!("turn-{index}"),
        );
        assert_eq!(tools.definitions.len(), 16);
        assert_eq!(Arc::strong_count(skill), 34);
        callbacks.push(tools);
        drop(captured);
        locked = state.lock().unwrap();
    }
    locked
        .registry
        .route(
            "session",
            "session.resources.clear",
            &json!({
                "expected_registry_revision":revision
            }),
            &runtime,
        )
        .unwrap();
    let replacement = json!({"expected_registry_revision":null,"resource":{
        "kind":"skill","name":"replacement","description":"","content":"new"
    }});
    // Four remaining slots can be used; a fifth must stay blocked by worker captures.
    for index in 0..4 {
        locked
            .registry
            .route(
                &format!("other-{index}"),
                "session.resources.register",
                &replacement,
                &runtime,
            )
            .unwrap();
    }
    assert_eq!(
        locked.registry.route(
            "blocked",
            "session.resources.register",
            &replacement,
            &runtime
        ),
        Err(Code::LimitExceeded)
    );
    for index in 0..60 {
        locked.finish_turn(&format!("turn-{index}"));
    }
    assert!(
        instruction_allocations
            .iter()
            .all(|skill| skill.upgrade().is_some())
    );
    assert_eq!(
        locked.registry.route(
            "blocked",
            "session.resources.register",
            &replacement,
            &runtime
        ),
        Err(Code::LimitExceeded)
    );
    drop(callbacks);
    assert!(
        instruction_allocations
            .iter()
            .all(|skill| skill.upgrade().is_none())
    );
    locked
        .registry
        .route(
            "blocked",
            "session.resources.register",
            &replacement,
            &runtime,
        )
        .unwrap();
}

#[test]
fn session_registry_rejects_collisions_stale_revisions_and_combined_skill_overflow() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime(&temp);
    let mut state = super::super::super::application::ApplicationState::default();
    for name in ["bash", "mcp_external", "Bad_name"] {
        assert_eq!(
            state.registry.route(
                "session",
                "session.resources.register",
                &json!({"expected_registry_revision":null,
            "resource":{"kind":"skill","name":name,"description":"","content":"instructions"}}),
                &runtime
            ),
            Err(Code::InvalidPayload)
        );
    }
    let registered = state
        .registry
        .route(
            "session",
            "session.resources.register",
            &json!({"expected_registry_revision":null,
        "resource":{"kind":"skill","name":"first","description":"","content":"x".repeat(8192)}}),
            &runtime,
        )
        .unwrap();
    let second = json!({"expected_registry_revision":registered["registry_revision"],
        "resource":{"kind":"skill","name":"second","description":"","content":"y".repeat(8192)}});
    assert_eq!(
        state
            .registry
            .route("session", "session.resources.register", &second, &runtime),
        Err(Code::LimitExceeded)
    );
    assert_eq!(
        state.registry.route(
            "session",
            "session.resources.clear",
            &json!({"expected_registry_revision":"stale"}),
            &runtime
        ),
        Err(Code::InvalidPayload)
    );
    let listed = state
        .registry
        .route("session", "session.resources.list", &json!({}), &runtime)
        .unwrap();
    assert_eq!(listed["entries"].as_array().unwrap().len(), 1);
    assert_eq!(listed["registry_revision"], registered["registry_revision"]);
    assert!(!listed.to_string().contains(&"x".repeat(100)));
}

#[test]
fn session_callback_profile_requires_exclusive_unix_negotiation() {
    for (unix, profiles, accepted) in [
        (false, json!(["application_callbacks_session_v1"]), false),
        (
            true,
            json!([
                "application_callbacks_session_v1",
                "application_callbacks_inline_v1"
            ]),
            false,
        ),
        (true, json!(["application_callbacks_session_v1"]), true),
    ] {
        let temp = TempDir::new().unwrap();
        let mut coordinator = Coordinator::new(runtime(&temp)).unwrap();
        coordinator.unix_transport = unix;
        let connection = coordinator.connect(Instant::now()).unwrap();
        let init = request(
            &coordinator,
            &connection,
            "initialize",
            None,
            None,
            None,
            json!({"supported_protocol_versions":[2],"requested_capabilities":profiles}),
        );
        let response = invoke(&mut coordinator, &connection, init);
        assert_eq!(response["error"].is_null(), accepted, "{response}");
        if accepted {
            assert_eq!(
                response["payload"]["capabilities"]["application_callbacks"]["max_tools"],
                16
            );
            assert_eq!(
                response["payload"]["capabilities"]["application_callbacks"]["registry"],
                true
            );
        }
    }
}

#[test]
fn session_registry_global_resource_count_includes_removed_pins() {
    let temp = TempDir::new().unwrap();
    let runtime = runtime(&temp);
    let mut state = super::super::super::application::ApplicationState::default();
    let mut revision = Value::Null;
    for index in 0..16 {
        let registered = state.registry.route("session", "session.resources.register", &json!({"expected_registry_revision":revision,
            "resource":{"kind":"skill","name":format!("skill_{index}"),"description":"","content":"text"}}), &runtime).unwrap();
        revision = registered["registry_revision"].clone();
    }
    let mut pins = Vec::new();
    for index in 0..64 {
        pins.push(state.capture_session("connection", "session", &json!({"expected_registry_revision":revision,"executor_id":null,"executor_generation":null})).unwrap());
        let result = state.registry.route("session", "session.resources.register", &json!({"expected_registry_revision":revision,
            "resource":{"kind":"skill","name":"skill_0","description":"","content":format!("revision {index}")}}), &runtime);
        if index == 63 {
            assert_eq!(result, Err(Code::LimitExceeded));
        } else {
            revision = result.unwrap()["registry_revision"].clone();
        }
    }
    state
        .registry
        .route(
            "session",
            "session.resources.clear",
            &json!({"expected_registry_revision":revision}),
            &runtime,
        )
        .unwrap();
    let fresh = json!({"expected_registry_revision":null,"resource":{"kind":"skill","name":"fresh","description":"","content":"new"}});
    assert_eq!(
        state
            .registry
            .route("other", "session.resources.register", &fresh, &runtime),
        Err(Code::LimitExceeded)
    );
    drop(pins);
    assert!(
        state
            .registry
            .route("other", "session.resources.register", &fresh, &runtime)
            .is_ok()
    );
}
