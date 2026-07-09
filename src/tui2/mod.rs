use crate::{
    agent::AgentOutputSink,
    output::{ActivityEvent, ActivityId, ActivitySender, OutputEvent},
    tui::terminal::TerminalGuard,
    tui::{TerminalInputBridge, TuiEvent, TuiSessionConfig},
};
use anyhow::Result;
use crossbeam_channel::{Receiver, Sender, bounded};
use crossterm::event::{Event, KeyCode, KeyEventKind, MouseButton, MouseEvent, MouseEventKind};
use ratatui::{
    layout::{Constraint, Layout, Rect},
    style::{Color, Style},
    text::Line,
    widgets::Paragraph,
};
use ratatui_comfy_tabs::{
    TabDirection, TabNav, TabNavState, TabOrientation, TabWheelDirection, VerticalPosition,
    tab_border, vertical_label,
};
use ratatui_core::widgets::StatefulWidget;
use std::sync::Arc;

mod workspace;

use workspace::WorkspaceState;

pub(crate) fn run_tui(config: TuiSessionConfig) -> Result<()> {
    let _terminal = TerminalGuard::enter()?;
    let (sender, receiver) = bounded::<TuiEvent>(1024);
    let mut app = Tui2App::new(config, receiver);
    let _runtime_bridge = RuntimeBridge::new(sender);
    let input_events = TerminalInputBridge::spawn();
    let mut terminal =
        ratatui::Terminal::new(ratatui::backend::CrosstermBackend::new(std::io::stdout()))?;
    let mut dirty = true;

    loop {
        if app.drain_events() {
            dirty = true;
        }
        if dirty {
            terminal.draw(|frame| app.draw(frame))?;
            dirty = false;
        }

        crossbeam_channel::select! {
            recv(app.events) -> event => {
                match event {
                    Ok(event) => {
                        app.apply_event(event);
                        dirty = true;
                    }
                    Err(_) => return Ok(()),
                }
            }
            recv(input_events.receiver) -> event => {
                let Ok(event) = event else {
                    return Ok(());
                };
                match event {
                    Event::Key(key) if matches!(key.kind, KeyEventKind::Press | KeyEventKind::Repeat) => {
                        // Workspace tab handles its own keys first
                        if app.tab_state.selected == 0 && app.workspace.handle_key(key.code) {
                            dirty = true;
                            continue;
                        }
                        match key.code {
                            KeyCode::Char('q') | KeyCode::Esc => return Ok(()),
                            KeyCode::Tab => {
                                app.tab_state.select_direction_wrapping(TabDirection::Next, 2);
                                dirty = true;
                            }
                            KeyCode::BackTab => {
                                app.tab_state.select_direction_wrapping(TabDirection::Previous, 2);
                                dirty = true;
                            }
                            _ => {}
                        }
                    }
                    Event::Mouse(mouse) => {
                        app.handle_mouse(mouse);
                        dirty = true;
                    }
                    Event::Resize(_, _) => dirty = true,
                    _ => {}
                }
            }
        }
    }
}

struct Tui2App {
    events: Receiver<TuiEvent>,
    tab_state: TabNavState,
    tab_labels: Vec<String>,
    tab_hit_area: Rect,
    workspace: WorkspaceState,
}

impl Tui2App {
    fn new(config: TuiSessionConfig, events: Receiver<TuiEvent>) -> Self {
        let paths = config.config.paths.clone();
        // ShellState/provider/model/session wiring reserved for workspace content phase.
        let _ = (
            config.config,
            config.manager,
            config.active_session,
            config.cwd,
            config.instructions,
            config.discovered_skills,
            config.skills,
            config.commands,
        );
        Self {
            events,
            tab_state: TabNavState::default(),
            tab_labels: vec![vertical_label("Workspaces"), vertical_label("Nexus")],
            tab_hit_area: Rect::default(),
            workspace: WorkspaceState::new(paths),
        }
    }

    fn drain_events(&mut self) -> bool {
        let mut changed = false;
        while let Ok(event) = self.events.try_recv() {
            self.apply_event(event);
            changed = true;
        }
        changed
    }

    fn apply_event(&mut self, event: TuiEvent) {
        match event {
            TuiEvent::Output(_)
            | TuiEvent::Activity(_)
            | TuiEvent::Error(_)
            | TuiEvent::Done
            | TuiEvent::RunCanceled { .. }
            | TuiEvent::RunFinished { .. }
            | TuiEvent::SessionTitleUpdated { .. }
            | TuiEvent::ModelCatalog { .. }
            | TuiEvent::LoginInstructions(_)
            | TuiEvent::CompactionFinished { .. }
            | TuiEvent::LoginFinished { .. }
            | TuiEvent::UpdateCheck(_)
            | TuiEvent::StartupLoaded { .. }
            | TuiEvent::SessionPreviewLoaded { .. }
            | TuiEvent::SessionSwitchLoaded { .. }
            | TuiEvent::FooterGitBranchLoaded { .. }
            | TuiEvent::GitRefresh { .. }
            | TuiEvent::UsageLoaded { .. } => { /* drained; workspace content not built yet */ }
        }
    }

