use super::state::{MissionControlState, ModalKind, RightColumnTab};
use ratatui::layout::{Constraint, Direction, Layout, Rect};

pub(crate) const RIGHT_COLUMN_RAIL_WIDTH: u16 = 5;
const TRANSCRIPT_RAIL_LABEL: &str = "Transcript";
pub(crate) const RIGHT_COLUMN_TAB_VERTICAL_PADDING: u16 = 1;
const RIGHT_COLUMN_RAIL_SEPARATOR_ROWS: u16 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum TuiPane {
    Workspaces,
    Transcript,
    ActivityTree,
    Detail,
    Summary,
    RightColumnRail,
    Prompt,
    Help,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct TuiLayout {
    pub(super) header: Rect,
    pub(super) workspaces: Option<Rect>,
    pub(super) transcript: Rect,
    pub(super) activity_tree: Option<Rect>,
    pub(super) detail: Option<Rect>,
    pub(super) summary: Option<Rect>,
    pub(super) right_column_rail: Option<Rect>,
    pub(super) prompt: Rect,
    pub(super) help: Option<Rect>,
}

impl TuiLayout {
    pub(crate) fn pane_at(&self, column: u16, row: u16) -> Option<TuiPane> {
        if self.help.is_some_and(|area| contains(area, column, row)) {
            return Some(TuiPane::Help);
        }
        if self.summary.is_some_and(|area| contains(area, column, row)) {
            return Some(TuiPane::Summary);
        }
        [
            (TuiPane::Workspaces, self.workspaces),
            (TuiPane::ActivityTree, self.activity_tree),
            (TuiPane::Detail, self.detail),
            (TuiPane::Transcript, Some(self.transcript)),
            (TuiPane::RightColumnRail, self.right_column_rail),
            (TuiPane::Prompt, Some(self.prompt)),
        ]
        .into_iter()
        .find_map(|(pane, area)| {
            area.filter(|area| contains(*area, column, row))
                .map(|_| pane)
        })
    }

    pub(crate) fn pane_area(&self, pane: TuiPane) -> Option<Rect> {
        match pane {
            TuiPane::Workspaces => self.workspaces,
            TuiPane::Transcript => Some(self.transcript),
            TuiPane::ActivityTree => self.activity_tree,
            TuiPane::Detail => self.detail,
            TuiPane::Summary => self.summary,
            TuiPane::RightColumnRail => self.right_column_rail,
            TuiPane::Prompt => Some(self.prompt),
            TuiPane::Help => self.help,
        }
    }

    pub(crate) fn header_modal_area(&self, modal: ModalKind) -> Option<Rect> {
        match modal {
            ModalKind::Workspaces => self.workspaces,
            ModalKind::Summary => self.summary,
            ModalKind::ActivityTree => self.activity_tree,
            ModalKind::SessionFiles => self.detail,
            _ => None,
        }
    }

    pub(crate) fn header_modal_at(&self, column: u16, row: u16) -> Option<ModalKind> {
        [
            ModalKind::Workspaces,
            ModalKind::Summary,
            ModalKind::ActivityTree,
            ModalKind::SessionFiles,
        ]
        .into_iter()
        .find(|&modal| {
            self.header_modal_area(modal)
                .is_some_and(|area| contains(area, column, row))
        })
    }

    pub(crate) fn right_column_tab_at(&self, column: u16, row: u16) -> Option<RightColumnTab> {
        [RightColumnTab::Activity, RightColumnTab::Diff]
            .into_iter()
            .find(|&tab| {
                self.right_column_tab_area(tab)
                    .is_some_and(|area| contains(area, column, row))
            })
    }

    pub(crate) fn right_column_tab_area(&self, tab: RightColumnTab) -> Option<Rect> {
        let rail = self.right_column_rail?;
        if rail.height < right_column_rail_height() {
            let index = match tab {
                RightColumnTab::Activity => 0,
                RightColumnTab::Diff => 1,
            };
            return (index < rail.height).then(|| Rect::new(rail.x, rail.y + index, rail.width, 1));
        }
        let y = match tab {
            RightColumnTab::Activity => rail.y,
            RightColumnTab::Diff => rail
                .y
                .saturating_add(right_column_tab_height(RightColumnTab::Activity))
                .saturating_add(RIGHT_COLUMN_RAIL_SEPARATOR_ROWS),
        };
        Some(Rect::new(
            rail.x,
            y,
            rail.width,
            right_column_tab_height(tab),
        ))
    }
}

pub(crate) fn right_column_tab_label(tab: RightColumnTab) -> &'static str {
    match tab {
        RightColumnTab::Activity => TRANSCRIPT_RAIL_LABEL,
        RightColumnTab::Diff => "Changes",
    }
}

fn right_column_tab_height(tab: RightColumnTab) -> u16 {
    (right_column_tab_label(tab).chars().count() as u16)
        .saturating_add(RIGHT_COLUMN_TAB_VERTICAL_PADDING.saturating_mul(2))
}

