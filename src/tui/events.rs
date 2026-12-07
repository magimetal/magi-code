pub(in crate::tui) mod delivery;

use self::delivery::send_tui_event;
use super::TuiEvent;
use crate::{
    agent::AgentOutputSink,
    output::{
        ActivityEvent, ActivityId, ActivityKind, ActivityMetadata, ActivitySender, ActivityStatus,
        OutputEvent,
    },
    tui::activity::{ReasoningSummaryGroup, sanitize_and_bound_preview},
};
use crossbeam_channel::Sender;

const ASSISTANT_ACTIVITY_DELTA_BYTES: usize = 96;

pub(crate) struct TuiOutputSink {
    sender: Sender<TuiEvent>,
    activity_sender: ActivitySender,
    activity_namespace: String,
    reasoning_summary_group: ReasoningSummaryGroup,
    assistant_turn: usize,
    reasoning_summary_sequence: usize,
    assistant_started: bool,
    pending_assistant_activity: String,
    pub(crate) usage_recorder: Option<std::sync::Arc<super::session_usage::SessionUsageRecorder>>,
    pub(crate) usage_source: &'static str,
    pub(crate) prompt_history_recorder: Option<super::prompt_history::PromptHistoryRecorder>,
}

impl TuiOutputSink {
    pub(crate) fn new(
        sender: Sender<TuiEvent>,
        activity_sender: ActivitySender,
        activity_namespace: String,
    ) -> Self {
        Self {
            sender,
            activity_sender,
            activity_namespace,
            reasoning_summary_group: ReasoningSummaryGroup::default(),
            assistant_turn: 0,
            reasoning_summary_sequence: 0,
            assistant_started: false,
            pending_assistant_activity: String::new(),
            usage_recorder: None,
            usage_source: "primary",
            prompt_history_recorder: None,
        }
    }
    fn emit_primary_reasoning_summary_lines(
        &mut self,
        text: &str,
        item_id: Option<&str>,
        turn_id: Option<&str>,
    ) -> anyhow::Result<()> {
        let id = if let Some(item_id) = item_id {
            ActivityId::new(format!(
                "reasoning/{}/{item_id}",
                turn_id.unwrap_or("current")
            ))
        } else {
            self.reasoning_summary_sequence = self.reasoning_summary_sequence.saturating_add(1);
            ActivityId::new(format!(
                "reasoning/{}/legacy-{}",
                turn_id.unwrap_or(&self.assistant_turn.to_string()),
                self.reasoning_summary_sequence
            ))
        };
        let event = self
            .reasoning_summary_group
            .append_identity_event(id, None, text);
        if let Some(event) = event {
            self.activity_event(event)?;
        }
        Ok(())
    }

    fn assistant_activity_id(&self) -> ActivityId {
        ActivityId::new(format!("assistant/{}", self.assistant_turn))
    }

    fn flush_assistant_activity_delta(&mut self) -> anyhow::Result<()> {
        if self.pending_assistant_activity.is_empty() {
            return Ok(());
        }
        let id = self.assistant_activity_id();
        let preview = std::mem::take(&mut self.pending_assistant_activity);
        self.activity_event(ActivityEvent::Delta { id, preview })
    }

    fn emit_assistant_activity(&mut self, text: &str) -> anyhow::Result<()> {
        if !self.assistant_started {
            self.assistant_started = true;
            let id = self.assistant_activity_id();
            self.activity_event(ActivityEvent::Started {
                id,
                parent_id: None,
                kind: ActivityKind::Assistant,
                status: ActivityStatus::Running,
                metadata: ActivityMetadata::new("assistant"),
            })?;
        }
        self.pending_assistant_activity.push_str(text);
        if self.pending_assistant_activity.len() >= ASSISTANT_ACTIVITY_DELTA_BYTES
            || self.pending_assistant_activity.contains('\n')
        {
            self.flush_assistant_activity_delta()?;
        }
        Ok(())
    }

    fn finish_assistant_activity(&mut self, text: &str) -> anyhow::Result<()> {
        if self.assistant_started {
            self.flush_assistant_activity_delta()?;

            let id = self.assistant_activity_id();
            self.activity_event(ActivityEvent::FinalPreview {
                id: id.clone(),
                preview: sanitize_and_bound_preview(text),
                metadata: None,
                status: Some(ActivityStatus::Success),
            })?;

            self.assistant_started = false;
            self.assistant_turn += 1;
            self.activity_event(ActivityEvent::Finished {
                id,
                status: ActivityStatus::Success,
                metadata: None,
            })?;
        }
        Ok(())
    }
}

