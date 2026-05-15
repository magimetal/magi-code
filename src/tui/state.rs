use crate::output::{
    ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivityStatus, OutputEvent,
};
use std::collections::{HashMap, HashSet};

const MAX_TRANSCRIPT_LINES: usize = 500;
const MAX_PREVIEW_CHARS: usize = 4000;

#[derive(Debug, Clone)]
pub(crate) struct ActivityNode {
    pub(crate) id: ActivityId,
    pub(crate) parent_id: Option<ActivityId>,
    pub(crate) kind: ActivityKind,
    pub(crate) status: ActivityStatus,
    pub(crate) metadata: ActivityMetadata,
    pub(crate) preview: String,
}

#[derive(Debug, Default)]
pub(crate) struct MissionControlState {
    pub(crate) nodes: HashMap<ActivityId, ActivityNode>,
    pub(crate) roots: Vec<ActivityId>,
    pub(crate) children: HashMap<ActivityId, Vec<ActivityId>>,
    pub(crate) expanded: HashSet<ActivityId>,
    pub(crate) transcript: Vec<String>,
    pub(crate) selected: usize,
    pub(crate) input: String,
    pub(crate) focus_input: bool,
    pub(crate) detail_scroll: u16,
    pub(crate) status: String,
    pub(crate) show_help: bool,
}

impl MissionControlState {
    pub(crate) fn selected_activity_text(&self) -> String {
        self.visible_nodes()
            .get(self.selected)
            .and_then(|(_, id)| self.nodes.get(id))
            .map(|node| {
                format!(
                    "id: {}\nstatus: {:?}\nkind: {:?}\n\n{}",
                    node.id.as_str(),
                    node.status,
                    node.kind,
                    node.preview
                )
            })
            .unwrap_or_else(|| "No activity selected.".to_string())
    }

    pub(crate) fn transcript_text(&self) -> String {
        if self.transcript.is_empty() {
            "Transcript will appear here.".to_string()
        } else {
            self.transcript.join("\n")
        }
    }
}

impl MissionControlState {
    pub(crate) fn apply_output_event(&mut self, event: &OutputEvent) {
        match event {
            OutputEvent::SessionHeader { model, cwd, .. } => {
                self.push_transcript(format!("session · {model} · {}", cwd.display()))
            }
            OutputEvent::UserPrompt { text } => self.push_transcript(format!("you: {text}")),
            OutputEvent::AssistantDelta { text } => self.append_assistant_delta(text),
            OutputEvent::ToolResult { summary, .. } => {
                self.push_transcript(format!("tool: {}", summary.label))
            }
        }
    }

    pub(crate) fn apply_activity_event(&mut self, event: ActivityEvent) {
        match event {
            ActivityEvent::Started {
                id,
                parent_id,
                kind,
                status,
                metadata,
            } => {
                if !self.nodes.contains_key(&id) {
                    self.attach(&id, parent_id.as_ref());
                    self.expanded.insert(id.clone());
                }
                let preview = self
                    .nodes
                    .get(&id)
                    .map(|n| n.preview.clone())
                    .unwrap_or_default();
                self.nodes.insert(
                    id.clone(),
                    ActivityNode {
                        id: id.clone(),
                        parent_id,
                        kind,
                        status,
                        metadata,
                        preview,
                    },
                );
            }
            ActivityEvent::Delta { id, preview } => {
                if !self.nodes.contains_key(&id) {
                    self.attach(&id, None);
                    self.nodes.insert(
                        id.clone(),
                        ActivityNode {
                            id: id.clone(),
                            parent_id: None,
                            kind: ActivityKind::Diagnostic,
                            status: ActivityStatus::Running,
                            metadata: ActivityMetadata::new(id.as_str()),
                            preview: String::new(),
                        },
                    );
                }
                if let Some(node) = self.nodes.get_mut(&id) {
                    node.preview.push_str(&sanitize_preview(&preview));
                    truncate_front(&mut node.preview, MAX_PREVIEW_CHARS);
                }
            }
            ActivityEvent::Finished {
                id,
                status,
                metadata,
            } => {
                if !self.nodes.contains_key(&id) {
                    self.attach(&id, None);
                    self.nodes.insert(
                        id.clone(),
                        ActivityNode {
                            id: id.clone(),
                            parent_id: None,
                            kind: ActivityKind::Diagnostic,
                            status,
                            metadata: metadata
                                .unwrap_or_else(|| ActivityMetadata::new(id.as_str())),
                            preview: String::new(),
                        },
                    );
                } else if let Some(node) = self.nodes.get_mut(&id) {
                    node.status = status;
                    if let Some(metadata) = metadata {
                        node.metadata = metadata;
                    }
                }
                self.aggregate_parent_status(&id);
            }
        }
    }

    fn attach(&mut self, id: &ActivityId, parent: Option<&ActivityId>) {
        match parent {
            Some(parent) => {
                let children = self.children.entry(parent.clone()).or_default();
                if !children.contains(id) {
                    children.push(id.clone());
                }
            }
            None => {
                if !self.roots.contains(id) {
                    self.roots.push(id.clone());
                }
            }
        }
    }

    fn aggregate_parent_status(&mut self, id: &ActivityId) {
        let mut parent = self.nodes.get(id).and_then(|node| node.parent_id.clone());
        while let Some(parent_id) = parent {
            let statuses = self.children.get(&parent_id).cloned().unwrap_or_default();
            let failed = statuses.iter().any(|child| {
                self.nodes.get(child).map(|n| n.status) == Some(ActivityStatus::Failed)
            });
            if failed {
                if let Some(node) = self.nodes.get_mut(&parent_id) {
                    node.status = ActivityStatus::Failed;
                }
            }
            parent = self
                .nodes
                .get(&parent_id)
                .and_then(|node| node.parent_id.clone());
        }
    }

