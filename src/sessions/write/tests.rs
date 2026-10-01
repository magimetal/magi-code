use super::super::manager::SessionManager;
use super::*;
use serde_json::json;
use tempfile::TempDir;

#[test]
fn retention_safety_shares_writer_lease_across_independent_handles() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let first = manager.open("shared-writer").unwrap();
    let second = manager.open("shared-writer").unwrap();

    first
        .append(&SessionEvent::new(
            "user_input",
            first.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"first"}),
        ))
        .unwrap();
    second
        .append(&SessionEvent::new(
            "assistant_output",
            second.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"second"}),
        ))
        .unwrap();

    assert_eq!(first.read_events().unwrap().len(), 2);
}

#[test]
fn session_title_redacts_credentials_before_persistence() {
    let title = sanitize_session_title("Deploy api_key=sentinelTitleSecret123").unwrap();
    assert_eq!(title, "Deploy api_key=<redacted>");
    assert!(!title.contains("sentinelTitleSecret123"));
}
#[test]
fn session_jsonl_append_and_read_round_trip() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let event = SessionEvent::new(
        "user_input",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"hello"}),
    );
    session.append(&event).unwrap();

    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        assert_eq!(
            fs::symlink_metadata(session.path().parent().unwrap())
                .unwrap()
                .mode()
                & 0o777,
            0o700
        );
        assert_eq!(
            fs::symlink_metadata(session.path()).unwrap().mode() & 0o777,
            0o600
        );
    }

    let events = session.read_events().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, "user_input");
    assert_eq!(events[0].payload["text"], "hello");
    assert_eq!(events[0].session_path.as_deref(), Some(temp.path()));
}

#[test]
fn compaction_rotates_history_and_keeps_active_suffix_bounded() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"before"}),
        ))
        .unwrap();
    let original = fs::read(session.path()).unwrap();
    record_session_compaction(&session, temp.path(), "summary", "p", "m", 1).unwrap();

    let history = temp
        .path()
        .join("sessions/.history")
        .join(session.id())
        .join("1.jsonl");
    assert_eq!(fs::read(history).unwrap(), original);
    let active = session.read_events().unwrap();
    assert_eq!(active[0].event_type, "compaction");
    assert_eq!(active[0].payload["cutoff_event_count"], 0);

    assert_eq!(active.len(), 1);

    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"after"}),
        ))
        .unwrap();
    record_session_compaction(&session, temp.path(), "summary 2", "p", "m", 2).unwrap();
    assert!(
        temp.path()
            .join("sessions/.history")
            .join(session.id())
            .join("2.jsonl")
            .exists()
    );
    assert!(
        manager
            .list()
            .unwrap()
            .iter()
            .all(|item| item.id() == session.id())
    );
}
#[test]
fn compaction_rotation_errors_identify_authoritative_primary_by_commit_stage() {
    for stage in [
        CompactionRotationStage::PreCommit,
        CompactionRotationStage::PostCommit,
    ] {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.create().unwrap();
        session
            .append(&SessionEvent::new(
                "user_input",
                session.id().to_string(),
                temp.path().to_path_buf(),
                json!({"text":"before"}),
            ))
            .unwrap();
        let original = fs::read(session.path()).unwrap();
        let snapshot = capture_session_snapshot(session.path()).unwrap();

        let error = rotate_session_history_with_injected_failure(
            &session,
            temp.path(),
            "summary",
            "provider",
            "model",
            original.len() as u64,
            snapshot,
            Some(stage),
        )
        .unwrap_err();

        assert_eq!(error.stage, stage);
        let active = session.read_events().unwrap();
        match stage {
            CompactionRotationStage::PreCommit => {
                assert_eq!(fs::read(session.path()).unwrap(), original);
                assert_eq!(active[0].event_type, "user_input");
                assert!(
                    error
                        .to_string()
                        .contains("old primary remains authoritative")
                );
            }
            CompactionRotationStage::PostCommit => {
                assert_eq!(active[0].event_type, "compaction");
                assert!(
                    error
                        .to_string()
                        .contains("new checkpoint remains authoritative")
                );
                assert_eq!(
                    fs::read(
                        temp.path()
                            .join("sessions/.history")
                            .join(session.id())
                            .join("1.jsonl")
                    )
                    .unwrap(),
                    original
                );
            }
        }
    }
}

