use super::{PICKER_MODAL, draw_modal_panel_with_hotkeys};
use crate::{protection::approval::ApprovalKind, tui::state::MissionControlState};
use ratatui::{
    Frame,
    layout::Rect,
    widgets::{Paragraph, Wrap},
};

pub(super) fn draw_user_approval(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(approval) = &state.modals.user_approval else {
        return;
    };
    let request = &approval.request;
    let title = if request.is_native_agent_permission() {
        "Agent Permission"
    } else {
        "Bash Protection"
    };
    let Some(text_area) = draw_modal_panel_with_hotkeys(
        frame,
        area,
        title,
        PICKER_MODAL,
        state.theme,
        "[Enter/a] allow",
        Some("[Esc/d] deny"),
    ) else {
        return;
    };
    let command = crate::output::sanitize_display_text(&request.command);
    let text = match &request.kind {
        ApprovalKind::NativeAgentPermission { title } => format!(
            "{}\n\nAllow applies to this request only.\n\n{command}",
            crate::output::sanitize_display_text(title)
        ),
        ApprovalKind::BashRisk {
            score,
            confidence,
            probabilities,
        } => {
            let probabilities = probabilities
                .iter()
                .map(|(level, probability)| format!("{level}: {probability:.2}"))
                .collect::<Vec<_>>()
                .join(", ");
            format!(
                "Jev flagged this command.\n\nRisk: {score:.2}  Confidence: {confidence:.2}\nProbabilities: {probabilities}\n\n{command}"
            )
        }
    };
    frame.render_widget(
        Paragraph::new(text)
            .style(state.theme.pane())
            .wrap(Wrap { trim: false }),
        text_area,
    );
}
