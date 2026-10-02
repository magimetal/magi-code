use super::super::write::{
    SESSION_TITLE_EVENT, record_session_compaction, record_session_event, record_session_title,
};
use super::*;
use chrono::TimeZone;
use serde_json::json;
use std::io::Write;
use tempfile::TempDir;

#[test]
fn compaction_checkpoint_appends_round_trip_and_redacts_summary() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    record_session_compaction(
        &session,
        temp.path(),
        "summary with sk-testSecret123456",
        "provider-a",
        "model-a",
        0,
    )
    .unwrap();

    let events = session.read_events().unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, "compaction");
    assert_eq!(
        events[0].payload["schema_version"],
        COMPACTION_SCHEMA_VERSION
    );
    assert_eq!(events[0].payload["provider"], "provider-a");
    assert_eq!(events[0].payload["model"], "model-a");
    assert_eq!(events[0].payload["cutoff_event_count"], 0);
    assert!(
        !events[0].payload["summary"]
            .to_string()
            .contains("sk-testSecret")
    );

    let (checkpoint, diagnostics) = latest_valid_compaction_checkpoint(session.id(), &events);
    assert!(diagnostics.is_empty(), "{diagnostics:?}");
    let checkpoint = checkpoint.unwrap();
    assert_eq!(checkpoint.provider, "provider-a");
    assert_eq!(checkpoint.model, "model-a");
    assert_eq!(checkpoint.cutoff_event_count, 0);
    assert_eq!(checkpoint.event_index, 0);
}

#[test]
fn compaction_checkpoint_rejects_empty_summary() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();

    let error = record_session_compaction(&session, temp.path(), " \n\t ", "p", "m", 0)
        .unwrap_err()
        .to_string();

    assert!(error.contains("empty"), "{error}");
    assert!(session.read_events().unwrap().is_empty());
}

#[test]
fn latest_valid_compaction_falls_back_after_malformed_or_mismatched_latest() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let valid = SessionEvent::new_kind(
        SessionEventKind::Compaction,
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({
            "schema_version": COMPACTION_SCHEMA_VERSION,
            "summary":"valid summary",
            "provider":"p",
            "model":"m",
            "cutoff_event_count": 0,
        }),
    );
    let malformed = SessionEvent::new_kind(
        SessionEventKind::Compaction,
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"schema_version": COMPACTION_SCHEMA_VERSION, "summary":" "}),
    );
    let mismatched = SessionEvent::new_kind(
        SessionEventKind::Compaction,
        "other".to_string(),
        temp.path().to_path_buf(),
        json!({
            "schema_version": COMPACTION_SCHEMA_VERSION,
            "summary":"wrong session",
            "provider":"p",
            "model":"m",
            "cutoff_event_count": 2,
        }),
    );

    let (checkpoint, diagnostics) =
        latest_valid_compaction_checkpoint(session.id(), &[valid.clone(), malformed, mismatched]);

    assert_eq!(checkpoint.unwrap().summary, "valid summary");
    assert_eq!(diagnostics.len(), 2);
    assert!(
        diagnostics
            .iter()
            .any(|message| message.contains("session_id_mismatch"))
    );
    assert!(
        diagnostics
            .iter()
            .any(|message| message.contains("empty_summary"))
    );
    assert!(!diagnostics.join("\n").contains("wrong session"));
}