fn right_column_rail_height() -> u16 {
    right_column_tab_height(RightColumnTab::Activity)
        .saturating_add(RIGHT_COLUMN_RAIL_SEPARATOR_ROWS)
        .saturating_add(right_column_tab_height(RightColumnTab::Diff))
}

fn right_column_rail_usable(area: Rect) -> bool {
    area.width >= RIGHT_COLUMN_RAIL_WIDTH + 20 && area.height >= 3
}

pub(crate) fn layout_for(area: Rect, state: &MissionControlState) -> TuiLayout {
    let prompt_wrap_width = area.width.saturating_sub(5).max(1);
    let prompt_content_rows = state.prompt_visible_rows(prompt_wrap_width);
    let prompt_height = prompt_content_rows.saturating_add(2);
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([Constraint::Min(3), Constraint::Length(prompt_height)])
        .split(area);
    let [header, body_area] =
        Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(root[0]);
    let right_column_rail = (!state.transcript_only_layout && right_column_rail_usable(body_area))
        .then(|| {
            Rect::new(
                body_area.right().saturating_sub(RIGHT_COLUMN_RAIL_WIDTH),
                body_area.y,
                RIGHT_COLUMN_RAIL_WIDTH,
                body_area.height,
            )
        });
    let mut transcript = Rect {
        width: body_area
            .width
            .saturating_sub(right_column_rail.map_or(0, |rail| rail.width)),
        ..body_area
    };
    let pinned = state.modals.header_modals_pinned && state.header_modals_allowed_on_tab();
    let mut modal_width = (transcript.width / 3).max(27).min(transcript.width);
    if pinned {
        modal_width = modal_width.min(transcript.width / 2);
    }
    let modal = Rect::new(
        transcript.right().saturating_sub(modal_width),
        transcript.y,
        modal_width,
        transcript.height,
    );
    if pinned {
        transcript.width = transcript.width.saturating_sub(modal_width);
    }
    let mut layout = TuiLayout {
        header,
        transcript,
        workspaces: None,
        activity_tree: None,
        detail: None,
        summary: None,
        right_column_rail,
        prompt: root[1],
        help: state
            .show_help
            .then_some(super::modal_container::modal_area(area, 60, 60)),
    };
    if state.header_modals_allowed_on_tab() && !state.modals.header_modals.is_empty() {
        let count = state.modals.header_modals.len() as u16;
        let mut y = modal.y;
        for (index, kind) in state.modals.header_modals.iter().enumerate() {
            let height = modal.height / count + u16::from((index as u16) < modal.height % count);
            let area = non_empty(Rect::new(modal.x, y, modal.width, height));
            match kind {
                ModalKind::Workspaces => layout.workspaces = area,
                ModalKind::Summary => layout.summary = area,
                ModalKind::ActivityTree => layout.activity_tree = area,
                ModalKind::SessionFiles => layout.detail = area,
                _ => {}
            }
            y = y.saturating_add(height);
        }
    }
    layout
}

fn non_empty(area: Rect) -> Option<Rect> {
    (area.width > 0 && area.height > 0).then_some(area)
}

