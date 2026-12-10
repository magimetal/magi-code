use super::*;
use crate::tui::{
    activity::truncate_display_width,
    modal_container::{draw_modal_container, modal_area},
    render::render_scrollbar_with_theme,
    theme::MissionControlTheme,
};
use ratatui::{
    Frame,
    layout::{Constraint, Layout, Margin, Rect},
    style::{Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Borders, HighlightSpacing, List, ListItem, ListState, Paragraph, Wrap},
};

const BETA_FEATURE_SUMMARY: &str = "Current beta features\n\nProgressive Session Maintenance (PSM): background summaries of saved session events, separate from conversation compaction.\n\nJev: optional command-risk, prose, prompt-injection and completion checks, plus skill suggestions, early compaction decisions and Bash file tracking. Requires TYPESAFE_API_KEY.\n\nEnable beta features to reveal their settings here. Each feature remains separately opt-in. Save and restart to apply runtime changes.";

struct Geometry {
    modal: Rect,
    scope: Rect,
    search: Rect,
    body: Rect,
    beta_summary: Rect,
    detail: Rect,
    notice: Rect,
    separator: Rect,
    actions: Rect,
}

fn geometry(area: Rect, editor: &SettingsEditor) -> Geometry {
    let modal = modal_area(area, 80, 80);
    let inner = modal.inner(Margin {
        horizontal: 2,
        vertical: 1,
    });
    let detail = if editor.expanded_details || editor.confirm.is_some() || editor.page == Page::Home
    {
        0
    } else if editor.editing.is_some()
        || editor
            .path_picker
            .as_ref()
            .is_some_and(|picker| picker.editing)
    {
        3
    } else if matches!(editor.page, Page::Task(_)) {
        1
    } else {
        3
    };
    let notice = if editor.notice.is_empty() || editor.expanded_details || editor.confirm.is_some()
    {
        0
    } else {
        Paragraph::new(clean(&editor.notice))
            .wrap(Wrap { trim: true })
            .line_count(inner.width.max(1))
            .clamp(1, 2) as u16
    };
    let rows = Layout::vertical([
        Constraint::Length(1),
        Constraint::Length(1),
        Constraint::Length(u16::from(inner.height >= 12)),
        Constraint::Min(1),
        Constraint::Length(1),
        Constraint::Length(detail.min(inner.height.saturating_sub(8))),
        Constraint::Length(notice.min(inner.height.saturating_sub(9))),
        Constraint::Length(1),
    ])
    .split(inner);
    let (body, beta_summary) = if editor.page == Page::Beta
        && !editor.beta_enabled()
        && !editor.expanded_details
        && editor.confirm.is_none()
    {
        let beta_rows =
            Layout::vertical([Constraint::Length(2), Constraint::Min(0)]).split(rows[3]);
        (beta_rows[0], beta_rows[1])
    } else {
        (rows[3], Rect::default())
    };
    Geometry {
        modal,
        scope: rows[0],
        search: rows[1],
        body,
        beta_summary,
        separator: rows[4],
        detail: rows[5],
        notice: rows[6],
        actions: rows[7],
    }
}

fn close_hint(editor: &SettingsEditor) -> Option<&'static str> {
    if editor.busy {
        None
    } else if editor.confirm.is_some()
        || editor.search_editing
        || editor.editing.is_some()
        || editor.model_picker.is_some()
        || editor.choice_picker.is_some()
        || editor.path_picker.is_some()
    {
        Some("[Esc] cancel")
    } else if editor.multi_choice_picker.is_some() || editor.expanded_details {
        Some("[Esc] return")
    } else if editor.page == Page::Home {
        Some("[Esc] close")
    } else {
        Some("[Esc] back")
    }
}

pub(crate) fn close_control_area(area: Rect, editor: &SettingsEditor) -> Option<Rect> {
    crate::tui::modal_container::close_control_area(
        geometry(area, editor).modal,
        close_hint(editor),
    )
}

fn clean(text: &str) -> String {
    crate::output::sanitize_display_text(text)
}

