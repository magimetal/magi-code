use crate::tui::{input, render, state};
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
    RewindModal,
    Usage,
    SubagentViewer,
    Transcript,
    Diff(usize),
    ReleaseNotes,
    ActivityTree,
    Detail,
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
    let top_modal = state.top_modal();
    if matches!(
        top_modal,
        Some(state::ModalKind::ThemePicker | state::ModalKind::Settings)
    ) {
        return None;
    }
    if top_modal.is_none()
        && state.diff.dialog.is_none()
        && state.right_column_tab == state::RightColumnTab::Diff
    {
        let layout = render::layout_for(terminal_area, state);
        if let Some(kind) = normalized_diff_scroll_kind(mouse)
            && let Some(pane) = crate::tui::diff::mouse_pane(mouse, layout.transcript)
        {
            return Some(MouseScrollBatch {
                target: MouseScrollTarget::Diff(pane),
                kind,
            });
        }
    }
    use crossterm::event::MouseEventKind;
    if !matches!(
        mouse.kind,
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    ) {
        return None;
    }
    if crate::tui::release_notes::mouse_scroll_hit(mouse, state) {
        return Some(MouseScrollBatch {
            target: MouseScrollTarget::ReleaseNotes,
            kind: mouse.kind,
        });
    }

    if state.header_modal_visible() {
        let layout = render::layout_for(terminal_area, state);
        if state.modals.header_modals_pinned
            && layout.pane_at(mouse.column, mouse.row) == Some(render::TuiPane::Transcript)
        {
            return Some(MouseScrollBatch {
                target: MouseScrollTarget::Transcript,
                kind: mouse.kind,
            });
        }
        return layout
            .activity_tree
            .map(|area| render::content_text_area_for_pane(render::TuiPane::ActivityTree, area))
            .filter(|area| area.contains((mouse.column, mouse.row).into()))
            .map(|_| MouseScrollBatch {
                target: MouseScrollTarget::ActivityTree,
                kind: mouse.kind,
            });
    }
    if top_modal == Some(state::ModalKind::ActivityDetail) {
        return render::activity_detail_modal_area(terminal_area)
            .contains((mouse.column, mouse.row).into())
            .then_some(MouseScrollBatch {
                target: MouseScrollTarget::Detail,
                kind: mouse.kind,
            });
    }
    if top_modal == Some(state::ModalKind::SubagentViewer) {
        return render::subagent_viewer_timeline_area(terminal_area)
            .filter(|area| point_in_rect(mouse.column, mouse.row, *area))
            .map(|_| MouseScrollBatch {
                target: MouseScrollTarget::SubagentViewer,
                kind: mouse.kind,
            });
    }

    if top_modal == Some(state::ModalKind::SessionPicker) {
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

    if top_modal == Some(state::ModalKind::SystemPrompt) {
        return render::system_prompt_text_area(terminal_area)
            .filter(|area| area.contains((mouse.column, mouse.row).into()))
            .map(|_| MouseScrollBatch {
                target: MouseScrollTarget::SystemPrompt,
                kind: mouse.kind,
            });
    }

    if top_modal == Some(state::ModalKind::Rewind) {
        return render::rewind_modal_text_area(terminal_area)
            .filter(|area| area.contains((mouse.column, mouse.row).into()))
            .map(|_| MouseScrollBatch {
                target: MouseScrollTarget::RewindModal,
                kind: mouse.kind,
            });
    }

    if top_modal == Some(state::ModalKind::Usage) {
        return render::usage_modal_text_area(terminal_area)
            .filter(|area| area.contains((mouse.column, mouse.row).into()))
            .map(|_| MouseScrollBatch {
                target: MouseScrollTarget::Usage,
                kind: mouse.kind,
            });
    }

    if top_modal.is_some() {
        return None;
    }

    let layout = render::layout_for(terminal_area, state);
    let target = match layout.pane_at(mouse.column, mouse.row)? {
        render::TuiPane::Transcript => MouseScrollTarget::Transcript,
        render::TuiPane::Help => MouseScrollTarget::Help,
        // Header panes exist only while a header modal is open, which returns above.
        render::TuiPane::Workspaces
        | render::TuiPane::ActivityTree
        | render::TuiPane::Detail
        | render::TuiPane::Summary
        | render::TuiPane::RightColumnRail
        | render::TuiPane::Prompt => return None,
    };
    Some(MouseScrollBatch {
        target,
        kind: mouse.kind,
    })
}

