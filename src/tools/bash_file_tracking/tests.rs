use super::*;
use crate::{output::ToolDispatchContext, tools::ToolRuntime};
use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    thread,
};

// Synthetic judgments test transport and file-pane plumbing, not live model accuracy.
fn judgment_server(
    operations: Vec<(&'static str, f64, f64)>,
) -> (TypeSafeClient, thread::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    listener.set_nonblocking(true).unwrap();
    let address = listener.local_addr().unwrap();
    let handle = thread::spawn(move || {
        for (operation, confidence, probability) in operations {
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                if let Ok((stream, _)) = listener.accept() {
                    break stream;
                }
                assert!(Instant::now() < deadline, "expected classifier request");
                thread::sleep(Duration::from_millis(5));
            };
            // Accepted sockets inherit the listener's nonblocking mode on macOS.
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut length = 0;
            loop {
                let mut line = String::new();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    length = value.trim().parse::<usize>().unwrap();
                }
            }
            assert!(length < 128 * 1024);
            let mut body = vec![0; length];
            reader.read_exact(&mut body).unwrap();
            let request: Value = serde_json::from_slice(&body).unwrap();
            let state: Value = serde_json::from_str(request["state"].as_str().unwrap()).unwrap();
            assert!(state.get("cwd").is_none());
            let answers: serde_json::Map<String, Value> = state["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .map(|(index, path)| {
                    let choice = if path == "new file.txt" {
                        operation
                    } else {
                        "none"
                    };
                    (
                        index.to_string(),
                        json!({"type": "choice", "choice": choice,
                        "confidence": confidence, "probabilities": {choice: probability}}),
                    )
                })
                .collect();
            let response = json!({"answers": answers}).to_string();
            write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", response.len(), response).unwrap();
        }
    });
    (
        TypeSafeClient::for_test(format!("http://{address}")),
        handle,
    )
}

