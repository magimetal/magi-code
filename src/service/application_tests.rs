use super::*;
use std::sync::atomic::{AtomicBool, Ordering};

fn setup() -> (SharedApplicationState, InlineTurn, Value) {
    let mut state = ApplicationState::default();
    let issued = state
        .route("first", "executor.create", None, &json!({}), Instant::now())
        .unwrap();
    let proof =
        json!({"executor_id":issued["executor_id"],"resume_secret":issued["resume_secret"]});
    state
        .route("first", "executor.confirm", None, &proof, Instant::now())
        .unwrap();
    let schema = json!({"type":"object","properties":{"text":{"type":"string","maxLength":128}},"required":["text"],"additionalProperties":false});
    let turn = state.capture("first", &json!({"executor_id":issued["executor_id"],"executor_generation":1,"tool":{"name":"client_echo","description":"Echo","input_schema":schema,"output_schema":schema},"skill":null})).unwrap();
    (Arc::new(Mutex::new(state)), turn, proof)
}
fn start(
    state: SharedApplicationState,
    turn: &InlineTurn,
    cancellation: Arc<AtomicBool>,
) -> std::thread::JoinHandle<ToolResult> {
    let tools = turn.tools(state, "session".into(), "turn".into());
    std::thread::spawn(move || {
        let mut context = ToolDispatchContext::new(None, None);
        context.provider_call_id = Some("provider-id".into());
        context.application_call_id = Some("persisted-call-id".into());
        context.cancellation = crate::cancellation::AgentCancellation::new(cancellation);
        (tools.callback)("client_echo", json!({"text":"input"}), &context)
    })
}
fn wait_for_call(state: &SharedApplicationState, dispatched: bool) {
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        if state
            .lock()
            .unwrap()
            .calls
            .get("persisted-call-id")
            .is_some_and(|call| call.dispatched == dispatched)
        {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "call did not reach expected state"
        );
        std::thread::sleep(Duration::from_millis(1));
    }
}
fn submit(
    state: &mut ApplicationState,
    connection: &str,
    turn: &InlineTurn,
    generation: u64,
) -> Result<Value, Code> {
    state.route(connection, "turn.application_tool_result", Some("session"), &json!({
        "executor_id":turn.executor_id,"executor_generation":generation,"turn_id":"turn","call_id":"persisted-call-id",
        "revision_sha256":turn.manifest()["revision_sha256"],"outcome":{"status":"success","value":{"text":"retained result"}}
    }), Instant::now())
}

#[test]
fn resume_fences_old_socket_and_preserves_deadline_without_redispatch() {
    let (state, turn, proof) = setup();
    let worker = start(Arc::clone(&state), &turn, Arc::new(AtomicBool::new(false)));
    wait_for_call(&state, true);
    {
        let mut state = state.lock().unwrap();
        assert_eq!(state.drain_events().len(), 1);
        let deadline = state.calls["persisted-call-id"].deadline;
        let resumed = state
            .route("second", "executor.resume", None, &proof, Instant::now())
            .unwrap();
        assert_eq!(resumed["executor_generation"], 2);
        assert!(submit(&mut state, "first", &turn, 1).is_err());
        assert!(submit(&mut state, "second", &turn, 1).is_err());
        assert_eq!(state.calls["persisted-call-id"].deadline, deadline);
        submit(&mut state, "second", &turn, 2).unwrap();
        assert!(submit(&mut state, "second", &turn, 2).is_err());
    }
    assert!(worker.join().unwrap().success);
    assert!(state.lock().unwrap().drain_events().is_empty());
}

#[test]
fn callback_need_starts_availability_wait_and_resume_allows_first_dispatch() {
    let (state, turn, proof) = setup();
    state
        .lock()
        .unwrap()
        .disconnect("first", Instant::now() - Duration::from_secs(80));
    let worker = start(Arc::clone(&state), &turn, Arc::new(AtomicBool::new(false)));
    wait_for_call(&state, false);
    {
        let mut state = state.lock().unwrap();
        assert!(
            state.calls["persisted-call-id"].deadline > Instant::now() + Duration::from_secs(58)
        );
        assert!(state.drain_events().is_empty());
        state
            .route("second", "executor.resume", None, &proof, Instant::now())
            .unwrap();
    }
    wait_for_call(&state, true);
    {
        let mut state = state.lock().unwrap();
        let events = state.drain_events();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].connection, "second");
        assert_eq!(events[0].payload["timeout_ms"], 120_000);
        submit(&mut state, "second", &turn, 2).unwrap();
    }
    assert!(worker.join().unwrap().success);
}

