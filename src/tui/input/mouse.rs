use super::clipboard;
use crate::tui::{
    git::GitRefreshReason,
    input, render,
    state::{self, RightColumnTab},
};
use std::{ops::Not, time::Instant};

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct MouseHandlingResult {
    pub(crate) changed: bool,
    pub(crate) copy: Option<String>,
    pub(crate) git_refresh: Option<GitRefreshReason>,
}

impl MouseHandlingResult {
    fn changed(changed: bool) -> Self {
        Self {
            changed,
            copy: None,
            git_refresh: None,
        }
    }

    fn copy(text: String) -> Self {
        Self {
            changed: true,
            copy: Some(text),
            git_refresh: None,
        }
    }
}

impl Not for MouseHandlingResult {
    type Output = bool;

    fn not(self) -> Self::Output {
        !self.changed && self.copy.is_none() && self.git_refresh.is_none()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct MouseScrollBatch {
    pub(crate) target: MouseScrollTarget,
    pub(crate) kind: crossterm::event::MouseEventKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MouseScrollTarget {
    SessionList,
    SessionPreview,
    SystemPrompt,
    Transcript,
    ActivityTree,
    GitFiles,
    Detail,
    GitDiff,
    Prompt,
    Help,
}

impl MouseScrollBatch {
    pub(crate) fn coalesces_with(self, other: Self) -> bool {
        self.target == other.target && self.kind == other.kind
    }
}

pub(crate) fn mouse_scroll_batch(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &state::MissionControlState,
) -> Option<MouseScrollBatch> {
    use crossterm::event::MouseEventKind;
    if !matches!(
        mouse.kind,
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    ) {
        return None;
    }

    if state.session_picker_visible() {
        if render::sessions_modal_list_area(terminal_area)
            .is_some_and(|area| point_in_rect(mouse.column, mouse.row, area))
        {
            return Some(MouseScrollBatch {
                target: MouseScrollTarget::SessionList,
                kind: mouse.kind,
            });
        }
        if render::sessions_modal_preview_area(terminal_area)
            .is_some_and(|area| point_in_rect(mouse.column, mouse.row, area))
        {
            return Some(MouseScrollBatch {
                target: MouseScrollTarget::SessionPreview,
                kind: mouse.kind,
            });
        }
        return None;
    }

    if state.system_prompt_modal_visible() {
        return render::system_prompt_text_area(terminal_area)
            .filter(|area| point_in_rect(mouse.column, mouse.row, *area))
            .map(|_| MouseScrollBatch {
                target: MouseScrollTarget::SystemPrompt,
                kind: mouse.kind,
            });
    }

    let layout = render::layout_for(terminal_area, state);
    let target = match layout.pane_at(mouse.column, mouse.row)? {
        render::TuiPane::Transcript => MouseScrollTarget::Transcript,
        render::TuiPane::ActivityTree if state.right_column_tab() == RightColumnTab::Git => {
            MouseScrollTarget::GitFiles
        }
        render::TuiPane::ActivityTree => MouseScrollTarget::ActivityTree,
        render::TuiPane::Detail if state.right_column_tab() == RightColumnTab::Git => {
            MouseScrollTarget::GitDiff
        }
        render::TuiPane::Detail => MouseScrollTarget::Detail,
        render::TuiPane::Prompt => MouseScrollTarget::Prompt,
        render::TuiPane::Help => MouseScrollTarget::Help,
        render::TuiPane::RightTabs | render::TuiPane::Status => return None,
    };
    Some(MouseScrollBatch {
        target,
        kind: mouse.kind,
    })
}

pub(crate) fn handle_mouse_event(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &mut state::MissionControlState,
) -> MouseHandlingResult {
    handle_mouse_event_with_scroll_rows(mouse, terminal_area, state, state::MOUSE_WHEEL_SCROLL_ROWS)
}

pub(crate) fn handle_mouse_event_with_scroll_rows(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &mut state::MissionControlState,
    scroll_rows: u16,
) -> MouseHandlingResult {
    use crossterm::event::{MouseButton, MouseEventKind};

    if state.session_picker_visible() {
        let changed = match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                if render::sessions_modal_list_area(terminal_area).is_some_and(|area| {
                    point_in_rect(mouse.column, mouse.row, area)
                        && match mouse.kind {
                            MouseEventKind::ScrollUp => {
                                state.session_picker_up(area.height as usize)
                            }
                            MouseEventKind::ScrollDown => {
                                state.session_picker_down(area.height as usize)
                            }
                            _ => false,
                        }
                }) {
                    true
                } else {
                    render::sessions_modal_preview_area(terminal_area).is_some_and(|area| {
                        point_in_rect(mouse.column, mouse.row, area)
                            && match mouse.kind {
                                MouseEventKind::ScrollUp => state.session_picker_preview_up_by(
                                    scroll_rows,
                                    area.height.max(1),
                                    area.width.max(1),
                                ),
                                MouseEventKind::ScrollDown => state.session_picker_preview_down_by(
                                    scroll_rows,
                                    area.height.max(1),
                                    area.width.max(1),
                                ),
                                _ => false,
                            }
                    })
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                render::sessions_modal_list_area(terminal_area).is_some_and(|area| {
                    point_in_rect(mouse.column, mouse.row, area)
                        && state.session_picker_select_visible_row(
                            (mouse.row - area.y) as usize,
                            area.height.max(1) as usize,
                        )
                })
            }
            _ => false,
        };
        return MouseHandlingResult::changed(changed);
    }

    if state.skills_modal_visible() {
        return MouseHandlingResult::changed(false);
    }

    if state.system_prompt_modal_visible()
        && matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        )
    {
        let changed = render::system_prompt_text_area(terminal_area).is_some_and(|area| {
            point_in_rect(mouse.column, mouse.row, area)
                && match mouse.kind {
                    MouseEventKind::ScrollUp => state.scroll_system_prompt_up_by(
                        scroll_rows,
                        area.height.max(1),
                        area.width.max(1),
                    ),
                    MouseEventKind::ScrollDown => state.scroll_system_prompt_down_by(
                        scroll_rows,
                        area.height.max(1),
                        area.width.max(1),
                    ),
                    _ => false,
                }
        });
        return MouseHandlingResult::changed(changed);
    }

    let layout = render::layout_for(terminal_area, state);
    let pane = layout.pane_at(mouse.column, mouse.row);

    match (pane, mouse.kind) {
        (Some(render::TuiPane::RightTabs), MouseEventKind::Down(MouseButton::Left)) => {
            let Some(tab) = layout
                .pane_area(render::TuiPane::RightTabs)
                .and_then(|area| render::right_tab_at_column(mouse.column, area, state))
            else {
                return MouseHandlingResult::changed(state.clear_selection());
            };
            let changed = state.clear_selection() | state.set_right_column_tab(tab);
            MouseHandlingResult {
                changed,
                copy: None,
                git_refresh: (tab == RightColumnTab::Git)
                    .then_some(GitRefreshReason::StatusAndSelectedDiff),
            }
        }
        (Some(render::TuiPane::Transcript), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Transcript).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Transcript, area);
                    state.scroll_transcript_up_by(
                        scroll_rows,
                        text_area.height,
                        text_area.width.max(1),
                    )
                },
            ))
        }
        (Some(render::TuiPane::Transcript), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Transcript).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Transcript, area);
                    state.scroll_transcript_down_by(
                        scroll_rows,
                        text_area.height,
                        text_area.width.max(1),
                    )
                },
            ))
        }
        (Some(render::TuiPane::ActivityTree), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(
                layout
                    .pane_area(render::TuiPane::ActivityTree)
                    .is_some_and(|area| {
                        let text_area =
                            render::content_text_area_for_pane(render::TuiPane::ActivityTree, area);
                        if state.right_column_tab() == RightColumnTab::Git {
                            state.scroll_git_files_up_by(scroll_rows, text_area.height)
                        } else {
                            state.scroll_activity_tree_up_by(scroll_rows, text_area.height)
                        }
                    }),
            )
        }
        (Some(render::TuiPane::ActivityTree), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(
                layout
                    .pane_area(render::TuiPane::ActivityTree)
                    .is_some_and(|area| {
                        let text_area =
                            render::content_text_area_for_pane(render::TuiPane::ActivityTree, area);
                        if state.right_column_tab() == RightColumnTab::Git {
                            state.scroll_git_files_down_by(scroll_rows, text_area.height)
                        } else {
                            state.scroll_activity_tree_down_by(scroll_rows, text_area.height)
                        }
                    }),
            )
        }
        (Some(render::TuiPane::ActivityTree), MouseEventKind::Down(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::ActivityTree)
            .and_then(|area| {
                text_cell(mouse.column, mouse.row, render::TuiPane::ActivityTree, area)
            })
            .map(|(row, _, text_area)| {
                if state.right_column_tab() == RightColumnTab::Git {
                    let selection_changed = state.clear_selection();
                    let focus_changed = !state.is_activity_tree_focused();
                    state.focus_activity_tree();
                    let selected = state.click_git_file_row(row, text_area.height.max(1));
                    MouseHandlingResult {
                        changed: selection_changed || focus_changed || selected,
                        copy: None,
                        git_refresh: selected.then_some(GitRefreshReason::SelectedDiffOnly),
                    }
                } else {
                    let selection_changed = state.clear_selection();
                    let focus_changed = !state.is_activity_tree_focused();
                    state.focus_activity_tree();
                    let activity_changed =
                        state.click_activity_tree_row(row, text_area.height.max(1));
                    MouseHandlingResult::changed(
                        selection_changed || focus_changed || activity_changed,
                    )
                }
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Detail), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Detail).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Detail, area);
                    if state.right_column_tab() == RightColumnTab::Git {
                        state.scroll_git_diff_up_by(
                            scroll_rows,
                            text_area.height,
                            text_area.width.max(1),
                        )
                    } else {
                        let visible_rows = state
                            .detail_body_viewport_rows(text_area.height, text_area.width.max(1));
                        state.scroll_detail_up_by(scroll_rows, visible_rows, text_area.width.max(1))
                    }
                },
            ))
        }
        (Some(render::TuiPane::Detail), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Detail).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Detail, area);
                    if state.right_column_tab() == RightColumnTab::Git {
                        state.scroll_git_diff_down_by(
                            scroll_rows,
                            text_area.height,
                            text_area.width.max(1),
                        )
                    } else {
                        let visible_rows = state
                            .detail_body_viewport_rows(text_area.height, text_area.width.max(1));
                        state.scroll_detail_down_by(
                            scroll_rows,
                            visible_rows,
                            text_area.width.max(1),
                        )
                    }
                },
            ))
        }
        (Some(render::TuiPane::Prompt), MouseEventKind::ScrollUp) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Prompt).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Prompt, area);
                    state.scroll_prompt_up_by(
                        scroll_rows,
                        text_area.height.max(1),
                        text_area.width.max(1),
                    )
                },
            ))
        }
        (Some(render::TuiPane::Prompt), MouseEventKind::ScrollDown) => {
            MouseHandlingResult::changed(layout.pane_area(render::TuiPane::Prompt).is_some_and(
                |area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Prompt, area);
                    state.scroll_prompt_down_by(
                        scroll_rows,
                        text_area.height.max(1),
                        text_area.width.max(1),
                    )
                },
            ))
        }
        (Some(render::TuiPane::Help), MouseEventKind::ScrollUp) => MouseHandlingResult::changed(
            layout.pane_area(render::TuiPane::Help).is_some_and(|area| {
                let text_area = render::content_text_area_for_pane(render::TuiPane::Help, area);
                let help_text = input::help_text();
                state.scroll_help_up_by(
                    scroll_rows,
                    text_area.height.max(1),
                    text_area.width.max(1),
                    &help_text,
                )
            }),
        ),
        (Some(render::TuiPane::Help), MouseEventKind::ScrollDown) => MouseHandlingResult::changed(
            layout.pane_area(render::TuiPane::Help).is_some_and(|area| {
                let text_area = render::content_text_area_for_pane(render::TuiPane::Help, area);
                let help_text = input::help_text();
                state.scroll_help_down_by(
                    scroll_rows,
                    text_area.height.max(1),
                    text_area.width.max(1),
                    &help_text,
                )
            }),
        ),
        (Some(render::TuiPane::Prompt), MouseEventKind::Down(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Prompt)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Prompt, area))
            .map(|(row, col, text_area)| {
                let pos = state.prompt_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                state.start_selection(render::TuiPane::Prompt, pos);
                MouseHandlingResult::changed(true)
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Transcript), MouseEventKind::Down(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Transcript)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Transcript, area))
            .map(|(row, col, text_area)| {
                if let Some(activity_id) = state.transcript_activity_button_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                ) {
                    let selection_changed = state.clear_selection();
                    let tab_changed = state.set_right_column_tab(RightColumnTab::Activity);
                    let focus_changed = !state.is_activity_tree_focused();
                    state.focus_activity_tree();
                    let activity_changed = state.select_activity_id(&activity_id);
                    if let Some(activity_rows) =
                        layout.pane_area(render::TuiPane::ActivityTree).map(|area| {
                            render::content_text_area_for_pane(render::TuiPane::ActivityTree, area)
                                .height
                                .max(1)
                        })
                    {
                        state.ensure_activity_selection_visible(activity_rows);
                    }
                    return MouseHandlingResult::changed(
                        selection_changed || tab_changed || focus_changed || activity_changed,
                    );
                }

                state
                    .transcript_text_position_for_cell(
                        row,
                        col,
                        text_area.height.max(1),
                        text_area.width.max(1),
                    )
                    .map(|pos| {
                        state.start_selection(render::TuiPane::Transcript, pos);
                        MouseHandlingResult::changed(true)
                    })
                    .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection()))
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Prompt), MouseEventKind::Drag(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Prompt)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Prompt, area))
            .map(|(row, col, text_area)| {
                let pos = state.prompt_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                MouseHandlingResult::changed(state.update_selection(render::TuiPane::Prompt, pos))
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Transcript), MouseEventKind::Drag(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Transcript)
            .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Transcript, area))
            .and_then(|(row, col, text_area)| {
                state.transcript_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                )
            })
            .map(|pos| {
                MouseHandlingResult::changed(
                    state.update_selection(render::TuiPane::Transcript, pos),
                )
            })
            .unwrap_or_else(|| MouseHandlingResult::changed(state.clear_selection())),
        (Some(render::TuiPane::Prompt), MouseEventKind::Up(MouseButton::Left)) => {
            let copy = state.finish_selection(render::TuiPane::Prompt);
            if let Some(text) = copy {
                MouseHandlingResult::copy(text)
            } else if let Some(area) = layout
                .pane_area(render::TuiPane::Prompt)
                .and_then(|area| text_cell(mouse.column, mouse.row, render::TuiPane::Prompt, area))
            {
                let (row, col, text_area) = area;
                let pos = state.prompt_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                state.move_prompt_cursor_to(
                    pos.byte,
                    text_area.height.max(1),
                    text_area.width.max(1),
                );
                MouseHandlingResult::changed(true)
            } else {
                MouseHandlingResult::changed(false)
            }
        }
        (Some(render::TuiPane::Transcript), MouseEventKind::Up(MouseButton::Left)) => state
            .finish_selection(render::TuiPane::Transcript)
            .map(MouseHandlingResult::copy)
            .unwrap_or_else(|| MouseHandlingResult::changed(false)),
        (_, MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)) => {
            MouseHandlingResult::changed(state.clear_selection())
        }
        _ => MouseHandlingResult::changed(false),
    }
}

