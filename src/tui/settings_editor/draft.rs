use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct PathPicker {
    pub field_index: usize,
    pub selected: usize,
    pub input: SingleLineField,
    pub entries: Vec<String>,
    pub editing: bool,
}

pub(super) fn draft_fields(settings: &Settings) -> Vec<SettingsField> {
    let mut fields = fields(settings);
    let mut add = |path, label, kind, value: Value, help| {
        fields.push(SettingsField {
            path,
            label,
            help,
            tab: 0,
            section_heading: None,
            subsection_heading: None,
            kind,
            original: value.clone(),
            value,
        });
    };
    add(
        "providers.catalog.manage",
        "Available models",
        FieldType::Action,
        json!("Open"),
        "Enable models before choosing them. This does not change the active conversation model. Catalog refresh is a separate operation.",
    );
    add(
        "providers.catalog.enabled",
        "Enabled models",
        FieldType::Hidden,
        json!(settings.models.enabled),
        "Model availability. Explicit empty lists disable all models for this scope.",
    );
    add(
        "knowledge.skills.disabled",
        "Disabled skills",
        FieldType::Hidden,
        json!(settings.skills.disabled),
        "Skill availability.",
    );
    add(
        "capabilities.tools.disabled",
        "Disabled direct tools",
        FieldType::Hidden,
        json!(settings.tools.disabled),
        "Direct tool availability; independent from Code Mode access.",
    );
    add(
        "capabilities.tools.code_mode.disabled",
        "Disabled Code Mode tools",
        FieldType::Hidden,
        json!(settings.tools.code_mode.disabled),
        "Tools available inside Code Mode; independent from direct tool access.",
    );
    add(
        "capabilities.tools.code_mode.enabled",
        "Enable Code Mode",
        FieldType::Boolean,
        json!(settings.tools.code_mode.enabled),
        "Enable the Code Mode tool. Direct and scripted tool availability are independent.",
    );
    add(
        "agent.subagents.disabled",
        "Disabled profiles",
        FieldType::Hidden,
        json!(settings.subagents.disabled),
        "Subagent profile availability.",
    );
    add(
        "agent.subagents.manage",
        "Available subagent profiles",
        FieldType::Action,
        json!("Open"),
        "Choose profiles available to subagents. Changes wait for Save.",
    );
    add(
        "capabilities.mcp.manage",
        "Review MCP server approvals",
        FieldType::Action,
        json!("Review"),
        "Separate security action: approval or revocation saves immediately in Global settings, outside this draft. Review the exact server definition before approving. Applies next launch.",
    );
    for field in &mut fields {
        let (task, group) = navigation::field_location(field.path);
        field.tab = task;
        field.section_heading = Some(group);
        field.subsection_heading = None;
        field.label = field.label.trim();
        match field.path {
            "sessions.psm.enabled" => field.label = "Maintain background summaries",
            "capabilities.tools.manage" => {
                field.label = "Direct tool availability";
                field.help = "Choose direct tools. Code Mode access is configured separately. Disabled tools remain configurable; changes wait for Save.";
            }
            "capabilities.tools.code_mode.manage" => {
                field.help = "Choose tools available inside Code Mode, independently of direct access. Changes wait for Save."
            }
            "knowledge.skills.refresh" => {
                field.label = "Rescan saved skill directories";
                field.help = "Operation: rescan saved directories without saving preference edits. Save or discard directory changes first.";
            }
            "knowledge.skills.additional_paths" => {
                field.help = "Edit one absolute directory per row. Ctrl-S accepts the list into the draft; save preferences afterward."
            }
            "internal_tooling.jev.humanize_protection.content_threshold"
            | "internal_tooling.jev.humanize_protection.humanized_threshold"
            | "internal_tooling.jev.skill_suggestion.gate_threshold"
            | "internal_tooling.jev.skill_suggestion.fit_threshold"
            | "internal_tooling.jev.compaction_timing.threshold" => {
                field.kind = FieldType::Probability
            }
            "knowledge.skills.manage" => {
                field.help = "Choose discovered skills available to agents. Changes wait for Save."
            }
            _ => {}
        }
    }
    fields.sort_by_key(|field| {
        let heading = field.section_heading.unwrap_or_default();
        let priority = match heading {
            "Available models"
            | "Jev status and diagnostics"
            | "Tool availability and MCP approvals" => 0,
            heading if heading.starts_with("Advanced") => 2,
            _ => 1,
        };
        (
            field.tab,
            field.path != "beta",
            priority,
            heading,
            field.path != "capabilities.tools.code_mode.enabled",
        )
    });
    fields
}