fn value_label(editor: &SettingsEditor, field: &SettingsField) -> String {
    match field.kind {
        FieldType::Model => editor.model_selection_label(field),
        FieldType::Boolean => if field.value.as_bool() == Some(true) {
            "On"
        } else {
            "Off"
        }
        .into(),
        FieldType::Action => "Open >".into(),
        FieldType::Paths => format!("{} directories", field.value.as_array().map_or(0, Vec::len)),
        _ if field.value.is_null() => "Default".into(),
        _ => value_text(&field.value),
    }
}

fn field_line(
    editor: &SettingsEditor,
    index: usize,
    width: usize,
    theme: MissionControlTheme,
) -> Line<'static> {
    let field = &editor.fields[index];
    let value = clean(&value_label(editor, field));
    let value_width = value.chars().count().min(width / 2).max(5).min(width);
    let label_width = width.saturating_sub(value_width + 4);
    let label = truncate_display_width(field.label, label_width);
    Line::from(vec![
        Span::styled(
            if editor.field_dirty(field) {
                "* "
            } else {
                "  "
            },
            theme.accent(false),
        ),
        Span::raw(format!("{label:label_width$}  ")),
        Span::styled(
            truncate_display_width(&value, value_width),
            theme.accent(false),
        ),
    ])
}

fn row_height(editor: &SettingsEditor, height: u16, index: usize) -> usize {
    if editor.model_picker.is_some()
        || editor.choice_picker.is_some()
        || editor.multi_choice_picker.is_some()
        || editor.path_picker.is_some()
        || height < 6
    {
        1
    } else if editor.page == Page::Home && height >= 21 {
        2 + TASKS.get(index).map_or(1, |(_, help)| help.lines().count())
    } else {
        2
    }
}

fn selected_row(editor: &SettingsEditor) -> usize {
    if let Some(picker) = &editor.model_picker {
        picker.selected
    } else if let Some(picker) = &editor.choice_picker {
        picker.selected
    } else if let Some(picker) = &editor.multi_choice_picker {
        picker.selected
    } else if let Some(picker) = &editor.path_picker {
        picker.selected
    } else {
        editor.selected
    }
}

fn visible_rows(editor: &SettingsEditor, height: u16, count: usize) -> std::ops::Range<usize> {
    if count == 0 {
        return 0..0;
    }
    let selected = selected_row(editor).min(count - 1);
    if editor.page != Page::Home || height < 21 {
        let visible = (usize::from(height) / row_height(editor, height, 0)).max(1);
        let start = selected
            .saturating_sub(visible - 1)
            .min(count.saturating_sub(visible));
        return start..(start + visible).min(count);
    }
    let mut start = 0;
    let mut end = selected + 1;
    let mut used: usize = (start..end)
        .map(|index| row_height(editor, height, index))
        .sum();
    while used > usize::from(height) && start < selected {
        used -= row_height(editor, height, start);
        start += 1;
    }
    while end < count && used + row_height(editor, height, end) <= usize::from(height) {
        used += row_height(editor, height, end);
        end += 1;
    }
    start..end
}

