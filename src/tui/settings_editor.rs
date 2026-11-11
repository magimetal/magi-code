mod fields;
use super::single_line_field::SingleLineField;
use crate::config::{Settings, SettingsScope};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use fields::fields;
use fields::parse_value;
pub(crate) use fields::value_text;
use serde_json::{Value, json};

mod model_picker;
mod render;
use model_picker::{ModelChoice, ModelPicker};
pub(crate) use render::{close_control_area, draw};

pub(crate) const TABS: &[&str] = &[
    "Agent settings",
    "Knowledge",
    "Models",
    "Tools",
    "Optional Features",
    "TUI",
    "PSM",
];
const AGENT_TAB: usize = 0;
pub(crate) const MODELS_TAB: usize = 2;

pub(super) fn models_scroll_offset(selected_row: usize, height: u16) -> usize {
    selected_row
        .saturating_add(1)
        .saturating_sub(usize::from(height.max(1)))
}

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

/// Tools-tab settings grouped by owning tool; a disabled tool hides its settings.
const TOOL_SETTING_PATH_PREFIXES: &[(&str, &str)] = &[
    ("capabilities.tools.code_mode.", crate::code_mode::TOOL_NAME),
    (
        "capabilities.tools.view_image.",
        crate::tools::contract::tool_name::VIEW_IMAGE,
    ),
    (
        "agent.subagents.execution.",
        crate::tools::contract::tool_name::SUBAGENTS,
    ),
    (
        "capabilities.tools.magi_control.",
        crate::tools::contract::tool_name::MAGI_CONTROL,
    ),
];

fn disabled_tool_names_including_code_mode(
    settings: &Settings,
) -> std::collections::BTreeSet<String> {
    let mut disabled = crate::config::disabled_tool_names_from_settings(settings);
    if !settings.tools.code_mode.enabled {
        disabled.insert(crate::code_mode::TOOL_NAME.to_string());
    }
    disabled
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
    pub tab: usize,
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
    expanded_categories: std::collections::BTreeSet<&'static str>,
    disabled_tools: std::collections::BTreeSet<String>,
    pub catalog_loading: bool,
    pub catalog_notice: String,
    discard_armed: bool,
    restart_required: bool,
}

pub(crate) enum EditorRequest {
    None,
    Close,
    Load(SettingsScope),
    Save,
    RefreshCatalog,
    RefreshSkills,
    OpenSkills,
    ResetJevCache,
    OpenTools,
    OpenCodeModeTools,
}

impl SettingsEditor {
    pub fn loading(scope: SettingsScope) -> Self {
        Self {
            scope,
            tab: 0,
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
            expanded_categories: std::collections::BTreeSet::new(),
            disabled_tools: std::collections::BTreeSet::new(),
            catalog_loading: false,
            catalog_notice: String::new(),
            discard_armed: false,
            restart_required: false,
        }
    }

    pub fn loaded(&mut self, settings: &Settings) {
        self.fields = fields(settings);
        self.disabled_tools = disabled_tool_names_including_code_mode(settings);
        let value = json!(settings.models.enabled);
        self.fields.push(SettingsField {
            path: "providers.catalog.enabled",
            label: "Models",
            help: "",
            tab: usize::MAX,
            section_heading: None,
            subsection_heading: None,
            kind: FieldType::Paths,
            original: value.clone(),
            value,
        });
        self.busy = false;
        self.notice = match self.scope {
            SettingsScope::Global => "You are editing global settings.",
            SettingsScope::Project => "Project values include inherited global settings.",
        }
        .into();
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
            && image_fields.iter().any(|f| !f.original.is_null());
        let mut changes: Vec<_> = self
            .fields
            .iter()
            .filter(|f| f.value != f.original)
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
    }

    pub fn mark_saved(&mut self) {
        if self.changes().is_empty() {
            return;
        }
        for field in &mut self.fields {
            field.original = field.value.clone();
        }
        self.restart_required = true;
        self.notice = "Settings saved. Restart magi-code to apply changes.".into();
    }
    pub fn sync_code_mode_settings(&mut self, settings: &crate::config::CodeModeToolSettings) {
        if let Some(field) = self
            .fields
            .iter_mut()
            .find(|field| field.path == "capabilities.tools.code_mode.compact_direct_tools")
        {
            let value = json!(settings.compact_direct_tools);
            field.original = value.clone();
            field.value = value;
        }
    }

    /// Tool picker saves return effective settings, which match Project drafts only.
    pub fn sync_tool_enabled(
        &mut self,
        changed_scope: SettingsScope,
        tool_name: &str,
        enabled: bool,
        effective_settings: &Settings,
    ) {
        match self.scope {
            SettingsScope::Project => {
                self.disabled_tools = disabled_tool_names_including_code_mode(effective_settings);
            }
            SettingsScope::Global if changed_scope == SettingsScope::Global => {
                if enabled {
                    self.disabled_tools.remove(tool_name);
                } else {
                    self.disabled_tools.insert(tool_name.to_string());
                }
            }
            SettingsScope::Global => {}
        }
        if self.tab != MODELS_TAB {
            self.selected = self.selected.min(self.controls().len().saturating_sub(1));
        }
    }

