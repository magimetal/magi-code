use super::*;

#[derive(Debug, Default, PartialEq, Eq)]
struct MouseHandlingResult {
    changed: bool,
    copy: Option<String>,
}

impl std::ops::Not for MouseHandlingResult {
    type Output = bool;

    fn not(self) -> bool {
        !self.changed && self.copy.is_none()
    }
}

fn handle_mouse_event(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &mut state::MissionControlState,
) -> MouseHandlingResult {
    handle_mouse_event_with_scroll_rows(mouse, terminal_area, state, state::MOUSE_WHEEL_SCROLL_ROWS)
}

fn handle_mouse_event_with_scroll_rows(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &mut state::MissionControlState,
    scroll_rows: u16,
) -> MouseHandlingResult {
    let Some(command) = classify_mouse_event(mouse, terminal_area, state, scroll_rows) else {
        return MouseHandlingResult::default();
    };
    let (changed, copy) =
        crate::tui::controller::apply_display_command_for_test(command, state, &[]);
    MouseHandlingResult { changed, copy }
}

fn mouse(
    kind: crossterm::event::MouseEventKind,
    column: u16,
    row: u16,
) -> crossterm::event::MouseEvent {
    crossterm::event::MouseEvent {
        kind,
        column,
        row,
        modifiers: crossterm::event::KeyModifiers::NONE,
    }
}
fn mouse_with_modifiers(
    kind: crossterm::event::MouseEventKind,
    column: u16,
    row: u16,
    modifiers: crossterm::event::KeyModifiers,
) -> crossterm::event::MouseEvent {
    crossterm::event::MouseEvent {
        kind,
        column,
        row,
        modifiers,
    }
}

fn rendered_close_click(
    state: &state::MissionControlState,
    area: ratatui::layout::Rect,
) -> crossterm::event::MouseEvent {
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(
        area.right(),
        area.bottom(),
    ))
    .unwrap();
    terminal
        .draw(|frame| render::draw_in_area(frame, area, state))
        .unwrap();
    let buffer = terminal.backend().buffer();
    let search = render::top_modal_close_control_area(area, state).unwrap_or(area);
    let (column, row) = (search.y..search.bottom())
        .find_map(|y| {
            (search.x.max(1)..search.right().min(area.right().saturating_sub(1))).find_map(|x| {
                (buffer[(x, y)].symbol() == "X"
                    && buffer[(x - 1, y)].symbol() == "["
                    && buffer[(x + 1, y)].symbol() == "]")
                    .then_some((x, y))
            })
        })
        .expect("visible [X] close control");
    mouse(
        crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
        column,
        row,
    )
}
mod modals;
mod scroll;
mod selection;
mod subagents;
