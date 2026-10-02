use super::*;

#[test]
#[ignore = "offline typing-under-load measurement; run with --release --ignored --nocapture --test-threads=1"]
fn profile_typing_under_streaming_load() {
    // Script real drain/classification/reduction/draw components, not the whole event loop.
    // Timings exclude terminal input capture, event-loop waits and physical display.
    const WARMUP: usize = 10;
    const SAMPLES: usize = 100;
    const DRAFT: &str = "benchmark draft ";
    for (scenario, history_turns, queued_events) in [
        ("typing_idle", 0, 0),
        ("typing_streaming", 0, 1024),
        ("typing_streaming_history", 120, 1024),
    ] {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1024);
        let mut app = test_app(&temp, sender.clone());
        let mut ui_state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        for turn in 0..history_turns {
            ui_state.apply_output_event(&OutputEvent::UserPrompt {
                text: format!("Inspect synthetic turn {turn}"),
            });
            ui_state.apply_output_event(&OutputEvent::AssistantComplete {
                text: include_str!(
                    "../../../../scripts/fixtures/cpu_profiling/rendering_transcript.md"
                )
                .to_string(),
            });
        }
        let area = ratatui::layout::Rect::new(0, 0, 120, 36);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height))
                .unwrap();
        let mut last_area = area;
        let mut redraw = RedrawIntent::None;
        let mut budget = DrainLoopBudgetState::default();
        let mut candidates = Vec::new();
        let mut clipboard = TestClipboard {
            succeed: true,
            copied: Vec::new(),
        };
        let mut samples = Vec::with_capacity(SAMPLES);
        for sample in 0..WARMUP + SAMPLES {
            // Setup stays outside timing. Refill to a fixed backlog without a racing producer.
            ui_state.set_prompt_text(DRAFT, DRAFT.len());
            while receiver.len() < queued_events {
                sender
                    .try_send(TuiEvent::Output(OutputEvent::AssistantDelta {
                        text: "streaming output\n".to_string(),
                    }))
                    .unwrap();
            }
            let typed = if sample % 2 == 0 { "x" } else { "y" };
            let event = TerminalInputEvent::KeyBurst(typed.to_string());
            let revision = ui_state.prompt_content_revision();
            let started = Instant::now();
            let outcome = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
            let drained_at = Instant::now();
            budget.apply_outcome(&outcome);
            let command = classify_prompt_key_burst_event(event, &ui_state, area, &candidates)
                .expect("typed character should edit prompt");
            let (flow, _) = app.reduce_input_command(
                command,
                &mut ui_state,
                &mut actions::ActionContext {
                    receiver: &receiver,
                    autocomplete_candidates: &mut candidates,
                    clipboard: &mut clipboard,
                    last_area: area,
                },
                revision,
            );
            budget.request_input_paint(&mut redraw, false, drained_at);
            draw_frame(
                &mut terminal,
                &mut ui_state,
                &mut last_area,
                &receiver,
                &mut redraw,
                &mut budget,
            )
            .unwrap();
            let drawn_at = Instant::now();

            // Verify observable feedback outside timing, not merely a fast return.
            assert!(matches!(flow, actions::AppControlFlow::Continue));
            let expected = format!("{DRAFT}{typed}");
            assert_eq!(ui_state.prompt_plain_text(), expected);
            let prompt_area = render::layout_for(area, &ui_state).prompt;
            let buffer = terminal.backend().buffer();
            assert!(
                (prompt_area.y..prompt_area.bottom()).any(|y| {
                    (prompt_area.x..prompt_area.right())
                        .map(|x| buffer[(x, y)].symbol())
                        .collect::<String>()
                        .contains(&expected)
                }),
                "typed draft must reach drawn prompt while output remains queued"
            );
            assert_eq!(receiver.len(), queued_events - outcome.processed);
            if queued_events > 0 {
                assert!(outcome.processed > 0 && !receiver.is_empty());
                assert!(ui_state.assistant_streaming);
            }
            if sample >= WARMUP {
                samples.push([
                    drained_at.duration_since(started).as_secs_f64() * 1000.0,
                    drawn_at.duration_since(drained_at).as_secs_f64() * 1000.0,
                    drawn_at.duration_since(started).as_secs_f64() * 1000.0,
                    outcome.processed as f64,
                    receiver.len() as f64,
                ]);
            }
        }
        println!(
            "typing_under_load {}",
            serde_json::json!({
                "schema": 1,
                "scenario": scenario,
                "backend": "test",
                "area": [area.width, area.height],
                "history_turns": history_turns,
                "queued_events_per_sample": queued_events,
                "warmup_samples": WARMUP,
                "sample_columns": ["drain_ms", "edit_to_draw_ms", "drain_then_edit_to_draw_ms", "events_drained", "backlog_after_draw"],
                "samples": samples,
            })
        );
        app.cleanup_after_run().unwrap();
    }
}

#[test]
fn animation_draw_coalesces_one_queued_input_turn_even_when_ignored() {
    for text in ["x", ""] {
        let mut ui_state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            color_enabled: true,
            ..Default::default()
        };
        let now = Instant::now();
        let mut last_tick = Some(now - FAST_MODE_RAINBOW_FRAME_INTERVAL);
        assert!(tick_fast_mode_rainbow(&mut ui_state, &mut last_tick, now));
        let phase = ui_state.welcome_animation_phase;
        let mut redraw = RedrawIntent::Immediate;
        let mut budget = DrainLoopBudgetState::default();
        let (input_sender, input_receiver) = bounded(2);
        input_sender
            .send(TerminalInputEvent::KeyBurst(text.to_string()))
            .unwrap();
        input_sender
            .send(TerminalInputEvent::KeyBurst("later".to_string()))
            .unwrap();
        assert!(budget.defer_animation_draw_for_queued_input(
            true,
            !input_receiver.is_empty(),
            false,
        ));
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded(1);
        let mut app = test_app(&temp, sender.clone());
        let area = test_area();
        let mut candidates = Vec::new();
        let mut clipboard = TestClipboard {
            succeed: true,
            copied: Vec::new(),
        };
        sender.send(TuiEvent::Done).unwrap();
        let revision = ui_state.prompt_content_revision();
        if let Some(command) = classify_prompt_key_burst_event(
            input_receiver.try_recv().unwrap(),
            &ui_state,
            area,
            &candidates,
        ) {
            app.reduce_input_command(
                command,
                &mut ui_state,
                &mut actions::ActionContext {
                    receiver: &receiver,
                    autocomplete_candidates: &mut candidates,
                    clipboard: &mut clipboard,
                    last_area: area,
                },
                revision,
            );
        }
        // The next loop must paint, including the classifier's early-continue
        // path, before either queued input or control work can run again.
        assert!(budget.input_paint_barrier_pending());
        assert!(!budget.defer_animation_draw_for_queued_input(true, true, false));
        assert_eq!(budget.input_paint_started, None);
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(area.width, area.height))
                .unwrap();
        let mut last_area = area;
        draw_frame(
            &mut terminal,
            &mut ui_state,
            &mut last_area,
            &receiver,
            &mut redraw,
            &mut budget,
        )
        .unwrap();
        assert_eq!(ui_state.prompt_plain_text(), text);
        assert_eq!(ui_state.welcome_animation_phase, phase);
        assert_eq!(input_receiver.len(), 1);
        assert_eq!(receiver.len(), 1);
        assert!(!budget.input_paint_barrier_pending());
        assert!(!should_draw_frame(redraw));
    }
}

#[test]
fn animation_coalescing_preserves_existing_draw_and_startup_barriers() {
    let mut budget = DrainLoopBudgetState::default();
    assert!(!budget.defer_animation_draw_for_queued_input(false, true, false));
    assert!(!budget.defer_animation_draw_for_queued_input(true, false, false));
    assert!(!budget.defer_animation_draw_for_queued_input(true, true, true));
    assert!(!budget.input_paint_barrier_pending());

    let outcome = DrainOutcome {
        exhausted: true,
        result: DrainResult {
            changed: true,
            ..Default::default()
        },
        ..Default::default()
    };
    assert!(budget.apply_outcome(&outcome));
    assert!(!budget.defer_animation_draw_for_queued_input(true, true, false));
    assert!(!budget.should_drain_at_loop_top());
    assert!(budget.after_draw());

    let mut redraw = RedrawIntent::None;
    let received = Instant::now();
    budget.request_input_paint_at(&mut redraw, received);
    assert!(!budget.defer_animation_draw_for_queued_input(true, true, false));
    assert_eq!(budget.input_paint_started, Some(received));
    assert!(budget.input_paint_barrier_pending());
}

struct TestClipboard {
    succeed: bool,
    copied: Vec<String>,
}

impl input::clipboard::ClipboardWriter for TestClipboard {
    fn copy(&mut self, text: &str) -> anyhow::Result<()> {
        self.copied.push(text.to_string());
        if self.succeed {
            Ok(())
        } else {
            Err(anyhow::anyhow!("clipboard unavailable"))
        }
    }
}

#[test]
fn selected_prompt_copy_action_uses_clipboard_success_and_failure_toasts() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();

    let mut success = TestClipboard {
        succeed: true,
        copied: Vec::new(),
    };
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut success);
    assert!(matches!(
        app.apply_input_action(
            input::InputAction::CopySelectedPrompt("selected".to_string()),
            &mut ui_state,
            &mut context,
        ),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(success.copied, vec!["selected"]);
    assert_eq!(
        ui_state.toast.as_ref().map(|toast| toast.message.as_str()),
        Some("Copied to clipboard")
    );

    let mut failure = TestClipboard {
        succeed: false,
        copied: Vec::new(),
    };
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut failure);
    assert!(matches!(
        app.apply_input_action(
            input::InputAction::CopySelectedPrompt("selected".to_string()),
            &mut ui_state,
            &mut context,
        ),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(failure.copied, vec!["selected"]);
    assert_eq!(
        ui_state.toast.as_ref().map(|toast| toast.message.as_str()),
        Some("Clipboard copy failed")
    );

    ui_state.toast = None;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut failure);
    assert!(matches!(
        app.apply_input_action(
            input::InputAction::CopySelectedPrompt(String::new()),
            &mut ui_state,
            &mut context,
        ),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(failure.copied, vec!["selected"]);
    assert!(ui_state.toast.is_none());
}

#[test]
fn oversized_prompt_burst_preserves_editor_state_and_modal_ownership() {
    let mut state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 3),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    state.insert_prompt_char('!', 1, 80);
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
    state.prompt_editor.start_selection_at(1);
    state.prompt_editor.update_selection_at(3);
    let before_text = state.prompt_plain_text();
    let before_cursor = state.prompt_cursor();
    let before_selection = state.prompt_selection_text();

    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurstTooLarge,
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(state.prompt_plain_text(), before_text);
    assert_eq!(state.prompt_cursor(), before_cursor);
    assert_eq!(state.prompt_selection_text(), before_selection);
    assert_eq!(state.status, state::PROMPT_TOO_LARGE_STATUS);
    assert_eq!(state.redo_prompt_edit(), state::PromptEditResult::Changed);

    let mut modal_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 5),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    modal_state.open_rewind_modal("rewind".to_string(), None, false);
    let modal_status = modal_state.status.clone();
    assert!(!apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurstTooLarge,
        &mut modal_state,
        test_area(),
        &[],
    ));
    assert_eq!(modal_state.prompt_plain_text(), "draft");
    assert_eq!(modal_state.status, modal_status);
    assert!(modal_state.rewind_modal_visible());
}

#[test]
fn accepted_prompt_burst_is_one_undo_step() {
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let text = "aé\t\n界".to_string();
    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst(text.clone()),
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(state.prompt_plain_text(), text);
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
    assert!(state.prompt_plain_text().is_empty());
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Unchanged);
}