    fn push_transcript(&mut self, line: String) {
        self.transcript.push(sanitize_preview(&line));
        self.truncate_transcript();
    }

    fn append_assistant_delta(&mut self, text: &str) {
        let text = sanitize_preview(text);
        if let Some(last) = self.transcript.last_mut() {
            if last.starts_with("assistant: ") {
                last.push_str(&text);
                return;
            }
        }
        self.transcript.push(format!("assistant: {text}"));
        self.truncate_transcript();
    }

    fn truncate_transcript(&mut self) {
        if self.transcript.len() > MAX_TRANSCRIPT_LINES {
            let drain = self.transcript.len() - MAX_TRANSCRIPT_LINES;
            self.transcript.drain(0..drain);
        }
    }

    pub(crate) fn visible_nodes(&self) -> Vec<(usize, ActivityId)> {
        let mut out = Vec::new();
        for root in &self.roots {
            self.collect_visible(root, 0, &mut out);
        }
        out
    }

    fn collect_visible(&self, id: &ActivityId, depth: usize, out: &mut Vec<(usize, ActivityId)>) {
        out.push((depth, id.clone()));
        if self.expanded.contains(id) {
            if let Some(children) = self.children.get(id) {
                for child in children {
                    self.collect_visible(child, depth + 1, out);
                }
            }
        }
    }
}

pub(crate) fn sanitize_preview(text: &str) -> String {
    redact(strip_control_sequences(text).as_str())
}

fn strip_control_sequences(text: &str) -> String {
    let mut out = String::new();
    let mut chars = text.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\u{1b}' {
            while let Some(next) = chars.peek().copied() {
                chars.next();
                if next.is_ascii_alphabetic() {
                    break;
                }
            }
        } else if ch.is_control() && ch != '\n' && ch != '\t' {
            continue;
        } else {
            out.push(ch);
        }
    }
    out
}

fn redact(text: &str) -> String {
    let mut out = String::new();
    let mut token = String::new();
    for ch in text.chars() {
        if ch.is_whitespace() {
            push_redacted_token(&mut out, &token);
            token.clear();
            out.push(ch);
        } else {
            token.push(ch);
        }
    }
    push_redacted_token(&mut out, &token);
    out
}

fn push_redacted_token(out: &mut String, token: &str) {
    if token.is_empty() {
        return;
    }
    if token.len() >= 24
        && token.chars().any(|c| c.is_ascii_digit())
        && token.chars().any(|c| c.is_ascii_alphabetic())
    {
        out.push_str("[REDACTED]");
    } else {
        out.push_str(token);
    }
}

fn truncate_front(text: &mut String, max: usize) {
    if text.len() <= max {
        return;
    }
    let keep_from = text
        .char_indices()
        .map(|(i, _)| i)
        .find(|i| *i >= text.len() - max)
        .unwrap_or(text.len());
    text.replace_range(0..keep_from, "…");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lifecycle_expansion_and_duplicate_start_are_stable() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("tool-1");
        let start = ActivityEvent::Started {
            id: id.clone(),
            parent_id: None,
            kind: ActivityKind::Tool,
            status: ActivityStatus::Running,
            metadata: ActivityMetadata::new("bash echo"),
        };
        state.apply_activity_event(start.clone());
        state.expanded.remove(&id);
        state.apply_activity_event(start);
        assert_eq!(state.roots, vec![id.clone()]);
        assert!(!state.expanded.contains(&id));
    }

    #[test]
    fn finish_before_start_creates_minimal_node() {
        let mut state = MissionControlState::default();
        state.apply_activity_event(ActivityEvent::Finished {
            id: ActivityId::new("late"),
            status: ActivityStatus::Success,
            metadata: None,
        });
        assert_eq!(state.roots.len(), 1);
    }

    #[test]
    fn preview_is_sanitized_and_bounded() {
        let mut state = MissionControlState::default();
        let id = ActivityId::new("n");
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "\u{1b}[31msecret abc123456789012345678901234\u{1b}[0m".to_string(),
        });
        let preview = &state.nodes.get(&id).unwrap().preview;
        assert!(!preview.contains("\u{1b}"));
        assert!(preview.contains("[REDACTED]"));
        state.apply_activity_event(ActivityEvent::Delta {
            id: id.clone(),
            preview: "x".repeat(5000),
        });
        assert!(state.nodes.get(&id).unwrap().preview.len() <= MAX_PREVIEW_CHARS + 3);
    }

    #[test]
    fn consecutive_assistant_deltas_append_to_one_transcript_message() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Hel".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "lo".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: " world".to_string(),
        });

        assert_eq!(state.transcript, vec!["assistant: Hello world".to_string()]);
        assert_eq!(state.transcript_text(), "assistant: Hello world");
    }

    #[test]
    fn user_prompt_starts_new_transcript_boundary_after_assistant_delta() {
        let mut state = MissionControlState::default();
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "First".to_string(),
        });
        state.apply_output_event(&OutputEvent::UserPrompt {
            text: "Next prompt".to_string(),
        });
        state.apply_output_event(&OutputEvent::AssistantDelta {
            text: "Second".to_string(),
        });

        assert_eq!(
            state.transcript,
            vec![
                "assistant: First".to_string(),
                "you: Next prompt".to_string(),
                "assistant: Second".to_string(),
            ]
        );
    }
}