#[test]
fn session_titles_sanitize_round_trip_and_latest_wins() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();

    assert_eq!(session_title_metadata(&session).unwrap().latest_title, None);
    assert_eq!(
        sanitize_session_title(" \"Fix parser\"\nnow "),
        Some("Fix parser now".to_string())
    );
    assert_eq!(sanitize_session_title("\n\t\r"), None);
    assert_eq!(
        sanitize_session_title(&"é".repeat(60))
            .unwrap()
            .chars()
            .count(),
        50
    );

    record_session_title(
        &session,
        temp.path(),
        "First title",
        "provider-a",
        "model-a",
    )
    .unwrap();
    record_session_title(
        &session,
        temp.path(),
        "'Second title'",
        "provider-b",
        "model-b",
    )
    .unwrap();

    let events = session.read_events().unwrap();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].event_type, SESSION_TITLE_EVENT);
    assert_eq!(events[0].payload["title"], "First title");
    assert_eq!(events[0].payload["provider"], "provider-a");
    assert_eq!(events[0].payload["model"], "model-a");
    assert!(events[0].payload.get("access_token").is_none());
    assert_eq!(
        session_title_metadata(&session)
            .unwrap()
            .latest_title
            .as_deref(),
        Some("Second title")
    );
}
#[test]
fn session_user_input_count_supports_first_message_trigger() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    assert_eq!(session_user_input_count(&session).unwrap(), 0);
    record_session_event(
        Some(&session),
        temp.path(),
        "user_input",
        json!({"text":"one"}),
    )
    .unwrap();
    assert_eq!(session_user_input_count(&session).unwrap(), 1);
    record_session_event(
        Some(&session),
        temp.path(),
        "user_input",
        json!({"text":"two"}),
    )
    .unwrap();
    assert_eq!(session_user_input_count(&session).unwrap(), 2);
}

#[test]
fn session_title_metadata_uses_first_persisted_non_empty_text() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    record_session_event(
        Some(&session),
        temp.path(),
        "diagnostic",
        json!({"text":"ignore"}),
    )
    .unwrap();
    record_session_event(
        Some(&session),
        temp.path(),
        "user_input",
        json!({"text":"   "}),
    )
    .unwrap();
    record_session_event(
        Some(&session),
        temp.path(),
        "user_input",
        json!({"text":"first durable prompt"}),
    )
    .unwrap();
    record_session_event(
        Some(&session),
        temp.path(),
        "user_input",
        json!({"text":"second prompt"}),
    )
    .unwrap();

    assert_eq!(
        session_title_metadata(&session)
            .unwrap()
            .first_user_input_text
            .as_deref(),
        Some("first durable prompt")
    );
}

#[test]
fn title_and_listing_metadata_reject_oversized_jsonl() {
    type ReadMetadataError = fn(&crate::sessions::Session) -> String;
    let cases: [(&str, ReadMetadataError); 2] = [
        ("title", |session| {
            session_title_metadata(session).unwrap_err().to_string()
        }),
        ("listing", |session| {
            session_metadata_for_listing(session)
                .unwrap_err()
                .to_string()
        }),
    ];

    for (case, read_metadata_error) in cases {
        let temp = TempDir::new().unwrap();
        let manager = SessionManager::new(temp.path().join("sessions"));
        let session = manager.open("oversized-metadata").unwrap();
        fs::create_dir_all(session.path().parent().unwrap()).unwrap();
        let mut file = fs::OpenOptions::new()
            .create(true)
            .write(true)
            .truncate(true)
            .open(session.path())
            .unwrap();
        file.write_all(b"{\"format_version\":1,").unwrap();
        file.set_len((MAX_METADATA_VISIT_BYTES as u64) + 1).unwrap();
        crate::sessions::store::secure_test_session_root(session.path().parent().unwrap());

        let error = read_metadata_error(&session);

        assert!(
            error.contains("tolerant read limit exceeded"),
            "{case}: {error}"
        );
        assert!(error.contains("bytes"), "{case}: {error}");
    }
}

