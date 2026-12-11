use super::*;

pub(super) const TASKS: &[(&str, &str)] = &[
    (
        "Choose models",
        "New session defaults, availability, and timeouts",
    ),
    (
        "Manage agents and skills",
        "Supporting agents, profiles, and skills",
    ),
    (
        "Control tools and access",
        "Tools, Code Mode, images, and MCP approvals",
    ),
    (
        "Manage sessions and context",
        "Compaction, summaries, and session titles",
    ),
    (
        "Change interface and integrations",
        "Prompt customization, display, and file completion\nDiff/changes with inline agent comments, and Herdr",
    ),
    (
        "Beta features",
        "Beta opt-in, Jev, and background session summaries",
    ),
];

const BETA_TASK_INDEX: usize = 5;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Availability {
    Tools,
    CodeMode,
    Skills,
    Subagents,
}

impl Availability {
    pub(super) fn path(self) -> &'static str {
        match self {
            Self::Tools => "capabilities.tools.disabled",
            Self::CodeMode => "capabilities.tools.code_mode.disabled",
            Self::Skills => "knowledge.skills.disabled",
            Self::Subagents => "agent.subagents.disabled",
        }
    }

    pub(super) fn title(self) -> &'static str {
        match self {
            Self::Tools => "Direct tool availability",
            Self::CodeMode => "Code Mode tool availability",
            Self::Skills => "Skill availability",
            Self::Subagents => "Subagent profiles",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Page {
    Home,
    Task(usize),
    Group { task: usize, heading: &'static str },
    Browse,
    Beta,
    Jev,
    Search,
    Models,
    Availability(Availability),
    Review,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PendingAction {
    Close,
    Scope,
    Discard,
    ResetCache,
}

/// One canonical destination per field, independent of the historical tab order.
pub(super) fn field_location(path: &str) -> (usize, &'static str) {
    if path == "beta" {
        return (BETA_TASK_INDEX, "Beta features");
    }
    if path.starts_with("agent.model.") {
        return (0, "New session defaults");
    }
    if path.starts_with("providers.") {
        return (
            0,
            if path.starts_with("providers.streaming.") {
                "Advanced response timeouts"
            } else {
                "Available models"
            },
        );
    }
    if path.starts_with("agent.side.") {
        return (1, "Side agent");
    }
    if path.starts_with("agent.primary_agents.") {
        return (1, "Primary agent");
    }
    if path.starts_with("agent.subagents.") {
        return (1, "Subagent profiles and execution");
    }
    if path.starts_with("knowledge.skills.") {
        return (1, "Skills");
    }
    if path.starts_with("internal_tooling.jev.") {
        let heading = if path.contains(".bash_protection.") {
            "Bash protection"
        } else if path.contains(".bash_file_tracking.") {
            "Bash file tracking"
        } else if path.contains(".humanize_protection.") {
            "Humanize protection"
        } else if path.contains(".prompt_injection_protection.") {
            "Prompt injection protection"
        } else if path.contains(".completion_verification.") {
            "Completion checks"
        } else if path.contains(".skill_suggestion.") {
            "Skill suggestions"
        } else if path.contains(".compaction_timing.") {
            "Compaction timing"
        } else {
            "Jev status and diagnostics"
        };
        return (BETA_TASK_INDEX, heading);
    }
    if path == "interface.tui.changes_enabled" {
        return (4, TASKS[4].0);
    }
    if path.starts_with("interface.tui.prompt_visibility.") {
        return (4, "Prompt visibility");
    }
    if path.starts_with("interface.") || path.starts_with("automation.") {
        return (
            4,
            if path.starts_with("automation.") {
                "Integrations"
            } else {
                "Display and file completion"
            },
        );
    }
    if path.starts_with("agent.compaction.")
        || path.starts_with("agent.context.")
        || path == "capabilities.tools.magi_control.compact"
    {
        let advanced = path.starts_with("agent.context.")
            || path.contains("threshold_")
            || path.ends_with("max_compactions_per_run");
        return (
            3,
            if advanced {
                "Advanced context limits"
            } else {
                "Conversation context"
            },
        );
    }
    if path.starts_with("agent.summarizer.") {
        return (3, "Summary agent");
    }
    if path.starts_with("sessions.titles.") {
        return (3, "Session titles");
    }
    if path.starts_with("sessions.psm.") {
        return (BETA_TASK_INDEX, "Background session summaries (PSM)");
    }
    if path.starts_with("capabilities.tools.code_mode.") {
        return (
            2,
            if path.contains(".limits.") {
                "Advanced Code Mode limits"
            } else {
                "Code Mode"
            },
        );
    }
    if path.starts_with("capabilities.tools.view_image.") {
        return (2, "Images");
    }
    (2, "Tool availability and MCP approvals")
}

impl SettingsEditor {
    pub(crate) fn open_model_availability(&mut self) {
        self.open_page(Page::Models);
    }

    pub(crate) fn open_skill_availability(&mut self) {
        self.open_page(Page::Availability(Availability::Skills));
    }

    pub(super) fn open_page(&mut self, page: Page) {
        if self.history.len() < 8 {
            self.history.push((self.page.clone(), self.selected));
        }
        self.page = page;
        self.selected = 0;
        self.action_focus = None;
    }

    fn back(&mut self) -> EditorRequest {
        if let Some((page, selected)) = self.history.pop() {
            self.page = page;
            self.selected = selected;
            self.action_focus = None;
            EditorRequest::None
        } else if self.dirty_count() > 0 {
            self.confirm = Some(PendingAction::Close);
            self.confirm_selected = 2;
            EditorRequest::None
        } else {
            EditorRequest::Close
        }
    }

    pub(super) fn title(&self) -> String {
        match &self.page {
            Page::Home => "Settings".into(),
            Page::Task(task) => format!("Settings > {}", TASKS[*task].0),
            Page::Group { heading, .. } => format!("Settings > {heading}"),
            Page::Beta => "Settings > Beta features".into(),
            Page::Jev => "Settings > Beta features > Jev".into(),
            Page::Browse => "Settings > Browse every setting".into(),
            Page::Search => "Settings > Search".into(),
            Page::Models => "Settings > Available models".into(),
            Page::Availability(kind) => format!("Settings > {}", kind.title()),
            Page::Review => "Settings > Review changes".into(),
        }
    }

    pub(super) fn origin_label(&self, index: usize) -> &'static str {
        let field = &self.fields[index];
        if self.path_removed(field.path) {
            if self.scope == SettingsScope::Project {
                "Draft: use Global value"
            } else {
                "Draft: use application default"
            }
        } else if field.value != field.original || self.pinned.contains(field.path) {
            "Unsaved override"
        } else if self.explicit.contains(field.path) {
            if self.scope == SettingsScope::Project {
                "Set for this project"
            } else {
                "Set in Global settings"
            }
        } else if self.scope == SettingsScope::Project {
            "Inherited from Global / application default"
        } else {
            "Application default"
        }
    }

    fn reset_or_pin_index(&self) -> Option<usize> {
        match self.page {
            Page::Models => self
                .fields
                .iter()
                .position(|field| field.path == "providers.catalog.enabled"),
            Page::Availability(kind) => self
                .fields
                .iter()
                .position(|field| field.path == kind.path()),
            _ => self.current_index(),
        }
    }

    fn pin_current(&mut self) {
        if let Some(index) = self.reset_or_pin_index()
            && self.fields[index].kind != FieldType::Action
        {
            self.track_field_edit(index);
            self.pinned.insert(self.fields[index].path);
            if let Some((_, provider)) = model_picker::MODEL_PAIRS
                .iter()
                .find(|(model, _)| *model == self.fields[index].path)
                && let Some(provider_index) =
                    self.fields.iter().position(|field| field.path == *provider)
            {
                self.track_field_edit(provider_index);
                self.pinned.insert(self.fields[provider_index].path);
            }
            self.notice =
                "Override staged, even if equal to inherited value. Save applies it.".into();
        }
    }

    pub(super) fn reset_current(&mut self) {
        let index = self.reset_or_pin_index();
        let Some(index) = index else {
            return;
        };
        if matches!(self.fields[index].kind, FieldType::Action) {
            return;
        }
        let path = self.fields[index].path;
        let mut paths = vec![path];
        if let Some(pair) = model_picker::MODEL_PAIRS
            .iter()
            .find(|(model, provider)| *model == path || *provider == path)
        {
            paths = vec![pair.0, pair.1];
        }
        if path.starts_with("capabilities.tools.view_image.vision_model.") {
            // Remove the optional selection as a group, not a pair of null leaves.
            paths = vec!["capabilities.tools.view_image.vision_model"];
        }
        for path in paths {
            for field in &mut self.fields {
                if (field.path == path || field.path.starts_with(&format!("{path}.")))
                    && let Some(value) = self.inherited.get(field.path)
                {
                    field.value = value.clone();
                    self.pinned.remove(field.path);
                }
            }
            self.removals.insert(path);
        }
        if path == "capabilities.tools.code_mode.enabled"
            && self.fields[index].value == json!(false)
            && let Some(dependent) = self.fields.iter().position(|field| {
                field.path == "capabilities.tools.code_mode.code_mode_only"
                    && field.value == json!(true)
            })
        {
            self.fields[dependent].value = json!(false);
            self.track_field_edit(dependent);
        }
        self.include_missing_models();
        self.notice = "Reset staged. Save applies it; Discard keeps saved preferences.".into();
    }

    pub(super) fn discard(&mut self) {
        for field in &mut self.fields {
            field.value = field.original.clone();
        }
        self.removals.clear();
        self.pinned.clear();
        self.notice = "Preference edits discarded. Operations and approvals are unaffected.".into();
    }

    pub(super) fn path_removed(&self, path: &str) -> bool {
        self.removals
            .iter()
            .any(|removed| path == *removed || path.starts_with(&format!("{removed}.")))
    }

    pub fn save_failed(&mut self) {
        self.after_save = None;
    }

    pub(super) fn draft_changed(&mut self) {
        self.notice = "Draft updated. Ctrl-S saves all preference edits.".into();
    }

    fn confirm_key(&mut self, key: KeyEvent) -> EditorRequest {
        let Some(action) = self.confirm else {
            return EditorRequest::None;
        };
        let simple = matches!(action, PendingAction::Discard | PendingAction::ResetCache);
        let last = if simple { 1 } else { 2 };
        match key.code {
            KeyCode::Esc => self.confirm = None,
            KeyCode::Left | KeyCode::Up => {
                self.confirm_selected = self.confirm_selected.saturating_sub(1)
            }
            KeyCode::Right | KeyCode::Down | KeyCode::Tab => {
                self.confirm_selected = (self.confirm_selected + 1) % (last + 1)
            }
            KeyCode::Enter => {
                let selected = self.confirm_selected;
                self.confirm = None;
                if selected == last {
                    return EditorRequest::None;
                }
                if simple {
                    if action == PendingAction::ResetCache {
                        return EditorRequest::ResetJevCache;
                    }
                    self.discard();
                } else if selected == 0 {
                    self.after_save = Some(action);
                    return EditorRequest::Save;
                } else {
                    self.discard();
                    return self.finish_pending(action);
                }
            }
            _ => {}
        }
        EditorRequest::None
    }

    pub(super) fn finish_pending(&mut self, action: PendingAction) -> EditorRequest {
        match action {
            PendingAction::Close => EditorRequest::Close,
            PendingAction::Scope => EditorRequest::Load(self.scope.toggle()),
            _ => EditorRequest::None,
        }
    }

    pub(super) fn footer_action(&mut self, action: usize) -> EditorRequest {
        match action {
            0 => {
                self.open_page(Page::Review);
            }
            1 if self.dirty_count() > 0 => return EditorRequest::Save,
            2 if self.dirty_count() > 0 => {
                self.confirm = Some(PendingAction::Discard);
                self.confirm_selected = 1;
            }
            _ => {}
        }
        EditorRequest::None
    }

    pub(super) fn browse_key(&mut self, key: KeyEvent) -> EditorRequest {
        if self.confirm.is_some() {
            return self.confirm_key(key);
        }
        if self.search_editing {
            match (key.code, key.modifiers) {
                (KeyCode::Esc, _) => {
                    self.search_editing = false;
                    return self.back();
                }
                (KeyCode::Enter, _) => {
                    self.search_editing = false;
                    return self.activate();
                }
                (KeyCode::Down | KeyCode::Tab, _) => self.search_editing = false,
                (KeyCode::Char('u'), KeyModifiers::CONTROL) => {
                    self.query.clear();
                    self.selected = 0;
                }
                (KeyCode::Backspace, _) => {
                    self.query.pop();
                    self.selected = 0;
                }
                (KeyCode::Char(c), modifiers)
                    if !modifiers.intersects(KeyModifiers::CONTROL | KeyModifiers::ALT)
                        && self.query.len() + c.len_utf8() <= 256 =>
                {
                    self.query.push(c);
                    self.selected = 0;
                }
                _ => {}
            }
            return EditorRequest::None;
        }
        match (key.code, key.modifiers) {
            (KeyCode::Esc, _) => return self.back(),
            (KeyCode::Char('s'), KeyModifiers::CONTROL) => {
                if self.dirty_count() > 0 {
                    return EditorRequest::Save;
                }
                self.notice = "No changes to save.".into();
            }
            (KeyCode::Char('g'), KeyModifiers::CONTROL) => {
                if self.dirty_count() > 0 {
                    self.confirm = Some(PendingAction::Scope);
                    self.confirm_selected = 2;
                } else {
                    return EditorRequest::Load(self.scope.toggle());
                }
            }
            (KeyCode::Char('/'), KeyModifiers::NONE)
            | (KeyCode::Char('f'), KeyModifiers::CONTROL) => {
                if self.page != Page::Search {
                    self.open_page(Page::Search);
                }
                self.action_focus = None;
                self.search_editing = true;
            }
            (KeyCode::Char('r'), KeyModifiers::CONTROL) => self.reset_current(),
            (KeyCode::Char('o'), KeyModifiers::CONTROL) => self.pin_current(),
            (KeyCode::Tab, _) => {
                self.action_focus = match self.action_focus {
                    None => Some(0),
                    Some(0) => Some(1),
                    Some(1) => Some(2),
                    _ => None,
                };
            }
            (KeyCode::BackTab, _) => {
                self.action_focus = match self.action_focus {
                    None => Some(2),
                    Some(0) => None,
                    Some(action) => Some(action - 1),
                };
            }
            (KeyCode::Left, _) if self.action_focus.is_some() => {
                self.action_focus = self.action_focus.and_then(|action| action.checked_sub(1));
            }
            (KeyCode::Right, _) if self.action_focus.is_some() => {
                self.action_focus = self
                    .action_focus
                    .filter(|action| *action < 2)
                    .map(|action| action + 1);
            }
            (KeyCode::Up | KeyCode::Down, _) if self.action_focus.is_some() => {
                self.action_focus = None;
            }
            (KeyCode::Up, _) => {
                self.action_focus = None;
                self.selected = self.selected.saturating_sub(1);
            }
            (KeyCode::Down, _) => {
                self.action_focus = None;
                self.selected = (self.selected + 1).min(self.control_count().saturating_sub(1));
            }
            (KeyCode::Home, _) => {
                self.action_focus = None;
                self.selected = 0;
            }
            (KeyCode::End, _) => {
                self.action_focus = None;
                self.selected = self.control_count().saturating_sub(1);
            }
            (KeyCode::PageUp, _) => {
                self.action_focus = None;
                self.selected = self.selected.saturating_sub(5);
            }
            (KeyCode::PageDown, _) => {
                self.action_focus = None;
                self.selected = (self.selected + 5).min(self.control_count().saturating_sub(1))
            }
            (KeyCode::Left, _) if self.page == Page::Models => {
                self.set_selected_provider_collapsed(true)
            }
            (KeyCode::Right, _) if self.page == Page::Models => {
                self.set_selected_provider_collapsed(false)
            }
            (KeyCode::Enter, _) | (KeyCode::Char(' '), KeyModifiers::NONE) => {
                if let Some(action) = self.action_focus {
                    return self.footer_action(action);
                }
                return self.activate();
            }
            _ => {}
        }
        EditorRequest::None
    }

    pub(super) fn control_count(&self) -> usize {
        match self.page {
            Page::Home => TASKS.len() + 1,
            Page::Models => self.model_controls().len() + 1,
            Page::Availability(kind) => self.availability_rows(kind).len(),
            Page::Review => self.review_indices().len(),
            _ => self.controls().len(),
        }
    }

    pub(super) fn review_indices(&self) -> Vec<usize> {
        self.fields
            .iter()
            .enumerate()
            .filter(|(_, field)| self.field_dirty(field))
            .map(|(index, _)| index)
            .collect()
    }

    fn activate(&mut self) -> EditorRequest {
        match self.page.clone() {
            Page::Home => self.open_page(if self.selected == BETA_TASK_INDEX {
                Page::Beta
            } else if self.selected < TASKS.len() {
                Page::Task(self.selected)
            } else {
                Page::Browse
            }),
            Page::Models => {
                if self.selected == 0 {
                    if !self.catalog_loading {
                        return EditorRequest::RefreshCatalog;
                    }
                } else {
                    self.toggle_selected_model_control();
                    self.draft_changed();
                }
            }
            Page::Availability(kind) => {
                self.toggle_availability(kind);
            }
            Page::Review => {
                if let Some(index) = self.review_indices().get(self.selected).copied() {
                    self.go_to_field(index);
                }
            }
            _ => match self.controls().get(self.selected).copied() {
                Some(SettingsControl::Category(index)) => {
                    let field = &self.fields[index];
                    if field.path == "providers.catalog.manage" {
                        self.open_page(Page::Models);
                    } else if field.path == "beta" {
                        self.open_page(Page::Beta);
                    } else if self.page == Page::Beta
                        && field.path.starts_with("internal_tooling.jev.")
                    {
                        self.open_page(Page::Jev);
                    } else {
                        self.open_page(Page::Group {
                            task: field.tab,
                            heading: field.section_heading.unwrap_or_default(),
                        });
                    }
                }
                Some(SettingsControl::Field(index))
                    if self.page == Page::Search || self.page == Page::Browse =>
                {
                    self.go_to_field(index)
                }
                Some(SettingsControl::Field(index))
                    if self.fields[index].kind == FieldType::Action =>
                {
                    match self.fields[index].path {
                        "providers.catalog.manage" => self.open_page(Page::Models),
                        "knowledge.skills.manage" => {
                            self.open_page(Page::Availability(Availability::Skills))
                        }
                        "agent.subagents.manage" => {
                            self.open_page(Page::Availability(Availability::Subagents))
                        }
                        "capabilities.tools.manage" => {
                            self.open_page(Page::Availability(Availability::Tools))
                        }
                        "capabilities.tools.code_mode.manage" => {
                            self.open_page(Page::Availability(Availability::CodeMode))
                        }
                        "capabilities.mcp.manage" => return EditorRequest::OpenMcp,
                        "knowledge.skills.refresh" => {
                            if self.fields.iter().any(|field| {
                                field.path == "knowledge.skills.additional_paths"
                                    && self.field_dirty(field)
                            }) {
                                self.notice = "Save or discard directory edits before rescanning saved directories.".into();
                            } else {
                                return EditorRequest::RefreshSkills;
                            }
                        }
                        "internal_tooling.jev.reset_cache" => {
                            self.confirm = Some(PendingAction::ResetCache);
                            self.confirm_selected = 1;
                        }
                        _ => {}
                    }
                }
                Some(SettingsControl::Field(_)) => {
                    self.begin_edit();
                }
                _ => {}
            },
        }
        EditorRequest::None
    }

    fn go_to_field(&mut self, index: usize) {
        let field = &self.fields[index];
        if matches!(
            field.path,
            "providers.catalog.enabled" | "providers.catalog.manage"
        ) {
            self.open_page(Page::Models);
            return;
        }
        if let Some(kind) = [
            Availability::Tools,
            Availability::CodeMode,
            Availability::Skills,
            Availability::Subagents,
        ]
        .into_iter()
        .find(|kind| kind.path() == field.path)
        {
            self.open_page(Page::Availability(kind));
            return;
        }
        let page = if field.path == "beta" {
            Page::Beta
        } else if field.path.starts_with("internal_tooling.jev.")
            && field.section_heading == Some("Jev status and diagnostics")
        {
            Page::Jev
        } else if field.section_heading == Some(TASKS[field.tab].0) {
            Page::Task(field.tab)
        } else {
            Page::Group {
                task: field.tab,
                heading: field.section_heading.unwrap_or_default(),
            }
        };
        self.open_page(page);
        self.selected = self
            .controls()
            .iter()
            .position(|control| *control == SettingsControl::Field(index))
            .unwrap_or(0);
    }
}