impl Availability {
    fn matches_entry(self, value: &Value, name: &str) -> bool {
        value.as_str().is_some_and(|entry| match self {
            Self::Tools | Self::CodeMode => {
                crate::tools::ToolCapability::canonical_dispatch_name(entry) == name
            }
            Self::Skills | Self::Subagents => entry == name,
        })
    }
}

impl SettingsEditor {
    pub fn set_availability_names(
        &mut self,
        tools: Vec<String>,
        skills: Vec<String>,
        profiles: Vec<String>,
    ) {
        self.tool_names = tools;
        self.skill_names = skills;
        self.profile_names = profiles;
        for names in [
            &mut self.tool_names,
            &mut self.skill_names,
            &mut self.profile_names,
        ] {
            names.sort();
            names.dedup();
        }
    }

    pub fn set_launch_tool_enables(
        &mut self,
        launch_tool_enables: crate::tools::LaunchToolEnables,
    ) {
        self.launch_tool_enables = launch_tool_enables;
    }

    /// Tool that --enable-tool turns on for this launch. The app computes the set from effective
    /// settings and capability ceilings; checkboxes stay tied to the draft.
    fn availability_launch_enabled(&self, kind: Availability, name: &str) -> bool {
        let enabled = match kind {
            Availability::Tools => &self.launch_tool_enables.direct,
            Availability::CodeMode => &self.launch_tool_enables.code_mode,
            Availability::Skills | Availability::Subagents => return false,
        };
        crate::tools::names::canonical_disabled_key(name).is_ok_and(|key| enabled.contains(&key))
    }

    fn audio_model_missing(&self) -> bool {
        self.fields
            .iter()
            .any(|field| field.path == model_picker::AUDIO_MODEL_PATH && field.value.is_null())
    }