#[test]
fn prompt_key_burst_autofocus_preserves_full_text_and_undo_grouping() {
    for modal in [None, Some('1'), Some('2'), Some('3')] {
        for text in ["Hello, world!", "7 + 2", "界é\t\nrest", "/n"] {
            let mut state = state::MissionControlState {
                focus_pane: state::TuiFocusPane::Transcript,
                show_help: true,
                ..Default::default()
            };
            if let Some(number) = modal {
                input::test_support::handle_key(
                    crossterm::event::KeyEvent::new(
                        crossterm::event::KeyCode::Char(number),
                        crossterm::event::KeyModifiers::ALT,
                    ),
                    &mut state,
                );
            }
            let before = state.top_modal();
            assert!(apply_prompt_key_burst_event(
                TerminalInputEvent::KeyBurst(text.to_string()),
                &mut state,
                test_area(),
                &[],
            ));
            assert!(state.prompt_accepts_input());
            assert_eq!(state.top_modal(), before);
            assert!(!state.show_help);
            assert_eq!(state.prompt_plain_text(), text);
            assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
            assert!(state.prompt_plain_text().is_empty());
            assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Unchanged);
        }
    }
}

#[test]
fn prompt_key_burst_autofocus_preserves_modal_and_paste_ownership() {
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Transcript,
        ..Default::default()
    };
    for text in ["!hello", " hello", ""] {
        assert!(!apply_prompt_key_burst_event(
            TerminalInputEvent::KeyBurst(text.to_string()),
            &mut state,
            test_area(),
            &[],
        ));
    }
    assert_eq!(
        input::classify_paste_with_all_viewports(
            "/n",
            &state,
            viewports::paste_viewports(test_area(), &state),
            &[],
        ),
        input::InputCommand::None,
    );
    state.open_rewind_modal("rewind".to_string(), None, false);
    assert!(!apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst("/n".to_string()),
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(state.focus_pane, state::TuiFocusPane::Transcript);
    assert!(state.prompt_plain_text().is_empty());
    assert!(state.rewind_modal_visible());
}

#[test]
fn prompt_key_burst_uses_the_full_prospective_prompt_for_paste_collapse() {
    let payload = "one\ntwo\nthree";
    for prefix in ['/', '!'] {
        let mut state = state::MissionControlState {
            focus_pane: state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        state.insert_prompt_char(prefix, 1, 80);
        assert!(apply_prompt_key_burst_event(
            TerminalInputEvent::KeyBurst(payload.to_string()),
            &mut state,
            test_area(),
            &[],
        ));
        assert_eq!(
            state.prompt_editor.visible_text(),
            format!("{prefix}{payload}")
        );
    }
}

#[test]
fn accepted_modal_burst_uses_single_line_normalization() {
    let mut state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("draft", 0),
        ..Default::default()
    };
    state.open_connect_provider(Vec::new(), None);
    state.start_connect_custom_configuration();
    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst("Local\r\nProvider".to_string()),
        &mut state,
        test_area(),
        &[],
    ));

    assert_eq!(
        state
            .modals
            .connect_provider
            .as_ref()
            .unwrap()
            .label
            .value(),
        "Local Provider"
    );
    assert_eq!(state.prompt_plain_text(), "draft");
}

#[test]
fn accepted_large_prompt_burst_is_one_undo_step() {
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let text = "x".repeat(crate::tui::prompt_editor::MAX_PROMPT_BYTES);
    assert!(apply_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst(text.clone()),
        &mut state,
        test_area(),
        &[],
    ));
    assert_eq!(
        state.prompt_plain_text().len(),
        crate::tui::prompt_editor::MAX_PROMPT_BYTES
    );
    assert_eq!(state.undo_prompt_edit(), state::PromptEditResult::Changed);
    assert!(state.prompt_plain_text().is_empty());
}

#[test]
fn accepted_prompt_burst_refreshes_autocomplete_through_controller_reducer() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let candidates = vec![state::AutocompleteCandidate::slash_command(
        "new",
        "start a new session",
    )];
    let mut state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let command = classify_prompt_key_burst_event(
        TerminalInputEvent::KeyBurst("/n".to_string()),
        &state,
        test_area(),
        &candidates,
    )
    .expect("prompt burst command");
    let prompt_revision_before = state.prompt_content_revision();
    let mut autocomplete_candidates = candidates;
    let mut clipboard = TestClipboard {
        succeed: true,
        copied: Vec::new(),
    };
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let (flow, result) =
        app.reduce_input_command(command, &mut state, &mut context, prompt_revision_before);

    assert!(matches!(flow, actions::AppControlFlow::Continue));
    assert!(result.changed);
    assert_eq!(state.prompt_plain_text(), "/n");
    assert!(state.autocomplete_visible());
}

pub(super) use crate::tui::tests::support::{test_area, test_paths};

#[test]
fn release_notes_normal_session_launch_loads_notes() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _) = bounded(4);
    let session = SessionManager::new(temp.path().join("sessions"))
        .create()
        .unwrap()
        .admit_standalone_writer()
        .unwrap();
    let mut app = test_app_with_launch(&temp, sender, None, Some(session), false);
    assert!(app.state.active_session_id().is_some());
    app.release_notes = crate::tui::release_notes::WelcomeReleaseNotes::start_for_release(
        app.config.paths.clone(),
        app.release_notes_eligible,
        "1.2.3",
        "Fixture notes",
    );
    let mut state = state::MissionControlState::default();
    let deadline = Instant::now() + Duration::from_secs(3);
    while !app.release_notes.poll(&mut state) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(state.release_notes, Some("Fixture notes"));
    app.cleanup_after_run().unwrap();
}

#[test]
fn release_notes_restart_submission_reveals_history_and_runs_command() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, receiver) = bounded(4);
    let mut app = test_app(&temp, sender);
    let mut state = state::MissionControlState {
        update_restart_welcome: true,
        release_notes: Some("Fixture notes"),
        ..Default::default()
    };
    state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
        text: "Restored question".into(),
    });
    let history: Vec<_> = state.transcript.iter().cloned().collect();
    assert!(!app.submit("/help".into(), &mut state, &receiver, test_area()));
    assert!(state.release_notes.is_none());
    assert!(!state.update_restart_welcome);
    assert!(!state.release_notes_displayed.get());
    assert_eq!(
        state.transcript.iter().cloned().collect::<Vec<_>>(),
        history
    );
    assert!(state.show_help);
}

#[test]
fn release_notes_resumed_empty_session_and_initial_prompt_are_ineligible() {
    let temp = tempfile::tempdir().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let session = manager.create().unwrap();
    for (prompt, resumed) in [(None, true), (Some("hello".into()), false)] {
        let (sender, _) = bounded(4);
        let app = test_app_with_launch(&temp, sender, prompt, Some(session.clone()), resumed);
        assert!(!app.release_notes_eligible);
    }
}

#[test]
fn release_notes_cleanup_joins_worker_after_terminal_restoration() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _) = bounded(4);
    let mut app = test_app(&temp, sender);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let guard = crate::tui::terminal::test_guard_with_restore_probe(Arc::clone(&calls)).unwrap();
    let worker_calls = Arc::clone(&calls);
    app.release_notes = crate::tui::release_notes::WelcomeReleaseNotes::with_test_worker(
        thread::spawn(move || {
            let deadline = Instant::now() + Duration::from_secs(3);
            while !worker_calls.lock().unwrap().contains(&"terminal restored") {
                assert!(Instant::now() < deadline);
                thread::yield_now();
            }
            worker_calls
                .lock()
                .unwrap()
                .push("release notes worker finished");
            Ok(())
        }),
    );
    drop(guard);
    app.cleanup_after_run().unwrap();
    assert!(
        calls
            .lock()
            .unwrap()
            .ends_with(&["terminal restored", "release notes worker finished"])
    );
}

pub(super) fn test_app(temp: &tempfile::TempDir, sender: Sender<TuiEvent>) -> MissionControlApp {
    test_app_with_initial_prompt(temp, sender, None)
}

pub(super) fn test_app_with_initial_prompt(
    temp: &tempfile::TempDir,
    sender: Sender<TuiEvent>,
    initial_prompt: Option<String>,
) -> MissionControlApp {
    test_app_with_launch(temp, sender, initial_prompt, None, false)
}

fn test_app_with_launch(
    temp: &tempfile::TempDir,
    sender: Sender<TuiEvent>,
    initial_prompt: Option<String>,
    active_session: Option<crate::sessions::Session>,
    resumed_session: bool,
) -> MissionControlApp {
    let mut app = MissionControlApp::new(
        TuiSessionConfig {
            config: EffectiveConfig {
                provider: Some("openai".to_string()),
                model: Some("test-model".to_string()),
                no_color: false,
                file_autocomplete_respects_gitignore: true,
                custom_providers: std::collections::BTreeMap::new(),
                thinking_level: crate::thinking::ThinkingLevel::Default,
                auth: None,
                paths: test_paths(temp.path()),
            },
            settings: crate::config::Settings::default(),
            appearance: crate::appearance::RuntimeAppearance::default(),
            theme_cli_override: false,
            initial_prompt,
            instructions: Vec::new(),
            discovered_skills: SkillDiscovery::default(),
            skills: SkillDiscovery::default(),
            commands: CommandRegistry::mvp(),
            manager: SessionManager::new(temp.path().join("sessions")),
            active_session,
            resumed_session,
            update_restart: false,
            cwd: temp.path().to_path_buf(),
            herdr_reporter: None,
        },
        sender,
    );
    app.startup_readiness = StartupReadiness::Ready;
    app
}
pub(super) fn action_context<'a, C: input::clipboard::ClipboardWriter + 'a>(
    receiver: &'a Receiver<TuiEvent>,
    autocomplete_candidates: &'a mut Vec<state::AutocompleteCandidate>,
    clipboard: &'a mut C,
) -> actions::ActionContext<'a> {
    actions::ActionContext {
        receiver,
        autocomplete_candidates,
        clipboard,
        last_area: ratatui::layout::Rect::new(0, 0, 100, 30),
    }
}

