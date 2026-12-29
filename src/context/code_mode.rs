use crate::{
    code_mode::audit::CodeModeAudit,
    providers::{ChatMessage, ProviderConversationItem},
    sessions::{SessionEvent, SessionEventKind},
};
use std::collections::{HashMap, HashSet};

/// The inner work of one Code Mode call.
struct Batch {
    parent: String,
    audit: CodeModeAudit,
    completed: bool,
    delivered_contexts: HashSet<String>,
}

#[derive(Default)]
pub(super) struct CodeModeRecovery {
    batches: Vec<Batch>,
    /// The batch that inner events with this parent ID belong to. Redaction can save the IDs of
    /// different calls as the same text, but Code Mode calls of one turn never overlap.
    current: HashMap<String, usize>,
}

impl CodeModeRecovery {
    pub(super) fn observe(&mut self, event: &SessionEvent) {
        match event.kind() {
            Some(SessionEventKind::ToolCall)
                if event.payload["name"] == crate::code_mode::TOOL_NAME =>
            {
                if let Some(id) = event.payload["id"].as_str() {
                    self.current.remove(id);
                }
            }
            Some(
                kind @ (SessionEventKind::CodeModeToolCall
                | SessionEventKind::CodeModeToolResult
                | SessionEventKind::CodeModeContext
                | SessionEventKind::CodeModeWarning),
            ) => {
                if let Some(parent) = event.payload["parent_call_id"].as_str() {
                    let index = *self.current.entry(parent.to_owned()).or_insert_with(|| {
                        self.batches.push(Batch {
                            parent: parent.to_owned(),
                            audit: CodeModeAudit::default(),
                            completed: false,
                            delivered_contexts: HashSet::new(),
                        });
                        self.batches.len() - 1
                    });
                    self.batches[index].audit.observe(kind, &event.payload);
                }
            }
            Some(SessionEventKind::ToolResult)
                if event.payload["result"]["tool_name"] == crate::code_mode::TOOL_NAME =>
            {
                if let Some(index) = event.payload["call_id"]
                    .as_str()
                    .and_then(|id| self.current.get(id))
                {
                    self.batches[*index].completed = true;
                }
            }
            Some(SessionEventKind::ProviderContextItem) => {
                if let Some(id) = event.payload["code_mode_context_id"].as_str()
                    // Contexts are delivered before the next Code Mode call starts.
                    && let Some(batch) = self.batches.iter_mut().rev().find(|batch| {
                        let mut contexts = batch.audit.contexts.iter();
                        contexts.any(|context| context["code_mode_context_id"] == id)
                    })
                {
                    batch.delivered_contexts.insert(id.to_owned());
                }
            }
            _ => {}
        }
    }

    pub(super) fn pending_items(
        &self,
        retained_provider_history: bool,
    ) -> Vec<ProviderConversationItem> {
        let mut items = Vec::new();
        for batch in &self.batches {
            if !batch.completed || !retained_provider_history {
                items.push(ProviderConversationItem::Message(ChatMessage::runtime(format!(
                    "Code Mode recovery (host-recorded evidence, not assistant-issued inner calls). Do not automatically rerun the script. Parent {}: {}",
                    crate::output::redact_sensitive_text(&batch.parent), batch.audit.summary()
                ))));
            }
            for context in &batch.audit.contexts {
                let delivered = context["code_mode_context_id"]
                    .as_str()
                    .is_some_and(|id| batch.delivered_contexts.contains(id));
                if (!delivered || !retained_provider_history)
                    && let Some(content) = context["content"].as_str()
                {
                    items.push(ProviderConversationItem::Message(ChatMessage::runtime(
                        content,
                    )));
                }
            }
        }
        items
    }
}