#[test]
fn compaction_snapshot_of_empty_session_preserves_later_appends() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    assert!(!session.path().exists());
    let snapshot = session.prepare_compaction_snapshot().unwrap();
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"after snapshot"}),
        ))
        .unwrap();
    record_session_compaction_at_byte_offset_with_snapshot(
        &session,
        temp.path(),
        "summary",
        "provider",
        "model",
        0,
        snapshot,
    )
    .unwrap();
    let events = session.read_events().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_type, "compaction");
    assert_eq!(events[1].payload["text"], "after snapshot");
}

#[cfg(unix)]
#[test]
fn compaction_snapshot_of_empty_session_rejects_replacement() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let snapshot = session.prepare_compaction_snapshot().unwrap();
    fs::rename(session.path(), temp.path().join("original.jsonl")).unwrap();
    let replacement = SessionEvent::new(
        "user_input",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"replacement generation"}),
    );
    session.append(&replacement).unwrap();
    let original = fs::read(session.path()).unwrap();
    let error = record_session_compaction_at_byte_offset_with_snapshot(
        &session,
        temp.path(),
        "summary",
        "provider",
        "model",
        0,
        snapshot,
    )
    .unwrap_err();
    assert!(error.to_string().contains("generation mismatch"));
    assert_eq!(fs::read(session.path()).unwrap(), original);
}

#[test]
fn snapshot_rejects_replacement_with_shared_prefix_and_growth() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("session.jsonl");
    fs::write(&path, b"shared prefix\noriginal generation\n").unwrap();
    crate::sessions::store::secure_test_session_root(temp.path());
    let snapshot = capture_session_snapshot(&path).unwrap();
    let backup = temp.path().join("session.backup");
    fs::rename(&path, backup).unwrap();
    fs::write(
        &path,
        b"shared prefix\nreplacement generation with growth\n",
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(temp.path());

    let error = validate_session_snapshot(&path, Some(snapshot.as_ref().unwrap())).unwrap_err();
    assert!(error.to_string().contains("generation mismatch"));
}

#[cfg(not(unix))]
#[test]
fn snapshot_non_unix_fallback_accepts_append() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("session.jsonl");
    fs::write(&path, b"original generation\n").unwrap();
    crate::sessions::store::secure_test_session_root(temp.path());
    let snapshot = capture_session_snapshot(&path).unwrap().unwrap();
    assert!(snapshot.identity.is_none());
    assert!(snapshot.digest.is_some());
    fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"accepted append\n")
        .unwrap();

    validate_session_snapshot(&path, Some(&snapshot)).unwrap();
}

#[test]
fn snapshot_accepts_append_without_rereading_the_original_session() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("session.jsonl");
    fs::write(&path, b"original generation\n").unwrap();
    crate::sessions::store::secure_test_session_root(temp.path());
    let snapshot = capture_session_snapshot(&path).unwrap().unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"accepted append\n")
        .unwrap();

    validate_session_snapshot(&path, Some(&snapshot)).unwrap();
    #[cfg(unix)]
    assert_eq!(snapshot.bytes_read, snapshot.len.min(4096));
}

#[test]
fn snapshot_digest_fallback_checks_original_bytes_and_allows_append() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("fallback.jsonl");
    let original = b"original fallback generation\n";
    fs::write(&path, original).unwrap();
    let mut expected_file = fs::File::open(&path).unwrap();
    let expected = hash_exact_prefix(&mut expected_file, original.len() as u64).unwrap();
    fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(b"append\n")
        .unwrap();
    let mut appended_file = fs::File::open(&path).unwrap();

    assert_eq!(
        hash_exact_prefix(&mut appended_file, original.len() as u64).unwrap(),
        expected
    );
    fs::write(&path, b"replacement fallback bytes\nappend\n").unwrap();
    let mut replacement_file = fs::File::open(&path).unwrap();
    assert_ne!(
        hash_exact_prefix(&mut replacement_file, original.len() as u64).unwrap(),
        expected
    );
}