#[test]
fn session_title_and_user_count_tolerate_malformed_lines() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("safe").unwrap();
    let first_title = SessionEvent::new_kind(
        SessionEventKind::SessionTitle,
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"title":"First title", "provider":"p", "model":"m"}),
    );
    let user_input = SessionEvent::new_kind(
        SessionEventKind::UserInput,
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"one"}),
    );
    let latest_title = SessionEvent::new_kind(
        SessionEventKind::SessionTitle,
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"title":"Latest title", "provider":"p", "model":"m"}),
    );
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        format!(
            "{}\nnot json\n{}\n{}\n",
            serde_json::to_string(&first_title).unwrap(),
            serde_json::to_string(&user_input).unwrap(),
            serde_json::to_string(&latest_title).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(session.path().parent().unwrap());

    assert!(session.read_events().is_err());
    let metadata = session_title_metadata(&session).unwrap();
    assert_eq!(metadata.latest_title.as_deref(), Some("Latest title"));
    assert_eq!(metadata.user_input_count, 1);
    assert_eq!(metadata.first_user_input_text.as_deref(), Some("one"));
    assert_eq!(
        session_title_metadata(&session)
            .unwrap()
            .latest_title
            .as_deref(),
        Some("Latest title")
    );
    assert_eq!(session_user_input_count(&session).unwrap(), 1);
}

#[test]
fn continue_uses_most_recent_session_by_latest_event_timestamp() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    fs::create_dir_all(temp.path().join("sessions")).unwrap();

    let z_old = manager.open("zzzz").unwrap();
    let a_new = manager.open("aaaa").unwrap();

    let z_old_event = event_at(&z_old, temp.path(), 2024, 1, 3);
    fs::write(
        z_old.path(),
        format!("{}\n", serde_json::to_string(&z_old_event).unwrap()),
    )
    .unwrap();

    let a_latest_outside_tail = event_at(&a_new, temp.path(), 2024, 1, 4);
    let a_tail_older = event_at(&a_new, temp.path(), 2024, 1, 2);
    fs::write(
        a_new.path(),
        format!(
            "{}\n{}\n{}\n",
            serde_json::to_string(&a_latest_outside_tail).unwrap(),
            "not-json".repeat(300 * 1024),
            serde_json::to_string(&a_tail_older).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(temp.path().join("sessions").as_path());

    let sessions = manager.list().unwrap();
    assert_eq!(sessions.last().unwrap().id(), "aaaa");
    assert_eq!(manager.most_recent().unwrap().unwrap().id(), "aaaa");
}

#[test]
fn session_list_activity_streams_latest_valid_timestamp_without_event_vec() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let older = manager.open("older").unwrap();
    let newer = manager.open("newer").unwrap();
    let older_event = event_at(&older, temp.path(), 2024, 1, 1);
    let newer_event = event_at(&newer, temp.path(), 2024, 1, 2);
    fs::create_dir_all(newer.path().parent().unwrap()).unwrap();
    fs::write(
        older.path(),
        format!("{}\n", serde_json::to_string(&older_event).unwrap()),
    )
    .unwrap();
    fs::write(
        newer.path(),
        format!(
            "{}\nnot json\n",
            serde_json::to_string(&newer_event).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(newer.path().parent().unwrap());

    let sessions = manager.list().unwrap();

    assert_eq!(sessions.last().unwrap().id(), "newer");
    assert_eq!(
        session_metadata_for_listing(&newer)
            .unwrap()
            .activity_time(&newer),
        SystemTime::from(newer_event.timestamp)
    );
}

#[test]
fn session_activity_streaming_uses_latest_valid_event_across_full_file() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("tail-session").unwrap();
    let old = event_at(&session, temp.path(), 2024, 1, 1);
    let recent = event_at(&session, temp.path(), 2024, 1, 2);
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        format!(
            "{}\n{}\nnot json\n",
            serde_json::to_string(&old).unwrap(),
            serde_json::to_string(&recent).unwrap()
        ),
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(session.path().parent().unwrap());

    assert_eq!(
        rebuild_session_metadata_record_from_jsonl(&session)
            .unwrap()
            .activity_time(&session),
        SystemTime::from(recent.timestamp)
    );
}

#[test]
fn session_metadata_sidecar_excludes_raw_transcript_and_secrets() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"raw prompt secret sk-testSecret123456", "api_key":"abc123"}),
        ))
        .unwrap();
    session
        .append(&SessionEvent::new(
            "tool_result",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"result":{"content":"tool output bearer secret-token"}}),
        ))
        .unwrap();
    record_session_title(
        &session,
        temp.path(),
        "Safe Indexed Title",
        "provider-a",
        "model-a",
    )
    .unwrap();

    let sidecar = fs::read_to_string(metadata_path_for_session(&session)).unwrap();

    assert!(sidecar.contains("Safe Indexed Title"));
    assert!(sidecar.contains("session_path"));
    for forbidden in [
        "raw prompt secret",
        "sk-testSecret123456",
        "api_key",
        "abc123",
        "tool output",
        "bearer secret-token",
        "provider-a",
        "model-a",
        "access_token",
        "account_id",
    ] {
        assert!(!sidecar.contains(forbidden), "sidecar leaked {forbidden}");
    }
}