pub(super) fn namespace_activity_event(
    event: ActivityEvent,
    activity_namespace: &str,
) -> ActivityEvent {
    match event {
        ActivityEvent::Started {
            id,
            parent_id,
            kind,
            status,
            metadata,
        } => ActivityEvent::Started {
            id: namespace_activity_id(id, activity_namespace),
            parent_id: parent_id.map(|id| namespace_activity_id(id, activity_namespace)),
            kind,
            status,
            metadata,
        },
        ActivityEvent::ToolStartedDetail { id, detail } => ActivityEvent::ToolStartedDetail {
            id: namespace_activity_id(id, activity_namespace),
            detail,
        },
        ActivityEvent::ToolMetadata { id, metadata } => ActivityEvent::ToolMetadata {
            id: namespace_activity_id(id, activity_namespace),
            metadata,
        },
        ActivityEvent::ToolResultDetail { id, detail } => ActivityEvent::ToolResultDetail {
            id: namespace_activity_id(id, activity_namespace),
            detail,
        },
        ActivityEvent::Delta { id, preview } => ActivityEvent::Delta {
            id: namespace_activity_id(id, activity_namespace),
            preview,
        },
        ActivityEvent::UsageUpdate {
            id,
            current_tokens,
            max_tokens,
            reasoning_tokens,
            source,
            request_sequence,
        } => ActivityEvent::UsageUpdate {
            id: namespace_activity_id(id, activity_namespace),
            current_tokens,
            max_tokens,
            reasoning_tokens,
            source,
            request_sequence,
        },
        ActivityEvent::UsageSnapshot {
            id,
            usage,
            request_sequence,
            final_usage,
        } => ActivityEvent::UsageSnapshot {
            id: namespace_activity_id(id, activity_namespace),
            usage,
            request_sequence,
            final_usage,
        },
        ActivityEvent::FinalPreview {
            id,
            preview,
            metadata,
            status,
        } => ActivityEvent::FinalPreview {
            id: namespace_activity_id(id, activity_namespace),
            preview,
            metadata,
            status,
        },
        ActivityEvent::Finished {
            id,
            status,
            metadata,
        } => ActivityEvent::Finished {
            id: namespace_activity_id(id, activity_namespace),
            status,
            metadata,
        },
        ActivityEvent::FastObservation {
            provider_id,
            model,
            requested_service_tier,
            outcome,
            request_sequence,
            ..
        } => ActivityEvent::FastObservation {
            provider_id,
            model,
            requested_service_tier,
            outcome,
            request_sequence,
            run_order: parse_activity_namespace_run_order(activity_namespace),
        },
    }
}

fn namespace_activity_id(id: ActivityId, activity_namespace: &str) -> ActivityId {
    if activity_namespace.is_empty() || id.as_str().starts_with(activity_namespace) {
        id
    } else {
        ActivityId::new(format!("{}{}", activity_namespace, id.as_str()))
    }
}

fn parse_activity_namespace_run_order(activity_namespace: &str) -> Option<u64> {
    let number = activity_namespace.strip_prefix("run-")?.strip_suffix('/')?;
    if number.is_empty() || !number.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    number.parse().ok()
}

fn namespace_output_event(event: OutputEvent, activity_namespace: &str) -> OutputEvent {
    match event {
        OutputEvent::ToolStarted { call, label } => {
            let mut call = *call;
            if !call.id.trim().is_empty() {
                call.id = namespace_activity_id(ActivityId::new(call.id), activity_namespace).0;
            }
            OutputEvent::ToolStarted {
                call: Box::new(call),
                label,
            }
        }
        OutputEvent::ToolResult {
            call,
            result,
            summary,
            changed_paths,
        } => {
            let mut call = *call;
            if !call.id.trim().is_empty() {
                call.id = namespace_activity_id(ActivityId::new(call.id), activity_namespace).0;
            }
            OutputEvent::ToolResult {
                call: Box::new(call),
                result,
                summary,
                changed_paths,
            }
        }
        OutputEvent::FastObservation {
            provider_id,
            model,
            requested_service_tier,
            outcome,
            request_sequence,
            ..
        } => OutputEvent::FastObservation {
            provider_id,
            model,
            requested_service_tier,
            outcome,
            request_sequence,
            run_order: parse_activity_namespace_run_order(activity_namespace),
        },

        OutputEvent::ProviderContextInjection { metadata } => {
            OutputEvent::ProviderContextInjection { metadata }
        }
        event => event,
    }
}