fn items(
    editor: &SettingsEditor,
    width: usize,
    height: u16,
    theme: MissionControlTheme,
) -> Vec<ListItem<'static>> {
    if let Some(picker) = &editor.model_picker {
        return picker
            .choices
            .iter()
            .map(|choice| {
                ListItem::new(clean(
                    choice
                        .as_ref()
                        .map_or(picker.default_label, |choice| &choice.label),
                ))
            })
            .collect();
    }
    if let Some(picker) = &editor.choice_picker {
        return picker
            .choices
            .iter()
            .map(|choice| ListItem::new(*choice))
            .collect();
    }
    if let Some(picker) = &editor.multi_choice_picker {
        return picker
            .choices
            .iter()
            .map(|choice| {
                let checked = editor.fields[picker.field_index]
                    .value
                    .as_array()
                    .is_some_and(|values| {
                        values.iter().any(|value| value.as_str() == Some(choice))
                    });
                ListItem::new(format!("[{}] {choice}", if checked { "x" } else { " " }))
            })
            .collect();
    }
    if let Some(picker) = &editor.path_picker {
        return picker
            .entries
            .iter()
            .map(|entry| ListItem::new(clean(entry)))
            .chain(std::iter::once(ListItem::new("+ Add directory")))
            .collect();
    }
    match &editor.page {
        Page::Home => TASKS
            .iter()
            .map(|(title, help)| {
                let mut lines = vec![Line::styled(*title, theme.title(true))];
                if height >= 21 {
                    lines.extend(
                        help.lines()
                            .map(|line| Line::styled(line, theme.muted(false))),
                    );
                }
                ListItem::new(lines)
            })
            .chain(std::iter::once({
                let mut lines = vec![Line::styled("Browse every setting  >", theme.title(true))];
                if height >= 21 {
                    lines.push(Line::styled("All controls in one list", theme.muted(false)));
                }
                ListItem::new(lines)
            }))
            .collect(),
        Page::Models => std::iter::once(ListItem::new(if editor.catalog_loading {
            "Refreshing catalog…"
        } else {
            "Refresh catalog (operation)"
        }))
        .chain(editor.model_controls().iter().map(|control| {
            ListItem::new(match *control {
                ModelControl::Provider { start, end } => {
                    let provider = model_provider(&editor.models[start].0);
                    let count = (start..end)
                        .filter(|index| editor.model_enabled(&editor.models[*index].0))
                        .count();
                    format!(
                        "{} {provider} · {count}/{} enabled",
                        if editor.provider_collapsed(provider) {
                            "▸"
                        } else {
                            "▾"
                        },
                        end - start
                    )
                }
                ModelControl::Model(index) => format!(
                    "  [{}] {}",
                    if editor.model_enabled(&editor.models[index].0) {
                        "x"
                    } else {
                        " "
                    },
                    clean(&editor.models[index].1)
                ),
            })
        }))
        .collect(),
        Page::Availability(kind) => editor
            .availability_rows(*kind)
            .iter()
            .map(|name| {
                ListItem::new(format!(
                    "[{}] {}{}",
                    if editor.availability_enabled(*kind, name) {
                        "x"
                    } else {
                        " "
                    },
                    clean(name),
                    if editor.availability_launch_enabled(*kind, name) {
                        " (enabled for this launch by --enable-tool)"
                    } else {
                        ""
                    }
                ))
            })
            .collect(),
        Page::Review => editor
            .review_indices()
            .iter()
            .map(|index| {
                let field = &editor.fields[*index];
                let reset = editor
                    .removals
                    .iter()
                    .any(|path| field.path == *path || field.path.starts_with(&format!("{path}.")));
                let before = clean(&value_text(&field.original));
                let after = if reset {
                    if editor.scope == SettingsScope::Project {
                        "Use Global value".into()
                    } else {
                        "Use application default".into()
                    }
                } else {
                    clean(&value_label(editor, field))
                };
                ListItem::new(format!("{}: {before} → {after}", field.label))
            })
            .collect(),
        _ => editor
            .controls()
            .iter()
            .map(|control| match *control {
                SettingsControl::Category(index) => {
                    let field = &editor.fields[index];
                    let dirty = editor.fields.iter().any(|candidate| {
                        (if editor.page == Page::Beta
                            && field.path.starts_with("internal_tooling.jev.")
                        {
                            candidate.path.starts_with("internal_tooling.jev.")
                        } else {
                            candidate.section_heading == field.section_heading
                        }) && editor.field_dirty(candidate)
                    });
                    ListItem::new(format!(
                        "{}{}  >",
                        if editor.page == Page::Beta
                            && field.path.starts_with("internal_tooling.jev.")
                        {
                            "Jev"
                        } else {
                            field.section_heading.unwrap_or_default()
                        },
                        if dirty { " *" } else { "" }
                    ))
                }
                SettingsControl::Field(index) => {
                    if matches!(editor.page, Page::Search | Page::Browse) {
                        let field = &editor.fields[index];
                        ListItem::new(format!(
                            "{} · {}",
                            field.section_heading.unwrap_or_default(),
                            field.label
                        ))
                    } else {
                        ListItem::new(field_line(editor, index, width, theme))
                    }
                }
            })
            .collect(),
    }
}

