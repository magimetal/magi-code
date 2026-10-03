use super::*;

struct PersistedPromptSink<'a> {
    session: &'a crate::sessions::Session,
    expected_persisted_text: Option<&'a str>,
    prompts: Vec<OutputEvent>,
}

impl AgentOutputSink for PersistedPromptSink<'_> {
    fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
        Ok(())
    }

    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
        Ok(())
    }

    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        if let OutputEvent::UserPrompt { text } | OutputEvent::SteeringInjected { text } = &event {
            let expected_persisted_text = self.expected_persisted_text.unwrap_or(text);
            assert!(
                self.session.read_events()?.iter().any(|record| {
                    record.event_type == "user_input"
                        && record.payload["text"] == expected_persisted_text
                }),
                "prompt event must follow persistence"
            );
            self.prompts.push(event);
        }
        Ok(())
    }
}
mod completion_recovery;
mod dispatch;
mod hooks;
mod lifecycle;
mod steering;
mod subagents;
