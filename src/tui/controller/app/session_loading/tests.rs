use super::super::tests::test_app;
use super::*;

#[test]
fn shutdown_cancels_and_joins_loading_without_replacing_active_history() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _receiver) = bounded(4);
    let mut app = test_app(&temp, sender);
    let session = app.state.session_manager.create().unwrap();
    app.state.current_session = Some(session.clone());
    let started = Arc::new(AtomicBool::new(false));
    let finished = Arc::new(AtomicBool::new(false));
    let worker_started = started.clone();
    let worker_finished = finished.clone();
    let mut ui = app.initial_ui_state(None);
    app.spawn_session_loading(1, "destination".into(), &mut ui, move |cancellation| {
        worker_started.store(true, Ordering::SeqCst);
        while !cancellation.is_canceled() {
            thread::yield_now();
        }
        worker_finished.store(true, Ordering::SeqCst);
        Err("session loading canceled".into())
    });
    let deadline = Instant::now() + Duration::from_secs(2);
    while !started.load(Ordering::SeqCst) {
        assert!(Instant::now() < deadline);
        thread::yield_now();
    }
    assert!(
        app.cleanup_after_run()
            .unwrap_err()
            .to_string()
            .contains("session loading canceled")
    );
    assert!(finished.load(Ordering::SeqCst));
    assert!(!app.session_load.is_pending());
    assert_eq!(app.state.active_session_id(), Some(session.id()));
}