pub(super) fn test_startup_critical() -> TuiStartupCritical {
    TuiStartupCritical {
        update_restart_history: None,
        disabled_tools: std::collections::HashSet::new(),
        disabled_subagent_profiles: std::collections::HashSet::new(),
        skills: SkillDiscovery::default(),
        subagent_profile_discovery: crate::subagents::profiles::SubagentProfileDiscovery::default(),
        primary_agent_discovery: crate::primary_agents::PrimaryAgentProfileDiscovery::default(),
        selected_primary_agent: None,
        subagent_card_rows: crate::config::DEFAULT_TUI_SUBAGENT_CARD_ROWS,
        mcp: None,
    }
}
fn process_test_post_drain(
    app: &mut MissionControlApp,
    ui_state: &mut state::MissionControlState,
    receiver: &Receiver<TuiEvent>,
    input_events: &TerminalInputBridge,
    drain_budget_state: &mut DrainLoopBudgetState,
    drain_outcome: &mut DrainOutcome,
) {
    let mut autocomplete_candidates = Vec::new();
    let mut pending_input_events = VecDeque::new();
    app.process_post_drain(
        ui_state,
        drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver,
            input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();
}

#[test]
fn startup_readiness_defers_simultaneous_enter_until_queue_paint_and_fence() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    app.pending_initial_prompt = Some("initial".to_string());
    app.initialize_startup_prompt_queue(true);
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("initial", "initial".len()),
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();
    let mut pending_input_events = VecDeque::from([TerminalInputEvent::Event(
        crossterm::event::Event::Key(crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        )),
    )]);
    let (_test_input_sender, test_input_receiver) = bounded::<TerminalInputEvent>(1);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);
    assert_eq!(pending_input_events.len(), 1);
    assert!(
        app.pending_startup_prompt
            .as_ref()
            .is_some_and(|pending| pending.initial_candidate)
    );

    let TerminalInputEvent::Event(crossterm::event::Event::Key(key)) =
        pending_input_events.pop_front().unwrap()
    else {
        panic!("expected simultaneous Enter event");
    };
    app.consume_startup_input_boundary_event();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let action = input::test_support::handle_key(key, &mut ui_state);
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        Some(&action),
        &mut ui_state,
    );
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut action_context =
        action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    assert!(matches!(
        app.apply_input_action(action, &mut ui_state, &mut action_context),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert!(ui_state.prompt_plain_text().is_empty());
    assert!(app.pending_startup_prompt.as_ref().is_some_and(|pending| {
        pending.prompt == "initial" && !pending.initial_candidate && !pending.painted
    }));
    assert!(app.worker.is_none());

    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let mut last_area = test_area();
    let mut redraw_intent = RedrawIntent::None;
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut drain_budget_state,
    )
    .unwrap();
    app.mark_pending_startup_prompt_painted();

    let (fence_sender, fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(fence_receiver);
    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: last_area,
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(app.deferred_startup_critical_loaded.is_empty());
    assert!(app.pending_startup_prompt.is_some());
    assert!(app.initial_prompt_flush_ack.is_some());
    fence_sender.send(()).unwrap();

    let deadline = Instant::now() + Duration::from_secs(1);
    let mut launches = 0;
    while launches == 0 {
        match app
            .submit_initial_prompt_if_ready(
                &mut ui_state,
                &receiver,
                last_area,
                &test_input_receiver,
                &mut pending_input_events,
            )
            .unwrap()
        {
            Some(actions::AppControlFlow::Continue) => launches += 1,
            Some(actions::AppControlFlow::Exit) => panic!("queued prompt exited the app"),
            None => {
                assert!(
                    Instant::now() < deadline,
                    "startup fence did not acknowledge"
                );
                thread::yield_now();
            }
        }
    }
    assert_eq!(launches, 1);
    assert!(app.pending_startup_prompt.is_none());
    assert!(app.active_run);
    assert!(app.worker.is_some());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            last_area,
            &test_input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    app.cleanup_after_run().unwrap();
}

#[test]
fn startup_readiness_boundary_is_finite_when_input_is_replenished() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    assert!(!app.submit(
        "queued prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    app.mark_pending_startup_prompt_painted();
    ui_state.set_prompt_text("draft", "draft".len());

    let enter_event = || {
        TerminalInputEvent::Event(crossterm::event::Event::Key(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Enter,
                crossterm::event::KeyModifiers::NONE,
            ),
        ))
    };
    let mut pending_input_events = VecDeque::from([enter_event()]);
    let (input_sender, input_receiver) = bounded::<TerminalInputEvent>(8);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 1 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);

    let TerminalInputEvent::Event(crossterm::event::Event::Key(key)) =
        pending_input_events.pop_front().unwrap()
    else {
        panic!("expected boundary Enter event");
    };
    app.consume_startup_input_boundary_event();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let action = input::test_support::handle_key(key, &mut ui_state);
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        Some(&action),
        &mut ui_state,
    );
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut action_ctx = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    assert!(matches!(
        app.apply_input_action(action, &mut ui_state, &mut action_ctx),
        actions::AppControlFlow::Continue
    ));
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert_eq!(ui_state.prompt_plain_text(), "draft");
    assert!(!app.active_run);
    assert!(app.worker.is_none());

    // These events arrived after the boundary. They must be handled as
    // later draft input, not extend Loading or replace the queued prompt.
    for _ in 0..8 {
        pending_input_events.push_back(enter_event());
    }
    let (readiness_fence_sender, readiness_fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(readiness_fence_receiver);
    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(app.startup_input_boundary.is_none());
    assert!(app.deferred_startup_critical_loaded.is_empty());
    assert_eq!(pending_input_events.len(), 8);
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert!(!app.active_run);

    readiness_fence_sender.send(()).unwrap();
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    for _ in 0..8 {
        let TerminalInputEvent::Event(crossterm::event::Event::Key(key)) =
            pending_input_events.pop_front().unwrap()
        else {
            panic!("expected replenished Enter event");
        };
        app.consume_startup_input_boundary_event();
        let prompt_revision_before = ui_state.prompt_content_revision();
        let action = input::test_support::handle_key(key, &mut ui_state);
        app.mark_initial_prompt_input(
            ui_state.prompt_content_revision() != prompt_revision_before,
            Some(&action),
            &mut ui_state,
        );
        let mut clipboard = input::clipboard::Osc52Clipboard;
        let mut action_ctx =
            action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
        assert!(matches!(
            app.apply_input_action(action, &mut ui_state, &mut action_ctx),
            actions::AppControlFlow::Continue
        ));
        assert_eq!(
            app.pending_startup_prompt
                .as_ref()
                .map(|pending| pending.prompt.as_str()),
            Some("queued prompt")
        );
        assert!(!app.active_run);
    }

    // The already-completed fence was consumed while the refill was
    // pending. A new fence is required before the immutable prompt can
    // launch, and it can launch only once.
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    let (fence_sender, fence_receiver) = bounded(1);
    fence_sender.send(()).unwrap();
    app.initial_prompt_flush_ack = Some(fence_receiver);
    assert!(matches!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap(),
        Some(actions::AppControlFlow::Continue)
    ));
    assert!(app.active_run);
    assert!(app.worker.is_some());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    app.cleanup_after_run().unwrap();
    drop(input_sender);
}

#[test]
fn startup_readiness_routes_one_key_burst_without_replacing_queued_prompt() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    assert!(!app.submit(
        "queued prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    ui_state.set_prompt_text("draft", "draft".len());

    let mut pending_input_events =
        VecDeque::from([TerminalInputEvent::KeyBurst(" +burst".to_string())]);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 1 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);
    assert!(app.pending_startup_prompt.as_ref().is_some_and(|pending| {
        pending.prompt == "queued prompt" && !pending.painted && !pending.initial_candidate
    }));

    let event = pending_input_events.pop_front().unwrap();
    app.consume_startup_input_boundary_event();
    let prompt_revision_before = ui_state.prompt_content_revision();
    assert!(apply_prompt_key_burst_event(
        event,
        &mut ui_state,
        test_area(),
        &autocomplete_candidates,
    ));
    app.mark_initial_prompt_input(
        ui_state.prompt_content_revision() != prompt_revision_before,
        None,
        &mut ui_state,
    );

    assert_eq!(ui_state.prompt_plain_text(), "draft +burst");
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 0 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert!(!app.active_run);
    assert!(app.worker.is_none());

    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(app.initial_prompt_flush_ack.is_none());
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    let mut last_area = test_area();
    let mut redraw_intent = RedrawIntent::None;
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut drain_budget_state,
    )
    .unwrap();
    app.mark_pending_startup_prompt_painted();
    let (_fence_sender, fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(fence_receiver);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            last_area,
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn startup_readiness_routes_oversized_burst_without_prompt_mutation_or_fence_bypass() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.startup_readiness = StartupReadiness::Loading;
    let mut ui_state = state::MissionControlState {
        focus_pane: state::TuiFocusPane::Prompt,
        pending_startup_critical_request_id: Some(1),
        ..Default::default()
    };
    assert!(!app.submit(
        "queued prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    ui_state.set_prompt_text("draft", "draft".len());
    let before_text = ui_state.prompt_plain_text();
    let before_cursor = ui_state.prompt_cursor();
    let before_selection = ui_state.prompt_selection_text();
    let before_revision = ui_state.prompt_content_revision();

    let mut pending_input_events = VecDeque::from([TerminalInputEvent::KeyBurstTooLarge]);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();
    let mut drain_outcome = DrainOutcome::default();
    drain_outcome
        .result
        .startup_critical_loaded
        .push((1, Ok(test_startup_critical())));
    let mut autocomplete_candidates = Vec::new();

    app.process_post_drain(
        &mut ui_state,
        &mut drain_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 1 })
    );
    assert_eq!(app.deferred_startup_critical_loaded.len(), 1);

    let event = pending_input_events.pop_front().unwrap();
    app.consume_startup_input_boundary_event();
    assert!(apply_prompt_key_burst_event(
        event,
        &mut ui_state,
        test_area(),
        &autocomplete_candidates,
    ));

    assert_eq!(ui_state.status, state::PROMPT_TOO_LARGE_STATUS);
    assert_eq!(ui_state.prompt_plain_text(), before_text);
    assert_eq!(ui_state.prompt_cursor(), before_cursor);
    assert_eq!(ui_state.prompt_selection_text(), before_selection);
    assert_eq!(ui_state.prompt_content_revision(), before_revision);
    assert_eq!(
        app.pending_startup_prompt
            .as_ref()
            .map(|pending| pending.prompt.as_str()),
        Some("queued prompt")
    );
    assert_eq!(
        app.startup_input_boundary,
        Some(StartupInputBoundary { remaining: 0 })
    );
    assert_eq!(app.startup_readiness, StartupReadiness::Loading);
    assert!(!app.active_run);
    assert!(app.worker.is_none());

    let mut readiness_outcome = DrainOutcome::default();
    app.process_post_drain(
        &mut ui_state,
        &mut readiness_outcome,
        &mut autocomplete_candidates,
        PostDrainContext {
            receiver: &receiver,
            input_events: &input_events,
            terminal_area: test_area(),
            pending_input_events: &mut pending_input_events,
            drain_budget_state: &mut drain_budget_state,
            finish_completed_worker: true,
        },
    )
    .unwrap();

    assert_eq!(app.startup_readiness, StartupReadiness::Ready);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            test_area(),
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );

    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(80, 24)).unwrap();
    let mut last_area = test_area();
    let mut redraw_intent = RedrawIntent::None;
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut drain_budget_state,
    )
    .unwrap();
    app.mark_pending_startup_prompt_painted();
    let (_fence_sender, fence_receiver) = bounded(1);
    app.initial_prompt_flush_ack = Some(fence_receiver);
    assert!(
        app.submit_initial_prompt_if_ready(
            &mut ui_state,
            &receiver,
            last_area,
            &input_events.receiver,
            &mut pending_input_events,
        )
        .unwrap()
        .is_none()
    );
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn session_preview_loaded_applies_selected_row_and_ignores_stale() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_session_picker(
        vec![state::SessionPickerRow {
            id: "target".to_string(),
            label: "target".to_string(),
            is_current: false,
            preview: None,
        }],
        1,
    );
    app.active_session_preview = Some(PendingSessionPreview {
        request_id: 2,
        session_id: "target".to_string(),
    });
    let mut stale = DrainResult::default();
    stale
        .session_preview_loaded
        .push((1, "target".to_string(), state::SessionPreviewState::Empty));

    assert!(!app.handle_session_preview_drain(&mut ui_state, &stale));
    assert!(
        ui_state.modals.session_picker.as_ref().unwrap().rows[0]
            .preview
            .is_none()
    );

    let mut current = DrainResult::default();
    current.session_preview_loaded.push((
        2,
        "target".to_string(),
        state::SessionPreviewState::Empty,
    ));
    assert!(app.handle_session_preview_drain(&mut ui_state, &current));
    assert!(matches!(
        ui_state.modals.session_picker.as_ref().unwrap().rows[0].preview,
        Some(state::SessionPreviewState::Empty)
    ));
}

