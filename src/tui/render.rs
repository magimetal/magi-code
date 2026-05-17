use super::{
    input,
    state::{
        activity_status_mark, compact_activity_metadata, transcript_entry_parts,
        MissionControlState, MAX_AUTOCOMPLETE_VISIBLE_ROWS, PROMPT_CURSOR_GLYPH,
    },
    theme::MATRIX_GREEN,
};
use crate::{
    output::{redact_sensitive_text, ActivityKind},
    rendering::{render, DisplayLine, RenderInputKind},
};
use ratatui::{
    layout::{Alignment, Constraint, Direction, Layout, Margin, Rect},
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
    let prompt_wrap_width = area.width.saturating_sub(4).max(1);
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
    frame.render_widget(Block::default().style(MATRIX_GREEN.app()), frame.area());

    draw_header(frame, layout.header, state);
    draw_transcript(frame, layout.transcript, state);
    draw_tree(frame, layout.activity_tree, state);
    draw_detail(frame, layout.detail, state);

    draw_prompt(frame, layout.prompt, state);
    draw_autocomplete(frame, frame.area(), layout.prompt, state);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(state.status.clone(), MATRIX_GREEN.accent(false)),
            Span::styled(
                " · F1 help · Ctrl-T activity · Esc prompt",
                MATRIX_GREEN.status_line(),
            ),
        ]))
        .style(MATRIX_GREEN.status_line()),
        layout.status,
    );

    if let Some(help) = layout.help {
        draw_help(frame, help);
    }
}

const PANE_TEXT_HORIZONTAL_PADDING: u16 = 1;

fn themed_block(title: &'static str, active: bool) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(MATRIX_GREEN.border(active))
        .title(Line::styled(title, MATRIX_GREEN.title(active)))
        .style(MATRIX_GREEN.app())
}

fn header_block(active: bool) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(MATRIX_GREEN.border(active))
        .style(MATRIX_GREEN.app())
}

fn overlay_block(title: &'static str) -> Block<'static> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(MATRIX_GREEN.border_alt().fg(MATRIX_GREEN.green))
        .title(Line::styled(title, MATRIX_GREEN.title_alt()))
        .style(MATRIX_GREEN.overlay_panel())
}

fn pane_text_area(block_inner: Rect) -> Rect {
    inset_when_space_allows(block_inner, PANE_TEXT_HORIZONTAL_PADDING, 0)
}

fn overlay_text_area(background: Rect) -> Rect {
    inset_when_space_allows(
        background,
        PANE_TEXT_HORIZONTAL_PADDING,
        PANE_TEXT_HORIZONTAL_PADDING,
    )
}

fn inset_when_space_allows(area: Rect, horizontal: u16, vertical: u16) -> Rect {
    let horizontal = if area.width > horizontal.saturating_mul(2) {
        horizontal
    } else {
        0
    };
    let vertical = if area.height > vertical.saturating_mul(2) {
        vertical
    } else {
        0
    };
    area.inner(Margin {
        horizontal,
        vertical,
    })
}

fn render_overlay_fill(frame: &mut Frame<'_>, block_inner: Rect) -> Rect {
    frame.render_widget(
        Block::default().style(MATRIX_GREEN.panel_alt()),
        block_inner,
    );
    overlay_text_area(block_inner)
}

fn render_overlay_fill_horizontal(frame: &mut Frame<'_>, block_inner: Rect) -> Rect {
    frame.render_widget(
        Block::default().style(MATRIX_GREEN.panel_alt()),
        block_inner,
    );
    pane_text_area(block_inner)
}

pub(crate) fn content_text_area_for_pane(pane: TuiPane, area: Rect) -> Rect {
    if matches!(pane, TuiPane::Status) {
        return area;
    }
    if matches!(pane, TuiPane::Header) {
        return pane_text_area(header_block(false).inner(area));
    }
    let block_inner = inset_when_space_allows(area, 1, 1);
    match pane {
        TuiPane::Transcript | TuiPane::ActivityTree | TuiPane::Detail | TuiPane::Prompt => {
            pane_text_area(block_inner)
        }
        TuiPane::Help => overlay_text_area(block_inner),
        TuiPane::Header | TuiPane::Status => area,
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
    let block = header_block(state.focus_input);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                "MAGI-CODE",
                MATRIX_GREEN.accent(true).add_modifier(Modifier::BOLD),
            ),
            Span::styled(" · focus: ", MATRIX_GREEN.muted(true)),
            Span::styled(focus, MATRIX_GREEN.accent(true)),
            Span::styled(" · activities: ", MATRIX_GREEN.muted(true)),
            Span::styled(state.nodes.len().to_string(), MATRIX_GREEN.accent(true)),
            Span::styled(" · bash preview: final output only", MATRIX_GREEN.dim(true)),
        ]))
        .style(MATRIX_GREEN.pane()),
        text_area,
    );
}