fn details(editor: &SettingsEditor) -> String {
    if editor.page == Page::Beta && !editor.beta_enabled() && editor.expanded_details {
        return BETA_FEATURE_SUMMARY.into();
    }
    if let Some(picker) = &editor.path_picker {
        return format!(
            "{} · Enter edit/add · Delete remove · Ctrl-S accept list into draft · Esc cancel list",
            editor.fields[picker.field_index].label
        );
    }
    if let Some(picker) = &editor.model_picker {
        return editor.fields[picker.field_index].help.into();
    }
    if let Some(picker) = &editor.choice_picker {
        return editor.fields[picker.field_index].help.into();
    }
    if let Some(picker) = &editor.multi_choice_picker {
        return format!(
            "{} · Space toggles into draft; Esc returns.",
            editor.fields[picker.field_index].help
        );
    }
    if editor.page == Page::Review {
        let change = editor.review_indices().get(editor.selected).map_or_else(
            || "No preference edits.".into(),
            |index| {
                let field = &editor.fields[*index];
                format!(
                    "{}\nBefore: {}\nAfter: {}\n{} · {}",
                    field.path,
                    value_text(&field.original),
                    value_text(&field.value),
                    editor.origin_label(*index),
                    editor.apply_hint(*index)
                )
            },
        );
        return format!("Save to: {}\n{change}", clean(&editor.destination));
    }
    if editor.page == Page::Home {
        return TASKS
            .get(editor.selected)
            .map_or("All controls in one list".into(), |(_, help)| {
                (*help).into()
            });
    }
    if let Page::Task(task) = editor.page
        && editor.current_index().is_none()
    {
        return TASKS[task].1.into();
    }
    if editor.page == Page::Models {
        return format!(
            "Enter/Space toggles model or whole provider; ←/→ folds. Ctrl-R resets availability. /model selects the conversation model.\n{}",
            clean(&editor.catalog_notice)
        );
    }
    if let Page::Availability(kind) = editor.page {
        return format!(
            "{} · Space toggles a draft, not a saved preference.\nDirect and Code Mode access are independent. Ctrl-R resets this list, not the separate Code Mode enabled flag.",
            kind.title()
        );
    }
    if let Some(index) = editor.current_index() {
        let field = &editor.fields[index];
        let help = editor.prerequisite(index).map_or_else(
            || field.help.to_string(),
            |prerequisite| format!("{prerequisite}\n{}", field.help),
        );
        let origin = if field.kind == FieldType::Action {
            "Separate operation / destination"
        } else {
            editor.origin_label(index)
        };
        return format!(
            "{help}\n{origin} · {}",
            if field.kind == FieldType::Action {
                "Review action before proceeding"
            } else {
                editor.apply_hint(index)
            }
        );
    }
    if editor.page == Page::Search {
        "No matching settings. Try a feature name or a setting path.".into()
    } else {
        String::new()
    }
}

fn action_rects(area: Rect) -> [Rect; 3] {
    let mut x = area.x;
    [11u16, 9, 12].map(|width| {
        let rect = Rect::new(
            x,
            area.y,
            width.min(area.right().saturating_sub(x)),
            area.height,
        );
        x = x.saturating_add(width);
        rect
    })
}