#[test]
fn rapid_session_preview_navigation_coalesces_to_one_active_and_latest_queued() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_session_picker(
        vec![
            state::SessionPickerRow {
                id: "one".to_string(),
                label: "one".to_string(),
                is_current: false,
                preview: None,
            },
            state::SessionPickerRow {
                id: "two".to_string(),
                label: "two".to_string(),
                is_current: false,
                preview: None,
            },
            state::SessionPickerRow {
                id: "three".to_string(),
                label: "three".to_string(),
                is_current: false,
                preview: None,
            },
        ],
        3,
    );

    assert!(app.request_selected_session_preview(&mut ui_state));
    ui_state.session_picker_down(3);
    assert!(!app.request_selected_session_preview(&mut ui_state));
    ui_state.session_picker_down(3);
    assert!(!app.request_selected_session_preview(&mut ui_state));

    assert_eq!(
        app.active_session_preview.as_ref().unwrap().session_id,
        "one"
    );
    assert_eq!(app.queued_session_preview.as_deref(), Some("three"));
}

#[test]
fn pending_session_switch_blocks_submit_new_prune_and_second_switch() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 1,
        session_id: "target".to_string(),
        generation: 0,
    });
    let mut ui_state = state::MissionControlState::default();

    assert!(!app.submit("hello".to_string(), &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.status, "session switch loading; action blocked");
    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.status, "session switch loading; action blocked");
    assert!(!app.submit(
        "/prune-sessions 1".to_string(),
        &mut ui_state,
        &receiver,
        test_area()
    ));
    assert_eq!(ui_state.status, "session switch loading; action blocked");

    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    let _ = app.apply_input_action(
        input::InputAction::SelectSession("other".to_string()),
        &mut ui_state,
        &mut context,
    );
    assert_eq!(ui_state.status, "session history is loading; please wait");
}

#[test]
fn session_switch_result_applies_snapshot_and_preserves_critical_events() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"target prompt"}),
        ))
        .unwrap();
    crate::sessions::record_session_title(
        &target,
        temp.path(),
        "Target title",
        "provider",
        "model",
    )
    .unwrap();

    let (sender, receiver) = bounded::<TuiEvent>(8);
    let mut app = test_app(&temp, sender.clone());
    app.state.session_manager = manager;
    app.state.current_session = Some(active.clone());
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 7,
        session_id: target.id().to_string(),
        generation: app.session_generation,
    });
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state.herdr_reporter = Some(owner.reporter());
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    sender
        .send(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None,
        })
        .unwrap();
    let mut ui_state = state::MissionControlState {
        transcript: vec!["old".to_string()].into(),
        ..Default::default()
    };
    ui_state.toggle_header_modals_pinned();
    ui_state.toggle_activity_tree_modal();
    ui_state.focus_summary();
    let panels = ui_state.modals.header_modals.clone();
    let mut result = DrainResult::default();
    result
        .session_switch_loaded
        .push((7, target.id().to_string(), Ok(loaded)));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));

    assert_eq!(app.state.active_session_id(), Some(target.id()));
    assert_eq!(ui_state.transcript, vec!["you: target prompt".to_string()]);
    assert_eq!(ui_state.modals.header_modals, panels);
    assert!(ui_state.modals.header_modals_pinned);
    assert!(ui_state.is_summary_focused());
    ui_state.toggle_header_modals_pinned();
    assert!(ui_state.modals.header_modals.is_empty());
    assert!(!ui_state.modals.header_modals_pinned);
    assert!(matches!(
        app.pending_critical_events.pop_front(),
        Some(TuiEvent::RunFinished {
            worker_id: _,
            final_event: None,
        })
    ));
    assert!(receiver.is_empty());
    assert!(app.pending_session_switch.is_none());
    app.state.herdr_reporter = None;
    assert!(app.submit(
        "follow-up prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area()
    ));
    assert!(app.active_run);
    assert!(app.worker.is_some());
    // Join the real provider worker without the 50ms cleanup grace period; under a loaded
    // parallel test run that bounded join can time out and fail cleanup spuriously.
    let worker = app.worker.take().unwrap();
    worker.cancel.store(true, Ordering::SeqCst);
    worker.handle.join().unwrap();
    app.cleanup_after_run().unwrap();
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    let session_report: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(session_report["method"], "pane.report_agent_session");
    assert_eq!(session_report["params"]["agent_session_id"], target.id());
    assert_eq!(session_report["params"]["session_start_source"], "select");
    let title_report: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
    assert_eq!(title_report["method"], "pane.report_metadata");
    assert_eq!(title_report["params"]["title"], "Target title");
}

#[test]
fn stale_title_update_is_not_reported_for_a_replaced_session() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let active = app.state.session_manager.open("active-session").unwrap();
    app.state.current_session = Some(active.clone());
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state.herdr_reporter = Some(owner.reporter());
    let mut ui_state = state::MissionControlState::default();

    let mut stale = DrainResult::default();
    apply_tui_event_to_state(
        &mut ui_state,
        TuiEvent::SessionTitleUpdated {
            session_id: "stale-session".to_string(),
            title: "stale title".to_string(),
        },
        &mut stale,
    );
    app.handle_session_title_drain(&mut ui_state, &stale);
    assert!(lines.lock().unwrap().is_empty());

    let mut current = DrainResult::default();
    apply_tui_event_to_state(
        &mut ui_state,
        TuiEvent::SessionTitleUpdated {
            session_id: active.id().to_string(),
            title: "current title".to_string(),
        },
        &mut current,
    );
    app.handle_session_title_drain(&mut ui_state, &current);
    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 1);
    let report: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
    assert_eq!(report["method"], "pane.report_metadata");
    assert_eq!(report["params"]["title"], "current title");
}

#[test]
fn session_switch_result_ignored_after_generation_change() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(active.clone());
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state = app
        .state
        .clone()
        .with_herdr_reporter(Some(owner.reporter()));
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 3,
        session_id: target.id().to_string(),
        generation: 0,
    });
    app.session_generation = 1;
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    let mut ui_state = state::MissionControlState {
        transcript: vec!["keep".to_string()].into(),
        ..Default::default()
    };
    let mut result = DrainResult::default();
    result
        .session_switch_loaded
        .push((3, target.id().to_string(), Ok(loaded)));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));
    assert_eq!(app.state.active_session_id(), Some(active.id()));
    assert_eq!(ui_state.transcript, vec!["keep".to_string()]);
    assert!(lines.lock().unwrap().is_empty());
    assert!(app.pending_session_switch.is_none());
    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));
    assert!(ui_state.status.starts_with("new session: "));
}

#[test]
fn session_switch_result_with_stale_request_or_session_id_keeps_current_pending_switch() {
    for (stale_request_id, stale_session_id) in [(1, "current-session"), (2, "stale-session")] {
        let temp = tempfile::TempDir::new().unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(4);
        let mut app = test_app(&temp, sender);
        let pending = PendingSessionSwitch {
            request_id: 2,
            session_id: "current-session".to_string(),
            generation: app.session_generation,
        };
        app.pending_session_switch = Some(pending.clone());
        let mut ui_state = state::MissionControlState {
            status: "still loading".to_string(),
            ..Default::default()
        };
        let mut result = DrainResult::default();
        result.session_switch_loaded.push((
            stale_request_id,
            stale_session_id.to_string(),
            Err("stale result".to_string()),
        ));

        assert!(
            !app.handle_session_switch_drain(&mut ui_state, &result, &receiver),
            "{stale_request_id} {stale_session_id}"
        );
        assert_eq!(app.pending_session_switch, Some(pending));
        assert_eq!(ui_state.status, "still loading");
    }
}

#[test]
fn footer_branch_event_updates_branch_and_ignores_stale() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.pending_footer_git_branch_request_id = Some(2);
    let mut ui_state = state::MissionControlState::default();
    let mut stale = DrainResult::default();
    stale
        .footer_git_branch_loaded
        .push((1, Some("old".to_string())));
    assert!(!app.handle_footer_git_branch_drain(&mut ui_state, &stale));
    assert!(ui_state.footer_git_branch.is_none());

    let mut current = DrainResult::default();
    current
        .footer_git_branch_loaded
        .push((2, Some("main".to_string())));
    assert!(app.handle_footer_git_branch_drain(&mut ui_state, &current));
    assert_eq!(ui_state.footer_git_branch.as_deref(), Some("main"));
}

#[test]
fn footer_branch_refresh_does_not_queue_duplicate_pending_request() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let receiver = app.session_receiver.clone();

    app.request_footer_git_branch_refresh();
    let request_id = app.next_footer_git_branch_request_id;
    assert_eq!(request_id, 1);
    assert_eq!(app.pending_footer_git_branch_request_id, Some(request_id));

    app.request_footer_git_branch_refresh();

    assert_eq!(app.next_footer_git_branch_request_id, request_id);
    assert_eq!(app.pending_footer_git_branch_request_id, Some(request_id));

    let event = receiver.recv_timeout(Duration::from_secs(1)).unwrap();
    let mut ui_state = state::MissionControlState::default();
    let mut drain_result = DrainResult::default();
    apply_control_event_to_state(&mut ui_state, event, &mut drain_result);
    assert!(drain_result.footer_git_branch_loaded.is_empty());
    assert!(!app.handle_footer_git_branch_drain(&mut ui_state, &drain_result));
    assert!(app.pending_footer_git_branch_request_id.is_none());
    assert!(receiver.try_recv().is_err());
}

#[test]
fn footer_branch_refresh_recovers_without_wake_delivery() {
    for disconnected in [false, true] {
        let temp = tempfile::TempDir::new().unwrap();
        std::fs::create_dir(temp.path().join(".git")).unwrap();
        std::fs::write(temp.path().join(".git/HEAD"), "ref: refs/heads/recovered\n").unwrap();
        let (sender, receiver) = bounded::<TuiEvent>(1);
        sender.send(TuiEvent::WorkerOutcomeReady).unwrap();
        let receiver = if disconnected { None } else { Some(receiver) };
        let mut app = test_app(&temp, sender);
        app.request_footer_git_branch_refresh();
        let deadline = Instant::now() + Duration::from_secs(1);
        while !app.footer_git_branch_worker.as_ref().unwrap().is_finished() {
            assert!(Instant::now() < deadline);
            thread::yield_now();
        }
        let mut ui_state = state::MissionControlState::default();
        assert!(app.handle_footer_git_branch_drain(&mut ui_state, &DrainResult::default()));
        assert_eq!(ui_state.footer_git_branch.as_deref(), Some("recovered"));
        assert!(app.pending_footer_git_branch_request_id.is_none());
        assert!(app.footer_git_branch_worker.is_none());
        app.request_footer_git_branch_refresh();
        assert_eq!(app.next_footer_git_branch_request_id, 2);
        drop(receiver);
        app.cleanup_after_run().unwrap();
        assert!(app.footer_git_branch_worker.is_none());
        assert!(app.pending_footer_git_branch_request_id.is_none());
    }
}

#[test]
fn retained_critical_snapshot_is_bounded_and_drains_before_refilled_queue() {
    let (sender, receiver) = bounded::<TuiEvent>(4);
    for worker_id in 0..4 {
        sender
            .try_send(TuiEvent::SessionTitleUpdated {
                session_id: worker_id.to_string(),
                title: "retained".into(),
            })
            .unwrap();
    }
    let mut pending = VecDeque::new();
    preserve_critical_tui_events(&receiver, &mut pending);
    for worker_id in 4..8 {
        sender
            .try_send(TuiEvent::SessionTitleUpdated {
                session_id: worker_id.to_string(),
                title: "live".into(),
            })
            .unwrap();
    }
    preserve_critical_tui_events(&receiver, &mut pending);
    assert_eq!(pending.len(), 4);
    assert_eq!(receiver.len(), 4);
    let mut ui_state = state::MissionControlState::default();
    let mut seen = Vec::new();
    for _ in 0..4 {
        let drained = drain_tui_events_with_pending(
            &receiver,
            &mut pending,
            &mut ui_state,
            DrainBudget {
                max_events: 2,
                max_elapsed: Duration::from_secs(1),
            },
        );
        assert_eq!(drained.processed, 2);
        seen.extend(
            drained
                .result
                .session_title_updated
                .into_iter()
                .map(|(id, _)| id),
        );
    }
    assert_eq!(seen, (0..8).map(|id| id.to_string()).collect::<Vec<_>>());
    assert!(pending.is_empty());
    assert!(receiver.is_empty());
}