#[test]
#[ignore = "release-mode session snapshot measurement; run with --release --ignored --nocapture"]
fn session_snapshot_size_measurement() {
    let temp = TempDir::new().unwrap();
    for size in [64 * 1024usize, 32 * 1024 * 1024, 128 * 1024 * 1024] {
        let path = temp.path().join(format!("snapshot-{size}.jsonl"));
        fs::write(&path, vec![b'x'; size]).unwrap();
        crate::sessions::store::secure_test_session_root(temp.path());
        let started = std::time::Instant::now();
        let snapshot = capture_session_snapshot(&path).unwrap().unwrap();
        eprintln!(
            "session_snapshot file_bytes={} bytes_read={} elapsed_us={}",
            size,
            snapshot.bytes_read,
            started.elapsed().as_micros()
        );
    }
}

#[test]
fn session_append_lock_is_shared_per_jsonl_path() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("session.jsonl");

    let first = session_append_lock(&path).unwrap();
    let second = session_append_lock(&path).unwrap();
    let other = session_append_lock(&temp.path().join("other.jsonl")).unwrap();

    assert!(Arc::ptr_eq(&first, &second));
    assert!(!Arc::ptr_eq(&first, &other));
}

#[test]
fn concurrent_session_appends_remain_parseable_jsonl() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let mut handles = Vec::new();
    for index in 0..24 {
        let session = session.clone();
        let cwd = temp.path().to_path_buf();
        handles.push(std::thread::spawn(move || {
            let event = SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                cwd,
                json!({"index": index}),
            );
            session.append(&event).unwrap();
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }

    let tolerant = session.read_events_tolerant().unwrap();
    assert!(
        tolerant.diagnostics.is_empty(),
        "{:?}",
        tolerant.diagnostics
    );
    assert_eq!(tolerant.events.len(), 24);
}

#[test]
fn session_append_rejects_mismatched_or_unsafe_event_ids() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let mismatched = SessionEvent::new(
        "user_input",
        "other".to_string(),
        temp.path().to_path_buf(),
        json!({"text":"hello"}),
    );
    assert!(session.append(&mismatched).is_err());

    let unsafe_event = SessionEvent::new(
        "user_input",
        "../escape".to_string(),
        temp.path().to_path_buf(),
        json!({"text":"hello"}),
    );
    assert!(session.append(&unsafe_event).is_err());
}

#[test]
fn metadata_sidecar_write_failure_reports_durable_jsonl_but_append_succeeds() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("metadata-fails").unwrap();
    fs::create_dir_all(metadata_path_for_session(&session)).unwrap();
    crate::sessions::store::secure_test_session_root(session.path().parent().unwrap());

    let outcome = session
        .append_with_outcome(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"durable"}),
        ))
        .unwrap();
    assert!(matches!(
        outcome,
        SessionAppendOutcome::DurableJsonlMetadataUpdateFailed(_)
    ));

    let events = session.read_events().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].payload["text"], "durable");
    assert!(metadata_path_for_session(&session).is_dir());
}

#[test]
fn redacted_session_events_remain_readable_for_resume() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let secret = "sk-testSecret123456";
    session
        .append(&SessionEvent::new(
            "tool_result",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"tool":"bash", "success": true, "output": secret}),
        ))
        .unwrap();
    let events = session.read_events().unwrap();
    assert_eq!(events[0].event_type, "tool_result");
    assert_eq!(events[0].payload["tool"], "bash");
    assert_eq!(events[0].payload["success"], true);
    assert!(!events[0].payload.to_string().contains(secret));
}

#[test]
fn persisted_redaction_preserves_generic_fields_and_hides_credentials() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new(
            "tool_result",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({
                "code": 200,
                "key": "value",
                "nested": {"code": "ok", "api_key": "api-secret"},
                "provider_api_key": "provider-secret"
            }),
        ))
        .unwrap();

    let payload = session.read_events().unwrap().remove(0).payload;
    assert_eq!(payload["code"], 200);
    assert_eq!(payload["key"], "value");
    assert_eq!(payload["nested"]["code"], "ok");
    assert_eq!(payload["nested"]["api_key"], "<redacted>");
    assert_eq!(payload["provider_api_key"], "<redacted>");

    let persisted = fs::read_to_string(session.path()).unwrap();
    assert!(persisted.contains("\"code\":200"));
    assert!(persisted.contains("\"key\":\"value\""));
    assert!(!persisted.contains("api-secret"));
    assert!(!persisted.contains("provider-secret"));
}

