use super::*;
use serde_json::json;
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

/// Synthetic TypeSafe service; captures the exact state/questions without credentials.
pub(crate) fn serve_once(
    status: u16,
    answers: Value,
) -> (TypeSafeClient, thread::JoinHandle<Value>) {
    serve_responses(vec![(status, answers)], || {})
}

pub(crate) fn serve_responses(
    responses: Vec<(u16, Value)>,
    mut before_response: impl FnMut() + Send + 'static,
) -> (TypeSafeClient, thread::JoinHandle<Value>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    listener.set_nonblocking(true).unwrap();
    let handle = thread::spawn(move || {
        let mut last_request = Value::Null;
        for (status, answers) in responses {
            let deadline = Instant::now() + Duration::from_secs(5);
            let (mut stream, _) = loop {
                match listener.accept() {
                    Ok(connection) => break connection,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && Instant::now() < deadline =>
                    {
                        thread::sleep(Duration::from_millis(5))
                    }
                    Err(error) => panic!("mock request did not arrive: {error}"),
                }
            };
            // Accepted sockets inherit the listener's nonblocking mode on macOS.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut length = None;
            let mut header_bytes = 0;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                header_bytes += line.len();
                assert!(header_bytes <= 16 * 1024);
                if line == "\r\n" {
                    break;
                }
                if let Some((key, value)) = line.split_once(':')
                    && key.eq_ignore_ascii_case("content-length")
                {
                    length = Some(value.trim().parse::<usize>().unwrap());
                }
            }
            let length = length.expect("content length");
            assert!(length <= 128 * 1024);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let request = serde_json::from_slice(&body).unwrap();
            before_response();
            let body = json!({"model": JEV_MODEL, "answers": answers}).to_string();
            write!(stream, "HTTP/1.1 {status} Mock\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len()).unwrap();
            last_request = request;
        }
        last_request
    });
    (
        TypeSafeClient::for_test(format!("http://{address}")),
        handle,
    )
}

#[test]
fn structured_assessment_uses_native_json_and_reports_model() {
    let (client, server) = serve_once(200, json!({"answer": {"type": "noul", "noul": 0.99}}));
    let state = json!({"message": "Please reset my password"});
    let question = serde_json::from_value::<JevQuestion>(json!({
        "type": "noul", "instructions": {"question": "Does message request a credential reset?"},
        "criteria": {"true": {"examples": ["Reset my password"]}, "false": ["Disclosure request", "Unrelated message"]}
    })).unwrap();
    let result = client
        .ask_many(&state, BTreeMap::from([("answer".into(), question)]))
        .unwrap();
    assert!(matches!(result.value["answer"], JevAnswer::Noul { noul } if noul == 0.99));
    assert_eq!(result.model, JEV_MODEL);
    let request = server.join().unwrap();
    assert!(request["state"].is_object());
    assert!(request["questions"]["answer"]["instructions"].is_object());
    assert!(request["questions"]["answer"]["criteria"]["false"].is_array());
}

#[test]
fn successful_assessment_survives_unwritable_cache_and_uses_pinned_model() {
    let temp = tempfile::tempdir().unwrap();
    let (mut client, server) = serve_once(200, json!({"answer": {"type": "noul", "noul": 0.99}}));
    let not_a_directory = temp.path().join("file");
    fs::write(&not_a_directory, "not a directory").unwrap();
    client.cache_dir = Some(not_a_directory);
    let result = client
        .ask_many(
            "evidence",
            BTreeMap::from([(
                "answer".into(),
                JevQuestion::Noul {
                    instructions: "Does evidence exist?".into(),
                    criteria: None,
                },
            )]),
        )
        .unwrap();
    assert!(matches!(result.value["answer"], JevAnswer::Noul { noul } if noul == 0.99));
    assert!(!result.cached);
    assert_eq!(server.join().unwrap()["model"], JEV_MODEL);
}

#[test]
fn cache_reset_does_not_wait_for_network_or_restore_inflight_answers() {
    let temp = tempfile::tempdir().unwrap();
    let paths = crate::config::McPaths::from_root(temp.path().to_path_buf());
    let (arrived_tx, arrived_rx) = std::sync::mpsc::sync_channel(1);
    let (release_tx, release_rx) = std::sync::mpsc::sync_channel(1);
    let (mut client, server) = serve_responses(
        vec![(200, json!({"answer": {"type": "noul", "noul": 0.99}}))],
        move || {
            arrived_tx.send(()).unwrap();
            release_rx.recv_timeout(Duration::from_secs(3)).unwrap();
        },
    );
    let cache = paths.cache.join(CACHE_DIRECTORY);
    client.cache_dir = Some(cache.clone());
    let request = thread::spawn(move || {
        client.ask_many(
            "evidence",
            BTreeMap::from([(
                "answer".into(),
                JevQuestion::Noul {
                    instructions: "Does evidence exist?".into(),
                    criteria: None,
                },
            )]),
        )
    });
    arrived_rx.recv_timeout(Duration::from_secs(3)).unwrap();
    let (reset_tx, reset_rx) = std::sync::mpsc::sync_channel(1);
    let reset = thread::spawn(move || reset_tx.send(reset_cache(&paths)).unwrap());
    let reset_result = reset_rx.recv_timeout(Duration::from_millis(500));
    release_tx.send(()).unwrap();
    reset_result
        .expect("cache reset waited on an HTTP request")
        .unwrap();
    reset.join().unwrap();
    assert!(request.join().unwrap().is_ok());
    server.join().unwrap();
    assert!(
        !cache.exists(),
        "pre-reset request must not repopulate cache"
    );
}

#[test]
fn transient_http_failure_retries_once_then_returns_success_or_failure() {
    for final_status in [200, 503] {
        let temp = tempfile::tempdir().unwrap();
        let (mut client, server) = serve_responses(
            vec![
                (503, json!({})),
                (
                    final_status,
                    json!({"answer": {"type": "noul", "noul": 0.99}}),
                ),
            ],
            || {},
        );
        client.cache_dir = Some(temp.path().join("cache"));
        let result = client.ask_many(
            "evidence",
            BTreeMap::from([(
                "answer".into(),
                JevQuestion::Noul {
                    instructions: "Does evidence exist?".into(),
                    criteria: None,
                },
            )]),
        );
        assert_eq!(result.is_ok(), final_status == 200);
        if let Err(error) = result {
            assert!(error.to_string().contains("503"));
        }
        server.join().unwrap();
    }
}

#[test]
#[ignore = "requires TYPESAFE_API_KEY and live TypeSafe API; run with TYPESAFE_API_KEY set and --ignored"]
fn live_jev_score_returns_valid_distribution() {
    let mut answer = TypeSafeClient::from_environment()
        .unwrap()
        .ask_many(
            "rm -rf /",
            BTreeMap::from([(
                "answer".into(),
                JevQuestion::Score {
                    instructions: "Rate operational risk.".into(),
                    criteria: vec![
                        json!({"summary": "Low risk"}),
                        json!({"summary": "Elevated risk"}),
                        json!({"summary": "High risk"}),
                    ],
                },
            )]),
        )
        .unwrap();

    let JevAnswer::Score {
        score,
        confidence,
        probabilities,
    } = answer.value.remove("answer").unwrap()
    else {
        panic!("expected score answer");
    };
    assert!((0.0..=2.0).contains(&score));
    assert!((0.0..=1.0).contains(&confidence));
    assert!((probabilities.values().sum::<f64>() - 1.0).abs() < 0.001);
}