#[test]
fn retained_critical_drain_obeys_elapsed_budget_before_live_queue() {
    let (sender, receiver) = bounded::<TuiEvent>(1);
    sender
        .try_send(TuiEvent::SessionTitleUpdated {
            session_id: "3".into(),
            title: "live".into(),
        })
        .unwrap();
    let mut pending = VecDeque::from([
        TuiEvent::SessionTitleUpdated {
            session_id: "1".into(),
            title: "first".into(),
        },
        TuiEvent::SessionTitleUpdated {
            session_id: "2".into(),
            title: "second".into(),
        },
    ]);
    let drained = drain_tui_events_with_pending(
        &receiver,
        &mut pending,
        &mut state::MissionControlState::default(),
        DrainBudget {
            max_events: 128,
            max_elapsed: Duration::ZERO,
        },
    );
    assert!(drained.exhausted);
    assert_eq!(
        drained.result.session_title_updated,
        vec![("1".into(), "first".into())]
    );
    assert_eq!(pending.len(), 1);
    assert_eq!(receiver.len(), 1);
}

#[test]
fn app_loop_draws_between_budgeted_chunks_under_full_receiver() {
    let (sender, receiver) = bounded::<TuiEvent>(4);
    for _ in 0..4 {
        sender.send(TuiEvent::Done).unwrap();
    }
    let mut ui_state = state::MissionControlState::default();
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();

    let outcome = drain_tui_events_budgeted(
        &receiver,
        &mut ui_state,
        DrainBudget {
            max_events: 2,
            max_elapsed: Duration::from_secs(1),
        },
    );
    if budget_state.apply_outcome(&outcome) {
        redraw_intent.request_immediate();
    }

    assert!(outcome.exhausted);
    assert_eq!(receiver.len(), 2);
    assert!(!budget_state.should_drain_at_loop_top());
    assert!(should_draw_frame(redraw_intent));
    assert!(budget_state.after_draw());
    assert!(budget_state.should_drain_at_loop_top());
}

#[test]
fn input_paint_marker_keeps_earliest_coalesced_edit() {
    let first = Instant::now();
    let second = first + Duration::from_millis(1);
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();

    budget_state.request_input_paint_at(&mut redraw_intent, second);
    budget_state.request_input_paint_at(&mut redraw_intent, first);

    assert_eq!(budget_state.input_paint_started, Some(first));
    assert!(budget_state.input_paint_barrier_pending());
    assert_eq!(budget_state.take_input_paint_started(), Some(first));
    assert_eq!(budget_state.input_paint_started, None);
}

#[test]
fn input_receipt_to_completed_test_backend_draw_stays_below_ci_ceiling() {
    // TestBackend covers the production-side input, bounded drain, state
    // projection, and completed Ratatui draw seam. It does not cover a
    // physical TTY write or flush, so this is intentionally a process
    // latency assertion rather than a terminal-device claim.
    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let mut ui_state = state::MissionControlState {
        provider: "openai".to_string(),
        model: "test-model".to_string(),
        focus_pane: state::TuiFocusPane::Prompt,
        perf: crate::tui::perf::TuiPerfCounters::with_enabled(true),
        ..Default::default()
    };
    let input_received_at = Instant::now();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let _ = input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('x'),
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui_state,
    );
    assert_ne!(ui_state.prompt_content_revision(), prompt_revision_before);

    let (sender, receiver) = bounded::<TuiEvent>(1);
    sender.send(TuiEvent::Done).unwrap();
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();
    budget_state.request_input_paint(
        &mut redraw_intent,
        tui_perf_enabled(&ui_state),
        input_received_at,
    );
    assert!(budget_state.input_paint_started.is_some());

    let post_drain = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert!(post_drain.result.changed);
    if budget_state.apply_outcome(&post_drain) {
        redraw_intent.request_immediate();
    }

    let mut last_area = ratatui::layout::Rect::new(0, 0, 80, 24);
    draw_frame(
        &mut terminal,
        &mut ui_state,
        &mut last_area,
        &receiver,
        &mut redraw_intent,
        &mut budget_state,
    )
    .unwrap();

    assert_eq!(budget_state.input_paint_started, None);
    let snapshot = ui_state.perf.latest_snapshot().unwrap();
    assert_eq!(ui_state.status, "run complete");
    assert!(
        snapshot.last_prompt_edit_to_draw_us < 50_000,
        "input receipt took {} µs through post-drain completed TestBackend draw",
        snapshot.last_prompt_edit_to_draw_us
    );
}

#[test]
fn prompt_mutation_paints_before_control_drain() {
    let backend = ratatui::backend::TestBackend::new(80, 24);
    let mut terminal = ratatui::Terminal::new(backend).unwrap();
    let mut ui_state = state::MissionControlState {
        provider: "openai".to_string(),
        model: "test-model".to_string(),
        focus_pane: state::TuiFocusPane::Prompt,
        status: "starting Mission Control…".to_string(),
        ..Default::default()
    };
    let input_received_at = Instant::now();
    let prompt_revision_before = ui_state.prompt_content_revision();
    let _ = input::test_support::handle_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('x'),
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui_state,
    );
    assert_ne!(ui_state.prompt_content_revision(), prompt_revision_before);

    let (sender, receiver) = bounded::<TuiEvent>(1);
    sender.send(TuiEvent::Done).unwrap();
    let mut redraw_intent = RedrawIntent::None;
    let mut budget_state = DrainLoopBudgetState::default();
    if ui_state.prompt_content_revision() != prompt_revision_before {
        budget_state.request_input_paint(
            &mut redraw_intent,
            tui_perf_enabled(&ui_state),
            input_received_at,
        );
    }
    assert!(budget_state.input_paint_barrier_pending());
    assert!(should_draw_frame(redraw_intent));

    let mut last_area = ratatui::layout::Rect::new(0, 0, 80, 24);
    let mut operations = Vec::new();
    if budget_state.input_paint_barrier_pending() {
        draw_frame(
            &mut terminal,
            &mut ui_state,
            &mut last_area,
            &receiver,
            &mut redraw_intent,
            &mut budget_state,
        )
        .unwrap();
        operations.push("draw");
    }
    operations.push("control-drain");
    let outcome = drain_tui_events_budgeted(
        &receiver,
        &mut ui_state,
        DrainBudget {
            max_events: 1,
            max_elapsed: Duration::from_secs(1),
        },
    );

    assert_eq!(operations, ["draw", "control-drain"]);
    assert!(outcome.result.changed);
    assert_eq!(ui_state.status, "run complete");
    assert!(!budget_state.input_paint_barrier_pending());
}

#[test]
fn reducer_exit_returns_exit_without_worker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(input::InputAction::Exit, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Exit));
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn reducer_exit_defers_provider_join_to_post_terminal_cleanup() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let cancel = Arc::new(AtomicBool::new(false));
    app.active_run = true;
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle: thread::spawn(|| {}),
        cancel: Arc::clone(&cancel),
        login_manual: None,
        outcome: Arc::new(WorkerOutcomeState::default()),
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });
    while !app.worker.as_ref().unwrap().handle.is_finished() {
        thread::yield_now();
    }

    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);
    let result = app.apply_input_action(input::InputAction::Exit, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Exit));
    assert!(cancel.load(Ordering::SeqCst));
    assert!(!app.active_run);
    assert!(app.worker.is_some());

    app.cleanup_after_run().unwrap();
    assert!(app.worker.is_none());
}

#[test]
fn reducer_open_set_model_opens_picker_when_idle() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(input::InputAction::OpenModel, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Continue));
    assert!(app.model_catalog_loading);
    assert!(ui_state.pending_model_catalog_request_id.is_some());
    assert_eq!(ui_state.status, "loading model catalogs…");
}

#[test]
fn reducer_open_set_model_rejects_while_active_run() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.active_run = true;
    let mut ui_state = state::MissionControlState::default();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(input::InputAction::OpenModel, &mut ui_state, &mut context);

    assert!(matches!(result, actions::AppControlFlow::Continue));
    assert!(!app.model_catalog_loading);
    assert!(ui_state.pending_model_catalog_request_id.is_none());
    assert_eq!(
        ui_state.status,
        "cannot change model while a prompt is running"
    );
}

#[test]
fn reducer_cancel_connect_provider_closes_custom_form() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_connect_provider(Vec::new(), None);
    ui_state.start_connect_custom_configuration();
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(
        input::InputAction::CancelConnectProvider,
        &mut ui_state,
        &mut context,
    );

    assert!(matches!(result, actions::AppControlFlow::Continue));
    assert!(ui_state.modals.connect_provider.is_none());
    assert_eq!(
        ui_state.status,
        "provider connection cancelled; settings unchanged"
    );
}

#[test]
fn reducer_cancel_connect_provider_replacement_returns_to_form() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_connect_provider(Vec::new(), None);
    ui_state.start_connect_custom_configuration();
    ui_state.open_connect_provider_replacement_confirmation(
        "local-ai".to_string(),
        "Old Local AI".to_string(),
        "New Local AI".to_string(),
        "http://localhost:9090/v1".to_string(),
        None,
    );
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(
        input::InputAction::CancelConnectProviderReplacement,
        &mut ui_state,
        &mut context,
    );

    assert!(matches!(result, actions::AppControlFlow::Continue));
    let connect = ui_state.modals.connect_provider.as_ref().unwrap();
    assert_eq!(connect.stage, state::ConnectProviderStage::ConfigureCustom);
    assert!(connect.replacement.is_none());
    assert_eq!(
        ui_state.status,
        "custom provider replacement cancelled; edit the form or cancel"
    );
}

fn finish_settings_save(app: &mut MissionControlApp, ui: &mut state::MissionControlState) {
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.settings_persistence.is_pending() {
        app.reap_settings_persistence_worker(ui);
        assert!(Instant::now() < deadline, "settings worker did not finish");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn settings_editor_load_failure_allows_dismissal_and_blocks_overlapping_loads() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    std::fs::create_dir_all(&app.config.paths.settings_file).unwrap();
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Global, &mut ui);
    app.load_settings_editor(crate::config::SettingsScope::Project, &mut ui);
    assert_eq!(
        ui.modals.settings_editor.as_ref().unwrap().scope,
        crate::config::SettingsScope::Global
    );
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_ref().unwrap();
    assert!(!editor.busy);
    assert!(editor.notice.contains("failed"), "{}", editor.notice);
    assert!(!editor.notice.to_lowercase().contains("restart"));
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Esc,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui,
    );
    assert!(ui.modals.settings_editor.is_none());
}

#[test]
fn settings_editor_worker_hot_reloads_saved_settings() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Global, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    assert!(!editor.busy);
    assert!(!editor.notice.to_lowercase().contains("restart"));
    let field = editor
        .fields
        .iter_mut()
        .find(|f| f.path == "sessions.titles.enabled")
        .unwrap();
    let enabled = !field.value.as_bool().unwrap();
    field.value = serde_json::json!(enabled);
    for (path, value) in [
        ("sessions.titles.provider", "openai-codex"),
        ("sessions.titles.model", "gpt-5.4"),
    ] {
        editor
            .fields
            .iter_mut()
            .find(|field| field.path == path)
            .unwrap()
            .value = serde_json::json!(value);
    }
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('s'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &mut ui,
    );
    finish_settings_save(&mut app, &mut ui);
    assert_eq!(
        crate::config::read_settings(&app.config.paths)
            .unwrap()
            .session_titles
            .enabled,
        enabled
    );
    assert_eq!(app.settings.session_titles.enabled, enabled);
    assert!(
        ui.modals
            .settings_editor
            .as_ref()
            .unwrap()
            .changes()
            .is_empty()
    );
    assert_eq!(ui.status, "Settings saved and reloaded");
}

