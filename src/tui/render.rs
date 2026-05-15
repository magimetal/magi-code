use super::{input, state::MissionControlState};
use crate::output::{ActivityKind, ActivityStatus};
use ratatui::{
    layout::{Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

pub(crate) fn draw(frame: &mut Frame<'_>, state: &MissionControlState) {
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(3),
            Constraint::Length(1),
        ])
        .split(frame.area());

    draw_header(frame, root[0], state);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
        .split(root[1]);
    let activity = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(body[1]);
    draw_transcript(frame, body[0], state);
    draw_tree(frame, activity[0], state);
    draw_detail(frame, activity[1], state);

    let input = Paragraph::new(state.input.as_str()).block(
        Block::default()
            .borders(Borders::ALL)
            .title("Prompt (Enter submit · /quit · Ctrl-C clear · Ctrl-D exit · F1 help)"),
    );
    frame.render_widget(input, root[2]);
    frame.render_widget(
        Paragraph::new(format!(
            "{} · F1 help · Ctrl-T activity · Esc prompt",
            state.status
        )),
        root[3],
    );

    if state.show_help {
        draw_help(frame, centered_rect(70, 60, frame.area()));
    }
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let focus = if state.focus_input {
        "prompt"
    } else {
        "activity"
    };
    frame.render_widget(
        Paragraph::new(format!(
            "Mission Control · focus: {focus} · activities: {} · live bash stdout/stderr: follow-up",
            state.nodes.len()
        ))
        .block(Block::default().borders(Borders::ALL).title("Header")),
        area,
    );
}

fn draw_transcript(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    frame.render_widget(
        Paragraph::new(state.transcript_text())
            .block(Block::default().borders(Borders::ALL).title("Transcript"))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn draw_tree(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let visible = state.visible_nodes();
    let mut lines = Vec::new();
    for (index, (depth, id)) in visible.iter().enumerate() {
        if let Some(node) = state.nodes.get(id) {
            let marker = if state.expanded.contains(id) {
                "▾"
            } else {
                "▸"
            };
            let prefix = "  ".repeat(*depth);
            let line = format!(
                "{prefix}{marker} {} {} {}",
                status_mark(node.status),
                kind_mark(&node.kind),
                node.metadata.label
            );
            let style = if index == state.selected {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default()
            };
            lines.push(Line::from(Span::styled(line, style)));
        }
    }
    if lines.is_empty() {
        lines.push(Line::from("No activity yet. Type a prompt below."));
    }
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Activity Tree"),
        ),
        area,
    );
}

fn draw_detail(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    frame.render_widget(
        Paragraph::new(state.selected_activity_text())
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Selected Activity Detail"),
            )
            .wrap(Wrap { trim: false })
            .scroll((state.detail_scroll, 0)),
        area,
    );
}

fn draw_help(frame: &mut Frame<'_>, area: Rect) {
    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(input::help_text())
            .block(Block::default().borders(Borders::ALL).title("Help"))
            .wrap(Wrap { trim: false }),
        area,
    );
}

fn centered_rect(percent_x: u16, percent_y: u16, r: Rect) -> Rect {
    let popup_layout = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Percentage((100 - percent_y) / 2),
            Constraint::Percentage(percent_y),
            Constraint::Percentage((100 - percent_y) / 2),
        ])
        .split(r);
    Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100 - percent_x) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100 - percent_x) / 2),
        ])
        .split(popup_layout[1])[1]
}

fn status_mark(status: ActivityStatus) -> &'static str {
    match status {
        ActivityStatus::Queued => "○",
        ActivityStatus::Running => "●",
        ActivityStatus::Success => "✓",
        ActivityStatus::Failed => "✗",
        ActivityStatus::Canceled => "⊘",
    }
}

fn kind_mark(kind: &ActivityKind) -> &'static str {
    match kind {
        ActivityKind::Tool => "⚙",
        ActivityKind::SubagentBatch => "▣",
        ActivityKind::SubagentTask => "◇",
        ActivityKind::Assistant => "✦",
        ActivityKind::Diagnostic => "!",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
    };
    use ratatui::{backend::TestBackend, buffer::Buffer};

    #[test]
    fn render_has_header_transcript_tree_detail_prompt_and_help() {
        let mut state = MissionControlState {
            status: "ready".to_string(),
            ..Default::default()
        };
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "hello".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        });
        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Header"));
        assert!(rendered.contains("Transcript"));
        assert!(rendered.contains("Activity Tree"));
        assert!(rendered.contains("Selected Activity Detail"));
        assert!(rendered.contains("Prompt"));

        state.show_help = true;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered_with_help = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered_with_help.contains("Help"));
    }

    #[test]
    fn render_places_activity_tree_above_detail_with_wider_transcript() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "hello".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        });

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let transcript = find_text(buffer, "Transcript").unwrap();
        let tree = find_text(buffer, "Activity Tree").unwrap();
        let detail = find_text(buffer, "Selected Activity Detail").unwrap();

        assert_eq!(tree.0, detail.0);
        assert!(tree.1 < detail.1);
        assert!(transcript.0 < tree.0);
        assert!(tree.0 >= 60);
    }

    fn find_text(buffer: &Buffer, needle: &str) -> Option<(u16, u16)> {
        let area = buffer.area;
        let needle = needle
            .chars()
            .map(|character| character.to_string())
            .collect::<Vec<_>>();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                if needle.iter().enumerate().all(|(offset, symbol)| {
                    let x = x + offset as u16;
                    x < area.x + area.width && buffer[(x, y)].symbol() == symbol
                }) {
                    return Some((x, y));
                }
            }
        }
        None
    }
}