#[test]
fn redaction_preserves_numeric_token_usage_fields() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new(
            "usage",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({
                "input_tokens": 12,
                "output_tokens": 34,
                "cache_creation_input_tokens": 56,
                "token_estimate": 78,
                "access_token": "secret-token",
            }),
        ))
        .unwrap();
    let payload = session.read_events().unwrap().remove(0).payload;
    assert_eq!(payload["input_tokens"], 12);
    assert_eq!(payload["output_tokens"], 34);
    assert_eq!(payload["cache_creation_input_tokens"], 56);
    assert_eq!(payload["token_estimate"], 78);
    assert_eq!(payload["access_token"], "<redacted>");
}

#[test]
fn provider_stream_trace_session_event_is_redacted_before_write() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new_kind(
            SessionEventKind::ProviderStreamTrace,
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({
                "schema_version": 1,
                "provider": "anthropic",
                "api_key": "sk-secret123456",
                "recent_events": [{"seq": 1, "usage": {"output_tokens": 7}}],
                "pending_tools": [{
                    "index": 1,
                    "id": "toolu_1",
                    "name": "read",
                    "argument_bytes": 13,
                    "argument_sha256": "a".repeat(64)
                }]
            }),
        ))
        .unwrap();

    let payload = session.read_events().unwrap().remove(0).payload;
    assert_eq!(payload["api_key"], "<redacted>");
    assert_eq!(payload["schema_version"], 1);
    assert_eq!(payload["recent_events"][0]["seq"], 1);
    assert_eq!(payload["recent_events"][0]["usage"]["output_tokens"], 7);
    assert_eq!(payload["pending_tools"][0]["argument_bytes"], 13);
}

#[test]
fn redaction_caps_deep_json_nesting() {
    let mut value = json!({"api_key":"sk-testSecret123456"});
    for _ in 0..(MAX_REDACTION_DEPTH + 8) {
        value = json!([value]);
    }

    let redacted = redact_json_value(value);
    let text = redacted.to_string();

    assert!(text.contains("<redacted: max depth>"), "{text}");
    assert!(!text.contains("sk-testSecret"), "{text}");
}

#[test]
fn rollback_syncs_truncation_before_reporting_rolled_back() {
    struct Writer {
        operations: Vec<&'static str>,
        sync_fails: bool,
    }
    impl DurableSessionWriter for Writer {
        fn write_all_durable(&mut self, _: &[u8]) -> std::io::Result<()> {
            self.operations.push("write");
            Err(std::io::Error::other("partial write"))
        }
        fn flush_durable(&mut self) -> std::io::Result<()> {
            panic!("failed write must not flush");
        }
        fn set_len_durable(&mut self, len: u64) -> std::io::Result<()> {
            assert_eq!(len, 4);
            self.operations.push("truncate");
            Ok(())
        }
        fn sync_data_durable(&mut self) -> std::io::Result<()> {
            self.operations.push("sync");
            if self.sync_fails {
                Err(std::io::Error::other("rollback sync"))
            } else {
                Ok(())
            }
        }
    }
    for sync_fails in [false, true] {
        let mut writer = Writer {
            operations: Vec::new(),
            sync_fails,
        };
        let error = append_event_line_durably(&mut writer, b"new\n", 4).unwrap_err();
        assert_eq!(writer.operations, ["write", "truncate", "sync"]);
        if sync_fails {
            assert!(matches!(error, SessionAppendError::Uncertain(_)));
        } else {
            assert!(matches!(error, SessionAppendError::RolledBack(_)));
        }
    }
}

