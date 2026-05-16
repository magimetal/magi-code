use super::{
    input,
    state::{MissionControlState, MAX_AUTOCOMPLETE_VISIBLE_ROWS},
};
use crate::output::{ActivityKind, ActivityStatus};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, Clear, Paragraph, Wrap},
    Frame,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TuiPane {
    Header,
    Transcript,
    ActivityTree,
    Detail,
    Prompt,
    Status,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TuiLayout {
    header: Rect,
    transcript: Rect,
    activity_tree: Rect,
    detail: Rect,
    prompt: Rect,
    status: Rect,
    help: Option<Rect>,
}

impl TuiLayout {
    pub(crate) fn pane_at(&self, column: u16, row: u16) -> Option<TuiPane> {
        if self.help.is_some_and(|area| contains(area, column, row)) {
            return Some(TuiPane::Help);
        }
        [
            (TuiPane::Header, self.header),
            (TuiPane::Transcript, self.transcript),
            (TuiPane::ActivityTree, self.activity_tree),
            (TuiPane::Detail, self.detail),
            (TuiPane::Prompt, self.prompt),
            (TuiPane::Status, self.status),
        ]
        .into_iter()
        .find_map(|(pane, area)| contains(area, column, row).then_some(pane))
    }

    pub(crate) fn pane_area(&self, pane: TuiPane) -> Option<Rect> {
        match pane {
            TuiPane::Header => Some(self.header),
            TuiPane::Transcript => Some(self.transcript),
            TuiPane::ActivityTree => Some(self.activity_tree),
            TuiPane::Detail => Some(self.detail),
            TuiPane::Prompt => Some(self.prompt),
            TuiPane::Status => Some(self.status),
            TuiPane::Help => self.help,
        }
    }
}

pub(crate) fn layout_for(area: Rect, state: &MissionControlState) -> TuiLayout {
    let prompt_wrap_width = area.width.saturating_sub(2).max(1);
    let prompt_content_rows = state.prompt_visible_rows(prompt_wrap_width);
    let prompt_height = prompt_content_rows.saturating_add(2);
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(3),
            Constraint::Min(8),
            Constraint::Length(prompt_height),
            Constraint::Length(1),
        ])
        .split(area);
    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
        .split(root[1]);
    let activity = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
        .split(body[1]);
    TuiLayout {
        header: root[0],
        transcript: body[0],
        activity_tree: activity[0],
        detail: activity[1],
        prompt: root[2],
        status: root[3],
        help: state.show_help.then_some(centered_rect(70, 60, area)),
    }
}

pub(crate) fn draw(frame: &mut Frame<'_>, state: &MissionControlState) {
    let layout = layout_for(frame.area(), state);

    draw_header(frame, layout.header, state);
    draw_transcript(frame, layout.transcript, state);
    draw_tree(frame, layout.activity_tree, state);
    draw_detail(frame, layout.detail, state);

    draw_prompt(frame, layout.prompt, state);
    draw_autocomplete(frame, frame.area(), layout.prompt, state);
    frame.render_widget(
        Paragraph::new(format!(
            "{} · F1 help · Ctrl-T activity · Esc prompt",
            state.status
        )),
        layout.status,
    );

    if let Some(help) = layout.help {
        draw_help(frame, help);
    }
}

fn contains(area: Rect, column: u16, row: u16) -> bool {
    column >= area.x
        && column < area.x.saturating_add(area.width)
        && row >= area.y
        && row < area.y.saturating_add(area.height)
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let focus = if state.focus_input {
        "prompt"
    } else {
        "activity"
    };
    frame.render_widget(
        Paragraph::new(format!(
            "Mission Control · focus: {focus} · activities: {} · bash preview: final output only",
            state.nodes.len()
        ))
        .block(Block::default().borders(Borders::ALL).title("Header")),
        area,
    );
}