    fn setting_belongs_to_disabled_tool(&self, path: &str) -> bool {
        TOOL_SETTING_PATH_PREFIXES
            .iter()
            .any(|(prefix, tool)| path.starts_with(prefix) && self.disabled_tools.contains(*tool))
    }

    pub fn insert_paste(&mut self, text: &str) {
        if self.busy {
            return;
        }
        if let Some(editor) = &mut self.editing {
            if editor.value().len().saturating_add(text.len()) > 16384 {
                self.notice = "Setting text is too large (maximum 16384 bytes).".into();
            } else {
                editor.insert_str(text);
            }
        }
    }

    fn controls(&self) -> Vec<SettingsControl> {
        let mut controls = Vec::new();
        let mut expanded = true;
        for (index, field) in self.fields.iter().enumerate() {
            if field.tab != self.tab
                || field.kind == FieldType::Hidden
                || self.setting_belongs_to_disabled_tool(field.path)
            {
                continue;
            }
            if self.tab == AGENT_TAB
                && let Some(heading) = field.section_heading
            {
                controls.push(SettingsControl::Category(index));
                expanded = self.expanded_categories.contains(heading);
            }
            if expanded {
                controls.push(SettingsControl::Field(index));
            }
        }
        controls
    }

    fn current_index(&self) -> Option<usize> {
        match self.controls().get(self.selected)? {
            SettingsControl::Field(index) => Some(*index),
            SettingsControl::Category(_) => None,
        }
    }

    fn set_selected_category_expanded(&mut self, expanded: bool) {
        let controls = self.controls();
        let Some((selected, index)) = controls
            .iter()
            .enumerate()
            .take(self.selected + 1)
            .rev()
            .find_map(|(selected, control)| match control {
                SettingsControl::Category(index) => Some((selected, *index)),
                SettingsControl::Field(_) => None,
            })
        else {
            return;
        };
        let Some(heading) = self.fields[index].section_heading else {
            return;
        };
        if expanded {
            self.expanded_categories.insert(heading);
        } else {
            self.expanded_categories.remove(heading);
            self.selected = selected;
        }
    }