fn draw_transcript(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let mut block = themed_block("Transcript", state.focus_input);
    if let Some(context_usage) = state.context_usage {
        block = block.title(
            Line::styled(
                context_usage_title(context_usage.current_tokens, context_usage.max_tokens),
                MATRIX_GREEN.title(state.focus_input),
            )
            .alignment(Alignment::Right),
        );
    }
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    frame.render_widget(
        Paragraph::new(transcript_lines(state))
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((state.transcript_render_scroll(visible_rows, wrap_width), 0)),
        text_area,
    );
}

fn context_usage_title(current_tokens: usize, max_tokens: usize) -> String {
    if max_tokens == 0 {
        format!("ctx {current_tokens}")
    } else {
        let percent = current_tokens.saturating_mul(100) / max_tokens;
        format!("ctx {current_tokens} / {max_tokens} · {percent}%")
    }
}

fn transcript_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    if state.transcript.is_empty() {
        return vec![Line::from(Span::styled(
            "Transcript will appear here. Type a prompt below.",
            MATRIX_GREEN.dim(state.focus_input),
        ))];
    }

    let mut lines = Vec::new();
    for (index, entry) in state.transcript.iter().enumerate() {
        if index > 0 {
            lines.push(Line::from(""));
        }
        append_transcript_entry_lines(&mut lines, entry, state.focus_input);
    }
    lines
}

fn append_transcript_entry_lines(lines: &mut Vec<Line<'static>>, entry: &str, active: bool) {
    let Some((label, kind, body)) = transcript_entry_parts(entry) else {
        lines.extend(
            entry
                .split('\n')
                .map(|line| Line::from(Span::styled(line.to_string(), MATRIX_GREEN.pane()))),
        );
        return;
    };

    let label_style = if kind == "session" {
        MATRIX_GREEN.muted(active)
    } else {
        MATRIX_GREEN.accent(active).add_modifier(Modifier::BOLD)
    };
    lines.push(Line::from(Span::styled(label.to_string(), label_style)));

    let body = body.trim_end_matches('\n');
    if body.is_empty() {
        return;
    }
    if kind == "assistant" {
        lines.extend(
            render(body, RenderInputKind::Markdown)
                .into_iter()
                .map(|line| indent_display_line(line, "  ")),
        );
    } else {
        lines.extend(body.split('\n').map(|line| {
            Line::from(Span::styled(
                format!("  {line}"),
                if kind == "session" {
                    MATRIX_GREEN.muted(active)
                } else {
                    MATRIX_GREEN.pane()
                },
            ))
        }));
    }
}

fn indent_display_line(line: DisplayLine, indent: &'static str) -> Line<'static> {
    let mut spans = Vec::with_capacity(line.spans.len().saturating_add(1));
    spans.push(Span::styled(indent, MATRIX_GREEN.pane()));
    spans.extend(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.text, MATRIX_GREEN.display_role(span.role))),
    );
    Line::from(spans)
}