#[test]
fn availability_and_execution_expiry_close_calls_and_reject_late_results() {
    for dispatched in [false, true] {
        let (state, turn, _) = setup();
        if !dispatched {
            state.lock().unwrap().disconnect("first", Instant::now());
        }
        let worker = start(Arc::clone(&state), &turn, Arc::new(AtomicBool::new(false)));
        wait_for_call(&state, dispatched);
        {
            let mut state = state.lock().unwrap();
            state.drain_events();
            state.calls.get_mut("persisted-call-id").unwrap().deadline = Instant::now();
            assert!(submit(&mut state, "first", &turn, 1).is_err());
        }
        let result = worker.join().unwrap();
        assert!(!result.success);
        assert_eq!(
            result.content,
            if dispatched {
                "tool_timeout"
            } else {
                "executor_unavailable"
            }
        );
        assert_eq!(
            result.metadata["external_effects"],
            if dispatched {
                "uncertain"
            } else {
                "not_dispatched"
            }
        );
        let events = state.lock().unwrap().drain_events();
        if dispatched {
            assert_eq!(events[0].name, "turn.application_tool_cancel");
        } else {
            assert!(events.is_empty());
        }
    }
}

#[test]
fn accepted_result_wins_over_later_stop_but_stop_rejects_new_results() {
    for accepted_first in [false, true] {
        let (state, turn, _) = setup();
        let cancellation = Arc::new(AtomicBool::new(false));
        let worker = start(Arc::clone(&state), &turn, Arc::clone(&cancellation));
        wait_for_call(&state, true);
        {
            let mut state = state.lock().unwrap();
            if accepted_first {
                submit(&mut state, "first", &turn, 1).unwrap();
            }
            cancellation.store(true, Ordering::SeqCst);
            assert!(submit(&mut state, "first", &turn, 1).is_err());
        }
        assert_eq!(worker.join().unwrap().success, accepted_first);
    }
}

#[test]
fn strict_contracts_reject_invalid_timeouts_schemas_and_collisions() {
    let (state, turn, _) = setup();
    let state = state.lock().unwrap();
    let value = serde_json::to_value(&turn).unwrap();
    for invalid in [
        json!(null),
        json!(999),
        json!(600_001),
        json!(1.5),
        json!("120000"),
    ] {
        let mut value = value.clone();
        value["tool"]["timeout_ms"] = invalid;
        assert!(state.capture("first", &value).is_err());
    }
    for timeout in [1000, 600000] {
        let mut value = value.clone();
        value["tool"]["timeout_ms"] = json!(timeout);
        assert_eq!(
            state.capture("first", &value).unwrap().tool.timeout_ms,
            timeout
        );
    }
    let mut omitted = value.clone();
    omitted["tool"]
        .as_object_mut()
        .unwrap()
        .remove("timeout_ms");
    assert_eq!(
        state.capture("first", &omitted).unwrap().tool.timeout_ms,
        120_000
    );
    for name in ["read", "mcp__echo", "Uppercase", "with-dash"] {
        let mut value = value.clone();
        value["tool"]["name"] = json!(name);
        assert!(state.capture("first", &value).is_err());
    }
    let mut unknown = value.clone();
    unknown["tool"]["input_schema"]["properties"]["text"]["pattern"] = json!(".*");
    assert!(state.capture("first", &unknown).is_err());
    let mut non_required = value;
    non_required["tool"]["output_schema"]["required"] = json!([]);
    assert!(state.capture("first", &non_required).is_err());
}

#[test]
fn unconfirmed_expired_and_released_secrets_cannot_authorize() {
    let mut state = ApplicationState::default();
    let now = Instant::now();
    let issued = state
        .route("first", "executor.create", None, &json!({}), now)
        .unwrap();
    let id = issued["executor_id"].as_str().unwrap();
    assert!(state.authorize("first", id, 1).is_err());
    let proof = json!({"executor_id":id,"resume_secret":issued["resume_secret"]});
    assert!(
        state
            .route(
                "second",
                "executor.resume",
                None,
                &proof,
                now + Duration::from_secs(60)
            )
            .is_err()
    );
    let (state, turn, proof) = setup();
    let mut state = state.lock().unwrap();
    state
        .route(
            "first",
            "executor.release",
            None,
            &json!({"executor_id":turn.executor_id,"executor_generation":1}),
            Instant::now(),
        )
        .unwrap();
    assert!(
        state
            .route("second", "executor.resume", None, &proof, Instant::now())
            .is_err()
    );
}