#[test]
fn settings_editor_worker_validation_error_keeps_draft_for_retry() {
    let temp = tempfile::TempDir::new().unwrap();
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Project, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    editor
        .fields
        .iter_mut()
        .find(|f| f.path == "interface.tui.subagent_card_rows")
        .unwrap()
        .value = serde_json::json!(900);
    let save = crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Char('s'),
        crossterm::event::KeyModifiers::CONTROL,
    );
    app.handle_settings_editor_key(save, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    assert!(!editor.busy);
    assert!(!editor.changes().is_empty());
    assert!(editor.notice.contains("failed"));
    assert!(!editor.notice.to_lowercase().contains("restart"));
    assert!(!ui.status.to_lowercase().contains("restart"));
    editor
        .fields
        .iter_mut()
        .find(|f| f.path == "interface.tui.subagent_card_rows")
        .unwrap()
        .value = serde_json::json!(12);
    app.handle_settings_editor_key(save, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(
        ui.modals
            .settings_editor
            .as_ref()
            .unwrap()
            .changes()
            .is_empty(),
        "{}",
        ui.status
    );
    assert!(app.config.paths.project_settings_file.exists());
}

#[test]
fn session_maintenance_lists_without_event_delivery_and_ignores_closed_picker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut ui = state::MissionControlState::default();
    app.open_sessions_modal(&mut ui, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert_eq!(ui.status, "loading sessions…");
    app.open_sessions_modal(&mut ui, ratatui::layout::Rect::new(0, 0, 80, 24));
    assert_eq!(ui.status, "session maintenance already in progress");
    ui.close_session_picker();
    ui.status = "closed".into();
    let deadline = Instant::now() + Duration::from_secs(5);
    while app.session_maintenance.is_pending() {
        app.reap_session_maintenance(&mut ui);
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ui.status, "closed");
    assert!(ui.modals.session_picker.is_none());
    app.open_sessions_modal(&mut ui, ratatui::layout::Rect::new(0, 0, 80, 24));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.reap_session_maintenance(&mut ui) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(ui.status, "select session");
    assert!(ui.modals.session_picker.is_some());
}

#[test]
fn session_maintenance_prune_errors_and_session_switch_guard() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let mut ui = state::MissionControlState::default();
    app.start_session_maintenance(Some("invalid".into()), None, &mut ui);
    app.start_session_switch_worker("other-session".into(), &mut ui);
    assert_eq!(ui.status, "session pruning in progress; please wait");
    assert!(app.pending_session_switch.is_none());
    let deadline = Instant::now() + Duration::from_secs(5);
    while !app.reap_session_maintenance(&mut ui) {
        assert!(Instant::now() < deadline);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(ui.status.contains("usage: /prune-sessions [days]"));
    assert!(!app.session_maintenance.is_pruning());
}

#[test]
fn settings_save_does_not_wait_for_derived_settings_lock_and_rejects_overlap() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    drop(receiver); // Completion must not depend on event delivery.
    let tools = Arc::clone(&app.disabled_tools);
    let held = tools.lock().unwrap();
    let mut ui = state::MissionControlState::default();
    app.set_tool_enabled("read", false, &mut ui);
    assert!(app.settings_persistence.is_pending());
    assert!(!app.reap_settings_persistence_worker(&mut ui));
    app.set_tool_enabled("write", false, &mut ui);
    assert_eq!(ui.status, "settings persistence already in progress");
    drop(held);
    finish_settings_save(&mut app, &mut ui);
    let settings = crate::config::read_settings(&app.config.paths).unwrap();
    let disabled = crate::config::disabled_tool_names_from_settings(&settings);
    assert!(disabled.contains("read"));
    assert!(!disabled.contains("write"));
    assert!(tools.lock().unwrap().contains("read"));
}

#[test]
fn settings_tool_availability_opens_nested_picker_and_disables_code_mode() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(2);
    let mut app = test_app(&temp, sender);
    drop(receiver);
    let mut editor =
        crate::tui::settings_editor::SettingsEditor::loading(crate::config::SettingsScope::Global);
    editor.loaded(&crate::config::Settings::default());
    editor.tab = 3;
    editor.selected = editor
        .visible_fields()
        .iter()
        .position(|field| field.path == "capabilities.tools.manage")
        .unwrap();
    let mut ui = state::MissionControlState::default();
    ui.modals.settings_editor = Some(editor);

    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui,
    );

    assert_eq!(ui.top_modal(), Some(state::ModalKind::Tools));
    let rows = &ui.modals.tools_modal.as_ref().unwrap().rows;
    assert!(rows.iter().any(|row| row.name == "magi_control"));
    assert!(
        rows.iter()
            .any(|row| row.name == "code_mode" && row.enabled)
    );

    app.set_tool_enabled("code_mode", false, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(!app.settings.tools.code_mode.enabled);
    assert!(
        !crate::config::read_settings(&app.config.paths)
            .unwrap()
            .tools
            .code_mode
            .enabled
    );
    assert!(
        ui.modals
            .tools_modal
            .as_ref()
            .unwrap()
            .rows
            .iter()
            .any(|row| { row.name == "code_mode" && !row.enabled })
    );
    ui.close_tools_modal();
    assert_eq!(ui.top_modal(), Some(state::ModalKind::Settings));
}

#[test]
fn settings_code_mode_tool_picker_saves_independent_scoped_permissions() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(2);
    let mut app = test_app(&temp, sender);
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    drop(receiver);
    crate::config::set_tool_disabled(
        &app.config.paths,
        crate::config::SettingsScope::Global,
        "read",
        true,
    )
    .unwrap();
    let mut editor =
        crate::tui::settings_editor::SettingsEditor::loading(crate::config::SettingsScope::Global);
    editor.loaded(
        &crate::config::load_settings_editor(
            &app.config.paths,
            crate::config::SettingsScope::Global,
        )
        .unwrap(),
    );
    editor.tab = 3;
    editor.selected = editor
        .visible_fields()
        .iter()
        .position(|field| field.path == "capabilities.tools.code_mode.manage")
        .unwrap();
    let mut ui = state::MissionControlState::default();
    ui.modals.settings_editor = Some(editor);
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Enter,
            crossterm::event::KeyModifiers::NONE,
        ),
        &mut ui,
    );
    let modal = ui.modals.tools_modal.as_ref().unwrap();
    assert!(modal.code_mode_tools);
    assert!(
        modal
            .rows
            .iter()
            .any(|row| row.name == "read" && row.enabled)
    );
    assert!(
        !modal
            .rows
            .iter()
            .any(|row| matches!(row.name.as_str(), "code_mode" | "magi_control"))
    );
    app.set_tool_enabled("write", false, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let saved = crate::config::load_settings_editor(
        &app.config.paths,
        crate::config::SettingsScope::Global,
    )
    .unwrap();
    assert_eq!(saved.tools.disabled, vec!["read"]);
    assert_eq!(saved.tools.code_mode.disabled, vec!["write"]);
    app.toggle_tools_settings_scope(&mut ui, ratatui::layout::Rect::default());
    assert!(ui.modals.tools_modal.as_ref().unwrap().code_mode_tools);
    app.set_tool_enabled("write", true, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(!ui.status.contains("failed"), "{}", ui.status);
    let project = crate::config::load_settings_editor(
        &app.config.paths,
        crate::config::SettingsScope::Project,
    )
    .unwrap();
    assert!(project.tools.code_mode.disabled.is_empty());
    assert_eq!(
        crate::config::load_settings_editor(
            &app.config.paths,
            crate::config::SettingsScope::Global
        )
        .unwrap()
        .tools
        .code_mode
        .disabled,
        vec!["write"]
    );
    ui.close_tools_modal();
    assert_eq!(ui.top_modal(), Some(state::ModalKind::Settings));
}

#[test]
fn settings_failure_rolls_back_rows_and_is_reported_at_cleanup() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.config.paths.settings_file = temp.path().to_path_buf();
    let mut ui = state::MissionControlState::default();
    ui.open_tools_modal_scoped(
        vec![state::ToolToggleRow {
            name: "read".into(),
            kind: "built-in".into(),
            enabled: false,
        }],
        5,
        crate::config::SettingsScope::Global,
        "Global".into(),
    );
    app.set_tool_enabled("read", false, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    assert!(ui.modals.tools_modal.as_ref().unwrap().rows[0].enabled);
    assert!(ui.status.contains("failed to save setting"));
    app.set_tool_enabled("read", false, &mut ui);
    assert!(ui.status.contains("restart Mission Control"));
    assert!(!app.settings_persistence.is_pending());
    assert!(app.cleanup_after_run().is_err());
}

#[test]
fn reducer_set_skill_enabled_refreshes_skill_autocomplete_candidates() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let skill = crate::skills::DiscoveredSkill {
        name: "demo".to_string(),
        path: temp.path().join("demo/SKILL.md"),
        frontmatter: std::collections::BTreeMap::new(),
    };
    app.discovered_skills
        .skills
        .insert("demo".to_string(), skill.clone());
    app.skills.skills.insert("demo".to_string(), skill);
    let mut ui_state = state::MissionControlState::default();
    ui_state.open_skills_modal(
        vec![state::SkillToggleRow {
            name: "demo".to_string(),
            source: "test".to_string(),
            enabled: true,
        }],
        5,
    );
    let mut autocomplete_candidates = Vec::new();
    let mut clipboard = input::clipboard::Osc52Clipboard;
    let mut context = action_context(&receiver, &mut autocomplete_candidates, &mut clipboard);

    let result = app.apply_input_action(
        input::InputAction::SetSkillEnabled {
            name: "demo".to_string(),
            enabled: false,
        },
        &mut ui_state,
        &mut context,
    );

    assert!(matches!(result, actions::AppControlFlow::Continue));
    finish_settings_save(&mut app, &mut ui_state);
    refresh_skill_autocomplete_candidates(&mut autocomplete_candidates, &app.skills);
    assert!(!autocomplete_candidates.iter().any(|candidate| {
        candidate.kind == state::AutocompleteKind::SkillTag && candidate.name == "demo"
    }));
}

#[test]
fn cleanup_after_run_cancels_and_joins_provider_worker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let cancel = Arc::new(AtomicBool::new(false));
    let worker_cancel = Arc::clone(&cancel);
    app.active_run = true;
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle: thread::spawn(move || {
            while !worker_cancel.load(Ordering::SeqCst) {
                thread::yield_now();
            }
        }),
        cancel: Arc::clone(&cancel),
        login_manual: None,
        outcome: Arc::new(WorkerOutcomeState::default()),
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });

    app.cleanup_after_run().unwrap();

    assert!(cancel.load(Ordering::SeqCst));
    assert!(!app.active_run);
    assert!(app.worker.is_none());
}

#[test]
fn auth_lock_does_not_block_picker_or_apply_after_cancel() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.config.paths.ensure_runtime_dirs().unwrap();
    let lock =
        crate::persistence::CrossProcessFileLock::acquire(&app.config.paths.auth_file).unwrap();
    let mut ui = state::MissionControlState::default();
    let start = Instant::now();
    app.open_connect_provider(&mut ui);
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(ui.modals.connect_provider.is_some());
    ui.modals.connect_provider = None;
    ui.status = "cancelled".into();
    drop(lock);
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.auth_worker.is_some() && Instant::now() < deadline {
        app.reap_auth_worker(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.auth_worker.is_none());
    assert!(ui.modals.connect_provider.is_none());
    assert_eq!(ui.status, "cancelled");
}