    fn handle_mouse(&mut self, mouse: MouseEvent) {
        let tab_refs: Vec<&str> = self.tab_labels.iter().map(String::as_str).collect();
        let nav = TabNav::new(&tab_refs, self.tab_state.selected)
            .orientation(TabOrientation::Vertical)
            .vertical_position(VerticalPosition::Left)
            .mouse_click(true)
            .mouse_wheel(true);
        match mouse.kind {
            MouseEventKind::Down(MouseButton::Left) => {
                self.tab_state
                    .handle_mouse_click(&nav, self.tab_hit_area, mouse.column, mouse.row);
            }
            MouseEventKind::ScrollDown => {
                self.tab_state.handle_mouse_wheel(
                    &nav,
                    self.tab_hit_area,
                    mouse.column,
                    mouse.row,
                    TabWheelDirection::Down,
                );
            }
            MouseEventKind::ScrollUp => {
                self.tab_state.handle_mouse_wheel(
                    &nav,
                    self.tab_hit_area,
                    mouse.column,
                    mouse.row,
                    TabWheelDirection::Up,
                );
            }
            _ => {}
        }
    }

    fn draw(&mut self, frame: &mut ratatui::Frame<'_>) {
        let area = frame.area();
        let app_bg = Color::Rgb(15, 15, 25);
        let bar_bg = Color::Rgb(25, 25, 45);
        let tab_border_color = Color::Rgb(50, 50, 80);

        frame.render_widget(Paragraph::new("").style(Style::default().bg(app_bg)), area);

        let [body_area, footer_area] =
            Layout::vertical([Constraint::Fill(1), Constraint::Length(1)]).areas(area);

        let tab_refs: Vec<&str> = self.tab_labels.iter().map(String::as_str).collect();
        let nav = TabNav::new(&tab_refs, self.tab_state.selected)
            .orientation(TabOrientation::Vertical)
            .vertical_position(VerticalPosition::Left)
            .style(Style::default().fg(Color::DarkGray).bg(app_bg))
            .highlight_style(Style::default().fg(Color::LightBlue).bg(app_bg))
            .border_style(Style::default().fg(tab_border_color).bg(app_bg))
            .border_set(tab_border::Rnd)
            .mouse_click(true)
            .mouse_wheel(true);
        let rail_width = nav.vertical_rail_width();
        let [tabs_area, content_area] =
            Layout::horizontal([Constraint::Length(rail_width), Constraint::Fill(1)])
                .areas(body_area);

        self.tab_hit_area = tabs_area;
        self.tab_state.ensure_selected_visible(&nav, tabs_area);
        StatefulWidget::render(nav, tabs_area, frame.buffer_mut(), &mut self.tab_state);

        match self.tab_state.selected {
            0 => self.workspace.render(content_area, frame.buffer_mut()),
            _ => {
                let content = Paragraph::new("Nexus — coming soon")
                    .style(Style::default().fg(Color::Gray).bg(app_bg));
                frame.render_widget(content, content_area);
            }
        }

        let footer = Paragraph::new(Line::from(
            " q/Esc exit | Tab next tab | Shift+Tab previous tab | click tabs",
        ))
        .style(Style::default().fg(Color::Gray).bg(bar_bg));
        frame.render_widget(footer, footer_area);
    }
}

struct RuntimeBridge {
    _sink: Tui2OutputSink,
}

impl RuntimeBridge {
    fn new(sender: Sender<TuiEvent>) -> Self {
        let activity_sender: ActivitySender = Arc::new({
            let sender = sender.clone();
            move |event| {
                let _ = sender.try_send(TuiEvent::Activity(event));
            }
        });
        Self {
            _sink: Tui2OutputSink::new(sender, activity_sender),
        }
    }
}

struct Tui2OutputSink {
    sender: Sender<TuiEvent>,
    activity_sender: ActivitySender,
}

impl Tui2OutputSink {
    fn new(sender: Sender<TuiEvent>, activity_sender: ActivitySender) -> Self {
        Self {
            sender,
            activity_sender,
        }
    }
}

impl AgentOutputSink for Tui2OutputSink {
    fn assistant_delta(&mut self, text: &str) -> Result<()> {
        self.output_event(OutputEvent::AssistantDelta {
            text: text.to_string(),
        })
    }

    fn output_event(&mut self, event: OutputEvent) -> Result<()> {
        self.sender
            .send(TuiEvent::Output(event))
            .map_err(|error| anyhow::anyhow!("tui2 event channel closed: {error}"))
    }

    fn activity_event(&mut self, event: ActivityEvent) -> Result<()> {
        self.sender
            .send(TuiEvent::Activity(event))
            .map_err(|error| anyhow::anyhow!("tui2 event channel closed: {error}"))
    }

    fn activity_sender(&self) -> Option<ActivitySender> {
        Some(self.activity_sender.clone())
    }

    fn current_parent_activity_id(&self) -> Option<ActivityId> {
        None
    }

    fn tool_block(&mut self, _block: &str) -> Result<()> {
        Ok(())
    }
}