pub(crate) fn draw(
    frame: &mut Frame<'_>,
    terminal_area: Rect,
    editor: &SettingsEditor,
    theme: MissionControlTheme,
) {
    let geometry = geometry(terminal_area, editor);
    let shortcuts = if editor.expanded_details {
        "↑↓ Scroll · Esc Return"
    } else if editor.busy {
        "Working…"
    } else if editor.search_editing {
        "Type to search · Enter Open · ↓ Results · Esc Back"
    } else if editor.path_picker.is_some() {
        "Enter Edit · Ctrl-S Accept list · Esc Cancel"
    } else if editor.editing.is_some()
        || editor.model_picker.is_some()
        || editor.choice_picker.is_some()
    {
        "Enter Accept · Esc Cancel"
    } else if editor.multi_choice_picker.is_some() {
        "Space Toggle · Esc Return"
    } else if editor.confirm.is_some() {
        "←→ Choose · Enter Confirm · Esc Cancel"
    } else if editor.action_focus.is_some() {
        "←→ Actions · Enter Select · Tab Next · ↑↓ List"
    } else if geometry.modal.width < 65 {
        "↑↓ Move · Enter Select · Tab Actions · Ctrl-S Save · F1 Help"
    } else {
        "↑↓ Move · Enter Select · / Search · Tab Actions · Ctrl-S Save · F1 Help"
    };
    let title_width = usize::from(geometry.modal.width.saturating_sub(20));
    draw_modal_container(
        frame,
        geometry.modal,
        truncate_display_width(&editor.title(), title_width),
        shortcuts,
        theme,
        close_hint(editor),
    );
    frame.render_widget(
        Paragraph::new(Line::from(vec![
            Span::styled(
                format!("Scope: {}", editor.scope.label()),
                theme.title(true),
            ),
            Span::styled("  Ctrl-G switch scope", theme.muted(false)),
        ])),
        geometry.scope,
    );
    let query = if editor.page == Page::Search {
        format!(
            "Search: {}{}",
            clean(&editor.query),
            if editor.search_editing { "_" } else { "" }
        )
    } else {
        "/ Search all settings".into()
    };
    frame.render_widget(
        Paragraph::new(query).style(if editor.search_editing {
            theme.selection()
        } else {
            theme.muted(false)
        }),
        geometry.search,
    );
    frame.render_widget(
        Block::default()
            .borders(Borders::TOP)
            .border_style(theme.border(false)),
        geometry.separator,
    );
    if editor.expanded_details {
        let text = format!(
            "Save to: {}\n\n{}\n\n{}\n\nCtrl-G changes scope. Ctrl-R resets to inherited/default. Ctrl-O pins an explicit override.\nTab cycles the list and Review, Save, Discard. Shift-Tab reverses. Esc returns; unsaved close/scope offers Save, Discard, Stay.",
            editor.destination,
            details(editor),
            editor.notice
        );
        let paragraph = Paragraph::new(clean(&text)).wrap(Wrap { trim: true });
        let last = paragraph
            .line_count(geometry.body.width.max(1))
            .saturating_sub(usize::from(geometry.body.height))
            .min(usize::from(u16::MAX)) as u16;
        frame.render_widget(
            paragraph.scroll((editor.detail_scroll.min(last), 0)),
            geometry.body,
        );
    } else if let Some(action) = editor.confirm {
        draw_confirmation(frame, geometry.body, editor, action, theme);
    } else {
        let items = items(
            editor,
            usize::from(geometry.body.width.saturating_sub(4)),
            geometry.body.height,
            theme,
        );
        let count = items.len();
        let rows = visible_rows(editor, geometry.body.height, count);
        let offset = rows.start;
        let visible = rows.len();
        let selected = selected_row(editor);
        let focused =
            !editor.search_editing && editor.action_focus.is_none() && editor.editing.is_none();
        let mut row_y = 0;
        let area = Rect {
            width: geometry.body.width.saturating_sub(1),
            ..geometry.body
        };
        for (index, item) in items.into_iter().enumerate().skip(offset).take(visible) {
            let spacing = row_height(editor, geometry.body.height, index);
            let list = List::new([item])
                .style(theme.app())
                .highlight_symbol("› ")
                .highlight_spacing(HighlightSpacing::Always)
                .highlight_style(theme.label(true, true).add_modifier(Modifier::BOLD));
            let row_area = Rect::new(
                area.x,
                area.y.saturating_add(row_y as u16),
                area.width,
                (spacing.saturating_sub(1).max(1) as u16)
                    .min(area.height.saturating_sub(row_y as u16)),
            );
            let mut selection =
                ListState::default().with_selected((focused && selected == index).then_some(0));
            frame.render_stateful_widget(list, row_area, &mut selection);
            row_y += spacing;
        }
        if count > visible {
            render_scrollbar_with_theme(frame, geometry.body, count, offset, visible, theme);
        }
        if count == 0 {
            frame.render_widget(
                Paragraph::new(if editor.busy {
                    "Loading settings…"
                } else {
                    "No items. Search or return to another task."
                })
                .style(theme.muted(false)),
                area,
            );
        }
    }
    frame.render_widget(
        Paragraph::new(BETA_FEATURE_SUMMARY)
            .wrap(Wrap { trim: true })
            .style(theme.muted(false)),
        geometry.beta_summary,
    );
    if let Some(edit) = &editor.editing {
        edit.render(
            frame,
            geometry.detail,
            "Value",
            "Enter accepts · Esc cancels",
            true,
            theme,
        );
    } else if let Some(picker) = &editor.path_picker
        && picker.editing
    {
        picker.input.render(
            frame,
            geometry.detail,
            "Absolute directory path",
            "Enter accepts · Esc cancels",
            true,
            theme,
        );
    } else {
        frame.render_widget(
            Paragraph::new(clean(&details(editor)))
                .wrap(Wrap { trim: true })
                .style(theme.muted(false)),
            geometry.detail,
        );
    }
    frame.render_widget(
        Paragraph::new(clean(&editor.notice))
            .wrap(Wrap { trim: true })
            .style(Style::default().fg(theme.text_status())),
        geometry.notice,
    );
    if editor.expanded_details
        || editor.confirm.is_some()
        || editor.editing.is_some()
        || editor.model_picker.is_some()
        || editor.choice_picker.is_some()
        || editor.multi_choice_picker.is_some()
        || editor.path_picker.is_some()
    {
        return;
    }
    let labels = ["Review", "Save", "Discard"];
    for (index, rect) in action_rects(geometry.actions).into_iter().enumerate() {
        let focused = editor.action_focus == Some(index);
        frame.render_widget(
            Paragraph::new(format!(
                "{} {} ",
                if focused { "›" } else { " " },
                labels[index]
            ))
            .style(if focused {
                theme.label(true, true).add_modifier(Modifier::BOLD)
            } else {
                theme.accent(false)
            }),
            rect,
        );
    }
    let x = geometry.actions.x.saturating_add(32);
    frame.render_widget(
        Paragraph::new(format!("{} unsaved", editor.dirty_count())).style(theme.muted(false)),
        Rect::new(
            x.min(geometry.actions.right()),
            geometry.actions.y,
            geometry.actions.right().saturating_sub(x),
            geometry.actions.height,
        ),
    );
}