    /// Why a checked or launch-enabled tool can still be unavailable, or how it was enabled.
    pub(super) fn availability_note(&self, kind: Availability, name: &str) -> &'static str {
        if matches!(kind, Availability::Tools | Availability::CodeMode)
            && name == crate::tools::contract::tool_name::LISTEN_AUDIO
            && self.audio_model_missing()
        {
            " (off: choose an audio model under Audio)"
        } else if self.availability_launch_enabled(kind, name) {
            " (enabled for this launch by --enable-tool)"
        } else {
            ""
        }
    }

    pub(super) fn field_dirty(&self, field: &SettingsField) -> bool {
        field.kind != FieldType::Action
            && (field.value != field.original
                || self.pinned.contains(field.path)
                || self
                    .removals
                    .iter()
                    .any(|path| field.path == *path || field.path.starts_with(&format!("{path}."))))
    }

    pub(super) fn dirty_count(&self) -> usize {
        self.fields
            .iter()
            .filter(|field| self.field_dirty(field))
            .count()
    }

    pub(super) fn track_field_edit(&mut self, index: usize) {
        let path = self.fields[index].path;
        let removed: Vec<_> = self
            .removals
            .iter()
            .copied()
            .filter(|removed| path == *removed || path.starts_with(&format!("{removed}.")))
            .collect();
        for removed in removed {
            self.removals.remove(removed);
            // Preserve an explicit edit even when it equals the pre-reset value.
            self.pinned.insert(path);
        }
        if path == "capabilities.tools.code_mode.enabled"
            && self.fields[index].value == json!(false)
            && let Some(dependent) = self
                .fields
                .iter()
                .position(|field| field.path == "capabilities.tools.code_mode.code_mode_only")
        {
            self.fields[dependent].value = json!(false);
            self.track_field_edit(dependent);
        }
    }

    pub(super) fn availability_rows(&self, kind: Availability) -> Vec<String> {
        let mut names = match kind {
            Availability::Tools | Availability::CodeMode => self.tool_names.clone(),
            Availability::Skills => self.skill_names.clone(),
            Availability::Subagents => self.profile_names.clone(),
        };
        if kind == Availability::Tools {
            names.push(crate::code_mode::TOOL_NAME.into());
        } else if kind == Availability::CodeMode {
            names.retain(|name| !matches!(name.as_str(), "code_mode" | "magi_control"));
        }
        // Saved exclusions set tool state, not the inventory of available tools.
        if matches!(kind, Availability::Skills | Availability::Subagents)
            && let Some(values) = self
                .fields
                .iter()
                .find(|field| field.path == kind.path())
                .and_then(|field| field.value.as_array())
        {
            names.extend(values.iter().filter_map(Value::as_str).map(str::to_string));
        }
        names.sort();
        names.dedup();
        names
    }

    pub(super) fn availability_enabled(&self, kind: Availability, name: &str) -> bool {
        if kind == Availability::Tools && name == crate::code_mode::TOOL_NAME {
            return self
                .fields
                .iter()
                .find(|field| field.path == "capabilities.tools.code_mode.enabled")
                .is_some_and(|field| field.value == json!(true));
        }
        !self
            .fields
            .iter()
            .find(|field| field.path == kind.path())
            .and_then(|field| field.value.as_array())
            .is_some_and(|values| values.iter().any(|value| kind.matches_entry(value, name)))
    }

    fn toggle_list_entry(&mut self, kind: Availability, entry: &str) {
        let Some(index) = self
            .fields
            .iter()
            .position(|field| field.path == kind.path())
        else {
            return;
        };
        let Some(values) = self.fields[index].value.as_array_mut() else {
            return;
        };
        let previous_len = values.len();
        values.retain(|value| !kind.matches_entry(value, entry));
        if values.len() == previous_len {
            values.push(json!(entry));
            values.sort_by(|a, b| a.as_str().cmp(&b.as_str()));
        }
        self.track_field_edit(index);
    }

    pub(super) fn toggle_availability(&mut self, kind: Availability) {
        let Some(name) = self.availability_rows(kind).get(self.selected).cloned() else {
            return;
        };
        if kind == Availability::Tools && name == crate::code_mode::TOOL_NAME {
            if let Some(index) = self
                .fields
                .iter()
                .position(|field| field.path == "capabilities.tools.code_mode.enabled")
            {
                self.fields[index].value = json!(!self.availability_enabled(kind, &name));
                self.track_field_edit(index);
            }
        } else {
            self.toggle_list_entry(kind, &name);
        }
        self.notice =
            "Availability draft updated. Ctrl-S saves; Esc returns without discarding.".into();
    }

    pub(super) fn prerequisite(&self, index: usize) -> Option<&'static str> {
        let path = self.fields[index].path;
        if path.starts_with("internal_tooling.jev.")
            && path != "internal_tooling.jev.enabled"
            && path != "internal_tooling.jev.reset_cache"
            && !self.fields.iter().any(|field| {
                field.path == "internal_tooling.jev.enabled" && field.value == json!(true)
            })
        {
            return Some("Inactive: enable Jev tooling; requires TYPESAFE_API_KEY after restart.");
        }
        if path.starts_with("capabilities.tools.view_image.")
            && !self.availability_enabled(Availability::Tools, "view_image")
            && !self.availability_enabled(Availability::CodeMode, "view_image")
        {
            return Some("Inactive: enable view_image in direct tools or Code Mode availability.");
        }
        if path.starts_with("capabilities.tools.listen_audio.") {
            if !self.availability_enabled(Availability::Tools, "listen_audio")
                && !self.availability_enabled(Availability::CodeMode, "listen_audio")
            {
                return Some(
                    "Inactive: enable listen_audio in direct tools or Code Mode availability.",
                );
            }
            if path != model_picker::AUDIO_MODEL_PATH && self.audio_model_missing() {
                return Some("Inactive: choose an audio model first.");
            }
        }
        if path.starts_with("capabilities.tools.code_mode.")
            && path != "capabilities.tools.code_mode.enabled"
            && !self.availability_enabled(Availability::Tools, crate::code_mode::TOOL_NAME)
        {
            return Some("Inactive: enable Code Mode to use these preferences.");
        }
        None
    }

    pub(super) fn apply_hint(&self, index: usize) -> &'static str {
        let path = self.fields[index].path;
        if path.starts_with("agent.model.") {
            "Applies to the next /new and future launches, not the current session."
        } else if path.starts_with("agent.side.")
            || path.starts_with("sessions.psm.")
            || path.starts_with("automation.")
            || path.starts_with("internal_tooling.jev.")
        {
            "Restart required to apply all changes."
        } else if path.starts_with("interface.") {
            "Applies after Save."
        } else {
            "Save updates future actions; restart to apply all changes."
        }
    }

    pub(super) fn open_path_picker(&mut self, index: usize) {
        let entries = self.fields[index]
            .value
            .as_array()
            .map(|values| {
                values
                    .iter()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        self.path_picker = Some(PathPicker {
            field_index: index,
            selected: 0,
            input: SingleLineField::plain(),
            entries,
            editing: false,
        });
    }

    pub(super) fn path_picker_key(&mut self, key: KeyEvent) {
        let Some(picker) = &mut self.path_picker else {
            return;
        };
        if picker.editing {
            match key.code {
                KeyCode::Esc => picker.editing = false,
                KeyCode::Enter => {
                    let value = picker.input.value().trim().to_string();
                    if value.is_empty() {
                        self.notice = "Enter an absolute directory path.".into();
                        return;
                    }
                    if !std::path::Path::new(&value).is_absolute() {
                        self.notice = "Skill directories must use absolute paths.".into();
                        return;
                    }
                    if picker.selected < picker.entries.len() {
                        picker.entries[picker.selected] = value;
                    } else {
                        picker.entries.push(value);
                    }
                    picker.editing = false;
                }
                KeyCode::Backspace => {
                    picker.input.backspace();
                }
                KeyCode::Delete => {
                    picker.input.delete_forward();
                }
                KeyCode::Left => picker.input.move_left(),
                KeyCode::Right => picker.input.move_right(),
                KeyCode::Home => picker.input.move_home(),
                KeyCode::End => picker.input.move_end(),
                KeyCode::Char(c)
                    if !key
                        .modifiers
                        .intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && picker.input.value().len() + c.len_utf8() <= 16384 =>
                {
                    picker.input.insert_char(c);
                }
                _ => {}
            }
            return;
        }
        match (key.code, key.modifiers) {
            (KeyCode::Esc, _) => self.path_picker = None,
            (KeyCode::Up, _) => picker.selected = picker.selected.saturating_sub(1),
            (KeyCode::Down, _) => picker.selected = (picker.selected + 1).min(picker.entries.len()),
            (KeyCode::Delete, _) if picker.selected < picker.entries.len() => {
                picker.entries.remove(picker.selected);
            }
            (KeyCode::Enter, _) => {
                picker.input.set_value(
                    picker
                        .entries
                        .get(picker.selected)
                        .cloned()
                        .unwrap_or_default(),
                );
                picker.editing = true;
            }
            (KeyCode::Char('s'), KeyModifiers::CONTROL) => {
                let index = picker.field_index;
                self.fields[index].value = json!(picker.entries);
                self.track_field_edit(index);
                self.path_picker = None;
                self.notice =
                    "Directory list accepted into draft. Ctrl-S saves all preferences.".into();
            }
            _ => {}
        }
    }
}