#[test]
fn metadata_sidecar_debounces_mid_turn_events_and_rebuilds_stale_cache() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"first prompt"}),
        ))
        .unwrap();
    let sidecar_path = metadata_path_for_session(&session);
    let before_tool_call = fs::read(&sidecar_path).unwrap();
    session
        .append(&SessionEvent::new(
            "tool_call",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"name":"read"}),
        ))
        .unwrap();
    assert_eq!(fs::read(&sidecar_path).unwrap(), before_tool_call);

    let external_input = SessionEvent::new(
        "user_input",
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"text":"second prompt"}),
    );
    let mut external_line = serde_json::to_vec(&external_input).unwrap();
    external_line.push(b'\n');
    fs::OpenOptions::new()
        .append(true)
        .open(session.path())
        .unwrap()
        .write_all(&external_line)
        .unwrap();

    session
        .append(&SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"answer"}),
        ))
        .unwrap();
    let rebuilt: SessionMetadataRecord =
        serde_json::from_slice(&fs::read(&sidecar_path).unwrap()).unwrap();
    assert_eq!(
        rebuilt.first_user_input_text.as_deref(),
        Some("first prompt")
    );
    assert_eq!(rebuilt.user_input_count, 2);

    session
        .append(&SessionEvent::new(
            "session_title",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"title":"Boundary title"}),
        ))
        .unwrap();
    let titled: SessionMetadataRecord =
        serde_json::from_slice(&fs::read(&sidecar_path).unwrap()).unwrap();
    assert_eq!(titled.latest_title.as_deref(), Some("Boundary title"));
}

#[test]
fn append_rebuilds_matching_incomplete_cached_metadata() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    session
        .append(&SessionEvent::new(
            "user_input",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"retained prompt"}),
        ))
        .unwrap();
    let marker = JsonlMarker::from_metadata(&fs::metadata(session.path()).unwrap());
    cache_session_metadata(
        &session,
        Some(SessionMetadataRecord::empty(&session, marker, false)),
    )
    .unwrap();

    session
        .append(&SessionEvent::new(
            "assistant_output",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"text":"answer"}),
        ))
        .unwrap();

    let record = read_complete_session_metadata(&session).unwrap().unwrap();
    assert!(record.complete);
    assert_eq!(record.user_input_count, 1);
    assert_eq!(
        record.first_user_input_text.as_deref(),
        Some("retained prompt")
    );
}