pub(crate) fn classify_mouse_input(
    mouse: crossterm::event::MouseEvent,
    area: ratatui::layout::Rect,
    state: &state::MissionControlState,
    scroll_rows: u16,
) -> input::InputCommand {
    if state.header_modal_visible() {
        let layout = render::layout_for(area, state);
        if let Some(modal) = layout.header_modal_at(mouse.column, mouse.row)
            && let Some(area) = layout.header_modal_area(modal)
            && crate::tui::modal_container::close_control_clicked(
                mouse,
                render::header_modal_close_control_area(area, modal),
            )
        {
            return input::InputCommand::display(match modal {
                state::ModalKind::Workspaces => input::DisplayCommand::ToggleWorkspacesModal,
                state::ModalKind::Summary => input::DisplayCommand::ToggleSummaryModal,
                state::ModalKind::ActivityTree => input::DisplayCommand::ToggleActivityTreeModal,
                _ => input::DisplayCommand::ToggleSessionFilesModal,
            });
        }
    }
    let control = if mouse.kind
        != crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left)
    {
        None
    } else if state.top_modal().is_some() {
        render::top_modal_close_control_area(area, state)
    } else if state.diff.dialog.is_some() {
        crate::tui::modal_container::close_control_area(
            crate::tui::diff::dialog_area(area),
            (!state.diff.saving).then_some("[Esc] close"),
        )
    } else {
        render::layout_for(area, state).help.and_then(|area| {
            crate::tui::modal_container::close_control_area(area, Some("[Esc] close"))
        })
    };
    if crate::tui::modal_container::close_control_clicked(mouse, control) {
        if state.top_modal().is_none() && state.diff.dialog.is_none() {
            return input::InputCommand::display(input::DisplayCommand::Focus(
                input::FocusCommand::ToggleHelp,
            ));
        }
        return input::classify_key_with_all_viewports(
            crossterm::event::KeyEvent::new(
                crossterm::event::KeyCode::Esc,
                crossterm::event::KeyModifiers::NONE,
            ),
            state,
            input::KeyViewports::default(),
            &[],
        );
    }
    if state.top_modal() == Some(state::ModalKind::Settings) {
        return input::InputCommand::action(input::InputAction::SettingsEditorMouse(mouse, area));
    }
    if state.top_modal() == Some(state::ModalKind::ConnectProvider)
        && state
            .modals
            .connect_provider
            .as_ref()
            .is_some_and(|connect| {
                connect.stage == state::ConnectProviderStage::OAuth && !connect.url.is_empty()
            })
        && mouse.kind == crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left)
        && let Some([open, copy]) = render::connect_provider_oauth_button_areas(area)
    {
        let point = (mouse.column, mouse.row).into();
        if open.contains(point) {
            return input::InputCommand::action(input::InputAction::OpenOAuthUrl);
        }
        if copy.contains(point) {
            return input::InputCommand::action(input::InputAction::CopyOAuthUrl);
        }
    }
    if state.top_modal() == Some(state::ModalKind::Skills)
        && mouse.kind == crossterm::event::MouseEventKind::Down(crossterm::event::MouseButton::Left)
        && let Some((name, enabled)) = render::skill_row_at(area, state, mouse.column, mouse.row)
    {
        return input::InputCommand::action(input::InputAction::SetSkillEnabled { name, enabled });
    }

    if state.header_modal_visible()
        && render::layout_for(area, state).header_modal_at(mouse.column, mouse.row)
            == Some(state::ModalKind::Workspaces)
    {
        return input::InputCommand::action(input::InputAction::WorkspaceMouse(mouse, area));
    }
    classify_mouse_event(mouse, area, state, scroll_rows)
        .map(input::InputCommand::display)
        .unwrap_or(input::InputCommand::None)
}