fn draw_tree(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let activity_focused = !state.focus_input;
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
            let selected = index == state.selected;
            let base_style = MATRIX_GREEN.label(selected, activity_focused);
            let metadata = compact_activity_metadata(&node.metadata.fields, 2);
            let mut spans = vec![
                Span::styled(prefix, base_style),
                Span::styled(
                    marker,
                    MATRIX_GREEN
                        .dim(activity_focused)
                        .bg(base_style.bg.unwrap_or(MATRIX_GREEN.background)),
                ),
                Span::styled(" ", base_style),
                Span::styled(
                    activity_status_mark(node.status),
                    MATRIX_GREEN.status(node.status, selected, activity_focused),
                ),
                Span::styled(" ", base_style),
                Span::styled(
                    kind_mark(&node.kind),
                    MATRIX_GREEN.kind(&node.kind, selected, activity_focused),
                ),
                Span::styled(" ", base_style),
                Span::styled(redact_sensitive_text(&node.metadata.label), base_style),
            ];
            if !metadata.is_empty() {
                spans.push(Span::styled(" · ", MATRIX_GREEN.dim(activity_focused)));
                spans.push(Span::styled(metadata, MATRIX_GREEN.muted(activity_focused)));
            }
            lines.push(Line::from(spans));
        }
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "No activity yet. Type a prompt below.",
            MATRIX_GREEN.dim(activity_focused),
        )));
    }
    let block = themed_block("Activity Tree", activity_focused);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    frame.render_widget(
        Paragraph::new(lines)
            .style(MATRIX_GREEN.pane())
            .scroll((state.activity_tree_render_scroll(visible_rows), 0)),
        text_area,
    );
}

fn draw_detail(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let block = themed_block("Selected Activity Detail", !state.focus_input);
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height;
    let wrap_width = text_area.width.max(1);
    let detail_text = state.selected_activity_text();
    let detail_kind = if looks_like_git_diff(&detail_text) {
        RenderInputKind::Diff
    } else {
        RenderInputKind::Plain
    };
    let detail_lines: Vec<Line<'static>> = render(&detail_text, detail_kind)
        .into_iter()
        .map(display_line_to_tui_line)
        .collect();
    frame.render_widget(
        Paragraph::new(detail_lines)
            .style(MATRIX_GREEN.pane())
            .wrap(Wrap { trim: false })
            .scroll((state.detail_render_scroll(visible_rows, wrap_width), 0)),
        text_area,
    );
}

fn looks_like_git_diff(text: &str) -> bool {
    text.lines().any(|line| {
        line.starts_with("diff --git ") || line.starts_with("@@ ") || line.starts_with("--- ")
    })
}

fn display_line_to_tui_line(line: DisplayLine) -> Line<'static> {
    Line::from(
        line.spans
            .into_iter()
            .map(|span| Span::styled(span.text, MATRIX_GREEN.display_role(span.role)))
            .collect::<Vec<_>>(),
    )
}

fn draw_prompt(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let block = themed_block("Prompt (Enter submit · Shift-Enter newline · /quit · Ctrl-C clear · Ctrl-D exit · F1 help)", state.focus_input)
        .title_bottom(Line::styled(prompt_metadata_title(state), MATRIX_GREEN.muted(state.focus_input)).alignment(Alignment::Right));
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = pane_text_area(inner);
    let visible_rows = text_area.height.max(1);
    let wrap_width = text_area.width.max(1);
    let input = Paragraph::new(prompt_lines(state))
        .style(MATRIX_GREEN.pane())
        .wrap(Wrap { trim: false })
        .scroll((state.prompt_render_scroll(visible_rows, wrap_width), 0));
    frame.render_widget(input, text_area);
}

fn prompt_lines(state: &MissionControlState) -> Vec<Line<'static>> {
    let prompt_style = MATRIX_GREEN.pane();
    state
        .prompt_text()
        .split('\n')
        .map(|line| {
            if let Some(cursor) = line.find(PROMPT_CURSOR_GLYPH) {
                let (before, cursor_and_after) = line.split_at(cursor);
                let after = &cursor_and_after[PROMPT_CURSOR_GLYPH.len_utf8()..];
                Line::from(vec![
                    Span::styled(before.to_string(), prompt_style),
                    Span::styled(
                        PROMPT_CURSOR_GLYPH.to_string(),
                        MATRIX_GREEN.cursor(state.focus_input),
                    ),
                    Span::styled(after.to_string(), prompt_style),
                ])
            } else {
                Line::from(Span::styled(line.to_string(), prompt_style))
            }
        })
        .collect()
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
            let selected_style = index == selected;
            let base = if selected_style {
                MATRIX_GREEN.selection()
            } else {
                MATRIX_GREEN.panel_alt()
            };
            let name_style = if selected_style {
                MATRIX_GREEN.selection().add_modifier(Modifier::BOLD)
            } else {
                Style::new()
                    .fg(MATRIX_GREEN.green_bright)
                    .bg(MATRIX_GREEN.panel_alt)
                    .add_modifier(Modifier::BOLD)
            };
            let description_style = if selected_style {
                MATRIX_GREEN.selection()
            } else {
                Style::new()
                    .fg(MATRIX_GREEN.green_muted)
                    .bg(MATRIX_GREEN.panel_alt)
            };
            Line::from(vec![
                Span::styled(format!("/{:<12}", candidate.name), name_style),
                Span::styled(candidate.description.clone(), description_style),
                Span::styled(" ", base),
            ])
        })
        .collect();

    frame.render_widget(Clear, area);
    let block = overlay_block("Slash commands");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = render_overlay_fill_horizontal(frame, inner);
    frame.render_widget(
        Paragraph::new(lines).style(MATRIX_GREEN.panel_alt()),
        text_area,
    );
}