    pub fn set_catalog(&mut self, catalog: &crate::model_catalog::CatalogForUi) {
        self.model_choices = catalog.entries.iter().map(ModelChoice::from).collect();
        let selected_id = (self.tab == MODELS_TAB && self.selected > 0)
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
        self.models.sort_by(|a, b| a.0.cmp(&b.0));
        self.models.dedup_by(|a, b| a.0 == b.0);
        if self.tab == MODELS_TAB {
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

    /// Rendered list rows: selectable controls, with nonselectable spacing and group footers.
    pub(super) fn model_rows(&self) -> Vec<Option<usize>> {
        let controls = self.model_controls();
        let mut rows = vec![None];
        for (index, control) in controls.iter().enumerate() {
            if index > 0 && matches!(control, ModelControl::Provider { .. }) {
                rows.push(None);
            }
            rows.push(Some(index));
            let ends_group = !matches!(controls.get(index + 1), Some(ModelControl::Model(_)));
            if ends_group {
                rows.push(None);
            }
        }
        rows
    }

    pub(super) fn model_control_document_row(&self, control_index: usize) -> usize {
        self.model_rows()
            .iter()
            .position(|row| *row == Some(control_index))
            .unwrap_or(0)
    }

    pub(super) fn model_control_at_document_row(&self, row: usize) -> Option<usize> {
        self.model_rows().get(row).copied().flatten()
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
        if key.code != KeyCode::Esc {
            self.discard_armed = false;
        }
        let dirty = !self.changes().is_empty();
        match (key.code, key.modifiers) {
            (KeyCode::Esc, _) => {
                if dirty && !self.discard_armed {
                    self.notice =
                        "Unsaved changes: Esc again discards; any other key keeps editing.".into();
                    self.discard_armed = true;
                    return EditorRequest::None;
                }
                return EditorRequest::Close;
            }
            (KeyCode::Char('s'), KeyModifiers::CONTROL) => {
                if dirty {
                    return EditorRequest::Save;
                }
                self.notice = if self.restart_required {
                    "No changes to save. Restart magi-code to apply previously saved changes."
                } else {
                    "No changes to save."
                }
                .into();
            }
            (KeyCode::Char('g'), KeyModifiers::CONTROL) => {
                if dirty {
                    self.notice = "Save or discard changes before switching scope.".into();
                } else {
                    return EditorRequest::Load(match self.scope {
                        SettingsScope::Global => SettingsScope::Project,
                        SettingsScope::Project => SettingsScope::Global,
                    });
                }
            }
            (KeyCode::Tab, modifiers) if !modifiers.contains(KeyModifiers::SHIFT) => {
                self.tab = (self.tab + 1) % TABS.len();
                self.selected = 0;
            }
            (KeyCode::Up, _) => self.selected = self.selected.saturating_sub(1),
            (KeyCode::Left, _) if self.tab == MODELS_TAB => {
                self.set_selected_provider_collapsed(true)
            }
            (KeyCode::Right, _) if self.tab == MODELS_TAB => {
                self.set_selected_provider_collapsed(false)
            }
            (KeyCode::Left, _) if self.tab == AGENT_TAB => {
                self.set_selected_category_expanded(false);
            }
            (KeyCode::Right, _) if self.tab == AGENT_TAB => {
                self.set_selected_category_expanded(true);
            }
            (KeyCode::Down, _) => {
                let last = if self.tab == MODELS_TAB {
                    self.model_controls().len()
                } else {
                    self.controls().len().saturating_sub(1)
                };
                self.selected = (self.selected + 1).min(last);
            }
            (KeyCode::Enter, _) | (KeyCode::Char(' '), KeyModifiers::NONE) => {
                if self.tab == MODELS_TAB {
                    if self.selected == 0 {
                        if key.code == KeyCode::Enter && !self.catalog_loading {
                            return EditorRequest::RefreshCatalog;
                        }
                    } else {
                        self.toggle_selected_model_control();
                    }
                } else if let Some(SettingsControl::Category(index)) =
                    self.controls().get(self.selected)
                {
                    let expanded = self.fields[*index]
                        .section_heading
                        .is_some_and(|heading| self.expanded_categories.contains(heading));
                    self.set_selected_category_expanded(!expanded);
                } else if let Some(index) = self
                    .current_index()
                    .filter(|index| self.fields[*index].kind == FieldType::Action)
                {
                    return match self.fields[index].path {
                        "knowledge.skills.refresh" => EditorRequest::RefreshSkills,
                        "knowledge.skills.manage"
                        | "capabilities.tools.manage"
                        | "capabilities.tools.code_mode.manage"
                            if dirty =>
                        {
                            self.notice =
                                "Save or discard changes before managing availability.".into();
                            EditorRequest::None
                        }
                        "knowledge.skills.manage" => EditorRequest::OpenSkills,
                        "capabilities.tools.code_mode.manage" => EditorRequest::OpenCodeModeTools,
                        "capabilities.tools.manage" => EditorRequest::OpenTools,
                        _ => EditorRequest::ResetJevCache,
                    };
                } else {
                    self.begin_edit();
                }
            }
            _ => {}
        }
        EditorRequest::None
    }

    fn begin_edit(&mut self) {
        let Some(index) = self.current_index() else {
            return;
        };
        let kind = self.fields[index].kind;
        match kind {
            FieldType::Boolean => {
                let field = &mut self.fields[index];
                field.value = json!(!field.value.as_bool().unwrap_or(false));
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
                self.fields[picker.field_index].value = if value == "default" {
                    Value::Null
                } else {
                    json!(value)
                };
                self.choice_picker = None;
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

/// Leading header columns (`┌ ▾ `) that fold/unfold a provider group on click.
const MODEL_FOLD_ARROW_COLUMNS: u16 = 4;

impl SettingsEditor {
    pub fn mouse(
        &mut self,
        mouse: crossterm::event::MouseEvent,
        area: ratatui::layout::Rect,
    ) -> EditorRequest {
        use crossterm::event::{MouseButton, MouseEventKind};
        if matches!(
            mouse.kind,
            MouseEventKind::ScrollUp | MouseEventKind::ScrollDown
        ) {
            let arrow_key = if mouse.kind == MouseEventKind::ScrollDown {
                KeyCode::Down
            } else {
                KeyCode::Up
            };
            return self.key(KeyEvent::new(arrow_key, KeyModifiers::NONE));
        }
        if self.busy || self.tab != MODELS_TAB {
            return EditorRequest::None;
        }
        let (button, list) = render::models_geometry(area, self);
        let point = ratatui::layout::Position::new(mouse.column, mouse.row);
        if button.contains(point) && mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            self.selected = 0;
            if !self.catalog_loading {
                return EditorRequest::RefreshCatalog;
            }
        }
        let list = ratatui::layout::Rect {
            height: list.height.saturating_sub(2),
            ..list
        };
        if list.contains(point) && mouse.kind == MouseEventKind::Down(MouseButton::Left) {
            let selected_row = self.model_control_document_row(self.selected.saturating_sub(1));
            let document_row =
                models_scroll_offset(selected_row, list.height) + usize::from(mouse.row - list.y);
            if let Some(control_index) = self.model_control_at_document_row(document_row) {
                self.selected = control_index + 1;
                let clicked_fold_arrow = mouse.column < list.x + MODEL_FOLD_ARROW_COLUMNS;
                match self.model_controls()[control_index] {
                    ModelControl::Provider { start, .. } if clicked_fold_arrow => {
                        let provider = model_provider(&self.models[start].0);
                        self.set_selected_provider_collapsed(!self.provider_collapsed(provider));
                    }
                    _ => self.toggle_selected_model_control(),
                }
            }
        }
        EditorRequest::None
    }
}
