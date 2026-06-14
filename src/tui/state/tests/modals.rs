use super::*;

#[test]
fn system_prompt_modal_open_scroll_and_close_preserves_unrelated_state() {
    let mut state = MissionControlState {
        input: "draft".to_string(),
        prompt_cursor: 5,
        prompt_scroll: 2,
        transcript: vec!["transcript".to_string()],
        transcript_scroll: 3,
        activity_scroll: 4,
        detail_scroll: 5,
        provider: "provider".to_string(),
        model: "model".to_string(),
        provider_ready: true,
        footer_session: "sess".to_string(),
        footer_session_id: Some("sess".to_string()),
        footer_cwd: "/tmp".to_string(),
        ..Default::default()
    };

    state.open_system_prompt_modal("one two three four five six".to_string());
    assert_eq!(state.modals.system_prompt_modal.as_ref().unwrap().scroll, 0);
    state.scroll_system_prompt_down_by(10, 1, 5);
    assert!(state.modals.system_prompt_modal.as_ref().unwrap().scroll > 0);
    state.scroll_system_prompt_up_by(u16::MAX, 1, 5);
    assert_eq!(state.modals.system_prompt_modal.as_ref().unwrap().scroll, 0);
    assert!(state.close_system_prompt_modal());

    assert_eq!(state.input, "draft");
    assert_eq!(state.prompt_cursor, 5);
    assert_eq!(state.prompt_scroll, 2);
    assert_eq!(state.transcript, vec!["transcript"]);
    assert_eq!(state.transcript_scroll, 3);
    assert_eq!(state.activity_scroll, 4);
    assert_eq!(state.detail_scroll, 5);
    assert_eq!(state.provider, "provider");
    assert_eq!(state.model, "model");
    assert!(state.provider_ready);
    assert_eq!(state.footer_session, "sess");
    assert_eq!(state.footer_cwd, "/tmp");
}
