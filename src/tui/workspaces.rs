//! Display-only workspace rows and forms; controller owns storage and runtimes.
use super::{
    single_line_field::SingleLineField,
    state::{MissionControlState, ModalKind},
};
use crate::workspaces::{ActiveInstanceId, WorkspaceId};
use ratatui::{
    Frame,
    layout::Rect,
    text::Line,
    widgets::{List, ListItem, ListState, Paragraph},
};

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkspaceTarget {
    Workspace(WorkspaceId),
    Instance(WorkspaceId, ActiveInstanceId, Option<String>),
    History(WorkspaceId, String),
    Recovery,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkspaceRow {
    pub(crate) target: WorkspaceTarget,
    pub(crate) name: String,
    pub(crate) status: String,
    pub(crate) current: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum WorkspaceOperation {
    CreateWorkspace,
    EditRoots(WorkspaceId),
    CreateSession(WorkspaceId),
    RenameSession(WorkspaceId, ActiveInstanceId),
    DeleteSession(WorkspaceId, ActiveInstanceId),
    DeleteWorkspace(WorkspaceId),
    LoadHistory(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WorkspaceForm {
    pub(crate) operation: WorkspaceOperation,
    pub(crate) name: SingleLineField,
    pub(crate) roots: SingleLineField,
    pub(crate) edit_roots: bool,
    pub(crate) error: Option<String>,
}

impl WorkspaceForm {
    pub(crate) fn new(operation: WorkspaceOperation, name: &str, roots: &str) -> Self {
        let edit_roots = matches!(operation, WorkspaceOperation::EditRoots(_));
        let mut form = Self {
            operation,
            name: SingleLineField::plain(),
            roots: SingleLineField::plain(),
            edit_roots,
            error: None,
        };
        form.name.set_value(name);
        form.roots.set_value(roots);
        form
    }

    pub(crate) fn has_roots(&self) -> bool {
        matches!(
            self.operation,
            WorkspaceOperation::CreateWorkspace | WorkspaceOperation::EditRoots(_)
        )
    }

    pub(crate) fn confirmation(&self) -> Option<&'static str> {
        match self.operation {
            WorkspaceOperation::LoadHistory(_) => Some(
                "Replace selected conversation; keep working copies and branches. Previous history retained. Files may differ from history. Type LOAD.",
            ),
            WorkspaceOperation::DeleteSession(..) => Some(
                "Delete working copies, uncommitted changes and local-only commits. History retained; load into another session. Source roots unchanged. Type DELETE.",
            ),
            WorkspaceOperation::DeleteWorkspace(_) => Some(
                "Delete workspace, ALL histories and working copies; uncommitted changes and local-only commits lost. Source roots unchanged. Type DELETE.",
            ),
            _ => None,
        }
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub(crate) struct WorkspacesPane {
    pub(crate) rows: Vec<WorkspaceRow>,
    pub(crate) selected: usize,
    pub(crate) history_visible: bool,
    pub(crate) form: Option<WorkspaceForm>,
    pub(crate) loading: bool,
    pub(crate) notice: Option<String>,
}

impl WorkspacesPane {
    pub(crate) fn offset(&self, height: u16) -> usize {
        self.selected
            .saturating_add(1)
            .saturating_sub(usize::from(height.max(1)))
            .min(self.rows.len().saturating_sub(usize::from(height.max(1))))
    }
}

pub(crate) fn draw(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let pane = &state.modals.workspaces;
    let block = super::render::modals::header_modal_block(
        state,
        ModalKind::Workspaces,
        "Workspaces",
        "[Enter] open [Ctrl-W] create [Ctrl-H] history",
    );
    let inner = super::render::pane_text_area(block.inner(area));
    frame.render_widget(block, area);
    if pane.rows.is_empty() {
        frame.render_widget(
            Paragraph::new(if pane.loading {
                "Restoring workspaces…"
            } else {
                "No workspaces. Ctrl-W creates one."
            })
            .style(state.theme.muted(false)),
            inner,
        );
        return;
    }
    let items = pane.rows.iter().map(|row| {
        let indent = if matches!(
            row.target,
            WorkspaceTarget::Instance(..) | WorkspaceTarget::History(..)
        ) {
            "  "
        } else {
            ""
        };
        let name = crate::output::sanitize_display_text(&row.name);
        let status = crate::output::sanitize_display_text(&row.status);
        ListItem::new(Line::from(format!(
            "{}{indent}{status} {name}",
            if row.current { "● " } else { "  " }
        )))
    });
    let mut list = ListState::default().with_selected(Some(pane.selected));
    *list.offset_mut() = pane.offset(inner.height);
    frame.render_stateful_widget(
        List::new(items)
            .style(state.theme.app())
            .highlight_style(state.theme.accent(false)),
        inner,
        &mut list,
    );
}

pub(crate) fn draw_form(frame: &mut Frame<'_>, area: Rect, state: &MissionControlState) {
    let Some(form) = &state.modals.workspaces.form else {
        return;
    };
    let title = match form.operation {
        WorkspaceOperation::CreateWorkspace => "Create workspace",
        WorkspaceOperation::EditRoots(_) => "Edit roots — new sessions only",
        WorkspaceOperation::CreateSession(_) => "Create session",
        WorkspaceOperation::RenameSession(..) => "Rename session and local branches",
        WorkspaceOperation::DeleteSession(..) => "Delete session — history retained",
        WorkspaceOperation::DeleteWorkspace(_) => "Delete workspace — history lost",
        WorkspaceOperation::LoadHistory(_) => "Load history into selected session",
    };
    let inner = super::modal_container::draw_modal_container(
        frame,
        super::modal_container::modal_area(area, 80, 80),
        title,
        "[Tab] field [Enter] save",
        state.theme,
        Some("[Esc] cancel"),
    );
    let mut y = inner.y;
    let explanation = form.confirmation().unwrap_or(if form.has_roots() {
        "Absolute root paths separated by ;. Root changes affect new sessions only. Existing sessions keep their copies."
    } else {
        "Session name; generated title and model controls stay separate."
    });
    let info_height = inner
        .height
        .saturating_sub(if form.has_roots() { 6 } else { 3 })
        .min(4);
    frame.render_widget(
        Paragraph::new(explanation)
            .wrap(ratatui::widgets::Wrap { trim: false })
            .style(state.theme.app()),
        Rect::new(inner.x, y, inner.width, info_height),
    );
    y = y.saturating_add(info_height);
    let name_area = Rect::new(
        inner.x,
        y,
        inner.width,
        inner.bottom().saturating_sub(y).min(3),
    );
    form.name.render(
        frame,
        name_area,
        if form.confirmation().is_some() {
            "Confirmation"
        } else {
            "Name"
        },
        "",
        !form.edit_roots,
        state.theme,
    );
    y = name_area.bottom();
    if form.has_roots() {
        let roots_area = Rect::new(
            inner.x,
            y,
            inner.width,
            inner.bottom().saturating_sub(y).min(3),
        );
        form.roots.render(
            frame,
            roots_area,
            "Roots",
            "/absolute/root; /another/root",
            form.edit_roots,
            state.theme,
        );
        y = roots_area.bottom();
    }
    if let Some(error) = form
        .error
        .as_ref()
        .or(state.modals.workspaces.notice.as_ref())
    {
        frame.render_widget(
            Paragraph::new(crate::output::sanitize_display_text(error))
                .wrap(ratatui::widgets::Wrap { trim: false })
                .style(state.theme.muted(false)),
            Rect::new(inner.x, y, inner.width, inner.bottom().saturating_sub(y)),
        );
    }
}