#[test]
fn bash_file_tracking_records_activity_without_granting_edit_anchors() {
    let temp = tempfile::tempdir().unwrap();
    let mut runtime = ToolRuntime::new(temp.path()).unwrap();
    let args = |command: &str| json!({"command": command, "intent": "Test shell file activity"});
    std::fs::write(temp.path().join("new file.txt"), "old").unwrap();
    let disabled = runtime.dispatch("bash", args("cat 'new file.txt'"));
    assert!(disabled.success);
    assert!(disabled.metadata.get("inferred_file_activity").is_none());
    assert!(disabled.metadata.get("bash_file_tracking").is_none());

    let (client, server) = judgment_server(vec![("write", 0.99, 0.99), ("edit", 0.99, 0.99)]);
    runtime.bash_file_tracking = Some(client);
    for (command, operation) in [
        ("printf old | tee 'new file.txt'", "write"),
        ("sed -i.bak 's/old/new/' 'new file.txt'", "edit"),
        ("cat 'new file.txt'", "read"),
    ] {
        let outcome = runtime.dispatch_with_context_outcome(
            "bash",
            args(command),
            ToolDispatchContext::new(None, None),
        );
        assert!(outcome.result.success, "{}", outcome.result.content);
        let activity = &outcome.result.metadata["inferred_file_activity"];
        assert_eq!(
            activity.as_array().unwrap().len(),
            1,
            "{command}: {activity}"
        );
        assert_eq!(activity[0]["operation"], operation);
        assert_eq!(
            activity[0]["path"],
            temp.path()
                .canonicalize()
                .unwrap()
                .join("new file.txt")
                .to_string_lossy()
                .as_ref()
        );
        assert!(outcome.changed_paths.is_empty());
        assert!(outcome.touched_paths.is_empty());
        assert!(!outcome.result.content.contains("inferred_file_activity"));
        let restored: crate::tools::ToolResult =
            serde_json::from_value(serde_json::to_value(&outcome.result).unwrap()).unwrap();
        assert_eq!(restored.metadata["inferred_file_activity"], *activity);
        assert_eq!(
            restored.metadata["bash_file_tracking"],
            serde_json::json!({
                "status": "completed", "source": if operation == "read" { "shell" } else { "jev" }
            })
        );
    }
    server.join().unwrap();
    let tag = crate::tools::hash_edit::format::compute_file_hash("new");
    let edit = json!({"input": format!("[new file.txt#{tag}]\nSWAP 1:\n+changed\n")});
    assert!(!runtime.dispatch("hash_edit", edit.clone()).success);
    assert_eq!(
        std::fs::read_to_string(temp.path().join("new file.txt")).unwrap(),
        "new"
    );
    assert!(
        runtime
            .dispatch("read", json!({"paths": ["new file.txt"]}))
            .success
    );
    assert!(runtime.dispatch("hash_edit", edit).success);

    #[cfg(unix)]
    {
        std::fs::create_dir_all(temp.path().join("real/nested")).unwrap();
        std::fs::write(temp.path().join("real/nested/new file.txt"), "elsewhere").unwrap();
        std::os::unix::fs::symlink("real/nested", temp.path().join("link")).unwrap();
        let result = runtime.dispatch("bash", args("cat 'link/new file.txt'"));
        assert!(result.success, "{}", result.content);
        assert_eq!(
            result.metadata["inferred_file_activity"][0]["path"],
            temp.path()
                .canonicalize()
                .unwrap()
                .join("real/nested/new file.txt")
                .to_string_lossy()
                .as_ref()
        );
        std::os::unix::fs::symlink("new file.txt", temp.path().join("alias.txt")).unwrap();
        let result = runtime.dispatch("bash", args("cat alias.txt"));
        assert!(result.success, "{}", result.content);
        assert!(result.metadata.get("inferred_file_activity").is_none());
    }

    let (client, server) = judgment_server(vec![
        ("read", 0.4, 0.99),
        ("read", 0.99, 0.4),
        ("invented-operation", 0.99, 0.99),
    ]);
    runtime.bash_file_tracking = Some(client);
    for _ in 0..3 {
        let result = runtime.dispatch("bash", args("grep changed 'new file.txt'"));
        assert!(result.success);
        assert!(result.metadata.get("inferred_file_activity").is_none());
        assert_eq!(result.metadata["bash_file_tracking"]["status"], "completed");
    }
    server.join().unwrap();

    let api_failure = runtime.dispatch("bash", args("grep changed 'new file.txt'"));
    assert!(api_failure.success);
    assert!(api_failure.metadata.get("inferred_file_activity").is_none());
    assert_eq!(
        api_failure.metadata["bash_file_tracking"]["status"],
        "error"
    );
    let failed = runtime.dispatch("bash", args("cat absent.txt"));
    assert!(!failed.success);
    assert!(failed.metadata.get("inferred_file_activity").is_none());
    assert_eq!(
        failed.metadata["bash_file_tracking"]["status"],
        "command_failed"
    );
}

#[test]
fn bash_file_tracking_bounds_candidates_and_omits_unresolved_or_sensitive_paths() {
    let cancel = AgentCancellation::default();
    for (command, expected) in [
        ("cat 'src/a file.rs'", vec!["src/a file.rs"]),
        (
            "python3 -c 'from pathlib import Path; Path(\"src/a.rs\").write_text(\"new\")'",
            vec!["new", "src/a.rs"],
        ),
        (
            "python3 <<'PY'\nopen('src/a.rs').read()\nPY",
            vec!["src/a.rs"],
        ),
        ("cat $FILE *.rs prefix\"$FILE\"", vec![]),
    ] {
        assert_eq!(
            candidate_paths(command, &cancel).unwrap().0,
            expected,
            "{command}"
        );
    }
    for command in [
        "cd src && cat lib.rs",
        "true || cat src/lib.rs",
        "cat src/lib.rs &",
        "if false; then cat src/lib.rs; fi",
        "f() { cat src/lib.rs; }; true",
        "python3 -c 'import os; os.chdir(\"src\"); open(\"a.rs\").read()'",
        "cat 'unfinished",
        "printf '%s' token=synthetic-secret > config.txt",
    ] {
        assert!(
            candidate_paths(&redact_sensitive_text(command), &cancel).is_none(),
            "{command}"
        );
    }
    assert!(candidate_paths(&format!("cat {}", "x".repeat(MAX_COMMAND_BYTES)), &cancel).is_none());
    let too_many = (0..=MAX_CANDIDATES)
        .map(|i| format!("file{i}.rs"))
        .collect::<Vec<_>>()
        .join(" ");
    assert!(candidate_paths(&format!("cat {too_many}"), &cancel).is_none());
}