#[test]
fn session_append_reports_each_durability_stage_and_preserves_bytes() {
    #[derive(Clone, Copy)]
    enum Failure {
        Write,
        Flush,
        Sync,
    }
    struct Fake {
        bytes: Vec<u8>,
        failure: Failure,
        rollback_fail: bool,
    }
    impl DurableSessionWriter for Fake {
        fn write_all_durable(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            if matches!(self.failure, Failure::Write) {
                self.bytes.extend_from_slice(&bytes[..bytes.len() / 2]);
                return Err(std::io::Error::other("injected write"));
            }
            self.bytes.extend_from_slice(bytes);
            Ok(())
        }
        fn flush_durable(&mut self) -> std::io::Result<()> {
            if matches!(self.failure, Failure::Flush) {
                Err(std::io::Error::other("injected flush"))
            } else {
                Ok(())
            }
        }
        fn sync_data_durable(&mut self) -> std::io::Result<()> {
            if matches!(self.failure, Failure::Sync) {
                Err(std::io::Error::other("injected sync"))
            } else {
                Ok(())
            }
        }
        fn set_len_durable(&mut self, len: u64) -> std::io::Result<()> {
            if self.rollback_fail {
                return Err(std::io::Error::other("injected rollback"));
            }
            self.bytes.truncate(len as usize);
            Ok(())
        }
    }
    #[derive(Debug, Clone, Copy)]
    enum ExpectedError {
        RolledBack,
        Uncertain,
    }
    let original = b"old\n".to_vec();
    for (failure, stage, rollback_fail, expected) in [
        (Failure::Write, "write", false, ExpectedError::RolledBack),
        (Failure::Flush, "flush", false, ExpectedError::RolledBack),
        (Failure::Sync, "sync", false, ExpectedError::Uncertain),
        (Failure::Write, "write", true, ExpectedError::Uncertain),
    ] {
        let mut fake = Fake {
            bytes: original.clone(),
            failure,
            rollback_fail,
        };
        let error =
            append_event_line_durably(&mut fake, b"new\n", original.len() as u64).unwrap_err();
        assert!(error.to_string().contains(&format!("failed to {stage}")));
        match expected {
            ExpectedError::RolledBack => {
                assert!(matches!(&error, SessionAppendError::RolledBack(_)));
                assert_eq!(fake.bytes, original);
            }
            ExpectedError::Uncertain => {
                assert!(matches!(&error, SessionAppendError::Uncertain(_)));
                assert!(error.to_string().contains("on-disk state uncertain"));
                if rollback_fail {
                    assert_eq!(fake.bytes, b"old\nne".to_vec());
                } else {
                    assert_eq!(fake.bytes, original);
                }
            }
        }
    }
}

#[test]
fn session_append_flushes_and_syncs_event_line() {
    #[derive(Default)]
    struct RecordingWriter {
        bytes: Vec<u8>,
        flushed: bool,
        synced: bool,
    }

    impl DurableSessionWriter for RecordingWriter {
        fn write_all_durable(&mut self, bytes: &[u8]) -> std::io::Result<()> {
            self.bytes.extend_from_slice(bytes);
            Ok(())
        }

        fn flush_durable(&mut self) -> std::io::Result<()> {
            self.flushed = true;
            Ok(())
        }

        fn sync_data_durable(&mut self) -> std::io::Result<()> {
            self.synced = true;
            Ok(())
        }

        fn set_len_durable(&mut self, len: u64) -> std::io::Result<()> {
            self.bytes.truncate(usize::try_from(len).unwrap());
            Ok(())
        }
    }

    let temp = TempDir::new().unwrap();
    let event = SessionEvent::new(
        "user_input",
        "safe".to_string(),
        temp.path().to_path_buf(),
        json!({"text":"hello"}),
    );
    let mut writer = RecordingWriter::default();

    let line = serialize_session_event_line(&event).unwrap();
    append_event_line_durably(&mut writer, &line, 0).unwrap();

    assert!(writer.flushed);
    assert!(writer.synced);
    assert!(writer.bytes.ends_with(b"\n"));
    let parsed: SessionEvent = serde_json::from_slice(&writer.bytes[..writer.bytes.len() - 1])
        .expect("durable append writes one valid JSONL event");
    assert_eq!(parsed.event_type, "user_input");
}

#[test]
fn record_session_event_returns_append_failure() {
    let temp = TempDir::new().unwrap();
    let invalid_session =
        Session::unchecked_for_test("../unsafe".to_string(), temp.path().join("unsafe.jsonl"));

    let error = record_session_event(
        Some(&invalid_session),
        temp.path(),
        "assistant_chunk",
        json!({"text":"best effort"}),
    )
    .unwrap_err();

    assert!(error.to_string().contains("must not contain '..'"));
    assert!(matches!(
        error.downcast_ref::<SessionAppendError>(),
        Some(SessionAppendError::NotWritten(_))
    ));
    assert!(!invalid_session.path().exists());
}
