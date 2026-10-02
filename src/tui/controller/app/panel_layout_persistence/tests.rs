use super::super::tests::{action_context, test_app};
use super::*;
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

struct Clipboard;
impl input::clipboard::ClipboardWriter for Clipboard {
    fn copy(&mut self, _: &str) -> anyhow::Result<()> {
        Ok(())
    }
}

fn key(
    app: &mut MissionControlApp,
    ui: &mut state::MissionControlState,
    receiver: &Receiver<TuiEvent>,
    code: KeyCode,
    modifiers: KeyModifiers,
) {
    let command = input::classify_key_with_all_viewports(
        KeyEvent::new(code, modifiers),
        ui,
        viewports::key_viewports(ratatui::layout::Rect::new(0, 0, 100, 30), ui),
        &[],
    );
    let revision = ui.prompt_content_revision();
    app.reduce_input_command(
        command,
        ui,
        &mut action_context(receiver, &mut Vec::new(), &mut Clipboard),
        revision,
    );
}

fn settle(app: &mut MissionControlApp, ui: &mut state::MissionControlState) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.panel_layout_persistence.is_pending() {
        app.reap_panel_layout_persistence(ui);
        assert!(Instant::now() < deadline, "panel save did not finish");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn panel_hotkeys_survive_restart_without_restoring_focus() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(1);
    let mut app = test_app(&temp, sender);
    let mut ui = app.initial_ui_state(None);
    assert!(ui.modals.header_modals.is_empty());
    // Fill the wake queue; completion remains recoverable without that wake.
    app.events.send(TuiEvent::WorkerOutcomeReady).unwrap();
    for (code, modifiers) in [
        (KeyCode::Char('3'), KeyModifiers::ALT),
        (KeyCode::Char('t'), KeyModifiers::CONTROL),
        (KeyCode::Char('4'), KeyModifiers::ALT),
        (KeyCode::Char('1'), KeyModifiers::ALT),
        (KeyCode::Char('a'), KeyModifiers::ALT),
    ] {
        key(&mut app, &mut ui, &receiver, code, modifiers);
    }
    settle(&mut app, &mut ui);
    let expected = panel_layout(&ui);
    assert_eq!(
        expected.open,
        vec![
            HeaderPanel::SessionFiles,
            HeaderPanel::ActivityTree,
            HeaderPanel::Summary,
            HeaderPanel::Workspaces,
        ]
    );
    assert!(expected.pinned);
    assert!(!expected.opened_by_pin);
    app.cleanup_after_run().unwrap();

    let (sender, receiver) = bounded(1);
    let mut restarted = test_app(&temp, sender);
    restarted.settings = crate::config::read_settings(&restarted.config.paths).unwrap();
    let mut restored = restarted.initial_ui_state(None);
    assert_eq!(panel_layout(&restored), expected);
    assert!(restored.prompt_accepts_input());
    assert_eq!(restored.modals.focused_header_modal, None);
    key(
        &mut restarted,
        &mut restored,
        &receiver,
        KeyCode::Char('a'),
        KeyModifiers::ALT,
    );
    assert_eq!(restored.modals.header_modals.len(), 4);
    for number in ['4', '3', '2', '1'] {
        key(
            &mut restarted,
            &mut restored,
            &receiver,
            KeyCode::Char(number),
            KeyModifiers::ALT,
        );
    }
    // Quit immediately after closing the last panel.
    restarted.cleanup_after_run().unwrap();
    assert_eq!(
        crate::config::read_settings(&restarted.config.paths)
            .unwrap()
            .tui
            .panel_layout,
        PanelLayoutSettings::default()
    );
}

#[test]
fn shutdown_flushes_latest_toggle_and_preserves_auto_open_unpin_behavior() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(1);
    let mut app = test_app(&temp, sender);
    let mut ui = app.initial_ui_state(None);
    // Hold the first save so subsequent real hotkeys must replace queued layout.
    let (release, wait) = bounded(1);
    app.panel_layout_persistence.worker = Some(
        CompletionWorker::spawn("held-panel-save", app.events.clone(), move || {
            wait.recv().unwrap();
            Ok(())
        })
        .unwrap(),
    );
    for _ in 0..5 {
        key(
            &mut app,
            &mut ui,
            &receiver,
            KeyCode::Char('a'),
            KeyModifiers::ALT,
        );
    }
    assert!(ui.modals.header_modals_opened_by_pin);
    release.send(()).unwrap();
    drop(receiver);
    app.cleanup_after_run().unwrap();
    app.settings = crate::config::read_settings(&app.config.paths).unwrap();
    let mut restored = app.initial_ui_state(None);
    assert_eq!(panel_layout(&restored), panel_layout(&ui));
    assert!(restored.modals.header_modals_opened_by_pin);
    let (_, receiver) = bounded(1);
    key(
        &mut app,
        &mut restored,
        &receiver,
        KeyCode::Char('a'),
        KeyModifiers::ALT,
    );
    assert!(restored.modals.header_modals.is_empty());
    app.cleanup_after_run().unwrap();
    assert_eq!(
        crate::config::read_settings(&app.config.paths)
            .unwrap()
            .tui
            .panel_layout,
        PanelLayoutSettings::default()
    );
}

#[test]
fn panel_save_failure_keeps_ui_usable_and_reports_at_shutdown() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(1);
    let mut app = test_app(&temp, sender);
    std::fs::create_dir_all(&app.config.paths.root).unwrap();
    std::fs::write(&app.config.paths.settings_file, "invalid json").unwrap();
    let mut ui = app.initial_ui_state(None);
    key(
        &mut app,
        &mut ui,
        &receiver,
        KeyCode::Char('4'),
        KeyModifiers::ALT,
    );
    settle(&mut app, &mut ui);
    assert!(ui.status.starts_with("failed to save panel layout:"));
    assert_eq!(ui.modals.header_modals, vec![ModalKind::Summary]);
    ui.status = "another action".into();
    assert!(!app.reap_panel_layout_persistence(&mut ui));
    assert_eq!(ui.status, "another action");
    assert!(
        app.cleanup_after_run()
            .unwrap_err()
            .to_string()
            .contains("failed to save panel layout:")
    );
    assert_eq!(
        std::fs::read_to_string(&app.config.paths.settings_file).unwrap(),
        "invalid json"
    );
}

#[test]
fn side_panel_hotkeys_do_not_overwrite_primary_layout() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(1);
    let mut app = test_app(&temp, sender);
    let mut ui = app.initial_ui_state(None);
    key(
        &mut app,
        &mut ui,
        &receiver,
        KeyCode::Char('a'),
        KeyModifiers::ALT,
    );
    settle(&mut app, &mut ui);
    let saved = crate::config::read_settings(&app.config.paths)
        .unwrap()
        .tui
        .panel_layout;
    let mut side = state::MissionControlState {
        transcript_only_layout: true,
        ..Default::default()
    };
    for code in ['1', '2', '3', 'a'] {
        key(
            &mut app,
            &mut side,
            &receiver,
            KeyCode::Char(code),
            KeyModifiers::ALT,
        );
    }
    assert!(side.modals.header_modals.is_empty());
    assert!(!app.panel_layout_persistence.is_pending());
    app.cleanup_after_run().unwrap();
    assert_eq!(
        crate::config::read_settings(&app.config.paths)
            .unwrap()
            .tui
            .panel_layout,
        saved
    );
}