impl AgentOutputSink for TuiOutputSink {
    fn steering_prompts_acknowledged(&mut self, prompts: &[String]) {
        let Some(recorder) = &self.prompt_history_recorder else {
            return;
        };
        for prompt in prompts {
            if let Ok(history) = recorder.record_steering_prompt(prompt) {
                let _ = send_tui_event(&self.sender, TuiEvent::PromptHistoryLoaded(history));
            }
        }
    }
    fn request_user_approval(
        &mut self,
        request: crate::protection::approval::UserApprovalRequest,
        cancellation: &crate::cancellation::AgentCancellation,
    ) -> anyhow::Result<bool> {
        let (response_sender, response_receiver) = crossbeam_channel::bounded(1);
        send_tui_event(
            &self.sender,
            TuiEvent::UserApprovalRequested {
                request,
                response: response_sender,
            },
        )?;
        loop {
            cancellation.check()?;
            match response_receiver.recv_timeout(std::time::Duration::from_millis(50)) {
                Ok(allowed) => return Ok(allowed),
                Err(crossbeam_channel::RecvTimeoutError::Timeout) => {}
                Err(crossbeam_channel::RecvTimeoutError::Disconnected) => return Ok(false),
            }
        }
    }
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        self.output_event(OutputEvent::AssistantDelta {
            text: text.to_string(),
        })
    }
    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        if let Some(recorder) = &mut self.prompt_history_recorder
            && let Ok(Some(history)) = recorder.record_event(&event)
        {
            let _ = send_tui_event(&self.sender, TuiEvent::PromptHistoryLoaded(history));
        }
        if let OutputEvent::ContextUsage {
            request_sequence, ..
        } = &event
            && let Some(recorder) = &self.usage_recorder
            && let Some(usage_event) = recorder.request_started(
                &format!("{}/{request_sequence}", self.usage_source),
                *request_sequence,
            )?
        {
            send_tui_event(&self.sender, TuiEvent::Activity(usage_event))?;
        }
        if let OutputEvent::UsageSnapshot {
            usage,
            request_sequence,
            final_usage,
        } = &event
            && let Some(recorder) = &self.usage_recorder
        {
            let usage_event = recorder.record(
                &format!("{}/{request_sequence}", self.usage_source),
                *usage,
                *request_sequence,
                *final_usage,
            )?;
            send_tui_event(&self.sender, TuiEvent::Activity(usage_event))?;
        }
        match &event {
            OutputEvent::ThinkingSummaryComplete { text } => {
                self.emit_primary_reasoning_summary_lines(text, None, None)?
            }
            OutputEvent::ThinkingSummaryCompleteIdentified {
                text,
                item_id,
                turn_id,
            } => self.emit_primary_reasoning_summary_lines(
                text,
                item_id.as_deref(),
                turn_id.as_deref(),
            )?,
            OutputEvent::AssistantDelta { text } => self.emit_assistant_activity(text)?,
            OutputEvent::AssistantComplete { text } => self.finish_assistant_activity(text)?,
            _ => {}
        }
        let event = namespace_output_event(event, &self.activity_namespace);
        send_tui_event(&self.sender, TuiEvent::Output(event))
    }
    fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
        if let Some(recorder) = &self.usage_recorder
            && let Some(usage_event) = recorder.record_activity(&event)?
        {
            send_tui_event(&self.sender, TuiEvent::Activity(usage_event))?;
        }
        let event = namespace_activity_event(event, &self.activity_namespace);
        send_tui_event(&self.sender, TuiEvent::Activity(event))
    }
    fn activity_sender(&self) -> Option<ActivitySender> {
        Some(self.activity_sender.clone())
    }
    fn current_parent_activity_id(&self) -> Option<ActivityId> {
        None
    }
    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
        Ok(())
    }
}