#[test]
fn metadata_indexes_first_session_path_and_keeps_legacy_missing_path_none() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let scoped = temp.path().join("scoped");
    fs::create_dir(&scoped).unwrap();
    let session = manager.open("scoped-session").unwrap();
    session
        .append(&SessionEvent::new(
            "diagnostic",
            session.id().to_string(),
            scoped.clone(),
            json!({}),
        ))
        .unwrap();

    let record: SessionMetadataRecord =
        serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap()).unwrap();
    assert_eq!(record.schema_version, SESSION_METADATA_SCHEMA_VERSION);
    assert_eq!(record.session_path.as_deref(), Some(scoped.as_path()));
    let summary = manager
        .list_metadata_summaries()
        .unwrap()
        .into_iter()
        .find(|summary| summary.session.id() == session.id())
        .unwrap();
    assert_eq!(summary.session_path.as_deref(), Some(scoped.as_path()));

    let legacy = manager.open("legacy-session").unwrap();
    let mut legacy_event = SessionEvent::new(
        "diagnostic",
        legacy.id().to_string(),
        temp.path().to_path_buf(),
        json!({}),
    );
    legacy_event.session_path = None;
    fs::create_dir_all(legacy.path().parent().unwrap()).unwrap();
    fs::write(
        legacy.path(),
        format!("{}\n", serde_json::to_string(&legacy_event).unwrap()),
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(legacy.path().parent().unwrap());

    let legacy_record = session_metadata_for_listing(&legacy).unwrap();
    assert_eq!(legacy_record.session_path, None);
}

#[test]
fn most_recent_uses_valid_sidecar_without_parsing_jsonl() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("indexed-session").unwrap();
    let event = event_at(&session, temp.path(), 2024, 1, 5);
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        format!("{}\n", serde_json::to_string(&event).unwrap()),
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(session.path().parent().unwrap());
    let mut record = rebuild_session_metadata_from_jsonl(&session).unwrap();
    fs::write(
        session.path(),
        "{\"format_version\":1,not valid jsonl but marker matches sidecar\n",
    )
    .unwrap();
    let marker = jsonl_marker(&session).unwrap();
    record.jsonl_len = marker.len;
    record.jsonl_modified_ns = marker.modified_ns;
    write_session_metadata(&session, &record).unwrap();

    let latest = manager.most_recent().unwrap().unwrap();

    assert_eq!(latest.id(), session.id());
}

#[test]
fn corrupt_sidecar_falls_back_to_jsonl_and_rebuilds() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("fallback-session").unwrap();
    let event = event_at(&session, temp.path(), 2024, 2, 1);
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        format!("{}\n", serde_json::to_string(&event).unwrap()),
    )
    .unwrap();
    fs::write(metadata_path_for_session(&session), "{not json").unwrap();
    crate::sessions::store::secure_test_session_root(session.path().parent().unwrap());

    let sessions = manager.list().unwrap();
    let rebuilt: SessionMetadataRecord =
        serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap()).unwrap();

    assert_eq!(sessions.len(), 1);
    assert_eq!(sessions[0].id(), session.id());
    assert_eq!(rebuilt.session_id, session.id());
    assert_eq!(rebuilt.latest_activity_timestamp, Some(event.timestamp));
}

#[test]
fn list_metadata_report_surfaces_invalid_session_entries_without_failing() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    fs::create_dir_all(temp.path().join("sessions")).unwrap();
    crate::sessions::store::secure_test_session_root(temp.path().join("sessions").as_path());
    let valid = manager.open("valid-session").unwrap();
    append_event_at(&valid, temp.path(), 2024, 2, 1);
    fs::write(temp.path().join("sessions/bad.name.jsonl"), "{}").unwrap();

    let report = manager.list_metadata_report().unwrap();

    assert_eq!(report.summaries.len(), 1);
    assert_eq!(report.summaries[0].session.id(), "valid-session");
    assert_eq!(report.diagnostics.len(), 1);
    assert!(report.diagnostics[0].message.contains("invalid session"));
}