fn draw_confirmation(
    frame: &mut Frame<'_>,
    area: Rect,
    editor: &SettingsEditor,
    action: PendingAction,
    theme: MissionControlTheme,
) {
    let message = match action {
        PendingAction::Close => "Unsaved preferences. Save before closing?",
        PendingAction::Scope => "Unsaved preferences. Save before changing scope?",
        PendingAction::Discard => {
            "Discard all preference edits? Operations and approvals stay applied."
        }
        PendingAction::ResetCache => {
            "Delete Jev cache now? Save/Discard cannot undo this operation."
        }
    };
    let rows = Layout::vertical([Constraint::Min(0), Constraint::Length(1)]).split(area);
    frame.render_widget(Paragraph::new(message).wrap(Wrap { trim: true }), rows[0]);
    let labels: &[&str] = if matches!(action, PendingAction::ResetCache | PendingAction::Discard) {
        &["Confirm", "Cancel"]
    } else {
        &["Save", "Discard", "Stay"]
    };
    let spans: Vec<_> = labels
        .iter()
        .enumerate()
        .map(|(index, label)| {
            Span::styled(
                format!(
                    "{}[{label}] ",
                    if index == editor.confirm_selected {
                        "› "
                    } else {
                        "  "
                    }
                ),
                if index == editor.confirm_selected {
                    theme.label(true, true).add_modifier(Modifier::BOLD)
                } else {
                    theme.muted(false)
                },
            )
        })
        .collect();
    frame.render_widget(Paragraph::new(Line::from(spans)), rows[1]);
}