#[test]
fn auth_removal_lock_keeps_ui_responsive_and_reconciles_result() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    sender.try_send(TuiEvent::WorkerOutcomeReady).unwrap();
    let mut app = test_app(&temp, sender);
    app.config.paths.ensure_runtime_dirs().unwrap();
    let lock =
        crate::persistence::CrossProcessFileLock::acquire(&app.config.paths.auth_file).unwrap();
    let mut ui = state::MissionControlState::default();
    let start = Instant::now();
    app.remove_logout_provider(crate::providers::OPENAI_CODEX_PROVIDER, &mut ui);
    assert!(start.elapsed() < Duration::from_millis(500));
    assert!(app.active_run);
    drop(lock);
    let deadline = Instant::now() + Duration::from_secs(3);
    while app.auth_worker.is_some() && Instant::now() < deadline {
        app.reap_auth_worker(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.auth_worker.is_none());
    assert!(!app.active_run);
    assert_ne!(ui.status, "removing provider credentials…");
    assert!(!app.reap_auth_worker(&mut ui));
}

#[test]
fn saturated_theme_save_reconciles_persistence_once() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    sender.try_send(TuiEvent::WorkerOutcomeReady).unwrap();
    let mut app = test_app(&temp, sender);
    let mut ui = state::MissionControlState::default();
    app.open_theme_picker(&mut ui);
    let deadline = Instant::now() + Duration::from_secs(3);
    while !app.theme_workers.is_empty() && Instant::now() < deadline {
        app.reap_theme_workers(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(ui.theme_picker_switch_variant());
    assert_eq!(
        ui.modals.theme_picker.as_ref().unwrap().active_variant,
        opaline::ThemeVariant::Light
    );
    app.theme_cli_override = true;
    let id = ui.theme_picker_selected_id().unwrap();
    app.preview_theme(&id, &mut ui);
    app.save_theme(&mut ui);
    assert!(app.pending_theme_save.is_some());
    while !app.theme_workers.is_empty() && Instant::now() < deadline {
        app.reap_theme_workers(&mut ui);
        thread::sleep(Duration::from_millis(1));
    }
    assert!(app.pending_theme_save.is_none());
    assert!(!ui.theme_picker_visible());
    assert!(!app.theme_cli_override);
    assert_eq!(app.appearance.theme.id, id);
    let saved: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&app.config.paths.settings_file).unwrap()).unwrap();
    assert_eq!(saved["interface"]["appearance"]["theme"], id);
    assert!(!app.reap_theme_workers(&mut ui));
}

#[test]
fn theme_picker_tab_preview_and_empty_search_cancel_restore_opening_theme() {
    use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    app.theme_catalog = Some(crate::appearance::ThemeCatalog::load(temp.path()));
    let opening = app.appearance.theme.id.clone();
    let mut ui = state::MissionControlState::default();
    app.open_theme_picker(&mut ui);
    let action =
        input::test_support::handle_key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE), &mut ui);
    let input::InputAction::PreviewTheme(light_id) = action else {
        panic!("switching to Light must preview its selected theme");
    };
    app.preview_theme(&light_id, &mut ui);
    assert_eq!(app.appearance.theme.id, light_id);
    assert_eq!(ui.theme_picker_preview_id(), Some(light_id.as_str()));

    for ch in light_id.chars() {
        if let input::InputAction::PreviewTheme(id) = input::test_support::handle_key(
            KeyEvent::new(KeyCode::Char(ch), KeyModifiers::NONE),
            &mut ui,
        ) {
            app.preview_theme(&id, &mut ui);
        }
    }
    assert!(matches!(
        input::test_support::handle_key(
            KeyEvent::new(KeyCode::BackTab, KeyModifiers::SHIFT),
            &mut ui
        ),
        input::InputAction::None
    ));
    assert!(ui.theme_picker_selected_id().is_none());
    app.save_theme(&mut ui);
    assert!(app.pending_theme_save.is_none());
    app.preview_theme(&opening, &mut ui);
    assert_eq!(app.appearance.theme.id, light_id);
    assert!(matches!(
        input::test_support::handle_key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE), &mut ui),
        input::InputAction::CancelTheme
    ));
    app.cancel_theme(&mut ui);
    assert_eq!(app.appearance.theme.id, opening);
    assert!(!ui.theme_picker_visible());
    assert!(app.join_theme_workers_for_cleanup().is_empty());
}

#[test]
fn blocked_catalog_reopen_is_coalesced_and_shutdown_bounded() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(1);
    let mut app = test_app(&temp, sender);
    let (release, blocked) = bounded::<()>(1);
    let (finished, completion) = bounded::<()>(1);
    app.theme_workers.push(ThemeWorker {
        request_id: 1,
        kind: ThemeWorkerKind::Catalog,
        handle: thread::spawn(move || {
            blocked.recv().unwrap();
            finished.send(()).unwrap();
            ThemeWorkerResult::Catalog(Err("cancelled read".into()))
        }),
    });
    let mut ui = state::MissionControlState::default();
    for _ in 0..30 {
        app.open_theme_picker(&mut ui);
        assert_eq!(app.theme_workers.len(), 1);
        assert_eq!(ui.theme_picker_catalog_request_id(), Some(1));
        app.cancel_theme(&mut ui);
    }
    let start = Instant::now();
    assert!(app.join_theme_workers_for_cleanup().is_empty());
    assert!(start.elapsed() < Duration::from_secs(1));
    release.send(()).unwrap();
    completion.recv_timeout(Duration::from_secs(1)).unwrap();
}

use std::sync::Mutex;
#[test]
fn cleanup_joins_theme_worker_after_terminal_restoration() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let calls = Arc::new(Mutex::new(Vec::new()));
    let guard = crate::tui::terminal::test_guard_with_restore_probe(Arc::clone(&calls)).unwrap();
    let worker_calls = Arc::clone(&calls);
    app.theme_workers.push(ThemeWorker {
        request_id: 1,
        kind: ThemeWorkerKind::Catalog,
        handle: thread::spawn(move || {
            while !worker_calls.lock().unwrap().contains(&"terminal restored") {
                thread::yield_now();
            }
            worker_calls.lock().unwrap().push("theme worker ran");
            ThemeWorkerResult::Catalog(Err("test catalog".into()))
        }),
    });
    drop(guard);
    app.cleanup_after_run().unwrap();
    let calls = calls.lock().unwrap();
    let restored = calls
        .iter()
        .position(|call| *call == "terminal restored")
        .unwrap();
    let worker = calls
        .iter()
        .position(|call| *call == "theme worker ran")
        .unwrap();
    assert!(
        worker > restored,
        "theme worker joined before terminal restoration: {calls:?}"
    );
}
#[test]
fn rejected_idle_command_restores_exact_prompt_snapshot() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    app.active_run = true;
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("/compact", 3),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let input::InputAction::Submit(prompt) = input::test_support::take_prompt_action(&mut ui_state)
    else {
        panic!("expected submit action");
    };
    assert!(ui_state.prompt_plain_text().is_empty());

    assert!(!app.submit(prompt, &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.prompt_plain_text(), "/compact");
    assert_eq!(ui_state.prompt_cursor(), 3);
    assert_eq!(
        ui_state.transcript.back().map(String::as_str),
        Some("error: cannot compact while a prompt is running")
    );
    assert!(receiver.try_recv().is_err());
}

#[test]
fn accepted_command_commits_prompt_snapshot() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("/help", 2),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    let input::InputAction::Submit(prompt) = input::test_support::take_prompt_action(&mut ui_state)
    else {
        panic!("expected submit action");
    };

    assert!(!app.submit(prompt, &mut ui_state, &receiver, test_area()));
    assert!(ui_state.show_help);

    ui_state.restore_rejected_prompt("fallback".to_string());
    assert_eq!(ui_state.prompt_plain_text(), "fallback");
}

#[test]
fn submit_defers_finished_worker_until_bounded_reconciliation() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender.clone());
    let cancel = Arc::new(AtomicBool::new(false));
    let outcome = Arc::new(WorkerOutcomeState::default());
    let handle = thread::spawn(|| {});
    while !handle.is_finished() {
        thread::yield_now();
    }
    app.active_run = true;
    send_completion(&sender, &outcome, None);
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle,
        cancel,
        login_manual: None,
        outcome,
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });

    let mut ui_state = state::MissionControlState {
        prompt_editor: state::PromptEditor::new("next prompt", "next prompt".len()),
        focus_pane: state::TuiFocusPane::Prompt,
        ..Default::default()
    };
    ui_state.start_running_prompt("previous prompt".to_string());
    let input::InputAction::Submit(prompt) = input::test_support::take_prompt_action(&mut ui_state)
    else {
        panic!("expected prompt submission");
    };

    assert!(!app.submit(prompt, &mut ui_state, &receiver, test_area()));
    assert_eq!(ui_state.prompt_plain_text(), "next prompt");
    assert_eq!(ui_state.prompt_cursor(), "next prompt".len());
    assert_eq!(
        ui_state.status,
        "previous prompt worker still shutting down"
    );
    assert!(ui_state.running_prompt.is_some());
    assert!(app.worker.is_some());
    assert!(app.active_run);
    assert!(matches!(
        receiver.try_recv(),
        Ok(TuiEvent::RunFinished { .. })
    ));

    app.cleanup_after_run().unwrap();
}

#[test]
fn submit_succeeds_after_bounded_reconciliation_finishes_worker() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender.clone());
    let cancel = Arc::new(AtomicBool::new(false));
    let outcome = Arc::new(WorkerOutcomeState::default());
    let worker_id = outcome.worker_id();
    let handle = thread::spawn(|| {});
    while !handle.is_finished() {
        thread::yield_now();
    }
    app.active_run = true;
    send_completion(&sender, &outcome, None);
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle,
        cancel,
        login_manual: None,
        outcome,
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });

    let mut ui_state = state::MissionControlState {
        active_worker_id: Some(worker_id),
        ..Default::default()
    };
    let drain = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert!(drain.result.run_finished);
    assert!(app.join_completed_worker(&mut ui_state));
    assert!(app.worker.is_none());
    assert!(!app.active_run);

    assert!(app.submit(
        "next prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area()
    ));
    assert!(app.worker.is_some());
    assert!(app.active_run);

    app.cleanup_after_run().unwrap();
}