fn contains(area: Rect, column: u16, row: u16) -> bool {
    column >= area.x
        && column < area.x.saturating_add(area.width)
        && row >= area.y
        && row < area.y.saturating_add(area.height)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_reaches_bottom_and_panels_use_all_remaining_rows() {
        let area = Rect::new(3, 2, 100, 30);
        let mut state = MissionControlState::default();
        for summary_visible in [false, true] {
            if summary_visible {
                state.focus_summary();
            }
            let layout = layout_for(area, &state);
            assert_eq!(layout.prompt.bottom(), area.bottom());
            assert_eq!(layout.transcript.bottom(), layout.prompt.y);
            assert_eq!(
                layout.transcript.height,
                area.height - layout.header.height - layout.prompt.height
            );
            assert_eq!(
                layout.pane_at(area.x, area.bottom() - 1),
                Some(TuiPane::Prompt)
            );
            assert!(layout.activity_tree.is_none());
            assert!(layout.detail.is_none());
            assert_eq!(
                layout.right_column_rail.expect("rail").bottom(),
                layout.prompt.y
            );
        }
        let layout = layout_for(area, &state);
        assert_eq!(layout.prompt.bottom(), area.bottom());
        assert_eq!(layout.transcript.bottom(), layout.prompt.y);
    }

    #[test]
    fn help_geometry_centers_overlay_and_matches_hit_testing() {
        let area = Rect::new(3, 2, 100, 30);
        let mut state = MissionControlState {
            show_help: true,
            ..Default::default()
        };
        for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
            state.right_column_tab = tab;
            let layout = layout_for(area, &state);
            let help = layout.help.expect("help");
            assert_eq!(help, Rect::new(23, 8, 60, 18));
            assert_eq!(layout.pane_at(help.x, help.y), Some(TuiPane::Help));
            assert_ne!(layout.pane_at(help.x - 1, help.y), Some(TuiPane::Help));
        }
    }

    #[test]
    fn full_width_header_stays_above_body_and_outside_pane_hit_targets() {
        let area = Rect::new(3, 2, 100, 30);
        let mut state = MissionControlState::default();
        for tab in [RightColumnTab::Activity, RightColumnTab::Diff] {
            state.right_column_tab = tab;
            let layout = layout_for(area, &state);
            assert_eq!(layout.header, Rect::new(area.x, area.y, area.width, 3));
            for pane in [
                Some(layout.transcript),
                layout.activity_tree,
                layout.summary,
                layout.right_column_rail,
            ]
            .into_iter()
            .flatten()
            {
                assert_eq!(pane.y, layout.header.bottom());
            }
            assert_eq!(layout.pane_at(area.x, area.y), None);
            assert_eq!(
                layout.pane_at(layout.transcript.x, layout.transcript.y),
                Some(TuiPane::Transcript)
            );
        }
    }

    #[test]
    fn transcript_uses_body_width_and_header_modals_overlay_without_resizing() {
        let area = Rect::new(3, 2, 100, 30);
        let mut state = MissionControlState::default();
        let base = layout_for(area, &state);
        assert_eq!(base.transcript.width, area.width - RIGHT_COLUMN_RAIL_WIDTH);
        assert_eq!(base.activity_tree, None);
        assert_eq!(base.detail, None);
        assert_eq!(base.summary, None);
        state.focus_activity_tree();
        let tree = layout_for(area, &state);
        assert_eq!(tree.transcript, base.transcript);
        let overlay = tree.activity_tree.unwrap();
        assert_eq!(overlay.width, 31);
        assert_eq!(overlay.right(), base.transcript.right());
        assert_eq!(overlay.y, base.header.bottom());
        assert_eq!(overlay.bottom(), base.prompt.y);
        assert_eq!(
            tree.pane_at(overlay.x, overlay.y),
            Some(TuiPane::ActivityTree)
        );
        state.toggle_session_files_modal();
        let files = layout_for(area, &state);
        let half = Rect {
            height: overlay.height / 2,
            ..overlay
        };
        assert_eq!(files.activity_tree, Some(half));
        assert_eq!(
            files.detail,
            Some(Rect {
                y: half.bottom(),
                ..half
            })
        );
        assert_eq!(files.transcript, base.transcript);
        state.focus_summary();
        let stacked = layout_for(area, &state);
        let third = Rect {
            height: overlay.height / 3,
            ..overlay
        };
        assert_eq!(stacked.activity_tree, Some(third));
        assert_eq!(
            stacked.detail,
            Some(Rect {
                y: third.bottom(),
                ..third
            })
        );
        assert_eq!(
            stacked.summary,
            Some(Rect {
                y: third.y + third.height * 2,
                ..third
            })
        );
        state.toggle_session_files_modal();
        let closed = layout_for(area, &state);
        assert_eq!(closed.activity_tree, Some(half));
        assert_eq!(
            closed.summary,
            Some(Rect {
                y: half.bottom(),
                ..half
            })
        );
        assert_eq!(closed.prompt, base.prompt);
    }

    #[test]
    fn right_column_rail_keeps_two_tabs_on_compact_screens() {
        assert!(!right_column_rail_usable(Rect::new(
            0,
            0,
            RIGHT_COLUMN_RAIL_WIDTH,
            3
        )));
        assert!(!right_column_rail_usable(Rect::new(0, 0, 20, 2)));
        assert!(!right_column_rail_usable(Rect::new(0, 0, 20, 3)));
        assert!(right_column_rail_usable(Rect::new(0, 0, 25, 3)));
        for area in [Rect::new(0, 0, 80, 30), Rect::new(0, 0, 100, 14)] {
            let layout = layout_for(area, &MissionControlState::default());
            let tab = layout
                .right_column_tab_area(RightColumnTab::Diff)
                .expect("Diff stays reachable");
            assert!(tab.bottom() <= layout.prompt.y);
        }
    }

    #[test]
    fn right_column_rail_falls_back_for_short_zero_and_tiny_layouts() {
        let state = MissionControlState::default();
        for area in [Rect::new(0, 0, 0, 0), Rect::new(0, 0, 3, 30)] {
            assert_eq!(
                layout_for(area, &state).right_column_rail,
                None,
                "rail should be omitted for {area:?}"
            );
        }

        assert!(
            layout_for(Rect::new(0, 0, 100, 30), &state)
                .right_column_rail
                .is_some()
        );
    }

    #[test]
    fn empty_header_modal_rectangles_are_omitted_on_tiny_terminals() {
        let mut state = MissionControlState::default();
        state.focus_activity_tree();
        for width in 0..=4 {
            for height in 0..=4 {
                let layout = layout_for(Rect::new(0, 0, width, height), &state);
                assert_eq!(layout.activity_tree, None);
                assert_eq!(layout.detail, None);
            }
        }
    }
}
