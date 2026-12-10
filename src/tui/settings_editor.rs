mod fields;
use super::single_line_field::SingleLineField;
use crate::config::{Settings, SettingsScope};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fields::fields;
use fields::parse_value;
pub(crate) use fields::value_text;
use serde_json::{Value, json};

mod draft;
mod model_picker;
mod navigation;
mod render;
use model_picker::{ModelChoice, ModelPicker};
use navigation::{Availability, Page, PendingAction, TASKS};
pub(crate) use render::{close_control_area, draw};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum ModelControl {
    Provider { start: usize, end: usize },
    Model(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SettingsControl {
    Category(usize),
    Field(usize),
}

const REASONING_CHOICES: &[&str] = &["default", "low", "medium", "high", "x_high", "max"];
const PROTECTION_LEVEL_CHOICES: &[&str] =
    &["permissive", "relaxed", "balanced", "cautious", "strict"];
const FAILURE_POLICY_CHOICES: &[&str] = &["auto_approve", "auto_deny"];
const PROMPT_INJECTION_FAILURE_POLICY_CHOICES: &[&str] = &["annotate", "quarantine"];
const PROMPT_INJECTION_TOOL_CHOICES: &[&str] = &[
    "read",
    "view_image",
    "bash",
    "hash_edit",
    "write",
    "grep",
    "find",
    "list_files",
    "subagents",
    "web",
    "ast_grep",
    "magi_control",
];
const COMPLETION_VERIFICATION_FAILURE_POLICY_CHOICES: &[&str] =
    &["accept_with_warning", "reject_with_warning"];

#[derive(Debug, Clone, PartialEq, Eq)]
struct ChoicePicker {
    field_index: usize,
    selected: usize,
    choices: &'static [&'static str],
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct MultiChoicePicker {
    field_index: usize,
    selected: usize,
    choices: &'static [&'static str],
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum FieldType {
    Boolean,
    Number,
    Probability,
    Paths,
    Model,
    Choice(&'static [&'static str]),
    MultiChoice(&'static [&'static str]),
    Action,
    Hidden,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettingsField {
    pub path: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub tab: usize,
    section_heading: Option<&'static str>,
    subsection_heading: Option<&'static str>,
    kind: FieldType,
    original: Value,
    pub value: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SettingsEditor {
    pub scope: SettingsScope,
    pub selected: usize,
    pub fields: Vec<SettingsField>,
    pub editing: Option<SingleLineField>,
    model_picker: Option<ModelPicker>,
    choice_picker: Option<ChoicePicker>,
    multi_choice_picker: Option<MultiChoicePicker>,
    model_choices: Vec<ModelChoice>,
    pub notice: String,
    pub busy: bool,
    pub models: Vec<(String, String)>,
    collapsed_providers: std::collections::BTreeSet<String>,
    page: Page,
    history: Vec<(Page, usize)>,
    query: String,
    search_editing: bool,
    action_focus: Option<usize>,
    confirm: Option<PendingAction>,
    confirm_selected: usize,
    after_save: Option<PendingAction>,
    explicit: BTreeSet<&'static str>,
    inherited: BTreeMap<&'static str, Value>,
    removals: BTreeSet<&'static str>,
    pinned: BTreeSet<&'static str>,
    destination: String,
    tool_names: Vec<String>,
    skill_names: Vec<String>,
    profile_names: Vec<String>,
    launch_tool_enables: crate::tools::LaunchToolEnables,
    path_picker: Option<draft::PathPicker>,
    pub catalog_loading: bool,
    pub catalog_notice: String,
    expanded_details: bool,
    detail_scroll: u16,
}

pub(crate) enum EditorRequest {
    None,
    Close,
    Load(SettingsScope),
    Save,
    RefreshCatalog,
    RefreshSkills,
    OpenMcp,
    ResetJevCache,
}

impl SettingsEditor {
    pub fn loading(scope: SettingsScope) -> Self {
        Self {
            scope,
            selected: 0,
            fields: Vec::new(),
            editing: None,
            model_picker: None,
            choice_picker: None,
            multi_choice_picker: None,
            model_choices: Vec::new(),
            notice: "Loading settings…".into(),
            busy: true,
            models: Vec::new(),
            collapsed_providers: std::collections::BTreeSet::new(),
            page: Page::Home,
            history: Vec::new(),
            query: String::new(),
            search_editing: false,
            action_focus: None,
            confirm: None,
            confirm_selected: 0,
            after_save: None,
            explicit: BTreeSet::new(),
            inherited: BTreeMap::new(),
            removals: BTreeSet::new(),
            pinned: BTreeSet::new(),
            destination: String::new(),
            tool_names: Vec::new(),
            skill_names: Vec::new(),
            profile_names: Vec::new(),
            launch_tool_enables: Default::default(),
            path_picker: None,
            catalog_loading: false,
            catalog_notice: String::new(),
            expanded_details: false,
            detail_scroll: 0,
        }
    }

    pub fn loaded(&mut self, snapshot: &crate::config::SettingsEditorSnapshot) {
        self.fields = draft::draft_fields(&snapshot.settings);
        self.inherited = draft::draft_fields(&snapshot.inherited)
            .into_iter()
            .map(|field| (field.path, field.value))
            .collect();
        self.explicit = snapshot.explicit.clone();
        self.destination = snapshot.destination.clone();
        self.include_missing_models();
        self.busy = false;
        self.notice.clear();
    }

    pub fn changes(&self) -> Vec<(&'static str, Value)> {
        let image_fields: Vec<_> = self
            .fields
            .iter()
            .filter(|f| {
                f.path
                    .starts_with("capabilities.tools.view_image.vision_model.")
            })
            .collect();
        let clearing_image = image_fields.iter().all(|f| f.value.is_null())
            && image_fields.iter().any(|f| self.field_dirty(f));
        let mut changes: Vec<_> = self
            .fields
            .iter()
            .filter(|f| self.field_dirty(f))
            .filter(|f| {
                !(clearing_image
                    && f.path
                        .starts_with("capabilities.tools.view_image.vision_model."))
            })
            .map(|f| (f.path, f.value.clone()))
            .collect();
        if clearing_image {
            changes.push(("capabilities.tools.view_image.vision_model", Value::Null));
        }
        self.include_paired_changes(&mut changes);
        changes
            .into_iter()
            .filter(|(path, _)| {
                !self
                    .removals
                    .iter()
                    .any(|removed| path == removed || path.starts_with(&format!("{removed}.")))
            })
            .collect()
    }

    pub fn mark_saved(&mut self) {
        for (path, _) in self.changes() {
            self.explicit.insert(path);
        }
        for path in &self.removals {
            self.explicit
                .retain(|existing| existing != path && !existing.starts_with(&format!("{path}.")));
        }
        for field in &mut self.fields {
            field.original = field.value.clone();
        }
        self.removals.clear();
        self.pinned.clear();
        self.notice = "Settings saved. Existing work keeps its captured settings.".into();
    }

    pub fn removed_paths(&self) -> Vec<&'static str> {
        self.removals.iter().copied().collect()
    }

    pub fn after_saved(&mut self) -> EditorRequest {
        self.after_save
            .take()
            .map_or(EditorRequest::None, |action| self.finish_pending(action))
    }

    pub fn insert_paste(&mut self, text: &str) {
        if self.busy {
            return;
        }
        if self.search_editing {
            let text: String = text.chars().filter(|c| !c.is_control()).take(256).collect();
            if self.query.len() + text.len() <= 256 {
                self.query.push_str(&text);
                self.selected = 0;
            }
        } else if let Some(picker) = &mut self.path_picker {
            if picker.input.value().len() + text.len() <= 16384 {
                picker.input.insert_str(text);
            }
        } else if let Some(editor) = &mut self.editing {
            if editor.value().len().saturating_add(text.len()) > 16384 {
                self.notice = "Setting text is too large (maximum 16384 bytes).".into();
            } else {
                editor.insert_str(text);
            }
        }
    }

    fn beta_enabled(&self) -> bool {
        self.fields
            .iter()
            .any(|field| field.path == "beta" && field.value == json!(true))
    }

    fn controls(&self) -> Vec<SettingsControl> {
        let mut headings = BTreeSet::new();
        let query = self.query.to_lowercase();
        let beta = self.beta_enabled();
        self.fields
            .iter()
            .enumerate()
            .filter_map(|(index, field)| {
                let beta_feature = field.path.starts_with("sessions.psm.")
                    || field.path.starts_with("internal_tooling.jev.");
                if field.kind == FieldType::Hidden || (!beta && beta_feature) {
                    return None;
                }
                match &self.page {
                    Page::Beta if field.path == "beta" => Some(SettingsControl::Field(index)),
                    Page::Beta if field.path.starts_with("internal_tooling.jev.") => (field.path
                        == "internal_tooling.jev.enabled")
                        .then_some(SettingsControl::Category(index)),
                    Page::Beta if beta_feature => {
                        let heading = field.section_heading?;
                        headings
                            .insert(heading)
                            .then_some(SettingsControl::Category(index))
                    }
                    Page::Jev if field.path.starts_with("internal_tooling.jev.") => {
                        let heading = field.section_heading?;
                        if heading == "Jev status and diagnostics" {
                            Some(SettingsControl::Field(index))
                        } else {
                            headings
                                .insert(heading)
                                .then_some(SettingsControl::Category(index))
                        }
                    }
                    Page::Task(task) if field.tab == *task && !beta_feature => {
                        let heading = field.section_heading?;
                        if heading == TASKS[*task].0 {
                            return Some(SettingsControl::Field(index));
                        }
                        headings
                            .insert(heading)
                            .then_some(SettingsControl::Category(index))
                    }
                    Page::Group { task, heading }
                        if field.tab == *task && field.section_heading == Some(*heading) =>
                    {
                        Some(SettingsControl::Field(index))
                    }
                    Page::Browse => Some(SettingsControl::Field(index)),
                    Page::Search => {
                        let related_path = match field.path {
                            "providers.catalog.manage" => "providers.catalog.enabled",
                            "knowledge.skills.manage" => "knowledge.skills.disabled",
                            "agent.subagents.manage" => "agent.subagents.disabled",
                            "capabilities.tools.manage" => "capabilities.tools.disabled",
                            "capabilities.tools.code_mode.manage" => {
                                "capabilities.tools.code_mode.disabled"
                            }
                            _ => model_picker::MODEL_PAIRS
                                .iter()
                                .find(|(model, _)| *model == field.path)
                                .map_or("", |(_, provider)| *provider),
                        };
                        let text = format!(
                            "{} {} {} {} {} {} {}",
                            field.label,
                            field.help,
                            field.path,
                            related_path,
                            field.section_heading.unwrap_or_default(),
                            TASKS[field.tab].0,
                            match field.path {
                                "capabilities.tools.manage"
                                | "capabilities.tools.code_mode.manage" =>
                                    self.tool_names.join(" "),
                                "knowledge.skills.manage" => self.skill_names.join(" "),
                                "agent.subagents.manage" => self.profile_names.join(" "),
                                "providers.catalog.manage" => self
                                    .models
                                    .iter()
                                    .map(|(id, _)| id.as_str())
                                    .collect::<Vec<_>>()
                                    .join(" "),
                                _ => String::new(),
                            }
                        )
                        .to_lowercase();
                        query
                            .split_whitespace()
                            .all(|word| text.contains(word))
                            .then_some(SettingsControl::Field(index))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    fn current_index(&self) -> Option<usize> {
        match self.controls().get(self.selected)? {
            SettingsControl::Field(index) => Some(*index),
            SettingsControl::Category(_) => None,
        }
    }

    pub fn set_catalog(&mut self, catalog: &crate::model_catalog::CatalogForUi) {
        self.model_choices = catalog.entries.iter().map(ModelChoice::from).collect();
        let selected_id = (self.page == Page::Models && self.selected > 0)
            .then(|| self.model_controls().get(self.selected - 1).copied())
            .flatten()
            .and_then(|control| match control {
                ModelControl::Model(index) => self.models.get(index).map(|row| row.0.clone()),
                ModelControl::Provider { .. } => None,
            });
        self.models = catalog
            .entries
            .iter()
            .map(|entry| {
                (
                    entry.id.clone(),
                    format!(
                        "{} · {}",
                        entry.id,
                        entry.display_name.as_deref().unwrap_or(&entry.model)
                    ),
                )
            })
            .collect();
        self.include_missing_models();
        self.models.sort_by(|a, b| a.0.cmp(&b.0));
        self.models.dedup_by(|a, b| a.0 == b.0);
        if self.page == Page::Models {
            self.selected = selected_id
                .and_then(|id| {
                    self.model_controls()
                        .iter()
                        .position(|control| match control {
                            ModelControl::Model(index) => self.models[*index].0 == id,
                            ModelControl::Provider { .. } => false,
                        })
                        .map(|index| index + 1)
                })
                .unwrap_or_else(|| self.selected.min(self.model_controls().len()));
        }
        self.catalog_notice = catalog.notice.clone().unwrap_or_else(|| {
            if catalog.stale {
                "Using stale catalog."
            } else {
                "Catalog loaded."
            }
            .into()
        });
    }

    fn include_missing_models(&mut self) {
        if let Some(ids) = self
            .fields
            .iter()
            .find(|field| field.path == "providers.catalog.enabled")
            .and_then(|field| field.value.as_array())
        {
            for id in ids.iter().filter_map(Value::as_str) {
                if !self.models.iter().any(|(existing, _)| existing == id) {
                    self.models
                        .push((id.into(), format!("{id} · unavailable in catalog")));
                }
            }
        }
        self.models.sort_by(|a, b| a.0.cmp(&b.0));
    }

    pub fn model_enabled(&self, id: &str) -> bool {
        self.fields
            .iter()
            .find(|f| f.path == "providers.catalog.enabled")
            .and_then(|f| f.value.as_array())
            .is_some_and(|ids| ids.iter().any(|v| v.as_str() == Some(id)))
    }

    pub(super) fn model_controls(&self) -> Vec<ModelControl> {
        let mut controls = Vec::new();
        let mut start = 0;
        while start < self.models.len() {
            let provider = model_provider(&self.models[start].0);
            let mut end = start + 1;
            while end < self.models.len() && model_provider(&self.models[end].0) == provider {
                end += 1;
            }
            controls.push(ModelControl::Provider { start, end });
            if !self.collapsed_providers.contains(provider) {
                controls.extend((start..end).map(ModelControl::Model));
            }
            start = end;
        }
        controls
    }

    pub(super) fn provider_collapsed(&self, provider: &str) -> bool {
        self.collapsed_providers.contains(provider)
    }

    /// Folds or unfolds the provider group containing the selected row.
    fn set_selected_provider_collapsed(&mut self, collapsed: bool) {
        let controls = self.model_controls();
        let Some(controls_through_selected) = self
            .selected
            .checked_sub(1)
            .and_then(|index| controls.get(..=index))
        else {
            return;
        };
        let Some(header_index) = controls_through_selected
            .iter()
            .rposition(|control| matches!(control, ModelControl::Provider { .. }))
        else {
            return;
        };
        let ModelControl::Provider { start, .. } = controls[header_index] else {
            return;
        };
        let provider = model_provider(&self.models[start].0).to_owned();
        if collapsed {
            self.collapsed_providers.insert(provider);
            self.selected = header_index + 1;
        } else {
            self.collapsed_providers.remove(&provider);
        }
    }

    fn toggle_selected_model_control(&mut self) {
        let Some(control) = self
            .model_controls()
            .get(self.selected.saturating_sub(1))
            .copied()
        else {
            return;
        };
        match control {
            ModelControl::Model(index) => self.toggle_model_at(index),
            ModelControl::Provider { start, end } => {
                let enable = (start..end).any(|index| !self.model_enabled(&self.models[index].0));
                for index in start..end {
                    self.set_model_enabled_at(index, enable);
                }
            }
        }
    }

    fn set_model_enabled_at(&mut self, index: usize, enabled: bool) {
        let Some((id, _)) = self.models.get(index) else {
            return;
        };
        let id = id.clone();
        let Some(ids) = self
            .fields
            .iter_mut()
            .find(|field| field.path == "providers.catalog.enabled")
            .and_then(|field| field.value.as_array_mut())
        else {
            return;
        };
        ids.retain(|value| value.as_str() != Some(&id));
        if enabled {
            ids.push(json!(id));
        }
        ids.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
        if let Some(index) = self
            .fields
            .iter()
            .position(|field| field.path == "providers.catalog.enabled")
        {
            self.track_field_edit(index);
        }
    }
    fn toggle_model_at(&mut self, index: usize) {
        let enabled = self
            .models
            .get(index)
            .is_some_and(|(id, _)| self.model_enabled(id));
        self.set_model_enabled_at(index, !enabled);
    }

    pub fn key(&mut self, key: KeyEvent) -> EditorRequest {
        if self.busy {
            return EditorRequest::None;
        }
        if self.expanded_details {
            match key.code {
                KeyCode::Esc | KeyCode::F(1) => self.expanded_details = false,
                KeyCode::Up => self.detail_scroll = self.detail_scroll.saturating_sub(1),
                KeyCode::Down => self.detail_scroll = self.detail_scroll.saturating_add(1),
                KeyCode::PageUp => self.detail_scroll = self.detail_scroll.saturating_sub(5),
                KeyCode::PageDown => self.detail_scroll = self.detail_scroll.saturating_add(5),
                KeyCode::Home => self.detail_scroll = 0,
                _ => {}
            }
            return EditorRequest::None;
        }
        if key.code == KeyCode::F(1) && self.confirm.is_none() {
            self.expanded_details = true;
            self.detail_scroll = 0;
            return EditorRequest::None;
        }
        if self.path_picker.is_some() {
            self.path_picker_key(key);
            return EditorRequest::None;
        }
        if self.multi_choice_picker.is_some() {
            self.multi_choice_picker_key(key);
            return EditorRequest::None;
        }
        if self.choice_picker.is_some() {
            self.choice_picker_key(key);
            return EditorRequest::None;
        }
        if self.model_picker.is_some() && self.model_picker_key(key) {
            return EditorRequest::None;
        }
        if self.editing.is_some() {
            self.edit_key(key);
            return EditorRequest::None;
        }
        self.browse_key(key)
    }

    fn begin_edit(&mut self) {
        let Some(index) = self.current_index() else {
            return;
        };
        let kind = self.fields[index].kind;
        match kind {
            FieldType::Paths => self.open_path_picker(index),
            FieldType::Boolean => {
                let field = &mut self.fields[index];
                field.value = json!(!field.value.as_bool().unwrap_or(false));
                self.track_field_edit(index);
            }
            FieldType::Model => self.open_model_picker(index),
            FieldType::Choice(choices) => self.open_choice_picker(index, choices),
            FieldType::MultiChoice(choices) => self.open_multi_choice_picker(index, choices),
            FieldType::Hidden | FieldType::Action => {}
            _ => {
                let mut editor = SingleLineField::plain();
                editor.set_value(value_text(&self.fields[index].value));
                self.editing = Some(editor);
            }
        }
    }

    fn open_choice_picker(&mut self, field_index: usize, choices: &'static [&'static str]) {
        let current = self.fields[field_index].value.as_str().unwrap_or("default");
        let selected = choices
            .iter()
            .position(|choice| *choice == current)
            .unwrap_or(0);
        self.choice_picker = Some(ChoicePicker {
            field_index,
            selected,
            choices,
        });
    }

    fn choice_picker_key(&mut self, key: KeyEvent) {
        let Some(picker) = self.choice_picker.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.choice_picker = None,
            KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
            KeyCode::Down => {
                picker.selected = (picker.selected + 1).min(picker.choices.len().saturating_sub(1));
            }
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = picker.choices.len().saturating_sub(1),
            KeyCode::Enter => {
                let Some(&value) = picker.choices.get(picker.selected) else {
                    return;
                };
                let index = picker.field_index;
                self.fields[picker.field_index].value = if value == "default" {
                    Value::Null
                } else {
                    json!(value)
                };
                self.choice_picker = None;
                self.track_field_edit(index);
                self.notice = "Draft updated. Ctrl-S saves all changed fields.".into();
            }
            _ => {}
        }
    }

    fn open_multi_choice_picker(&mut self, field_index: usize, choices: &'static [&'static str]) {
        self.multi_choice_picker = Some(MultiChoicePicker {
            field_index,
            selected: 0,
            choices,
        });
    }

    fn multi_choice_picker_key(&mut self, key: KeyEvent) {
        let Some(picker) = self.multi_choice_picker.as_mut() else {
            return;
        };
        match key.code {
            KeyCode::Esc => self.multi_choice_picker = None,
            KeyCode::Up => picker.selected = picker.selected.saturating_sub(1),
            KeyCode::Down => {
                picker.selected = (picker.selected + 1).min(picker.choices.len().saturating_sub(1));
            }
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = picker.choices.len().saturating_sub(1),
            KeyCode::Enter | KeyCode::Char(' ') => {
                let Some(&choice) = picker.choices.get(picker.selected) else {
                    return;
                };
                let values = self.fields[picker.field_index]
                    .value
                    .as_array_mut()
                    .expect("multi-choice setting must be an array");
                if values.iter().any(|value| value.as_str() == Some(choice)) {
                    values.retain(|value| value.as_str() != Some(choice));
                } else {
                    values.push(json!(choice));
                    values.sort_by(|left, right| left.as_str().cmp(&right.as_str()));
                }
                let index = picker.field_index;
                self.track_field_edit(index);
                self.notice = "Draft updated. Esc returns; Ctrl-S saves all changed fields.".into();
            }
            _ => {}
        }
    }

    fn edit_key(&mut self, key: KeyEvent) {
        let Some(index) = self.current_index() else {
            return;
        };
        let editor = self.editing.as_mut().expect("editing checked by caller");
        match key.code {
            KeyCode::Esc => self.editing = None,
            KeyCode::Enter => match parse_value(self.fields[index].kind, editor.value()) {
                Ok(value) => {
                    self.fields[index].value = value;
                    self.track_field_edit(index);
                    self.editing = None;
                    self.notice = "Draft updated. Ctrl-S saves all changed fields.".into();
                }
                Err(error) => self.notice = error.into(),
            },
            KeyCode::Backspace => {
                editor.backspace();
            }
            KeyCode::Delete => {
                editor.delete_forward();
            }
            KeyCode::Left => editor.move_left(),
            KeyCode::Right => editor.move_right(),
            KeyCode::Home => editor.move_home(),
            KeyCode::End => editor.move_end(),
            KeyCode::Char(c)
                if !key
                    .modifiers
                    .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                    && editor.value().len().saturating_add(c.len_utf8()) <= 16384 =>
            {
                editor.insert_char(c);
            }
            _ => {}
        }
    }
}

fn model_provider(id: &str) -> &str {
    id.split_once('/').map_or(id, |(provider, _)| provider)
}

impl SettingsEditor {
    pub fn mouse(
        &mut self,
        mouse: crossterm::event::MouseEvent,
        area: ratatui::layout::Rect,
    ) -> EditorRequest {
        render::mouse(self, mouse, area)
    }
}
