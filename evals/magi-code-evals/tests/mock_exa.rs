use magi_code_evals::{MockExaResponse, MockExaResult, MockExaServer};
use std::time::Duration;

#[test]
fn mock_exa_server_starts_on_random_localhost_port_and_returns_canned_search_response() {
    let server = MockExaServer::start(vec![MockExaResponse::search_results(vec![
        MockExaResult::new("Rust", "https://www.rust-lang.org").highlight("safe systems"),
    ])])
    .expect("start mock exa");

    assert!(server.base_url().starts_with("http://127.0.0.1:"));
    let response = reqwest::blocking::Client::new()
        .post(format!("{}/search", server.base_url()))
        .header("x-api-key", "mock-key")
        .json(&serde_json::json!({"query": "rust", "numResults": 1}))
        .send()
        .expect("send request");
    let body: serde_json::Value = response.json().expect("json body");
    let request = server.recv_request().expect("request captured");

    server.finish().expect("mock server thread");
    assert!(request.starts_with("POST /search HTTP/1.1"), "{request}");
    assert!(request.contains("\"query\":\"rust\""), "{request}");
    assert_eq!(body["results"][0]["title"], "Rust");
}

#[test]
fn mock_exa_server_supports_multi_query_canned_responses() {
    let server = MockExaServer::start(vec![
        MockExaResponse::single_result("One", "https://one.example", "first"),
        MockExaResponse::single_result("Two", "https://two.example", "second"),
    ])
    .expect("start mock exa");
    let client = reqwest::blocking::Client::new();

    let first: serde_json::Value = client
        .post(format!("{}/search", server.base_url()))
        .json(&serde_json::json!({"query": "one"}))
        .send()
        .expect("send first")
        .json()
        .expect("first json");
    let second: serde_json::Value = client
        .post(format!("{}/search", server.base_url()))
        .json(&serde_json::json!({"query": "two"}))
        .send()
        .expect("send second")
        .json()
        .expect("second json");
    let first_request = server.recv_request().expect("first request");
    let second_request = server.recv_request().expect("second request");

    server.finish().expect("mock server thread");
    assert!(
        first_request.contains("\"query\":\"one\""),
        "{first_request}"
    );
    assert!(
        second_request.contains("\"query\":\"two\""),
        "{second_request}"
    );
    assert_eq!(first["results"][0]["title"], "One");
    assert_eq!(second["results"][0]["title"], "Two");
}

#[test]
fn mock_exa_server_supports_error_malformed_truncation_and_timeout_scenarios() {
    let server = MockExaServer::start(vec![
        MockExaResponse::missing_api_key(),
        MockExaResponse::malformed_json(),
        MockExaResponse::large_result(128),
        MockExaResponse::empty_results().with_delay(Duration::from_millis(100)),
    ])
    .expect("start mock exa");
    let client = reqwest::blocking::Client::builder()
        .timeout(Duration::from_millis(20))
        .build()
        .expect("client");

    let missing_key_status = client
        .post(format!("{}/search", server.base_url()))
        .send()
        .expect("missing key response")
        .status();
    let malformed = client
        .post(format!("{}/search", server.base_url()))
        .send()
        .expect("malformed response")
        .text()
        .expect("malformed text");
    let large: serde_json::Value = client
        .post(format!("{}/search", server.base_url()))
        .send()
        .expect("large response")
        .json()
        .expect("large json");
    let timeout = client.post(format!("{}/search", server.base_url())).send();

    let _ = server.recv_request().expect("missing key request");
    let _ = server.recv_request().expect("malformed request");
    let _ = server.recv_request().expect("large request");
    let _ = server.recv_request().expect("timeout request");
    server.finish().expect("mock server thread");

    assert_eq!(missing_key_status, reqwest::StatusCode::UNAUTHORIZED);
    assert_eq!(malformed, "not-json");
    assert_eq!(
        large["results"][0]["text"]
            .as_str()
            .expect("large text")
            .len(),
        128
    );
    assert!(timeout.expect_err("request should time out").is_timeout());
}
