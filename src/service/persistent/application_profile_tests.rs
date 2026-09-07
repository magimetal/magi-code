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