pub(crate) fn apply_copy_request(
    text: &str,
    state: &mut state::MissionControlState,
    clipboard: &mut impl clipboard::ClipboardWriter,
    now: Instant,
) -> bool {
    if text.is_empty() {
        return false;
    }
    if clipboard.copy(text).is_ok() {
        state.show_copy_success_toast(now);
    } else {
        state.show_copy_failure_toast(now);
    }
    true
}

fn point_in_rect(column: u16, row: u16, area: ratatui::layout::Rect) -> bool {
    column >= area.x
        && row >= area.y
        && column < area.x.saturating_add(area.width)
        && row < area.y.saturating_add(area.height)
}

fn text_cell(
    column: u16,
    row: u16,
    pane: render::TuiPane,
    pane_area: ratatui::layout::Rect,
) -> Option<(u16, u16, ratatui::layout::Rect)> {
    let text_area = render::content_text_area_for_pane(pane, pane_area);
    if column < text_area.x
        || row < text_area.y
        || column >= text_area.x.saturating_add(text_area.width)
        || row >= text_area.y.saturating_add(text_area.height)
    {
        return None;
    }
    Some((row - text_area.y, column - text_area.x, text_area))
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeClipboard {
        result: anyhow::Result<()>,
        calls: usize,
    }

    impl clipboard::ClipboardWriter for FakeClipboard {
        fn copy(&mut self, _text: &str) -> anyhow::Result<()> {
            self.calls += 1;
            self.result
                .as_ref()
                .map(|_| ())
                .map_err(|error| anyhow::anyhow!(error.to_string()))
        }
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

    #[test]
    fn mouse_scroll_batch_classifies_same_target_batches_and_excludes_clicks() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let state = state::MissionControlState::default();

        let first = mouse(crossterm::event::MouseEventKind::ScrollUp, 1, 4);
        let second = mouse(crossterm::event::MouseEventKind::ScrollUp, 1, 5);
        let click = mouse(
            crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
            1,
            4,
        );
        let other_direction = mouse(crossterm::event::MouseEventKind::ScrollDown, 1, 4);
        let detail = mouse(crossterm::event::MouseEventKind::ScrollUp, 61, 18);

        let first_batch = mouse_scroll_batch(first, area, &state).expect("scroll batch");
        assert!(
            first_batch
                .coalesces_with(mouse_scroll_batch(second, area, &state).expect("same target"))
        );
        assert!(!first_batch.coalesces_with(
            mouse_scroll_batch(other_direction, area, &state).expect("direction differs")
        ));
        assert!(
            !first_batch
                .coalesces_with(mouse_scroll_batch(detail, area, &state).expect("target differs"))
        );
        assert_eq!(mouse_scroll_batch(click, area, &state), None);
    }

    #[test]
    fn batched_mouse_scroll_applies_row_delta_and_clamps_detail_scroll() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState::default();
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: crate::output::ActivityId::new("tool-1"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("long detail"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Delta {
            id: crate::output::ActivityId::new("tool-1"),
            preview: (0..40)
                .map(|line| format!("detail line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        });

        let layout = render::layout_for(area, &state);
        let detail = layout.pane_area(render::TuiPane::Detail).unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Detail, detail);
        let rows = state::MOUSE_WHEEL_SCROLL_ROWS * 3;
        assert!(handle_mouse_event_with_scroll_rows(
            mouse(crossterm::event::MouseEventKind::ScrollDown, text.x, text.y,),
            area,
            &mut state,
            rows,
        ));
        assert_eq!(state.detail_scroll, usize::from(rows));

        let body_rows = state.detail_body_viewport_rows(text.height, text.width.max(1));
        let full_pane_overflow = state.detail_scroll_overflow(text.height, text.width.max(1));
        let overflow = state.detail_scroll_overflow(body_rows, text.width.max(1));
        assert!(overflow > full_pane_overflow);
        assert!(handle_mouse_event_with_scroll_rows(
            mouse(crossterm::event::MouseEventKind::ScrollDown, text.x, text.y,),
            area,
            &mut state,
            u16::MAX,
        ));
        assert_eq!(state.detail_scroll, overflow);
    }

    #[test]
    fn system_prompt_modal_mouse_wheel_scrolls_content_and_blocks_fallthrough() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState::default();
        for line in 0..30 {
            state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
                text: format!("transcript line {line}"),
            });
        }
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: crate::output::ActivityId::new("tool-1"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("long detail"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Delta {
            id: crate::output::ActivityId::new("tool-1"),
            preview: (0..20)
                .map(|line| format!("detail line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        });
        state.input = "x".repeat(1000);
        state.open_system_prompt_modal(
            (0..40)
                .map(|line| format!("system prompt line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let modal_content = render::system_prompt_text_area(area).unwrap();

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: modal_content.x + modal_content.width / 2,
                row: modal_content.y + modal_content.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
            state::MOUSE_WHEEL_SCROLL_ROWS
        );
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.prompt_scroll, 0);
        assert_eq!(state.activity_scroll, 0);
        assert_eq!(state.detail_scroll, 0);
        assert_eq!(state.help_scroll, 0);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: modal_content.x + modal_content.width / 2,
                row: modal_content.y + modal_content.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
            0
        );

        let before = (
            state.transcript_scroll,
            state.prompt_scroll,
            state.activity_scroll,
            state.detail_scroll,
            state.help_scroll,
            state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
        );
        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            before,
            (
                state.transcript_scroll,
                state.prompt_scroll,
                state.activity_scroll,
                state.detail_scroll,
                state.help_scroll,
                state.system_prompt_render_scroll(modal_content.height, modal_content.width.max(1)),
            )
        );
    }

    #[test]
    fn mouse_wheel_scrolls_hovered_scrollable_pane() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState::default();
        for line in 0..30 {
            state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
                text: format!("line {line}"),
            });
        }
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: crate::output::ActivityId::new("tool-1"),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("long detail"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Delta {
            id: crate::output::ActivityId::new("tool-1"),
            preview: (0..20)
                .map(|line| format!("detail line {line}"))
                .collect::<Vec<_>>()
                .join("\n"),
        });

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 61,
                row: 18,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.detail_scroll,
            usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
        );

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 61,
                row: 18,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.detail_scroll, 0);
        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 61,
                row: 18,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));

        for index in 0..20 {
            state.apply_activity_event(crate::output::ActivityEvent::Started {
                id: crate::output::ActivityId::new(format!("tree-{index}")),
                parent_id: None,
                kind: crate::output::ActivityKind::Tool,
                status: crate::output::ActivityStatus::Running,
                metadata: crate::output::ActivityMetadata::new(format!("tree item {index}")),
            });
        }
        state.selected = 0;
        let selected_before = state.selected_activity_id();
        let detail_before = state.selected_activity_text();
        state.activity_scroll = 0;
        state.detail_scroll = 2;
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 61,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.activity_scroll,
            usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
        );
        assert_eq!(state.selected, 0);
        assert_eq!(state.selected_activity_id(), selected_before);
        assert_eq!(state.selected_activity_text(), detail_before);
        assert_eq!(state.detail_scroll, 2);
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 61,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.activity_scroll, 0);
        assert_eq!(state.selected, 0);
        assert_eq!(state.detail_scroll, 2);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: 1,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.transcript_scroll,
            usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
        );

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.transcript_scroll, 0);
        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 4,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));

        state.input = "x".repeat(1000);
        state.prompt_cursor = 0;
        let layout = render::layout_for(area, &state);
        let prompt = layout.pane_area(render::TuiPane::Prompt).unwrap();
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: prompt.x + 1,
                row: prompt.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.prompt_scroll,
            usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
        );
        assert_eq!(state.prompt_cursor, 0);
        assert_eq!(state.detail_scroll, 2);
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: prompt.x + 1,
                row: prompt.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.prompt_scroll, 0);

        state.show_help = true;
        let help = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Help)
            .unwrap();
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: help.x + help.width / 2,
                row: help.y + help.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(
            state.help_scroll,
            usize::from(state::MOUSE_WHEEL_SCROLL_ROWS)
        );
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 0);
        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: help.x + help.width / 2,
                row: help.y + help.height / 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.help_scroll, 0);

        assert!(!handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 99,
                row: 29,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
    }

    #[test]
    fn mouse_click_switches_right_column_tabs() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState::default();
        let tabs = render::layout_for(area, &state)
            .pane_area(render::TuiPane::RightTabs)
            .unwrap();

        let activity_label = "[Tab] Activity 0";
        let git_label = "[Tab] Git 0";
        let start = tabs.x
            + tabs
                .width
                .saturating_sub((activity_label.len() + 1 + git_label.len()) as u16);

        let git = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: start + activity_label.len() as u16 + 1,
                row: tabs.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(state.right_column_tab(), RightColumnTab::Git);
        assert_eq!(
            git.git_refresh,
            Some(GitRefreshReason::StatusAndSelectedDiff)
        );

        let activity = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: start,
                row: tabs.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(state.right_column_tab(), RightColumnTab::Activity);
        assert_eq!(activity.git_refresh, None);
    }

    #[test]
    fn git_file_click_selects_visible_row_and_refreshes_diff() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState::default();
        state.set_right_column_tab(RightColumnTab::Git);
        state.replace_git_status(
            state::GitPaneStatus::Ready,
            vec![
                state::GitChangedFile {
                    status: "M".into(),
                    path: "a".into(),
                    staged: false,
                    unstaged: true,
                    untracked: false,
                },
                state::GitChangedFile {
                    status: "M".into(),
                    path: "b".into(),
                    staged: false,
                    unstaged: true,
                    untracked: false,
                },
            ],
        );
        let list = render::layout_for(area, &state)
            .pane_area(render::TuiPane::ActivityTree)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::ActivityTree, list);

        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );

        assert_eq!(state.git_pane.selected, 1);
        assert_eq!(result.git_refresh, Some(GitRefreshReason::SelectedDiffOnly));
    }

    #[test]
    fn mouse_activity_tree_click_selects_and_second_click_toggles() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        let parent = crate::output::ActivityId::new("parent");
        let child = crate::output::ActivityId::new("child");
        let sibling = crate::output::ActivityId::new("sibling");
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: parent.clone(),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("parent item"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: child,
            parent_id: Some(parent.clone()),
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("child item"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: sibling.clone(),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("sibling item"),
        });

        let tree = render::layout_for(area, &state)
            .pane_area(render::TuiPane::ActivityTree)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::ActivityTree, tree);

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y + 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert!(state.is_activity_tree_focused());
        assert_eq!(state.selected_activity_id(), Some(sibling.clone()));
        assert!(state.expanded.contains(&parent));

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.selected_activity_id(), Some(parent.clone()));
        assert!(state.expanded.contains(&parent));

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.selected_activity_id(), Some(parent.clone()));
        assert!(!state.expanded.contains(&parent));

        assert!(handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        ));
        assert_eq!(state.selected_activity_id(), Some(parent.clone()));
        assert!(state.expanded.contains(&parent));
    }

    #[test]
    fn mouse_transcript_activity_button_selects_activity_and_focuses_tree() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let target = crate::output::ActivityId::new("call_read");
        let sibling = crate::output::ActivityId::new("call_bash");
        let mut state = state::MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            right_column_tab: RightColumnTab::Git,
            ..Default::default()
        };
        state.transcript.push("tool: ✓ read • done".to_string());
        state.transcript_activity_links.insert(
            0,
            state::TranscriptActivityLink {
                activity_id: target.clone(),
                tool_name: "read".to_string(),
            },
        );
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: target.clone(),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Success,
            metadata: crate::output::ActivityMetadata::new("read src/lib.rs"),
        });
        state.apply_activity_event(crate::output::ActivityEvent::Started {
            id: sibling.clone(),
            parent_id: None,
            kind: crate::output::ActivityKind::Tool,
            status: crate::output::ActivityStatus::Running,
            metadata: crate::output::ActivityMetadata::new("bash cargo check"),
        });
        state.invalidate_transcript_cache();
        assert_eq!(state.selected_activity_id(), Some(sibling));

        let transcript = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Transcript)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);
        let lines = state.cached_transcript_lines(text.width.max(1));
        let (row, col) = lines
            .iter()
            .enumerate()
            .find_map(|(row, line)| {
                let text = line
                    .spans
                    .iter()
                    .map(|span| span.content.as_ref())
                    .collect::<String>();
                text.find("[view-activity]").map(|byte_col| {
                    (
                        row as u16,
                        unicode_width::UnicodeWidthStr::width(&text[..byte_col]) as u16,
                    )
                })
            })
            .expect("activity button rendered");
        assert!(
            col > text.width / 2,
            "activity button should be right-aligned: col={col}"
        );
        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x + col,
                row: text.y + row,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );

        assert!(result.changed);
        assert_eq!(state.right_column_tab(), RightColumnTab::Activity);
        assert!(state.is_activity_tree_focused());
        assert_eq!(state.selected_activity_id(), Some(target));
        assert!(state.selection.is_none());
    }

    #[test]
    fn mouse_transcript_click_without_activity_button_keeps_selection_behavior() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState {
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            transcript: vec!["tool: ✓ read • done".to_string()],
            ..Default::default()
        };
        let transcript = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Transcript)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);
        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x + 4,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );

        assert!(result.changed);
        assert!(!state.is_activity_tree_focused());
        assert!(state.selection.is_some());
    }

    #[test]
    fn mouse_prompt_drag_returns_copy_and_up_without_down_does_not() {
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let mut state = state::MissionControlState {
            input: "hello world".to_string(),
            focus_pane: crate::tui::state::TuiFocusPane::Prompt,
            ..Default::default()
        };
        let prompt = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Prompt)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Prompt, prompt);

        let no_down = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 1,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(no_down.copy, None);
        assert_eq!(state.prompt_cursor, 1);

        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                column: text.x + 6,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        let copied = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 6,
                row: text.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(copied.copy.as_deref(), Some("hello"));
        assert!(state.selection.is_none());
    }

    #[test]
    fn copy_request_updates_toast_for_success_failure_and_empty() {
        let now = Instant::now();
        let mut state = state::MissionControlState::default();
        let mut ok = FakeClipboard {
            result: Ok(()),
            calls: 0,
        };
        assert!(apply_copy_request("text", &mut state, &mut ok, now));
        assert_eq!(ok.calls, 1);
        assert_eq!(state.toast.as_ref().unwrap().message, "Copied to clipboard");

        let mut failed = FakeClipboard {
            result: Err(anyhow::anyhow!("no clipboard")),
            calls: 0,
        };
        assert!(apply_copy_request("text", &mut state, &mut failed, now));
        assert_eq!(failed.calls, 1);
        assert_eq!(
            state.toast.as_ref().unwrap().message,
            "Clipboard copy failed"
        );

        assert!(!apply_copy_request("", &mut state, &mut failed, now));
        assert_eq!(failed.calls, 1);
    }

    #[test]
    fn mouse_transcript_drag_copies_visible_text_without_soft_wrap_newline() {
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        let mut state = state::MissionControlState::default();
        state.apply_output_event(&crate::output::OutputEvent::UserPrompt {
            text: "abcdef ghij".to_string(),
        });
        let transcript = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Transcript)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);

        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x + 2,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                column: text.x + 8,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        let copied = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 8,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert_eq!(copied.copy.as_deref(), Some("abcdef"));
    }

    #[test]
    fn mouse_transcript_word_wrap_selection_keeps_spaces_and_no_soft_newline() {
        let area = ratatui::layout::Rect::new(0, 0, 32, 40);
        let mut state = state::MissionControlState {
            transcript: vec!["assistant: alpha beta supercalifragilistic".to_string()],
            ..Default::default()
        };
        let transcript = render::layout_for(area, &state)
            .pane_area(render::TuiPane::Transcript)
            .unwrap();
        let text = render::content_text_area_for_pane(render::TuiPane::Transcript, transcript);
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left),
                column: text.x + 2,
                row: text.y + 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Drag(crossterm::event::MouseButton::Left),
                column: text.x + 4,
                row: text.y + 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        let copied = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::Up(crossterm::event::MouseButton::Left),
                column: text.x + 4,
                row: text.y + 2,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );

        assert_eq!(copied.copy.as_deref(), Some("alpha beta supe"));
    }

    #[test]
    fn session_picker_mouse_wheel_scrolls_list_and_blocks_fallthrough() {
        let mut state = state::MissionControlState {
            transcript: vec!["hello\nworld\nagain".to_string()],
            ..Default::default()
        };
        state.open_session_picker(
            (0..4)
                .map(|index| state::SessionPickerRow {
                    id: format!("session-{index}"),
                    label: format!("session-{index}"),
                    is_current: false,
                    preview: None,
                })
                .collect(),
            2,
        );
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        let list = render::sessions_modal_list_area(area).unwrap();
        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: list.x,
                row: list.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert!(result.changed);
        assert_eq!(state.modals.session_picker.as_ref().unwrap().selected, 1);
        assert_eq!(state.transcript_scroll, 0);
    }

    #[test]
    fn session_picker_mouse_wheel_at_bounds_is_bounded() {
        let mut state = state::MissionControlState {
            transcript: vec!["hello\nworld\nagain".to_string()],
            activity_scroll: 4,
            detail_scroll: 5,
            help_scroll: 6,
            ..Default::default()
        };
        state.open_session_picker(
            (0..3)
                .map(|index| state::SessionPickerRow {
                    id: format!("session-{index}"),
                    label: format!("session-{index}"),
                    is_current: false,
                    preview: None,
                })
                .collect(),
            2,
        );
        let area = ratatui::layout::Rect::new(0, 0, 80, 24);
        let list = render::sessions_modal_list_area(area).unwrap();

        let at_top = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollUp,
                column: list.x,
                row: list.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );
        assert!(!at_top.changed);
        assert_eq!(state.modals.session_picker.as_ref().unwrap().selected, 0);
        assert_eq!(state.modals.session_picker.as_ref().unwrap().scroll, 0);
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 4);
        assert_eq!(state.detail_scroll, 5);
        assert_eq!(state.help_scroll, 6);

        for _ in 0..4 {
            let _ = handle_mouse_event(
                crossterm::event::MouseEvent {
                    kind: crossterm::event::MouseEventKind::ScrollDown,
                    column: list.x,
                    row: list.y,
                    modifiers: crossterm::event::KeyModifiers::NONE,
                },
                area,
                &mut state,
            );
        }
        let picker = state.modals.session_picker.as_ref().unwrap();
        assert_eq!(picker.selected, 2);
        assert_eq!(picker.scroll, 0);
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 4);
        assert_eq!(state.detail_scroll, 5);
        assert_eq!(state.help_scroll, 6);
    }

    #[test]
    fn session_picker_preview_mouse_wheel_scrolls_preview_and_blocks_fallthrough() {
        let mut state = state::MissionControlState {
            transcript: vec!["hello\nworld\nagain".to_string()],
            ..Default::default()
        };
        state.open_session_picker(
            vec![state::SessionPickerRow {
                id: "session-a".to_string(),
                label: "session-a".to_string(),
                is_current: false,
                preview: None,
            }],
            2,
        );
        state.set_session_preview(
            "session-a",
            state::SessionPreviewState::Ready(state::SessionPreview {
                first: state::PreviewMessage {
                    role: "user",
                    text: (0..40)
                        .map(|index| format!("preview line {index}"))
                        .collect::<Vec<_>>()
                        .join("\n"),
                },
                most_recent: None,
            }),
        );
        let area = ratatui::layout::Rect::new(0, 0, 100, 30);
        let preview = render::sessions_modal_preview_area(area).unwrap();
        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: preview.x,
                row: preview.y,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            area,
            &mut state,
        );

        assert!(result.changed);
        let picker = state.modals.session_picker.as_ref().unwrap();
        assert_eq!(picker.selected, 0);
        assert!(picker.preview_scroll > 0);
        assert_eq!(state.transcript_scroll, 0);
        assert_eq!(state.activity_scroll, 0);
        assert_eq!(state.detail_scroll, 0);
        assert_eq!(state.help_scroll, 0);
    }

    #[test]
    fn skills_modal_mouse_blocks_fallthrough() {
        let mut state = state::MissionControlState {
            transcript: vec!["hello\nworld\nagain".to_string()],
            ..Default::default()
        };
        state.open_skills_modal(
            vec![state::SkillToggleRow {
                name: "review".to_string(),
                enabled: true,
            }],
            input::DEFAULT_PICKER_VISIBLE_ROWS as usize,
        );
        let result = handle_mouse_event(
            crossterm::event::MouseEvent {
                kind: crossterm::event::MouseEventKind::ScrollDown,
                column: 1,
                row: 1,
                modifiers: crossterm::event::KeyModifiers::NONE,
            },
            ratatui::layout::Rect::new(0, 0, 80, 24),
            &mut state,
        );
        assert!(!result.changed);
        assert_eq!(state.transcript_scroll, 0);
    }
}