fn draw_transcript(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let visible_rows = area.height.saturating_sub(2);
    let wrap_width = area.width.saturating_sub(2).max(1);
    frame.render_widget(
        Paragraph::new(state.transcript_text())
            .block(Block::default().borders(Borders::ALL).title("Transcript"))
            .wrap(Wrap { trim: false })
            .scroll((state.transcript_render_scroll(visible_rows, wrap_width), 0)),
        area,
    );
}

fn draw_tree(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let visible_rows = area.height.saturating_sub(2);
    let visible = state.visible_nodes();
    let mut lines = Vec::new();
    for (index, (depth, id)) in visible.iter().enumerate() {
        if let Some(node) = state.nodes.get(id) {
            let marker = if !state.has_activity_children(id) {
                "•"
            } else if state.expanded.contains(id) {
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
        Paragraph::new(lines)
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Activity Tree"),
            )
            .scroll((state.activity_tree_render_scroll(visible_rows), 0)),
        area,
    );
}

fn draw_detail(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let visible_rows = area.height.saturating_sub(2);
    let wrap_width = area.width.saturating_sub(2).max(1);
    frame.render_widget(
        Paragraph::new(state.selected_activity_text())
            .block(
                Block::default()
                    .borders(Borders::ALL)
                    .title("Selected Activity Detail"),
            )
            .wrap(Wrap { trim: false })
            .scroll((state.detail_render_scroll(visible_rows, wrap_width), 0)),
        area,
    );
}

fn draw_prompt(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let visible_rows = area.height.saturating_sub(2).max(1);
    let wrap_width = area.width.saturating_sub(2).max(1);
    let input = Paragraph::new(state.prompt_text())
        .block(
            Block::default()
                .borders(Borders::ALL)
                .title("Prompt (Enter submit · Shift-Enter newline · /quit · Ctrl-C clear · Ctrl-D exit · F1 help)")
                .title_bottom(Line::from(prompt_metadata_title(state)).alignment(Alignment::Right)),
        )
        .wrap(Wrap { trim: false })
        .scroll((state.prompt_render_scroll(visible_rows, wrap_width), 0));
    frame.render_widget(input, area);
}

fn prompt_metadata_title(state: &MissionControlState) -> String {
    let provider = state.provider.trim();
    let model = state.model.trim();
    if provider.is_empty() && model.is_empty() {
        String::new()
    } else if provider.is_empty() {
        model.to_string()
    } else if model.is_empty() {
        provider.to_string()
    } else {
        format!("{provider} · {model}")
    }
}

fn draw_autocomplete(
    frame: &mut Frame<'_>,
    terminal_area: Rect,
    prompt_area: Rect,
    state: &MissionControlState,
) {
    let Some(autocomplete) = &state.autocomplete else {
        return;
    };
    if autocomplete.candidates.is_empty() || terminal_area.width == 0 || terminal_area.height == 0 {
        return;
    }

    let visible_count = autocomplete
        .candidates
        .len()
        .min(MAX_AUTOCOMPLETE_VISIBLE_ROWS);
    let popup_height = (visible_count as u16)
        .saturating_add(2)
        .min(terminal_area.height);
    if popup_height == 0 {
        return;
    }
    let min_width = 24;
    let popup_width = prompt_area.width.max(min_width).min(terminal_area.width);
    let x = prompt_area.x.min(
        terminal_area
            .x
            .saturating_add(terminal_area.width.saturating_sub(popup_width)),
    );
    let y = if prompt_area.y.saturating_sub(terminal_area.y) >= popup_height {
        prompt_area.y.saturating_sub(popup_height)
    } else {
        prompt_area.y.saturating_add(prompt_area.height).min(
            terminal_area
                .y
                .saturating_add(terminal_area.height.saturating_sub(popup_height)),
        )
    };
    let area = Rect::new(x, y, popup_width, popup_height);

    let selected = autocomplete
        .selected
        .min(autocomplete.candidates.len().saturating_sub(1));
    let start = selected.saturating_add(1).saturating_sub(visible_count);
    let lines: Vec<Line<'_>> = autocomplete
        .candidates
        .iter()
        .enumerate()
        .skip(start)
        .take(visible_count)
        .map(|(index, candidate)| {
            let style = if index == selected {
                Style::default().add_modifier(Modifier::REVERSED)
            } else {
                Style::default()
            };
            Line::from(vec![
                Span::styled(format!("/{:<12}", candidate.name), style),
                Span::styled(candidate.description.clone(), style),
            ])
        })
        .collect();

    frame.render_widget(Clear, area);
    frame.render_widget(
        Paragraph::new(lines).block(
            Block::default()
                .borders(Borders::ALL)
                .title("Slash commands"),
        ),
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
    fn render_prompt_shows_provider_and_model_on_bottom_right_border() {
        let state = MissionControlState {
            provider: "openai-codex".to_string(),
            model: "gpt-5.5".to_string(),
            ..Default::default()
        };
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let metadata = find_text(buffer, "openai-codex · gpt-5.5").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(metadata.1, layout.prompt.y + layout.prompt.height - 1);
        assert!(metadata.0 > layout.prompt.x + layout.prompt.width / 2);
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

    #[test]
    fn render_transcript_tails_overflow_by_default() {
        let mut state = MissionControlState::default();
        for line in 0..8 {
            state.apply_output_event(&OutputEvent::UserPrompt {
                text: format!("line-{line}"),
            });
        }

        let backend = TestBackend::new(80, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("line-7"));
        assert!(!rendered.contains("line-0"));
    }

    #[test]
    fn render_transcript_tails_single_long_wrapped_message() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: format!("HEAD {} TAIL-WRAPPED", "x".repeat(180)),
        });

        let backend = TestBackend::new(50, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("TAIL-WRAPPED"));
        assert!(!rendered.contains("HEAD"));
    }

    #[test]
    fn render_transcript_tails_word_wrapped_overflow() {
        let state = MissionControlState {
            transcript: vec![
                "assistant: alpha beta gamma delta epsilon zeta eta theta iota kappa lambda mu nu xi omicron pi rho sigma tau upsilon phi chi psi omega SENTINEL"
                    .to_string(),
            ],
            ..Default::default()
        };

        let backend = TestBackend::new(33, 12);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("SENTINEL"), "{rendered}");
        assert!(!rendered.contains("alpha"), "{rendered}");
    }

    #[test]
    fn render_activity_tree_scrolls_to_selected_overflow_item() {
        let mut state = MissionControlState::default();
        for index in 0..10 {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(format!("a{index}")),
                parent_id: None,
                kind: ActivityKind::Tool,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new(format!("item-{index}")),
            });
        }
        state.selected = 9;

        let backend = TestBackend::new(80, 16);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("item-9"));
        assert!(!rendered.contains("item-0"));
    }

    #[test]
    fn render_selected_activity_detail_when_activity_selected_after_scrolling() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a2"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Success,
            metadata: ActivityMetadata::new("read file"),
        });
        state.selected = 1;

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

        assert!(rendered.contains("id: a2"));
        assert!(rendered.contains("status: Success"));
        assert!(rendered.contains("label: read file"));
    }

    #[test]
    fn render_shows_thin_prompt_cursor_when_prompt_focused() {
        let mut state = MissionControlState {
            input: "hello".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        assert!(find_text(buffer, "hello").is_some());
        assert!(find_text(buffer, "▏").is_some());
        assert!(find_text(buffer, "▌").is_none());

        state.prompt_cursor_visible = false;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let blink_off_buffer = terminal.backend().buffer();
        assert!(find_text(blink_off_buffer, "hello").is_some());
        assert!(find_text(blink_off_buffer, "▏").is_some());

        state.focus_input = false;
        state.prompt_cursor_visible = true;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let activity_focus_buffer = terminal.backend().buffer();
        assert!(find_text(activity_focus_buffer, "hello").is_some());
        assert!(find_text(activity_focus_buffer, "▏").is_none());
    }

    #[test]
    fn render_places_prompt_cursor_at_logical_position() {
        let state = MissionControlState {
            input: "abcd".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            prompt_cursor: 2,
            ..Default::default()
        };
        let backend = TestBackend::new(40, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let ab = find_text(buffer, "ab").unwrap();
        let cursor = find_text(buffer, "▏").unwrap();
        let cd = find_text(buffer, "cd").unwrap();
        assert_eq!(ab.1, cursor.1);
        assert_eq!(cursor.1, cd.1);
        assert!(ab.0 < cursor.0 && cursor.0 < cd.0);
    }

    #[test]
    fn render_prompt_can_show_start_after_cursor_auto_reveal() {
        let mut state = MissionControlState {
            input: format!("HEAD{}TAIL", "x".repeat(130)),
            focus_input: true,
            prompt_cursor_visible: true,
            prompt_cursor: 0,
            ..Default::default()
        };
        state.ensure_prompt_cursor_visible(5, 18);
        let backend = TestBackend::new(20, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("HEAD"));
        assert!(!rendered.contains("TAIL"));
    }

    #[test]
    fn layout_grows_prompt_to_five_wrapped_rows() {
        let mut state = MissionControlState {
            input: "x".repeat(28),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        let layout = layout_for(Rect::new(0, 0, 20, 30), &state);
        assert_eq!(layout.prompt.height, 4);

        state.input = "x".repeat(100);
        let capped_layout = layout_for(Rect::new(0, 0, 20, 30), &state);
        assert_eq!(capped_layout.prompt.height, 7);
    }

    #[test]
    fn render_prompt_tails_overflow_after_five_wrapped_rows() {
        let mut state = MissionControlState {
            input: format!("HEAD{}TAIL", "x".repeat(130)),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.prompt_cursor = state.input.len();
        state.ensure_prompt_cursor_visible(5, 18);
        let backend = TestBackend::new(20, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("TAIL"));
        assert!(!rendered.contains("HEAD"));
    }

    #[test]
    fn layout_routes_mouse_coordinates_to_hovered_pane() {
        let mut state = MissionControlState::default();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);

        assert_eq!(layout.pane_at(1, 4), Some(TuiPane::Transcript));
        assert_eq!(layout.pane_at(61, 4), Some(TuiPane::ActivityTree));
        assert_eq!(layout.pane_at(61, 18), Some(TuiPane::Detail));
        assert_eq!(layout.pane_at(1, 27), Some(TuiPane::Prompt));

        state.show_help = true;
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        assert_eq!(layout.pane_at(50, 15), Some(TuiPane::Help));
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

    fn state_with_autocomplete() -> MissionControlState {
        let mut state = MissionControlState {
            input: "/mo".to_string(),
            prompt_cursor: 3,
            focus_input: true,
            ..Default::default()
        };
        state.recompute_autocomplete(&[
            crate::tui::state::AutocompleteCandidate {
                name: "model".to_string(),
                description: "show or change model".to_string(),
            },
            crate::tui::state::AutocompleteCandidate {
                name: "login".to_string(),
                description: "configure auth".to_string(),
            },
        ]);
        state
    }

    #[test]
    fn render_autocomplete_popup_when_visible() {
        let state = state_with_autocomplete();
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(rendered.contains("Slash commands"));
        assert!(rendered.contains("/model"));
        assert!(rendered.contains("show or change model"));
    }

    #[test]
    fn render_autocomplete_popup_absent_when_hidden() {
        let state = MissionControlState::default();
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let rendered = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();
        assert!(!rendered.contains("Slash commands"));
    }

    #[test]
    fn render_autocomplete_small_terminal_does_not_panic() {
        let state = state_with_autocomplete();
        let backend = TestBackend::new(12, 5);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
    }
}