pub(super) fn mouse(
    editor: &mut SettingsEditor,
    mouse: crossterm::event::MouseEvent,
    area: Rect,
) -> EditorRequest {
    use crossterm::event::{MouseButton, MouseEventKind};
    if editor.busy {
        return EditorRequest::None;
    }
    if matches!(
        mouse.kind,
        MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
    ) {
        return editor.key(KeyEvent::new(
            if mouse.kind == MouseEventKind::ScrollDown {
                KeyCode::Down
            } else {
                KeyCode::Up
            },
            KeyModifiers::NONE,
        ));
    }
    if mouse.kind != MouseEventKind::Down(MouseButton::Left) {
        return EditorRequest::None;
    }
    let geometry = geometry(area, editor);
    let point = (mouse.column, mouse.row).into();
    if let Some(action) = editor.confirm {
        if geometry.body.contains(point) && mouse.row == geometry.body.bottom().saturating_sub(1) {
            let widths: &[u16] =
                if matches!(action, PendingAction::Discard | PendingAction::ResetCache) {
                    &[12, 11]
                } else {
                    &[9, 12, 9]
                };
            let mut x = geometry.body.x;
            for (index, width) in widths.iter().enumerate() {
                if mouse.column >= x && mouse.column < x.saturating_add(*width) {
                    editor.confirm_selected = index;
                    return editor.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
                }
                x = x.saturating_add(*width);
            }
        }
        return EditorRequest::None;
    }
    if editor.expanded_details
        || editor.editing.is_some()
        || editor
            .path_picker
            .as_ref()
            .is_some_and(|picker| picker.editing)
    {
        return EditorRequest::None;
    }
    let picking = editor.path_picker.is_some()
        || editor.model_picker.is_some()
        || editor.choice_picker.is_some()
        || editor.multi_choice_picker.is_some();
    if !picking {
        if geometry.scope.contains(point) {
            return editor.key(KeyEvent::new(KeyCode::Char('g'), KeyModifiers::CONTROL));
        }
        if geometry.search.contains(point) {
            return editor.key(KeyEvent::new(KeyCode::Char('/'), KeyModifiers::NONE));
        }
        for (index, rect) in action_rects(geometry.actions).into_iter().enumerate() {
            if rect.contains(point) {
                return editor.footer_action(index);
            }
        }
    }
    if geometry.body.contains(point) {
        let count = if let Some(picker) = &editor.model_picker {
            picker.choices.len()
        } else if let Some(picker) = &editor.choice_picker {
            picker.choices.len()
        } else if let Some(picker) = &editor.multi_choice_picker {
            picker.choices.len()
        } else if let Some(picker) = &editor.path_picker {
            picker.entries.len() + 1
        } else {
            editor.control_count()
        };
        let mut row_y = 0;
        let selected = visible_rows(editor, geometry.body.height, count).find(|&index| {
            row_y += row_height(editor, geometry.body.height, index);
            usize::from(mouse.row - geometry.body.y) < row_y
        });
        let Some(selected) = selected else {
            return EditorRequest::None;
        };
        editor.action_focus = None;
        if let Some(picker) = &mut editor.model_picker {
            picker.selected = selected;
        } else if let Some(picker) = &mut editor.choice_picker {
            picker.selected = selected;
        } else if let Some(picker) = &mut editor.multi_choice_picker {
            picker.selected = selected;
        } else if let Some(picker) = &mut editor.path_picker {
            picker.selected = selected;
        } else {
            editor.selected = selected;
        }
        editor.search_editing = false;
        return editor.key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE));
    }
    EditorRequest::None
}
