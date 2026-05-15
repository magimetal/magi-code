use super::{send_best_effort, send_critical, TuiEvent};
use crate::{
    agent::AgentOutputSink,
    output::{ActivityEvent, ActivityId, ActivitySender, OutputEvent},
};
use crossbeam_channel::Sender;

pub(crate) struct TuiOutputSink {
    sender: Sender<TuiEvent>,
    activity_sender: ActivitySender,
}

impl TuiOutputSink {
    pub(crate) fn new(sender: Sender<TuiEvent>, activity_sender: ActivitySender) -> Self {
        Self {
            sender,
            activity_sender,
        }
    }
}

impl AgentOutputSink for TuiOutputSink {
    fn assistant_delta(&mut self, text: &str) -> anyhow::Result<()> {
        self.output_event(OutputEvent::AssistantDelta {
            text: text.to_string(),
        })
    }

    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        match event {
            OutputEvent::AssistantDelta { .. } => {
                send_best_effort(&self.sender, TuiEvent::Output(event));
                Ok(())
            }
            OutputEvent::SessionHeader { .. }
            | OutputEvent::UserPrompt { .. }
            | OutputEvent::ToolResult { .. } => {
                send_critical(&self.sender, TuiEvent::Output(event))
            }
        }
    }

    fn activity_event(&mut self, event: ActivityEvent) -> anyhow::Result<()> {
        (self.activity_sender)(event);
        Ok(())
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