#[test]
fn append_without_metadata_rebuilds_sidecar_before_mid_turn_append() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.open("missing-sidecar").unwrap();
    let old_title = SessionEvent::new_kind(
        SessionEventKind::SessionTitle,
        session.id().to_string(),
        temp.path().to_path_buf(),
        json!({"title":"Old Title", "provider":"p", "model":"m"}),
    );
    fs::create_dir_all(session.path().parent().unwrap()).unwrap();
    fs::write(
        session.path(),
        format!("{}\n", serde_json::to_string(&old_title).unwrap()),
    )
    .unwrap();
    crate::sessions::store::secure_test_session_root(session.path().parent().unwrap());

    session
        .append(&SessionEvent::new(
            "diagnostic",
            session.id().to_string(),
            temp.path().to_path_buf(),
            json!({"message":"new append"}),
        ))
        .unwrap();

    let append_record: SessionMetadataRecord =
        serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap()).unwrap();
    assert!(append_record.complete);
    assert_eq!(append_record.latest_title.as_deref(), Some("Old Title"));

    let summaries = manager.list_metadata_summaries().unwrap();
    let rebuilt: SessionMetadataRecord =
        serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap()).unwrap();
    assert_eq!(summaries[0].latest_title.as_deref(), Some("Old Title"));
    assert!(rebuilt.complete);
}

#[test]
fn metadata_rebuild_does_not_publish_stale_complete_under_append() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    for iteration in 0..32 {
        let session = manager.open(format!("rebuild-race-{iteration}")).unwrap();
        record_session_event(
            Some(&session),
            temp.path(),
            "user_input",
            json!({"text":"seed"}),
        )
        .unwrap();
        fs::remove_file(metadata_path_for_session(&session)).unwrap();

        let append_session = session.clone();
        let cwd = temp.path().to_path_buf();
        let handle = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_micros(50 * iteration));
            append_session
                .append(&SessionEvent::new(
                    "user_input",
                    append_session.id().to_string(),
                    cwd,
                    json!({"text":"concurrent"}),
                ))
                .unwrap();
        });

        let record = session_metadata_for_listing(&session).unwrap();
        handle.join().unwrap();

        let final_marker = jsonl_marker(&session).unwrap();
        let actual_user_inputs = session
            .read_events_tolerant()
            .unwrap()
            .events
            .iter()
            .filter(|event| event.kind() == Some(SessionEventKind::UserInput))
            .count();
        if record.complete
            && record.jsonl_len == final_marker.len
            && record.jsonl_modified_ns == final_marker.modified_ns
        {
            assert_eq!(record.user_input_count, actual_user_inputs);
        }
    }
}

#[test]
fn concurrent_session_appends_update_metadata_without_losing_latest() {
    let temp = TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    let mut handles = Vec::new();
    for index in 0..16 {
        let session = session.clone();
        let cwd = temp.path().to_path_buf();
        handles.push(std::thread::spawn(move || {
            let mut event = SessionEvent::new(
                "diagnostic",
                session.id().to_string(),
                cwd,
                json!({"index": index}),
            );
            event.timestamp = Utc.with_ymd_and_hms(2024, 3, 1, 0, 0, index).unwrap();
            session.append(&event).unwrap();
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }

    let record: SessionMetadataRecord =
        serde_json::from_slice(&fs::read(metadata_path_for_session(&session)).unwrap()).unwrap();
    let tolerant = session.read_events_tolerant().unwrap();

    assert!(tolerant.diagnostics.is_empty());
    assert_eq!(tolerant.events.len(), 16);
    assert!(record.complete);
    assert!(record.jsonl_len < fs::metadata(session.path()).unwrap().len());
}

fn append_event_at(session: &Session, cwd: &Path, year: i32, month: u32, day: u32) {
    session
        .append(&event_at(session, cwd, year, month, day))
        .unwrap();
}

fn event_at(session: &Session, cwd: &Path, year: i32, month: u32, day: u32) -> SessionEvent {
    let mut event = SessionEvent::new(
        "diagnostic",
        session.id().to_string(),
        cwd.to_path_buf(),
        json!({}),
    );
    event.timestamp = Utc.with_ymd_and_hms(year, month, day, 0, 0, 0).unwrap();
    event
}