fn draw_help(frame: &mut Frame<'_>, area: Rect) {
    frame.render_widget(Clear, area);
    let block = overlay_block("Help");
    let inner = block.inner(area);
    frame.render_widget(block, area);
    let text_area = render_overlay_fill(frame, inner);
    frame.render_widget(
        Paragraph::new(input::help_text())
            .style(MATRIX_GREEN.panel_alt())
            .wrap(Wrap { trim: false }),
        text_area,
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
        ToolDisplaySummary, ToolStatus,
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
        assert!(rendered.contains("MAGI-CODE"));
        assert!(!rendered.contains("Header"));
        assert!(!rendered.contains("Mission Control"));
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
    fn render_header_keeps_top_border_without_blank_leading_row() {
        let state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let header = find_text(buffer, "MAGI-CODE").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(layout.header.y, 0);
        assert_eq!(layout.header.height, 3);
        assert_eq!(buffer[(layout.header.x, layout.header.y)].symbol(), "┌");
        assert_eq!(header.1, layout.header.y + 1);
        assert_eq!(buffer[(layout.header.x, layout.header.y + 2)].symbol(), "└");
    }

    #[test]
    fn render_transcript_shows_context_usage_on_right_border() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::ContextUsage {
            current_tokens: 12345,
            max_tokens: 128000,
        });
        let backend = TestBackend::new(100, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let transcript = find_text(buffer, "Transcript").unwrap();
        let usage = find_text(buffer, "ctx 12345 / 128000 · 9%").unwrap();
        let layout = layout_for(Rect::new(0, 0, 100, 20), &state);

        assert_eq!(transcript.1, layout.transcript.y);
        assert_eq!(usage.1, layout.transcript.y);
        assert!(usage.0 > layout.transcript.x + layout.transcript.width / 2);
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
    fn render_transcript_markdown_code_and_boundaries() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "show code".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "# Plan\n\n- use `render`\n\n```rust\nfn main() {}\n```".to_string(),
        });
        state.apply_output_event(&OutputEvent::ToolResult {
            call: Box::new(crate::providers::ToolCall {
                id: "tool-1".to_string(),
                name: "bash".to_string(),
                arguments: serde_json::json!({}),
            }),
            result: Box::new(crate::tools::ToolResult {
                tool_name: "bash".to_string(),
                success: true,
                content: "ok".to_string(),
                metadata: serde_json::json!({}),
            }),
            summary: Box::new(ToolDisplaySummary {
                tool_name: "bash".to_string(),
                status: ToolStatus::Success,
                unicode_mark: "✓",
                ascii_mark: "OK",
                label: "bash echo ok".to_string(),
                metadata: Vec::new(),
            }),
        });

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let rendered = buffer
            .content()
            .iter()
            .map(|cell| cell.symbol())
            .collect::<String>();

        assert!(rendered.contains("◇ You"));
        assert!(rendered.contains("✦ Assistant"));
        assert!(rendered.contains("⚙ Tool"));
        assert!(rendered.contains("# Plan"));
        assert!(rendered.contains("• use "));
        assert!(rendered.contains("language: rust"));
        assert!(rendered.contains("fn main"));
        let heading = find_text(buffer, "# Plan").unwrap();
        assert_eq!(
            buffer[heading].style().fg,
            MATRIX_GREEN
                .display_role(crate::rendering::DisplayRole::Heading)
                .fg
        );
    }

    #[test]
    fn render_transcript_multiline_markdown_preserves_alignment() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantComplete {
            text: "First paragraph\n\n- one\n- two\n\nAfter".to_string(),
        });

        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let layout = layout_for(Rect::new(0, 0, 80, 20), &state);
        let rendered = rendered_text_in_area(terminal.backend().buffer(), layout.transcript);

        assert!(rendered.contains("  First paragraph"), "{rendered}");
        assert!(rendered.contains("  • one"), "{rendered}");
        assert!(rendered.contains("  • two"), "{rendered}");
        assert!(rendered.contains("  After"), "{rendered}");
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

        assert!(rendered.contains("✓ SUCCESS"));
        assert!(rendered.contains("id: a2"));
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
    fn render_prompt_preserves_explicit_newlines_with_cursor_styling() {
        let state = MissionControlState {
            input: "ALPHA\nBETA".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            prompt_cursor: "ALPHA\nBE".len(),
            ..Default::default()
        };
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let alpha = find_text(buffer, "ALPHA").unwrap();
        let be = find_text(buffer, "BE").unwrap();
        let cursor = find_text(buffer, "▏").unwrap();
        let ta = find_text(buffer, "TA").unwrap();

        assert_eq!(be.1, alpha.1 + 1);
        assert_eq!(cursor.1, be.1);
        assert_eq!(ta.1, be.1);
        assert!(be.0 < cursor.0 && cursor.0 < ta.0);
        assert_eq!(buffer[cursor].fg, MATRIX_GREEN.green_neon);
        assert_eq!(buffer[cursor].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[alpha].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[be].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[ta].fg, MATRIX_GREEN.text);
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
        state.ensure_prompt_cursor_visible(5, 16);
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
        state.ensure_prompt_cursor_visible(5, 16);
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

    fn rendered_text_in_area(buffer: &Buffer, area: Rect) -> String {
        let mut rendered = String::new();
        for y in area.y..area.y + area.height {
            for x in area.x..area.x + area.width {
                rendered.push_str(buffer[(x, y)].symbol());
            }
            rendered.push('\n');
        }
        rendered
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
    fn render_applies_matrix_styles_to_primary_surfaces() {
        let mut state = MissionControlState {
            status: "ready".to_string(),
            input: "scan".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "hello".to_string(),
        });
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let header = find_text(buffer, "MAGI-CODE").unwrap();
        assert_eq!(buffer[header].fg, MATRIX_GREEN.green_bright);
        assert_eq!(buffer[header].bg, MATRIX_GREEN.background);

        let transcript_text = find_text(buffer, "hello").unwrap();
        assert_eq!(buffer[transcript_text].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);

        let cursor = find_text(buffer, "▏").unwrap();
        assert_eq!(buffer[cursor].fg, MATRIX_GREEN.green_neon);
        assert_eq!(buffer[cursor].bg, MATRIX_GREEN.background);

        let status = find_text(buffer, "ready").unwrap();
        assert_eq!(buffer[status].fg, MATRIX_GREEN.green_bright);
        assert_eq!(buffer[status].bg, MATRIX_GREEN.background);
    }

    #[test]
    fn render_focus_group_controls_pane_borders() {
        let mut state = MissionControlState {
            input: "ready".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "transcript-active".to_string(),
        });
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("a1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("activity-inactive"),
        });

        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let transcript_text = find_text(buffer, "transcript-active").unwrap();
        let prompt_text = find_text(buffer, "ready").unwrap();
        let activity_text = find_text(buffer, "activity-inactive").unwrap();
        let detail_text = find_text(buffer, "id: a1").unwrap();
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[activity_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[detail_text].bg, MATRIX_GREEN.background);
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);
        assert_eq!(
            buffer[(layout.header.x, layout.header.y)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(layout.transcript.x, layout.transcript.y)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(layout.prompt.x, layout.prompt.y)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(layout.activity_tree.x, layout.activity_tree.y)].fg,
            MATRIX_GREEN.border_dark
        );
        assert_eq!(
            buffer[(layout.detail.x, layout.detail.y)].fg,
            MATRIX_GREEN.border_dark
        );

        state.focus_input = false;
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let transcript_text = find_text(buffer, "transcript-active").unwrap();
        let prompt_text = find_text(buffer, "ready").unwrap();
        let activity_text = find_text(buffer, "activity-inactive").unwrap();
        let detail_text = find_text(buffer, "id: a1").unwrap();
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_text].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[activity_text].bg, MATRIX_GREEN.selection);
        assert_eq!(buffer[detail_text].bg, MATRIX_GREEN.background);
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);
        assert_eq!(
            buffer[(layout.header.x, layout.header.y)].fg,
            MATRIX_GREEN.border_dark
        );
        assert_eq!(
            buffer[(layout.transcript.x, layout.transcript.y)].fg,
            MATRIX_GREEN.border_dark
        );
        assert_eq!(
            buffer[(layout.prompt.x, layout.prompt.y)].fg,
            MATRIX_GREEN.border_dark
        );
        assert_eq!(
            buffer[(layout.activity_tree.x, layout.activity_tree.y)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(layout.detail.x, layout.detail.y)].fg,
            MATRIX_GREEN.green_bright
        );
    }

    #[test]
    fn render_pane_background_stays_base_inside_borders() {
        let state = MissionControlState {
            input: "ready".to_string(),
            focus_input: true,
            prompt_cursor_visible: true,
            ..Default::default()
        };
        let backend = TestBackend::new(100, 24);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 24), &state);

        let header_border = (layout.header.x, layout.header.y);
        let header_inner = find_text(buffer, "MAGI-CODE").unwrap();
        let prompt_border = (layout.prompt.x, layout.prompt.y);
        let prompt_inner = find_text(buffer, "ready").unwrap();

        assert_eq!(buffer[header_border].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[header_inner].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_border].bg, MATRIX_GREEN.background);
        assert_eq!(buffer[prompt_inner].bg, MATRIX_GREEN.background);
    }

    #[test]
    fn render_pane_background_uses_base_across_inner_area() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        state.transcript = vec!["padded transcript".to_string()];

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let transcript_inner = Rect::new(
            layout.transcript.x + 1,
            layout.transcript.y + 1,
            layout.transcript.width - 2,
            layout.transcript.height - 2,
        );

        assert_eq!(
            buffer[(transcript_inner.x, transcript_inner.y)].bg,
            MATRIX_GREEN.background
        );
        assert_eq!(
            buffer[(transcript_inner.x + 1, transcript_inner.y)].bg,
            MATRIX_GREEN.background
        );
        assert_eq!(
            buffer[(
                transcript_inner.x + transcript_inner.width - 1,
                transcript_inner.y
            )]
                .bg,
            MATRIX_GREEN.background
        );
        assert_eq!(
            buffer[(
                transcript_inner.x + 1,
                transcript_inner.y + transcript_inner.height - 1
            )]
                .bg,
            MATRIX_GREEN.background
        );
    }

    #[test]
    fn render_pane_text_uses_horizontal_padding_and_border_only_vertical() {
        let mut state = MissionControlState {
            focus_input: true,
            ..Default::default()
        };
        state.transcript = vec!["padded transcript".to_string()];

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 100, 30), &state);
        let transcript_text = find_text(buffer, "padded transcript").unwrap();

        assert_eq!(transcript_text.0, layout.transcript.x + 2);
        assert_eq!(transcript_text.1, layout.transcript.y + 1);
        assert_eq!(buffer[transcript_text].bg, MATRIX_GREEN.background);
    }

    #[test]
    fn render_activity_tree_includes_compact_metadata_without_raw_detail_noise() {
        let mut state = MissionControlState::default();
        let mut metadata = ActivityMetadata::new("bash cargo test");
        metadata.detail = Some("bash preview: final output only".to_string());
        metadata.fields = vec![
            ("exit_code".to_string(), "101".to_string()),
            ("output_lines".to_string(), "12".to_string()),
            ("timed_out".to_string(), "false".to_string()),
        ];
        state.apply_activity_event(ActivityEvent::Started {
            id: ActivityId::new("tool-1"),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Failed,
            metadata,
        });

        let backend = TestBackend::new(120, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();
        let layout = layout_for(Rect::new(0, 0, 120, 20), &state);
        let rendered = rendered_text_in_area(buffer, layout.activity_tree);

        assert!(rendered.contains("bash cargo test · exit 101 · lines 12"));
        assert!(!rendered.contains("timed out false"));
        assert!(!rendered.contains("final output only"));
    }

    #[test]
    fn render_activity_status_kind_and_selection_styles() {
        let mut state = MissionControlState {
            focus_input: false,
            ..Default::default()
        };
        let cases = [
            ("queued-tool", ActivityStatus::Queued, ActivityKind::Tool),
            (
                "running-batch",
                ActivityStatus::Running,
                ActivityKind::SubagentBatch,
            ),
            (
                "success-task",
                ActivityStatus::Success,
                ActivityKind::SubagentTask,
            ),
            (
                "failed-assistant",
                ActivityStatus::Failed,
                ActivityKind::Assistant,
            ),
            (
                "canceled-diagnostic",
                ActivityStatus::Canceled,
                ActivityKind::Diagnostic,
            ),
        ];
        for (label, status, kind) in cases {
            state.apply_activity_event(ActivityEvent::Started {
                id: ActivityId::new(label),
                parent_id: None,
                kind,
                status,
                metadata: ActivityMetadata::new(label),
            });
        }
        state.selected = 2;

        let backend = TestBackend::new(100, 30);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let queued = find_text(buffer, "queued-tool").unwrap();
        assert_eq!(buffer[(queued.0 - 4, queued.1)].fg, MATRIX_GREEN.green_dim);
        assert_eq!(buffer[(queued.0 - 4, queued.1)].bg, MATRIX_GREEN.background);
        assert_eq!(
            buffer[(queued.0 - 2, queued.1)].fg,
            MATRIX_GREEN.green_bright
        );

        let running = find_text(buffer, "running-batch").unwrap();
        assert_eq!(
            buffer[(running.0 - 4, running.1)].fg,
            MATRIX_GREEN.green_bright
        );
        assert_eq!(
            buffer[(running.0 - 2, running.1)].fg,
            MATRIX_GREEN.cyan_mint
        );

        let selected = find_text(buffer, "success-task").unwrap();
        assert_eq!(buffer[selected].bg, MATRIX_GREEN.selection);
        assert_eq!(
            buffer[(selected.0 - 4, selected.1)].fg,
            MATRIX_GREEN.green_neon
        );
        assert_eq!(
            buffer[(selected.0 - 4, selected.1)].bg,
            MATRIX_GREEN.selection
        );
        assert_eq!(buffer[(selected.0 - 2, selected.1)].fg, MATRIX_GREEN.mint);

        let failed = find_text(buffer, "failed-assistant").unwrap();
        assert_eq!(
            buffer[(failed.0 - 4, failed.1)].fg,
            MATRIX_GREEN.lavender_cool
        );
        assert_eq!(buffer[(failed.0 - 4, failed.1)].bg, MATRIX_GREEN.error_bg);
        assert_eq!(buffer[(failed.0 - 2, failed.1)].fg, MATRIX_GREEN.green_neon);

        let canceled = find_text(buffer, "canceled-diagnostic").unwrap();
        assert_eq!(
            buffer[(canceled.0 - 4, canceled.1)].fg,
            MATRIX_GREEN.green_dim
        );
        assert_eq!(
            buffer[(canceled.0 - 2, canceled.1)].fg,
            MATRIX_GREEN.lavender_cool
        );
    }

    #[test]
    fn render_autocomplete_popup_uses_themed_background_and_selection() {
        let mut state = MissionControlState {
            input: "/".to_string(),
            prompt_cursor: 1,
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
        let backend = TestBackend::new(80, 20);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| draw(frame, &state)).unwrap();
        let buffer = terminal.backend().buffer();

        let title = find_text(buffer, "Slash commands").unwrap();
        assert_eq!(buffer[title].fg, MATRIX_GREEN.green_neon);
        assert_eq!(buffer[title].bg, MATRIX_GREEN.panel_alt);

        let selected = find_text(buffer, "/model").unwrap();
        assert_eq!(buffer[selected].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[selected].bg, MATRIX_GREEN.selection);

        let description = find_text(buffer, "show or change model").unwrap();
        assert_eq!(buffer[description].fg, MATRIX_GREEN.text);
        assert_eq!(buffer[description].bg, MATRIX_GREEN.selection);

        let unselected = find_text(buffer, "/login").unwrap();
        assert_eq!(buffer[unselected].fg, MATRIX_GREEN.green_bright);
        assert_eq!(buffer[unselected].bg, MATRIX_GREEN.panel_alt);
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
