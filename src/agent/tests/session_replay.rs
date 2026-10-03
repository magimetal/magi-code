use super::*;

#[derive(Clone, Copy)]
enum BashCancelPoint {
    ToolStarted,
    ToolResult,
}

struct BashCancelSink {
    cancel: Arc<AtomicBool>,
    point: BashCancelPoint,
}

impl AgentOutputSink for BashCancelSink {
    fn assistant_delta(&mut self, _text: &str) -> anyhow::Result<()> {
        Ok(())
    }

    fn output_event(&mut self, event: OutputEvent) -> anyhow::Result<()> {
        let should_cancel = match self.point {
            BashCancelPoint::ToolStarted => matches!(event, OutputEvent::ToolStarted { .. }),
            BashCancelPoint::ToolResult => matches!(event, OutputEvent::ToolResult { .. }),
        };
        if should_cancel {
            self.cancel.store(true, Ordering::SeqCst);
        }
        Ok(())
    }

    fn tool_block(&mut self, _block: &str) -> anyhow::Result<()> {
        Ok(())
    }
}
mod bash_mode;
mod events;
mod failed_turns;
mod hooks;
mod stream_recovery;
mod warnings;
