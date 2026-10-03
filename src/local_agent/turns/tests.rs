use super::*;
use crate::{agent::AgentOutputSink, sessions::SessionManager};
use std::time::Duration;

#[test]
fn approval_allow_deny_stale_duplicate_and_cancel_are_run_scoped_and_redacted() {
    for (allow, cancel) in [(true, false), (false, false), (true, true)] {
        let temp = tempfile::tempdir().unwrap();
        let session = SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let cancel_flag = Arc::new(AtomicBool::new(false));
        let cancellation = crate::cancellation::AgentCancellation::new(Arc::clone(&cancel_flag));
        let (sender, receiver) = crossbeam_channel::bounded(32);
        let events = sink::Events::new(
            sender,
            Arc::clone(&cancel_flag),
            session.id().into(),
            "run".into(),
        );
        let approvals = Arc::new(approvals::Approvals::default());
        let owned = Arc::clone(&approvals);
        let cwd = temp.path().to_path_buf();
        let worker = std::thread::spawn(move || {
            let mut sink = sink::Sink::new(events, session, cwd, owned);
            sink.request_bash_approval(
                crate::protection::bash::BashApprovalRequest {
                    command: "echo api_key=fixture-private-value".into(),
                    score: 1.0,
                    confidence: 1.0,
                    probabilities: Default::default(),
                },
                &cancellation,
            )
            .unwrap()
        });
        let requested = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(requested.name, "approval.requested");
        assert!(!requested.data.to_string().contains("fixture-private-value"));
        assert_eq!(requested.data["expires_in_ms"], 60_000);
        let id = requested.data["approval_id"].as_str().unwrap();
        let cancellation = crate::cancellation::AgentCancellation::new(Arc::clone(&cancel_flag));
        assert_eq!(
            approvals.answer("wrong", true, &cancellation).unwrap_err(),
            "stale_approval"
        );
        if cancel {
            cancel_flag.store(true, Ordering::SeqCst);
        }
        if cancel {
            assert_eq!(
                approvals.answer(id, true, &cancellation).unwrap_err(),
                "stale_approval"
            );
        } else {
            approvals.answer(id, allow, &cancellation).unwrap();
            assert_eq!(
                approvals.answer(id, !allow, &cancellation).unwrap_err(),
                "stale_approval"
            );
        }
        assert_eq!(worker.join().unwrap(), allow && !cancel);
        assert_eq!(
            approvals.answer(id, true, &cancellation).unwrap_err(),
            "stale_approval"
        );
    }
}

#[test]
fn authoritative_reconciliation_repairs_dropped_deltas_and_limits_content_without_private_records()
{
    let temp = tempfile::tempdir().unwrap();
    let session = SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let (sender, receiver) = crossbeam_channel::bounded(1);
    let flag = Arc::new(AtomicBool::new(false));
    let events = sink::Events::new(sender, flag, session.id().into(), "run".into());
    let mut sink = sink::Sink::new(
        events,
        session,
        temp.path().into(),
        Arc::new(approvals::Approvals::default()),
    );
    sink.assistant_delta("first ").unwrap();
    sink.assistant_delta("second ").unwrap(); // Full queue drops this delta, not accepted text.
    let first = receiver.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(first.name, "message.delta");
    sink.finish(true).unwrap();
    let final_message = receiver.recv_timeout(Duration::from_secs(1)).unwrap();
    assert_eq!(final_message.name, "message.reconcile");
    assert_eq!(final_message.data["text"], "first second ");
    assert_eq!(final_message.data["partial"], true);
    assert_eq!(
        sink.assistant_delta(&"x".repeat(8 * 1024 * 1024))
            .unwrap_err()
            .downcast_ref::<RunFailure>()
            .unwrap()
            .0,
        "content_limit"
    );
}

#[test]
fn stalled_authoritative_output_cancels_instead_of_silently_dropping_content() {
    let temp = tempfile::tempdir().unwrap();
    let session = SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap();
    let (sender, _receiver) = crossbeam_channel::bounded(1);
    let flag = Arc::new(AtomicBool::new(false));
    let events = sink::Events::new(sender, Arc::clone(&flag), session.id().into(), "run".into());
    let mut sink = sink::Sink::new(
        events,
        session,
        temp.path().into(),
        Arc::new(approvals::Approvals::default()),
    );
    sink.assistant_delta("accepted reply ").unwrap();
    let started = std::time::Instant::now();
    assert_eq!(
        sink.finish(false)
            .unwrap_err()
            .downcast_ref::<RunFailure>()
            .unwrap()
            .0,
        "output_unavailable"
    );
    assert!(flag.load(Ordering::SeqCst));
    assert!(started.elapsed() < Duration::from_secs(3));
}
