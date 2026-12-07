use crate::{
    output::{ActivityEvent, OutputEvent},
    tui::{TuiEvent, send_best_effort, send_critical},
};
use crossbeam_channel::Sender;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::tui) enum EventDelivery {
    Critical,
    BestEffort,
}

pub(super) fn output_event_delivery(event: &OutputEvent) -> EventDelivery {
    match event {
        // Streaming deltas can flood bounded TUI channels; final reconciliation
        // events remain critical so readable state is recoverable.
        OutputEvent::AssistantDelta { .. } | OutputEvent::ThinkingSummaryDelta { .. } => {
            EventDelivery::BestEffort
        }
        OutputEvent::SessionHeader { .. }
        | OutputEvent::UserPrompt { .. }
        | OutputEvent::SteeringInjected { .. }
        | OutputEvent::AutomaticUserPrompt { .. }
        | OutputEvent::CompactionTriggered { .. }
        | OutputEvent::CompactionStarted
        | OutputEvent::CompactionCompleted { .. }
        | OutputEvent::CompactionFailed { .. }
        | OutputEvent::BashCommand { .. }
        | OutputEvent::ContextUsage { .. }
        | OutputEvent::UsageSnapshot { .. }
        | OutputEvent::FastObservation { .. }
        | OutputEvent::ThinkingSummaryComplete { .. }
        | OutputEvent::ThinkingSummaryCompleteIdentified { .. }
        | OutputEvent::AssistantComplete { .. }
        | OutputEvent::Diagnostic { .. }
        | OutputEvent::HookDiagnostic { .. }
        | OutputEvent::ProviderContextInjection { .. }
        | OutputEvent::SubdirInstructionInjection { .. }
        | OutputEvent::ToolStarted { .. }
        | OutputEvent::ToolResult { .. } => EventDelivery::Critical,
    }
}

pub(super) fn activity_event_delivery(event: &ActivityEvent) -> EventDelivery {
    match event {
        // Tool/subagent previews may drop under pressure; lifecycle and final
        // previews are required to reconcile activity tree state.
        ActivityEvent::Delta { .. } => EventDelivery::BestEffort,
        ActivityEvent::Started { .. }
        | ActivityEvent::UsageUpdate { .. }
        | ActivityEvent::UsageSnapshot { .. }
        | ActivityEvent::ToolStartedDetail { .. }
        | ActivityEvent::ToolMetadata { .. }
        | ActivityEvent::ToolResultDetail { .. }
        | ActivityEvent::FinalPreview { .. }
        | ActivityEvent::Finished { .. }
        | ActivityEvent::FastObservation { .. } => EventDelivery::Critical,
    }
}

pub(in crate::tui) fn tui_event_delivery(event: &TuiEvent) -> EventDelivery {
    match event {
        TuiEvent::WorkerOutcomeReady => EventDelivery::BestEffort,
        TuiEvent::Output(event) => output_event_delivery(event),
        TuiEvent::Activity(event) => activity_event_delivery(event),
        TuiEvent::UserApprovalRequested { .. } => EventDelivery::Critical,
        TuiEvent::Error(_)
        | TuiEvent::PromptHistoryLoaded(_)
        | TuiEvent::WorkerCompletionDeliveryFailed { .. }
        | TuiEvent::ModelCatalog { .. }
        | TuiEvent::ModelSelectionFinished { .. }
        | TuiEvent::ThemeCatalogLoaded { .. }
        | TuiEvent::ThemePersisted { .. }
        | TuiEvent::FastModePersisted { .. }
        | TuiEvent::OAuthInstructions { .. }
        | TuiEvent::OAuthFinished { .. }
        | TuiEvent::CustomProviderFinished { .. }
        | TuiEvent::CompactionFinishedAuthoritative { .. }
        | TuiEvent::Done
        | TuiEvent::RunCanceled { .. }
        | TuiEvent::RunFinished { .. }
        | TuiEvent::SessionTitleUpdated { .. }
        | TuiEvent::SessionPreviewLoaded { .. }
        | TuiEvent::SessionSwitchLoaded { .. }
        | TuiEvent::RewindFinished { .. }
        | TuiEvent::ExportFinished { .. }
        | TuiEvent::FooterGitBranchLoaded { .. }
        | TuiEvent::StartupCriticalLoaded { .. }
        | TuiEvent::StartupDecorativeLoaded { .. }
        | TuiEvent::UsageLoaded { .. } => EventDelivery::Critical,
    }
}

pub(in crate::tui) fn send_tui_event(
    sender: &Sender<TuiEvent>,
    event: TuiEvent,
) -> anyhow::Result<()> {
    match tui_event_delivery(&event) {
        EventDelivery::Critical => send_critical(sender, event),
        EventDelivery::BestEffort => {
            send_best_effort(sender, event);
            Ok(())
        }
    }
}
