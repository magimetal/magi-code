use super::single_line_field::SingleLineField;
use crate::config::{Settings, SettingsScope};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use serde_json::{Value, json};

mod model_picker;
mod render;
use model_picker::{ModelChoice, ModelPicker};
pub(crate) use render::{close_control_area, draw};

#[cfg(test)]
mod tests;

pub(crate) const TABS: &[&str] = &[
    "Context",
    "Agent settings",
    "Models",
    "Tools",
    "Internal Tooling",
    "Other",
];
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
            catalog_loading: false,
            catalog_notice: String::new(),
            discard_armed: false,
            restart_required: false,
        }
    }

    pub fn loaded(&mut self, settings: &Settings) {
        self.fields = fields(settings);
        let value = json!(settings.models.disabled);
        self.fields.push(SettingsField {
            path: "providers.catalog.disabled",
            label: "Models",
            help: "",
            tab: usize::MAX,
            section_heading: None,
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

    pub fn visible_fields(&self) -> Vec<&SettingsField> {
        self.fields
            .iter()
            .filter(|f| f.tab == self.tab && f.kind != FieldType::Hidden)
            .collect()
    }

    fn current_index(&self) -> Option<usize> {
        self.fields
            .iter()
            .enumerate()
            .filter(|(_, f)| f.tab == self.tab && f.kind != FieldType::Hidden)
            .nth(self.selected)
            .map(|(i, _)| i)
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
        !self
            .fields
            .iter()
            .find(|f| f.path == "providers.catalog.disabled")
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

    /// Rendered list rows: `Some(control_index)` for selectable rows, `None` for group footers.
    pub(super) fn model_rows(&self) -> Vec<Option<usize>> {
        let controls = self.model_controls();
        let mut rows = Vec::new();
        for (index, control) in controls.iter().enumerate() {
            rows.push(Some(index));
            let ends_expanded_group = matches!(control, ModelControl::Model(_))
                && !matches!(controls.get(index + 1), Some(ModelControl::Model(_)));
            if ends_expanded_group {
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
            .find(|field| field.path == "providers.catalog.disabled")
            .and_then(|field| field.value.as_array_mut())
        else {
            return;
        };
        ids.retain(|value| value.as_str() != Some(&id));
        if !enabled {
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
            (KeyCode::Down, _) => {
                let last = if self.tab == MODELS_TAB {
                    self.model_controls().len()
                } else {
                    self.visible_fields().len().saturating_sub(1)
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
                } else if let Some(index) = self
                    .current_index()
                    .filter(|index| self.fields[*index].kind == FieldType::Action)
                {
                    return if matches!(
                        self.fields[index].path,
                        "capabilities.tools.manage" | "capabilities.tools.code_mode.manage"
                    ) {
                        if dirty {
                            self.notice =
                                "Save or discard changes before managing tool availability.".into();
                            EditorRequest::None
                        } else {
                            if self.fields[index].path == "capabilities.tools.code_mode.manage" {
                                EditorRequest::OpenCodeModeTools
                            } else {
                                EditorRequest::OpenTools
                            }
                        }
                    } else {
                        EditorRequest::ResetJevCache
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
            KeyCode::Down => picker.selected = (picker.selected + 1).min(picker.choices.len() - 1),
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = picker.choices.len() - 1,
            KeyCode::Enter => {
                let value = picker.choices[picker.selected];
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
            KeyCode::Down => picker.selected = (picker.selected + 1).min(picker.choices.len() - 1),
            KeyCode::Home => picker.selected = 0,
            KeyCode::End => picker.selected = picker.choices.len() - 1,
            KeyCode::Enter | KeyCode::Char(' ') => {
                let choice = picker.choices[picker.selected];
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

fn parse_value(kind: FieldType, text: &str) -> Result<Value, &'static str> {
    if kind == FieldType::Paths {
        return Ok(json!(
            text.split(';')
                .map(str::trim)
                .filter(|p| !p.is_empty())
                .collect::<Vec<_>>()
        ));
    }
    if text.trim().is_empty() && kind != FieldType::Probability {
        return Ok(Value::Null);
    }
    match kind {
        FieldType::Number => text
            .trim()
            .parse::<u64>()
            .map(|n| json!(n))
            .map_err(|_| "Enter a non-negative whole number, or leave blank for default."),
        FieldType::Probability => text
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|value| (0.0..=1.0).contains(value))
            .map(|value| json!(value))
            .ok_or("Enter a number between 0 and 1."),
        _ => Ok(json!(text.trim())),
    }
}

pub(crate) fn value_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.clone(),
        Value::Array(items) => items
            .iter()
            .filter_map(Value::as_str)
            .collect::<Vec<_>>()
            .join("; "),
        _ => value.to_string(),
    }
}

fn fields(s: &Settings) -> Vec<SettingsField> {
    use FieldType::*;
    let context = s.context.clone().unwrap_or_default();
    let image = &s.tools.view_image;
    let mut fields = Vec::new();
    macro_rules! field {
        ($tab:expr, $path:literal, $label:literal, $kind:expr, $value:expr, $help:literal $(, $heading:literal)?) => {{
            let value = json!($value);
            fields.push(SettingsField {
                path: $path,
                label: $label,
                help: $help,
                tab: $tab,
                section_heading: None $(.or(Some($heading)))?,
                kind: $kind,
                original: value.clone(),
                value,
            });
        }};
    }
    field!(
        0,
        "agent.compaction.auto.enabled",
        "Automatic compaction",
        Boolean,
        s.compaction.auto.enabled,
        "Summarize older turns automatically.",
        "Compaction"
    );
    field!(
        0,
        "agent.compaction.auto.threshold_percent",
        "Auto-compact threshold (%)",
        Number,
        s.compaction.auto.threshold_percent,
        "1–100; blank disables this threshold."
    );
    field!(
        0,
        "agent.compaction.auto.threshold_tokens",
        "Auto-compact threshold (tokens)",
        Number,
        s.compaction.auto.threshold_tokens,
        "Positive token count; blank disables this threshold."
    );
    field!(
        0,
        "agent.compaction.auto.max_compactions_per_run",
        "Subagent auto compact limit",
        Number,
        s.compaction.auto.max_compactions_per_run,
        "Automatic compactions per run (including subagents). 0 removes the count cap; blank uses default 4."
    );
    field!(
        1,
        "agent.compaction.provider",
        "Compaction provider",
        Hidden,
        s.compaction.provider,
        ""
    );
    field!(
        1,
        "agent.compaction.model",
        "Compaction model",
        Model,
        s.compaction.model,
        "Choose an enabled model, or use the active conversation model. Required from another provider when Claude subscription compaction is off.",
        "Compaction"
    );
    field!(
        1,
        "agent.compaction.claude_subscription.allow_compaction",
        "Allow Claude compaction",
        Boolean,
        s.compaction.claude_subscription.allow_compaction,
        "Allow claude-subscription models to compact. Off requires a Compaction model from another provider.",
        "Claude subscription (202,000-token ceiling)"
    );
    field!(
        1,
        "agent.compaction.claude_subscription.reserve_tokens",
        "Compaction reserve (tokens)",
        Number,
        s.compaction.claude_subscription.reserve_tokens,
        "1–201999; default 16384. Subtracted from 202000 when the compaction provider is claude-subscription."
    );
    field!(
        1,
        "agent.compaction.claude_subscription.threshold_percent",
        "Claude compact threshold (%)",
        Number,
        s.compaction.claude_subscription.threshold_percent,
        "1–100; default 100% of the reduced context limit. Blank disables this trigger; automatic compaction stays enabled."
    );
    field!(
        1,
        "agent.compaction.claude_subscription.threshold_tokens",
        "Claude compact threshold (tokens)",
        Number,
        s.compaction.claude_subscription.threshold_tokens,
        "Default 202000; capped at the reduced context limit. First token or percent threshold reached wins."
    );
    field!(
        0,
        "agent.context.enabled",
        "Fallback context budget",
        Boolean,
        context.enabled,
        "Enable fallback context trimming.",
        "Fallback context"
    );
    field!(
        0,
        "agent.context.max_tokens",
        "Context token limit",
        Number,
        context.max_tokens,
        "Fallback context capacity in tokens."
    );
    field!(
        0,
        "agent.context.reserve_tokens",
        "Reserved output tokens",
        Number,
        context.reserve_tokens,
        "Tokens reserved for output."
    );
    field!(
        0,
        "agent.context.keep_recent_tokens",
        "Keep recent tokens",
        Number,
        context.keep_recent_tokens,
        "Recent conversation tokens to retain."
    );
    field!(
        1,
        "agent.subagents.execution.absolute_paths",
        "Allow outside-project paths",
        Boolean,
        s.tools.subagents.absolute_paths,
        "Allow subagents to access paths outside the project.",
        "Subagents"
    );
    field!(
        1,
        "agent.subagents.execution.max_depth",
        "Maximum nesting depth",
        Number,
        s.tools.subagents.max_depth,
        "Maximum nested subagent depth; validated on save."
    );
    field!(
        1,
        "agent.side.model",
        "Side model",
        Model,
        s.side.model,
        "Choose an enabled model, or inherit the primary provider/model when a side session starts.",
        "Side agent"
    );
    field!(
        1,
        "agent.side.provider",
        "Side provider",
        Hidden,
        s.side.provider,
        ""
    );
    field!(
        1,
        "agent.summarizer.auto_start",
        "Start summarizer automatically",
        Boolean,
        s.summarizer.auto_start,
        "Start session summaries automatically.",
        "Summary agent"
    );
    field!(
        1,
        "agent.summarizer.model",
        "Summary model",
        Model,
        s.summarizer.model,
        "Choose an enabled model, or use the active conversation model."
    );
    field!(
        1,
        "agent.summarizer.provider",
        "Summary provider",
        Hidden,
        s.summarizer.provider,
        ""
    );
    field!(
        1,
        "agent.summarizer.reasoning",
        "Summary reasoning",
        Choice(REASONING_CHOICES),
        s.summarizer.reasoning,
        "default, low, medium, high, x_high, max; blank uses default."
    );
    field!(
        1,
        "sessions.titles.enabled",
        "Generate session titles",
        Boolean,
        s.session_titles.enabled,
        "Automatically name sessions.",
        "Session titles"
    );
    field!(
        1,
        "sessions.titles.model",
        "Title model",
        Model,
        s.session_titles.model,
        "Choose an enabled model. Clear only when session titles are disabled."
    );
    field!(
        1,
        "sessions.titles.provider",
        "Title provider",
        Hidden,
        s.session_titles.provider,
        ""
    );
    field!(
        4,
        "internal_tooling.jev.enabled",
        "Enable Jev tooling",
        Boolean,
        s.jev.enabled,
        "Enable TypeSafe Jev features. Requires TYPESAFE_API_KEY after restart.",
        "Jev"
    );
    field!(
        4,
        "internal_tooling.jev.show_debug_messages",
        "  Show Jev debug messages",
        Boolean,
        s.jev.show_debug_messages,
        "Show successful Jev diagnostics. Warnings remain visible when disabled."
    );
    field!(
        4,
        "internal_tooling.jev.bash_protection.enabled",
        "  Enable Bash protection",
        Boolean,
        s.jev.bash_protection.enabled,
        "Used only when Jev tooling is enabled. Score bash commands before execution and request approval for risky commands.",
        "  Bash protection"
    );
    field!(
        4,
        "internal_tooling.jev.bash_protection.protection_level",
        "  Protection level",
        Choice(PROTECTION_LEVEL_CHOICES),
        s.jev.bash_protection.protection_level,
        "Used only when Jev tooling is enabled. permissive, relaxed, balanced, cautious, or strict."
    );
    field!(
        4,
        "internal_tooling.jev.bash_protection.failure_policy",
        "  API failure policy",
        Choice(FAILURE_POLICY_CHOICES),
        s.jev.bash_protection.failure_policy,
        "Used only when Jev tooling is enabled. auto_approve or auto_deny; defaults to auto_approve."
    );
    field!(
        4,
        "internal_tooling.jev.bash_file_tracking.enabled",
        "  Track Bash file activity",
        Boolean,
        s.jev.bash_file_tracking.enabled,
        "Infer reads, writes, and edits for Session files. Sends bounded, redacted commands to TypeSafe; guesses never grant edit permissions. Requires restart.",
        "  Bash file tracking"
    );
    field!(
        4,
        "internal_tooling.jev.humanize_protection.enabled",
        "  Enable prose protection",
        Boolean,
        s.jev.humanize_protection.enabled,
        "Used only when Jev tooling is enabled. Check comments and documentation before write and hash_edit calls.",
        "  Prose protection"
    );
    field!(
        4,
        "internal_tooling.jev.humanize_protection.content_threshold",
        "  Prose detection threshold",
        Number,
        s.jev.humanize_protection.content_threshold,
        "Used only when Jev tooling is enabled. Probability from 0 to 1 required to treat a change as comments or documentation."
    );
    field!(
        4,
        "internal_tooling.jev.humanize_protection.humanized_threshold",
        "  Humanized threshold",
        Number,
        s.jev.humanize_protection.humanized_threshold,
        "Used only when Jev tooling is enabled. Probability from 0 to 1 required to allow comments or documentation."
    );
    field!(
        4,
        "internal_tooling.jev.humanize_protection.failure_policy",
        "  API failure policy",
        Choice(FAILURE_POLICY_CHOICES),
        s.jev.humanize_protection.failure_policy,
        "Used only when Jev tooling is enabled. auto_approve or auto_deny; defaults to auto_deny."
    );
    field!(
        4,
        "internal_tooling.jev.prompt_injection_protection.enabled",
        "  Assess tool output",
        Boolean,
        s.jev.prompt_injection_protection.enabled,
        "Assess untrusted tool output for prompt injection. Defaults to observe-only.",
        "  Prompt injection protection"
    );
    field!(
        4,
        "internal_tooling.jev.prompt_injection_protection.enforcement_enabled",
        "  Enforce decisions",
        Boolean,
        s.jev.prompt_injection_protection.enforcement_enabled,
        "Annotate or withhold risky output from provider context. Leave disabled to observe only."
    );
    field!(
        4,
        "internal_tooling.jev.prompt_injection_protection.protection_level",
        "  Protection level",
        Choice(PROTECTION_LEVEL_CHOICES),
        s.jev.prompt_injection_protection.protection_level,
        "Choose permissive, relaxed, balanced, cautious, or strict. Balanced is the default."
    );
    field!(
        4,
        "internal_tooling.jev.prompt_injection_protection.max_assessed_bytes",
        "  Maximum assessed bytes",
        Number,
        s.jev.prompt_injection_protection.max_assessed_bytes,
        "Bound sent to Jev; truncation appears in diagnostics."
    );
    field!(
        4,
        "internal_tooling.jev.prompt_injection_protection.failure_policy",
        "  API failure policy",
        Choice(PROMPT_INJECTION_FAILURE_POLICY_CHOICES),
        s.jev.prompt_injection_protection.failure_policy,
        "annotate or quarantine; defaults to quarantine."
    );
    field!(
        4,
        "internal_tooling.jev.prompt_injection_protection.tools",
        "  Protected tools",
        MultiChoice(PROMPT_INJECTION_TOOL_CHOICES),
        s.jev.prompt_injection_protection.tools,
        "Select tool outputs assessed for prompt injection. Defaults to web."
    );

    field!(
        4,
        "internal_tooling.jev.completion_verification.enabled",
        "  Verify completions",
        Boolean,
        s.jev.completion_verification.enabled,
        "Assess terminal assistant responses with bounded Jev judgments. Defaults to observe-only.",
        "  Completion verification"
    );
    field!(
        4,
        "internal_tooling.jev.completion_verification.enforcement_enabled",
        "  Enforce completion decisions",
        Boolean,
        s.jev.completion_verification.enforcement_enabled,
        "Allow one bounded corrective continuation or disclose limitations."
    );
    field!(
        4,
        "internal_tooling.jev.completion_verification.threshold",
        "  Completion threshold",
        Probability,
        s.jev.completion_verification.threshold,
        "Probability threshold from 0 to 1 for completion dimensions."
    );
    field!(
        4,
        "internal_tooling.jev.completion_verification.max_state_bytes",
        "  Maximum evidence bytes",
        Number,
        s.jev.completion_verification.max_state_bytes,
        "Maximum bounded evidence sent to Jev."
    );
    field!(
        4,
        "internal_tooling.jev.completion_verification.max_continuations",
        "  Maximum continuations",
        Number,
        s.jev.completion_verification.max_continuations,
        "Maximum verifier-triggered continuations per user turn."
    );
    field!(
        4,
        "internal_tooling.jev.completion_verification.failure_policy",
        "  Verifier failure policy",
        Choice(COMPLETION_VERIFICATION_FAILURE_POLICY_CHOICES),
        s.jev.completion_verification.failure_policy,
        "accept_with_warning or reject_with_warning."
    );

    field!(
        4,
        "internal_tooling.jev.skill_suggestion.enabled",
        "  Suggest skills",
        Boolean,
        s.jev.skill_suggestion.enabled,
        "Used only when Jev tooling is enabled. Before each typed prompt, Jev ranks skills and adds one hint naming the best fit. Off sends requests unchanged.",
        "  Skill suggestion"
    );
    field!(
        4,
        "internal_tooling.jev.skill_suggestion.gate_threshold",
        "  Skill need threshold",
        Number,
        s.jev.skill_suggestion.gate_threshold,
        "Probability from 0 to 1 that a prompt needs any skill before candidates are checked."
    );
    field!(
        4,
        "internal_tooling.jev.skill_suggestion.fit_threshold",
        "  Skill fit threshold",
        Number,
        s.jev.skill_suggestion.fit_threshold,
        "Probability from 0 to 1 that the best candidate fits before it is suggested."
    );

    field!(
        4,
        "internal_tooling.jev.compaction_timing.enabled",
        "  Compact at task boundaries",
        Boolean,
        s.jev.compaction_timing.enabled,
        "Used only when Jev tooling and auto-compaction are enabled. Between the soft threshold and the auto-compaction threshold, compact early when Jev judges the new prompt starts unrelated work. Off keeps current timing.",
        "  Compaction timing"
    );
    field!(
        4,
        "internal_tooling.jev.compaction_timing.soft_threshold_percent",
        "  Soft threshold percent",
        Number,
        s.jev.compaction_timing.soft_threshold_percent,
        "Context percentage from 1 to 99 where early compaction checks begin."
    );
    field!(
        4,
        "internal_tooling.jev.compaction_timing.threshold",
        "  Task boundary threshold",
        Number,
        s.jev.compaction_timing.threshold,
        "Probability from 0 to 1 required to compact early."
    );

    field!(
        4,
        "internal_tooling.jev.reset_cache",
        "Reset Jev cache",
        Action,
        "Reset",
        "Delete all cached Jev responses. New requests will call TypeSafe again."
    );

    field!(
        5,
        "automation.integrations.herdr.enabled",
        "Herdr integration",
        Boolean,
        s.integrations.herdr.enabled,
        "Enable Herdr integration after restart.",
        "Integrations"
    );
    field!(
        3,
        "capabilities.tools.manage",
        "Enable/disable tools",
        Action,
        "Open",
        "Choose which built-in, Code Mode, and MCP tools are available.",
        "Tool availability"
    );
    field!(
        3,
        "capabilities.tools.view_image.absolute_paths",
        "Images outside project",
        Boolean,
        image.absolute_paths,
        "Allow image reads outside the project.",
        "View image"
    );
    field!(
        3,
        "capabilities.tools.view_image.max_image_bytes",
        "Maximum image bytes",
        Number,
        image.max_image_bytes,
        "Positive byte limit; validated on save."
    );
    field!(
        3,
        "capabilities.tools.view_image.vision_model.provider",
        "Image provider",
        Hidden,
        image.vision_model.as_ref().map(|m| &m.provider),
        ""
    );
    field!(
        3,
        "capabilities.tools.view_image.vision_model.model",
        "Image model",
        Model,
        image.vision_model.as_ref().map(|m| &m.model),
        "Choose an enabled model, or clear the image model override."
    );
    field!(
        3,
        "capabilities.tools.code_mode.compact_direct_tools",
        "Compact direct tools",
        Boolean,
        s.tools.code_mode.compact_direct_tools,
        "Hide inventory and MCP tools from direct calls; requires Code Mode.",
        "Code Mode"
    );
    field!(
        3,
        "capabilities.tools.code_mode.nudges_enabled",
        "Suggest mechanical batches",
        Boolean,
        s.tools.code_mode.nudges_enabled,
        "At most one advisory hint per turn; never forces batching."
    );
    field!(
        3,
        "capabilities.tools.code_mode.manage",
        "Manage Code Mode tools",
        Action,
        Value::Null,
        "Choose tools available inside Code Mode, independently of direct tools."
    );
    field!(
        3,
        "capabilities.tools.code_mode.limits.max_source_bytes",
        "Maximum source bytes",
        Number,
        s.tools.code_mode.limits.max_source_bytes,
        "1 to 1048576 UTF-8 bytes of JavaScript source."
    );
    field!(
        3,
        "capabilities.tools.code_mode.limits.max_inner_calls",
        "Maximum inner calls",
        Number,
        s.tools.code_mode.limits.max_inner_calls,
        "1 to 1000 synchronous calls per batch."
    );
    field!(
        3,
        "capabilities.tools.code_mode.limits.max_runtime_ms",
        "JavaScript time budget (milliseconds)",
        Number,
        s.tools.code_mode.limits.max_runtime_ms,
        "1 to 3600000 milliseconds; excludes host-tool wait time."
    );
    field!(
        3,
        "capabilities.tools.code_mode.limits.max_memory_bytes",
        "Sandbox memory bytes",
        Number,
        s.tools.code_mode.limits.max_memory_bytes,
        "1048576 to 268435456 bytes; exhausting memory terminates the batch."
    );
    field!(
        3,
        "capabilities.tools.code_mode.limits.max_inner_result_bytes",
        "Maximum SDK response bytes",
        Number,
        s.tools.code_mode.limits.max_inner_result_bytes,
        "1 to 16777216 bytes, including discovery responses."
    );
    field!(
        3,
        "capabilities.tools.code_mode.limits.max_total_result_bytes",
        "Aggregate SDK response bytes",
        Number,
        s.tools.code_mode.limits.max_total_result_bytes,
        "1 to 67108864 bytes per batch, including discovery."
    );
    field!(
        3,
        "capabilities.tools.code_mode.limits.max_return_bytes",
        "Maximum returned bytes",
        Number,
        s.tools.code_mode.limits.max_return_bytes,
        "1 to 4194304 JSON bytes; host warnings remain separate."
    );
    field!(
        5,
        "interface.tui.subagent_card_rows",
        "Subagent card rows",
        Number,
        s.tui.subagent_card_rows,
        "1–50 rows; blank uses default.",
        "Appearance"
    );
    field!(
        5,
        "interface.tui.autocomplete.respects_gitignore",
        "Autocomplete respects gitignore",
        Boolean,
        s.file_autocomplete_respects_gitignore,
        "Hide ignored files from file completion."
    );
    field!(
        0,
        "knowledge.skills.additional_paths",
        "Additional skill directories",
        Paths,
        s.skills.additional_paths,
        "Separate paths with semicolons; blank clears the list.",
        "Skill directories"
    );
    field!(
        1,
        "providers.streaming.semantic_progress_timeout_seconds",
        "Main stream timeout (seconds)",
        Number,
        s.provider_stream.semantic_progress_timeout_seconds,
        "Seconds without semantic progress; blank uses default.",
        "Streaming"
    );
    field!(
        1,
        "providers.streaming.subagent_semantic_progress_timeout_seconds",
        "Subagent stream timeout (seconds)",
        Number,
        s.provider_stream.subagent_semantic_progress_timeout_seconds,
        "Seconds without semantic progress; blank uses default."
    );
    field!(
        3,
        "capabilities.tools.magi_control.compact",
        "Allow agent-requested compaction",
        Boolean,
        s.tools.magi_control.compact,
        "Allow compact through magi_control. Context usage remains available; disable the whole tool through tool availability.",
        "Magi control"
    );
    fields
}

fn model_provider(id: &str) -> &str {
    id.split_once('/').map_or(id, |(provider, _)| provider)
}

/// Leading header columns (`┌─ ▾`) that fold/unfold a provider group on click.
const MODEL_FOLD_ARROW_COLUMNS: u16 = 5;

impl SettingsEditor {
    pub fn mouse(
        &mut self,
        mouse: crossterm::event::MouseEvent,
        area: ratatui::layout::Rect,
    ) -> EditorRequest {
        use crossterm::event::{MouseButton, MouseEventKind};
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
        if list.contains(point) {
            let controls = self.model_controls();
            match mouse.kind {
                MouseEventKind::ScrollDown => {
                    self.selected = (self.selected + 1).min(controls.len())
                }
                MouseEventKind::ScrollUp => self.selected = self.selected.saturating_sub(1),
                MouseEventKind::Down(MouseButton::Left) => {
                    let selected_row =
                        self.model_control_document_row(self.selected.saturating_sub(1));
                    let document_row = models_scroll_offset(selected_row, list.height)
                        + usize::from(mouse.row - list.y);
                    if let Some(control_index) = self.model_control_at_document_row(document_row) {
                        self.selected = control_index + 1;
                        let clicked_fold_arrow = mouse.column < list.x + MODEL_FOLD_ARROW_COLUMNS;
                        match self.model_controls()[control_index] {
                            ModelControl::Provider { start, .. } if clicked_fold_arrow => {
                                let provider = model_provider(&self.models[start].0);
                                self.set_selected_provider_collapsed(
                                    !self.provider_collapsed(provider),
                                );
                            }
                            _ => self.toggle_selected_model_control(),
                        }
                    }
                }
                _ => {}
            }
        }
        EditorRequest::None
    }
}