pub(crate) fn classify_mouse_event(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &state::MissionControlState,
    scroll_rows: u16,
) -> Option<input::DisplayCommand> {
    use crossterm::event::{MouseButton, MouseEventKind};

    if crate::tui::release_notes::mouse_scroll_hit(mouse, state) {
        return Some(input::DisplayCommand::Scroll(input::ScrollCommand {
            target: input::ScrollTarget::ReleaseNotes,
            down: mouse.kind == MouseEventKind::ScrollDown,
            rows: scroll_rows,
            visible_rows: state.release_notes_viewport.get().1,
            wrap_width: state.release_notes_viewport.get().0,
        }));
    }

    let top_modal = state.top_modal();
    let layout = render::layout_for(terminal_area, state);
    if state.can_switch_main_tabs()
        && !state.show_help
        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
        && let Some(tab) = layout.right_column_tab_at(mouse.column, mouse.row)
    {
        return Some(input::DisplayCommand::Focus(
            input::FocusCommand::RightColumnTab(tab),
        ));
    }
    if (matches!(
        top_modal,
        Some(
            state::ModalKind::Workspaces
                | state::ModalKind::Summary
                | state::ModalKind::ActivityTree
                | state::ModalKind::SessionFiles
        )
    ) || (top_modal.is_none() && !state.show_help && state.diff.dialog.is_none()))
        && mouse.kind == MouseEventKind::Down(MouseButton::Left)
    {
        if render::header_pin_toggle_area(layout.header, state)
            .is_some_and(|area| area.contains((mouse.column, mouse.row).into()))
        {
            return Some(input::DisplayCommand::ToggleHeaderModalsPinned);
        }
        for (area, command) in render::header_toggle_areas(layout.header, state)
            .into_iter()
            .zip([
                input::DisplayCommand::ToggleWorkspacesModal,
                input::DisplayCommand::ToggleActivityTreeModal,
                input::DisplayCommand::ToggleSessionFilesModal,
                input::DisplayCommand::ToggleSummaryModal,
            ])
        {
            if area.is_some_and(|area| area.contains((mouse.column, mouse.row).into())) {
                return Some(command);
            }
        }
    }
    // Header overlays share mouse input by geometry, not keyboard focus.
    let top_modal = if state.header_modal_visible() {
        if layout.pane_at(mouse.column, mouse.row) == Some(render::TuiPane::Prompt)
            || (state.modals.header_modals_pinned
                && layout.pane_at(mouse.column, mouse.row) == Some(render::TuiPane::Transcript))
        {
            None
        } else if let Some(modal) = layout.header_modal_at(mouse.column, mouse.row) {
            Some(modal)
        } else {
            return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
        }
    } else {
        top_modal
    };
    if top_modal == Some(state::ModalKind::ActivityTree) {
        if let Some(area) = layout.activity_tree {
            let text = render::content_text_area_for_pane(render::TuiPane::ActivityTree, area);
            if text.contains((mouse.column, mouse.row).into()) {
                if matches!(
                    mouse.kind,
                    MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
                ) {
                    return Some(input::DisplayCommand::Scroll(input::ScrollCommand {
                        target: input::ScrollTarget::ActivityTree,
                        down: mouse.kind == MouseEventKind::ScrollDown,
                        rows: scroll_rows,
                        visible_rows: text.height,
                        wrap_width: render::scroll_view_content_width(text).max(1),
                    }));
                }
                if mouse.kind == MouseEventKind::Down(MouseButton::Left)
                    && mouse.column
                        < text
                            .x
                            .saturating_add(render::scroll_view_content_width(text))
                {
                    return Some(input::DisplayCommand::Mouse(
                        input::MouseCommand::ClickActivityTree {
                            row: mouse.row.saturating_sub(text.y),
                            visible_rows: text.height,
                        },
                    ));
                }
            }
            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                return Some(input::DisplayCommand::Focus(
                    input::FocusCommand::HeaderModal(state::ModalKind::ActivityTree),
                ));
            }
        }
        return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
    }
    if matches!(
        top_modal,
        Some(state::ModalKind::Summary | state::ModalKind::SessionFiles)
    ) {
        let files = top_modal == Some(state::ModalKind::SessionFiles);
        if let Some(area) = if files { layout.detail } else { layout.summary }
            && point_in_rect(mouse.column, mouse.row, area)
        {
            let text = render::content_text_area_for_pane(render::TuiPane::Summary, area);
            if !files
                && text.height > 0
                && mouse.kind == MouseEventKind::Down(MouseButton::Left)
                && mouse.row == text.y
                && mouse.column >= text.x
                && mouse.column < text.x.saturating_add(9).min(text.right())
            {
                return Some(input::DisplayCommand::batch([
                    input::DisplayCommand::Focus(input::FocusCommand::HeaderModal(
                        state::ModalKind::Summary,
                    )),
                    input::DisplayCommand::ToggleSummary,
                ]));
            }
            if matches!(
                mouse.kind,
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
            ) {
                let body = render::summary_section_body(area, files);
                return Some(input::DisplayCommand::ScrollSummary {
                    files,
                    down: mouse.kind == MouseEventKind::ScrollDown,
                    rows: scroll_rows,
                    width: body.width,
                    height: body.height,
                });
            }
            if mouse.kind == MouseEventKind::Down(MouseButton::Left) {
                return Some(input::DisplayCommand::Focus(
                    input::FocusCommand::HeaderModal(if files {
                        state::ModalKind::SessionFiles
                    } else {
                        state::ModalKind::Summary
                    }),
                ));
            }
        }
        return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
    }
    if top_modal.is_none()
        && (state.diff.dialog.is_some()
            || (state.right_column_tab == state::RightColumnTab::Diff
                && render::layout_for(terminal_area, state)
                    .transcript
                    .contains((mouse.column, mouse.row).into())))
    {
        let mut mouse = mouse;
        if state.diff.dialog.is_none()
            && let Some(kind) = normalized_diff_scroll_kind(mouse)
        {
            mouse.kind = kind;
        }
        return Some(input::DisplayCommand::Diff(
            crate::tui::diff::DiffCommand::Mouse(mouse, terminal_area, scroll_rows),
        ));
    }
    if matches!(
        top_modal,
        Some(state::ModalKind::ThemePicker | state::ModalKind::Settings)
    ) {
        return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
    }

    if top_modal == Some(state::ModalKind::ActivityDetail) {
        let area = render::activity_detail_modal_area(terminal_area);
        let text = render::content_text_area_for_pane(render::TuiPane::Detail, area);
        let width = render::scroll_view_content_width(text).max(1);
        let command = if area.contains((mouse.column, mouse.row).into()) {
            match mouse.kind {
                MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                    input::DisplayCommand::Scroll(input::ScrollCommand {
                        target: input::ScrollTarget::Detail,
                        down: mouse.kind == MouseEventKind::ScrollDown,
                        rows: scroll_rows,
                        visible_rows: state.detail_body_viewport_rows(text.height, width),
                        wrap_width: width,
                    })
                }
                MouseEventKind::Down(MouseButton::Left)
                    if text.contains((mouse.column, mouse.row).into()) =>
                {
                    input::DisplayCommand::Mouse(input::MouseCommand::ClickActivityDetail {
                        row: mouse.row - text.y,
                        visible_rows: text.height,
                        wrap_width: width,
                    })
                }
                _ => input::DisplayCommand::Mouse(input::MouseCommand::Consume),
            }
        } else {
            input::DisplayCommand::Mouse(input::MouseCommand::Consume)
        };
        return Some(command);
    }
    if top_modal == Some(state::ModalKind::SubagentViewer) {
        let command = match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                render::subagent_viewer_timeline_area(terminal_area)
                    .filter(|area| point_in_rect(mouse.column, mouse.row, *area))
                    .map(|area| {
                        input::DisplayCommand::Scroll(input::ScrollCommand {
                            target: input::ScrollTarget::SubagentViewer,
                            down: mouse.kind == MouseEventKind::ScrollDown,
                            rows: scroll_rows,
                            visible_rows: area.height.max(1),
                            wrap_width: render::scroll_view_content_width(area).max(1),
                        })
                    })
            }
            MouseEventKind::Down(MouseButton::Left) => {
                render::subagent_viewer_tab_at(terminal_area, state, mouse.column, mouse.row).map(
                    |visible_index| {
                        input::DisplayCommand::Mouse(input::MouseCommand::SelectSubagentViewerTab {
                            visible_index,
                        })
                    },
                )
            }
            _ => None,
        };
        return Some(command.unwrap_or(input::DisplayCommand::Mouse(input::MouseCommand::Consume)));
    }
    if top_modal == Some(state::ModalKind::SessionPicker) {
        let command = match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                if let Some(area) = render::sessions_modal_list_area(terminal_area)
                    && point_in_rect(mouse.column, mouse.row, area)
                {
                    Some(input::DisplayCommand::Modal(
                        input::ModalCommand::SessionPickerMove {
                            focus: state::SessionPickerFocus::List,
                            down: mouse.kind == MouseEventKind::ScrollDown,
                            amount: 1,
                            visible_rows: area.height.max(1) as usize,
                            preview_rows: render::sessions_modal_preview_area(terminal_area)
                                .map(|area| area.height.max(1))
                                .unwrap_or(1),
                            preview_width: render::sessions_modal_preview_area(terminal_area)
                                .map(|area| render::scroll_view_content_width(area).max(1))
                                .unwrap_or(1),
                        },
                    ))
                } else if let Some(area) = render::sessions_modal_preview_area(terminal_area)
                    && point_in_rect(mouse.column, mouse.row, area)
                {
                    Some(input::DisplayCommand::Scroll(input::ScrollCommand {
                        target: input::ScrollTarget::SessionPreview,
                        down: mouse.kind == MouseEventKind::ScrollDown,
                        rows: scroll_rows,
                        visible_rows: area.height.max(1),
                        wrap_width: render::scroll_view_content_width(area).max(1),
                    }))
                } else {
                    None
                }
            }
            MouseEventKind::Down(MouseButton::Left) => {
                render::sessions_modal_list_area(terminal_area).and_then(|area| {
                    point_in_rect(mouse.column, mouse.row, area).then(|| {
                        input::DisplayCommand::Mouse(input::MouseCommand::SelectSessionRow {
                            visible_index: (mouse.row - area.y) as usize,
                            visible_rows: area.height.max(1) as usize,
                        })
                    })
                })
            }
            _ => None,
        };
        return Some(command.unwrap_or(input::DisplayCommand::Mouse(input::MouseCommand::Consume)));
    }

    if top_modal == Some(state::ModalKind::Skills) {
        let command = match mouse.kind {
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => {
                render::skills_modal_list_area(terminal_area)
                    .filter(|area| point_in_rect(mouse.column, mouse.row, *area))
                    .map(|area| {
                        input::DisplayCommand::Scroll(input::ScrollCommand {
                            target: input::ScrollTarget::Skills,
                            down: mouse.kind == MouseEventKind::ScrollDown,
                            rows: scroll_rows,
                            visible_rows: area.height.max(1),
                            wrap_width: render::scroll_view_content_width(area).max(1),
                        })
                    })
            }
            _ => None,
        };
        return Some(command.unwrap_or(input::DisplayCommand::Mouse(input::MouseCommand::Consume)));
    }

    if matches!(
        top_modal,
        Some(state::ModalKind::Mcp | state::ModalKind::Tools | state::ModalKind::Subagents)
    ) {
        return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
    }

    if top_modal == Some(state::ModalKind::SystemPrompt)
        && matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        )
    {
        return render::system_prompt_text_area(terminal_area)
            .filter(|area| area.contains((mouse.column, mouse.row).into()))
            .map(|area| {
                input::DisplayCommand::Scroll(input::ScrollCommand {
                    target: input::ScrollTarget::SystemPrompt,
                    down: mouse.kind == MouseEventKind::ScrollDown,
                    rows: scroll_rows,
                    visible_rows: area.height.max(1),
                    wrap_width: render::scroll_view_content_width(area).max(1),
                })
            });
    }

    if top_modal == Some(state::ModalKind::Rewind)
        && matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        )
    {
        return render::rewind_modal_text_area(terminal_area)
            .filter(|area| area.contains((mouse.column, mouse.row).into()))
            .map(|area| {
                input::DisplayCommand::Scroll(input::ScrollCommand {
                    target: input::ScrollTarget::Rewind,
                    down: mouse.kind == MouseEventKind::ScrollDown,
                    rows: scroll_rows,
                    visible_rows: area.height.max(1),
                    wrap_width: render::scroll_view_content_width(area).max(1),
                })
            });
    }

    if top_modal == Some(state::ModalKind::Usage)
        && matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        )
    {
        return render::usage_modal_text_area(terminal_area)
            .filter(|area| area.contains((mouse.column, mouse.row).into()))
            .map(|area| {
                input::DisplayCommand::Scroll(input::ScrollCommand {
                    target: input::ScrollTarget::Usage,
                    down: mouse.kind == MouseEventKind::ScrollDown,
                    rows: scroll_rows,
                    visible_rows: area.height.max(1),
                    wrap_width: render::scroll_view_content_width(area).max(1),
                })
            });
    }

    if top_modal.is_some() {
        return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
    }

    if crate::tui::release_notes::shows_restart_welcome(state)
        && layout.pane_at(mouse.column, mouse.row) == Some(render::TuiPane::Transcript)
    {
        return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
    }
    if matches!(
        layout.pane_at(mouse.column, mouse.row),
        Some(render::TuiPane::RightColumnRail | render::TuiPane::Summary)
    ) {
        return Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume));
    }

    let pane = layout.pane_at(mouse.column, mouse.row).filter(|pane| {
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            return true;
        }
        layout.pane_area(*pane).is_none_or(|area| {
            let text_area = render::content_text_area_for_pane(*pane, area);
            let width = match pane {
                render::TuiPane::Prompt => text_area.width,
                render::TuiPane::Transcript => {
                    render::transcript_scroll_view_content_width(text_area)
                }
                _ => render::scroll_view_content_width(text_area),
            };
            mouse.column < text_area.x.saturating_add(width)
        })
    });

    match (pane, mouse.kind) {
        (Some(render::TuiPane::Transcript), MouseEventKind::ScrollUp)
        | (Some(render::TuiPane::Transcript), MouseEventKind::ScrollDown) => {
            layout.pane_area(render::TuiPane::Transcript).map(|area| {
                let text_area =
                    render::content_text_area_for_pane(render::TuiPane::Transcript, area);
                input::DisplayCommand::Scroll(input::ScrollCommand {
                    target: input::ScrollTarget::Transcript,
                    down: mouse.kind == MouseEventKind::ScrollDown,
                    rows: scroll_rows,
                    visible_rows: text_area.height,
                    wrap_width: render::transcript_scroll_view_content_width(text_area).max(1),
                })
            })
        }
        (Some(render::TuiPane::Help), MouseEventKind::ScrollUp)
        | (Some(render::TuiPane::Help), MouseEventKind::ScrollDown) => {
            layout.pane_area(render::TuiPane::Help).map(|area| {
                let text_area = render::content_text_area_for_pane(render::TuiPane::Help, area);
                input::DisplayCommand::Scroll(input::ScrollCommand {
                    target: input::ScrollTarget::Help,
                    down: mouse.kind == MouseEventKind::ScrollDown,
                    rows: scroll_rows,
                    visible_rows: text_area.height,
                    wrap_width: render::scroll_view_content_width(text_area).max(1),
                })
            })
        }
        (Some(render::TuiPane::Summary), MouseEventKind::ScrollUp)
        | (Some(render::TuiPane::Summary), MouseEventKind::ScrollDown) => {
            Some(input::DisplayCommand::Mouse(input::MouseCommand::Consume))
        }
        (Some(render::TuiPane::Prompt), MouseEventKind::Down(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Prompt)
            .and_then(|_| {
                state.prompt_cursor_at_position(ratatui::layout::Position::new(
                    mouse.column,
                    mouse.row,
                ))
            })
            .map(|byte| {
                input::DisplayCommand::Mouse(input::MouseCommand::StartPromptSelection { byte })
            })
            .or_else(|| Some(clear_selection_command())),
        (Some(render::TuiPane::Transcript), MouseEventKind::Down(MouseButton::Left)) => {
            if let Some(target) = subagent_card_target(mouse, terminal_area, state) {
                Some(input::DisplayCommand::Mouse(match target {
                    crate::tui::transcript_cards::TranscriptHitTarget::SelectTask {
                        batch_id,
                        task_id,
                    } => input::MouseCommand::PinSubagentCard { batch_id, task_id },
                    crate::tui::transcript_cards::TranscriptHitTarget::OpenTranscript {
                        batch_id,
                        task_id,
                    } => input::MouseCommand::OpenSubagentViewer { batch_id, task_id },
                }))
            } else {
                layout
                    .pane_area(render::TuiPane::Transcript)
                    .and_then(|area| transcript_text_cell(mouse.column, mouse.row, area))
                    .and_then(|(row, col, text_area)| {
                        state.transcript_text_position_for_cell(
                            row,
                            col,
                            text_area.height.max(1),
                            render::transcript_scroll_view_content_width(text_area).max(1),
                        )
                    })
                    .map(|position| {
                        input::DisplayCommand::Mouse(
                            input::MouseCommand::StartTranscriptSelection { position },
                        )
                    })
                    .or_else(|| Some(clear_selection_command()))
            }
        }
        (Some(render::TuiPane::Prompt), MouseEventKind::Drag(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Prompt)
            .and_then(|_| {
                state.prompt_cursor_at_position(ratatui::layout::Position::new(
                    mouse.column,
                    mouse.row,
                ))
            })
            .map(|byte| {
                input::DisplayCommand::Mouse(input::MouseCommand::UpdatePromptSelection { byte })
            })
            .or_else(|| Some(clear_selection_command())),
        (Some(render::TuiPane::Transcript), MouseEventKind::Drag(MouseButton::Left)) => layout
            .pane_area(render::TuiPane::Transcript)
            .and_then(|area| transcript_text_cell(mouse.column, mouse.row, area))
            .and_then(|(row, col, text_area)| {
                state.transcript_text_position_for_cell(
                    row,
                    col,
                    text_area.height.max(1),
                    render::transcript_scroll_view_content_width(text_area).max(1),
                )
            })
            .map(|position| {
                input::DisplayCommand::Mouse(input::MouseCommand::UpdateTranscriptSelection {
                    position,
                })
            })
            .or_else(|| Some(clear_selection_command())),
        (Some(render::TuiPane::Prompt), MouseEventKind::Up(MouseButton::Left)) => {
            let pane_area = layout.pane_area(render::TuiPane::Prompt);
            let byte = state
                .prompt_cursor_at_position(ratatui::layout::Position::new(mouse.column, mouse.row));
            let (visible_rows, wrap_width) = pane_area
                .map(|area| {
                    let text_area =
                        render::content_text_area_for_pane(render::TuiPane::Prompt, area);
                    (
                        text_area.height.max(1),
                        render::scroll_view_content_width(text_area).max(1),
                    )
                })
                .unwrap_or((1, 1));
            Some(input::DisplayCommand::Mouse(
                input::MouseCommand::FinishPromptSelection {
                    byte,
                    visible_rows,
                    wrap_width,
                },
            ))
        }
        (Some(render::TuiPane::Transcript), MouseEventKind::Up(MouseButton::Left)) => {
            layout.pane_area(render::TuiPane::Transcript).map(|area| {
                let text_area =
                    render::content_text_area_for_pane(render::TuiPane::Transcript, area);
                input::DisplayCommand::Mouse(input::MouseCommand::FinishTranscriptSelection {
                    wrap_width: render::transcript_scroll_view_content_width(text_area).max(1),
                })
            })
        }

        (_, MouseEventKind::Down(MouseButton::Left) | MouseEventKind::Drag(MouseButton::Left)) => {
            Some(input::DisplayCommand::Mouse(
                input::MouseCommand::ClearSelection,
            ))
        }
        _ => None,
    }
}

fn clear_selection_command() -> input::DisplayCommand {
    input::DisplayCommand::Mouse(input::MouseCommand::ClearSelection)
}

fn subagent_card_target(
    mouse: crossterm::event::MouseEvent,
    terminal_area: ratatui::layout::Rect,
    state: &state::MissionControlState,
) -> Option<crate::tui::transcript_cards::TranscriptHitTarget> {
    let pane_area =
        render::layout_for(terminal_area, state).pane_area(render::TuiPane::Transcript)?;
    let area = render::content_text_area_for_pane(render::TuiPane::Transcript, pane_area);
    let content_width = render::transcript_scroll_view_content_width(area).max(1);
    if mouse.column < area.x
        || mouse.column >= area.x.saturating_add(content_width)
        || mouse.row < area.y
        || mouse.row >= area.y.saturating_add(area.height)
    {
        return None;
    }
    let visible = crate::tui::transcript_cards::visible_anchored_scrollback_visual_lines(
        state,
        content_width,
        area.height,
    );
    let mut visual_row =
        usize::from(mouse.row.saturating_sub(area.y)).saturating_add(visible.scroll_offset);
    let line = visible.lines.iter().find(|line| {
        let rows = crate::tui::transcript_cards::visual_line_rows(line, content_width);
        if visual_row < rows {
            true
        } else {
            visual_row = visual_row.saturating_sub(rows);
            false
        }
    })?;
    if visual_row != 0 {
        return None;
    }
    let column = mouse.column.saturating_sub(area.x);
    line.hit_regions
        .iter()
        .find(|region| region.columns.contains(&column))
        .map(|region| region.target.clone())
}

fn normalized_diff_scroll_kind(
    mouse: crossterm::event::MouseEvent,
) -> Option<crossterm::event::MouseEventKind> {
    use crossterm::event::{KeyModifiers, MouseEventKind};

    match mouse.kind {
        MouseEventKind::ScrollLeft | MouseEventKind::ScrollRight => Some(mouse.kind),
        MouseEventKind::ScrollUp if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
            Some(MouseEventKind::ScrollLeft)
        }
        MouseEventKind::ScrollDown if mouse.modifiers.contains(KeyModifiers::SHIFT) => {
            Some(MouseEventKind::ScrollRight)
        }
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown => Some(mouse.kind),
        _ => None,
    }
}

fn point_in_rect(column: u16, row: u16, area: ratatui::layout::Rect) -> bool {
    column >= area.x
        && row >= area.y
        && column
            < area
                .x
                .saturating_add(render::scroll_view_content_width(area))
        && row < area.y.saturating_add(area.height)
}

fn transcript_text_cell(
    column: u16,
    row: u16,
    pane_area: ratatui::layout::Rect,
) -> Option<(u16, u16, ratatui::layout::Rect)> {
    let text_area = render::content_text_area_for_pane(render::TuiPane::Transcript, pane_area);
    let width = render::transcript_scroll_view_content_width(text_area);
    if column < text_area.x
        || row < text_area.y
        || column >= text_area.x.saturating_add(width)
        || row >= text_area.y.saturating_add(text_area.height)
    {
        return None;
    }
    Some((row - text_area.y, column - text_area.x, text_area))
}

#[cfg(test)]
mod tests;