#[test]
fn bounded_drain_keeps_old_worker_until_matching_completion_and_ignores_stale_marker() {
    let temp = tempfile::TempDir::new().unwrap();
    let capacity = UI_DRAIN_BUDGET.max_events + 3;
    let (sender, receiver) = bounded::<TuiEvent>(capacity);
    let old_outcome = Arc::new(WorkerOutcomeState::default());
    let old_worker_outcome = Arc::clone(&old_outcome);
    for _ in 0..=UI_DRAIN_BUDGET.max_events {
        sender.send(TuiEvent::Done).unwrap();
    }
    let old_sender = sender.clone();
    let old_handle = thread::spawn(move || {
        send_completion(&old_sender, &old_worker_outcome, None);
    });
    while !old_handle.is_finished() {
        thread::yield_now();
    }
    let old_worker_id = old_outcome.worker_id();

    let mut app = test_app(&temp, sender.clone());
    app.active_run = true;
    app.worker = Some(WorkerState {
        shutdown_policy: WorkerShutdownPolicy::Cancel,
        handle: old_handle,
        cancel: Arc::new(AtomicBool::new(false)),
        login_manual: None,
        outcome: old_outcome,
        outcome_reconciled: false,
        steering: crate::agent::steering::AgentSteering::default(),
        accepts_steering: true,
    });
    let mut ui_state = state::MissionControlState::default();
    ui_state.start_running_prompt("old prompt".to_string());
    ui_state.active_worker_id = Some(old_worker_id);
    let input_events = TerminalInputBridge::spawn();
    let mut drain_budget_state = DrainLoopBudgetState::default();

    let mut first = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert_eq!(first.processed, UI_DRAIN_BUDGET.max_events);
    assert!(!first.result.run_finished);
    process_test_post_drain(
        &mut app,
        &mut ui_state,
        &receiver,
        &input_events,
        &mut drain_budget_state,
        &mut first,
    );
    assert!(app.worker.is_some());
    assert!(app.active_run);

    ui_state.set_prompt_text("next prompt", "next prompt".len());
    assert!(!app.submit(
        "next prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    assert!(app.worker.is_some());
    assert!(app.active_run);

    let mut second = drain_tui_events_budgeted(&receiver, &mut ui_state, UI_DRAIN_BUDGET);
    assert!(second.result.run_finished);
    assert_eq!(second.result.run_finished_worker_ids, vec![old_worker_id]);
    process_test_post_drain(
        &mut app,
        &mut ui_state,
        &receiver,
        &input_events,
        &mut drain_budget_state,
        &mut second,
    );
    assert!(app.worker.is_none());
    assert!(!app.active_run);

    sender
        .send(TuiEvent::RunFinished {
            worker_id: old_worker_id,
            final_event: Some(Box::new(TuiEvent::Error(
                "stale old completion".to_string(),
            ))),
        })
        .unwrap();
    assert!(app.submit(
        "new prompt".to_string(),
        &mut ui_state,
        &receiver,
        test_area(),
    ));
    let new_worker_id = app.worker.as_ref().unwrap().outcome.worker_id();
    assert_ne!(new_worker_id, old_worker_id);
    assert!(app.active_run);

    let mut stale = drain_tui_events_budgeted(
        &receiver,
        &mut ui_state,
        DrainBudget {
            max_events: 1,
            max_elapsed: Duration::from_secs(1),
        },
    );
    assert_eq!(stale.processed, 1);
    assert!(!stale.result.run_finished);
    process_test_post_drain(
        &mut app,
        &mut ui_state,
        &receiver,
        &input_events,
        &mut drain_budget_state,
        &mut stale,
    );
    assert!(app.active_run);
    assert_eq!(ui_state.active_worker_id, Some(new_worker_id));
    assert_eq!(
        ui_state
            .running_prompt
            .as_ref()
            .map(|prompt| prompt.text.as_str()),
        Some("new prompt")
    );

    app.cleanup_after_run().unwrap();
}

#[test]
fn pending_global_save_blocks_scope_switch_until_inherited_rows_are_current() {
    use crate::config::SettingsScope;
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    let mut ui = state::MissionControlState::default();
    app.open_tools_modal(&mut ui, test_area());
    let tools = Arc::clone(&app.disabled_tools);
    let held = tools.lock().unwrap();
    app.set_tool_enabled("read", false, &mut ui);
    app.toggle_tools_settings_scope(&mut ui, test_area());
    assert_eq!(ui.tools_modal_scope(), Some(SettingsScope::Global));
    assert_eq!(ui.status, "settings save pending; scope change blocked");
    drop(held);
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        TuiEvent::WorkerOutcomeReady
    ));
    // The wake must make the result immediately consumable, even before
    // the worker thread has finished exiting.
    assert!(app.reap_settings_persistence_worker(&mut ui));
    finish_settings_save(&mut app, &mut ui);
    app.toggle_tools_settings_scope(&mut ui, test_area());
    assert_eq!(ui.tools_modal_scope(), Some(SettingsScope::Project));
    let modal = ui.modals.tools_modal.as_ref().unwrap();
    assert!(
        !modal
            .rows
            .iter()
            .find(|row| row.name == "read")
            .unwrap()
            .enabled
    );
}

#[test]
fn session_listing_wake_has_an_immediately_available_result() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let mut ui = state::MissionControlState::default();
    app.open_sessions_modal(&mut ui, test_area());
    assert!(matches!(
        receiver.recv_timeout(Duration::from_secs(1)).unwrap(),
        TuiEvent::WorkerOutcomeReady
    ));
    assert!(app.reap_session_maintenance(&mut ui));
    assert_eq!(ui.status, "select session");
    assert!(app.session_maintenance.cleanup().is_empty());
}

#[test]
fn selected_session_title_event_in_same_drain_is_not_reported_twice() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();
    target
        .append(&crate::sessions::SessionEvent::new(
            "user_input",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({"text":"target prompt"}),
        ))
        .unwrap();
    crate::sessions::record_session_title(
        &target,
        temp.path(),
        "Target title",
        "provider",
        "model",
    )
    .unwrap();

    let (sender, receiver) = bounded::<TuiEvent>(8);
    let mut app = test_app(&temp, sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(active);
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state.herdr_reporter = Some(owner.reporter());
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 1,
        session_id: target.id().to_string(),
        generation: app.session_generation,
    });
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    let mut drain = DrainResult::default();
    drain
        .session_switch_loaded
        .push((1, target.id().to_string(), Ok(loaded)));
    drain
        .session_title_updated
        .push((target.id().to_string(), "Target title".to_string()));

    let mut ui_state = state::MissionControlState::default();
    assert!(app.handle_background_session_drain(&mut ui_state, &drain, &receiver));

    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&lines[0]).unwrap()["method"],
        "pane.report_agent_session"
    );
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&lines[1]).unwrap()["method"],
        "pane.report_metadata"
    );
}

#[test]
fn failed_session_switch_emits_no_herdr_writes() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let active = app.state.session_manager.open("active-session").unwrap();
    app.state.current_session = Some(active);
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state = app
        .state
        .clone()
        .with_herdr_reporter(Some(owner.reporter()));
    app.pending_session_switch = Some(PendingSessionSwitch {
        request_id: 9,
        session_id: "failed-session".to_string(),
        generation: app.session_generation,
    });
    let mut ui_state = state::MissionControlState::default();
    let mut result = DrainResult::default();
    result.session_switch_loaded.push((
        9,
        "failed-session".to_string(),
        Err("switch failed".to_string()),
    ));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));
    assert_eq!(ui_state.status, "switch failed");
    assert!(lines.lock().unwrap().is_empty());
    assert!(app.pending_session_switch.is_none());
    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));
    assert!(ui_state.status.starts_with("new session: "));
}

#[test]
fn matched_session_switch_canceled_by_export_releases_pending_state() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let pending = PendingSessionSwitch {
        request_id: 4,
        session_id: "target-session".to_string(),
        generation: app.session_generation,
    };
    app.pending_session_switch = Some(pending.clone());
    app.pending_export = Some(PendingExport {
        request_id: 1,
        session_id: "active-session".to_string(),
        generation: app.session_generation,
    });
    let mut ui_state = state::MissionControlState::default();

    let mut result = DrainResult::default();
    result.session_switch_loaded.push((
        pending.request_id,
        pending.session_id,
        Err("unused switch result".to_string()),
    ));

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &receiver));
    assert!(app.pending_session_switch.is_none());
    assert_eq!(
        ui_state.status,
        "session export is in progress; session switch canceled"
    );
}

#[test]
fn session_switch_preserves_events_with_disconnected_wake_queue() {
    let temp = tempfile::TempDir::new().unwrap();
    let manager = SessionManager::new(temp.path().join("sessions"));
    let active = manager.open("active-session").unwrap();
    let target = manager.open("target-session").unwrap();

    target
        .append(&crate::sessions::SessionEvent::new(
            "diagnostic",
            target.id().to_string(),
            temp.path().to_path_buf(),
            serde_json::json!({}),
        ))
        .unwrap();

    let (app_sender, app_receiver) = bounded::<TuiEvent>(1);
    drop(app_receiver);
    let (preserved_sender, preserved_receiver) = bounded::<TuiEvent>(1);
    preserved_sender
        .send(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None,
        })
        .unwrap();

    let mut app = test_app(&temp, app_sender);
    app.state.session_manager = manager;
    app.state.current_session = Some(active.clone());
    let pending = PendingSessionSwitch {
        request_id: 6,
        session_id: target.id().to_string(),
        generation: app.session_generation,
    };
    app.pending_session_switch = Some(pending.clone());
    let loaded = start_session_switch_load(
        &app.state.session_manager,
        app.state.config.as_ref(),
        target.id(),
    )
    .unwrap();
    let mut result = DrainResult::default();
    result
        .session_switch_loaded
        .push((pending.request_id, pending.session_id, Ok(loaded)));
    let mut ui_state = state::MissionControlState::default();

    assert!(app.handle_session_switch_drain(&mut ui_state, &result, &preserved_receiver));
    assert!(app.pending_session_switch.is_none());
    assert_eq!(app.state.active_session_id(), Some(target.id()));
    assert!(preserved_receiver.is_empty());
    assert!(matches!(
        app.pending_critical_events.front(),
        Some(TuiEvent::RunFinished {
            worker_id: 0,
            final_event: None
        })
    ));

    assert!(!app.submit(
        "/new".to_string(),
        &mut ui_state,
        &preserved_receiver,
        test_area()
    ));
    assert!(ui_state.status.starts_with("new session: "));
}

#[test]
fn tui_new_session_reports_one_transition_and_one_title_clear() {
    let temp = tempfile::TempDir::new().unwrap();
    let (sender, receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    let active = app.state.session_manager.open("active-session").unwrap();
    app.state.current_session = Some(active);
    let (owner, lines) = crate::herdr::HerdrOwner::new_for_test();
    app.state = app
        .state
        .clone()
        .with_herdr_reporter(Some(owner.reporter()));
    let mut ui_state = state::MissionControlState::default();

    assert!(!app.submit("/new".to_string(), &mut ui_state, &receiver, test_area()));

    let lines = lines.lock().unwrap();
    assert_eq!(lines.len(), 2);
    let transition = serde_json::from_str::<serde_json::Value>(&lines[0]).unwrap();
    let clear = serde_json::from_str::<serde_json::Value>(&lines[1]).unwrap();
    assert_eq!(transition["method"], "pane.report_agent_session");
    assert_eq!(transition["params"]["session_start_source"], "new");
    assert_eq!(clear["method"], "pane.report_metadata");
    assert_eq!(clear["params"]["clear_title"], true);
}
#[test]
fn settings_models_save_draft_in_project_without_changing_runtime_or_global() {
    let temp = tempfile::tempdir().unwrap();
    let (sender, _receiver) = bounded::<TuiEvent>(4);
    let mut app = test_app(&temp, sender);
    std::fs::create_dir_all(temp.path().join("project")).unwrap();
    app.model_catalog_cache = Some(crate::model_catalog::CatalogForUi {
        entries: vec![crate::model_catalog::ModelCatalogEntry::new_codex("model")],
        stale: false,
        notice: None,
    });
    let mut ui = state::MissionControlState::default();
    app.load_settings_editor(crate::config::SettingsScope::Project, &mut ui);
    finish_settings_save(&mut app, &mut ui);
    let editor = ui.modals.settings_editor.as_mut().unwrap();
    editor.tab = crate::tui::settings_editor::MODELS_TAB;
    editor.selected = 1;
    editor.key(crossterm::event::KeyEvent::new(
        crossterm::event::KeyCode::Enter,
        crossterm::event::KeyModifiers::NONE,
    ));
    assert!(!editor.model_enabled("openai-codex/model"));
    let global = std::fs::read(&app.config.paths.settings_file).ok();
    app.handle_settings_editor_key(
        crossterm::event::KeyEvent::new(
            crossterm::event::KeyCode::Char('s'),
            crossterm::event::KeyModifiers::CONTROL,
        ),
        &mut ui,
    );
    finish_settings_save(&mut app, &mut ui);
    assert_eq!(
        crate::config::read_settings(&app.config.paths)
            .unwrap()
            .models
            .disabled,
        vec!["openai-codex/model"]
    );
    assert_eq!(app.settings.models.disabled, vec!["openai-codex/model"]);
    assert_eq!(std::fs::read(&app.config.paths.settings_file).ok(), global);
    assert!(
        ui.modals
            .settings_editor
            .as_ref()
            .unwrap()
            .changes()
            .is_empty()
    );
}
