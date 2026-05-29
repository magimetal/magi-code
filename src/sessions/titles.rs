use crate::{
    agent::cancellation::AgentCancellation,
    config::{McPaths, SessionTitleConfig, load_effective_provider_selection},
    providers::{ChatMessage, Provider, ProviderEvent, ProviderRequest, ProviderSelection},
    sessions::{Session, latest_session_title, record_session_title, session_user_input_count},
};
use std::{path::PathBuf, sync::Arc, thread};

pub(crate) const SESSION_TITLE_MAX_CHARS: usize = 50;
const TITLE_CONTEXT_MAX_CHARS: usize = 2000;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SessionTitleUpdate {
    pub(crate) session_id: String,
    pub(crate) title: String,
}

pub(crate) type SessionTitleNotifier = Arc<dyn Fn(SessionTitleUpdate) + Send + Sync + 'static>;

#[derive(Clone)]
pub(crate) struct SessionTitleJob {
    pub(crate) paths: McPaths,
    pub(crate) session: Session,
    pub(crate) cwd: PathBuf,
    pub(crate) config: SessionTitleConfig,
    pub(crate) first_prompt: String,
    pub(crate) cancellation: AgentCancellation,
    pub(crate) notifier: Option<SessionTitleNotifier>,
}

pub(crate) fn should_start_title_generation(session: &Session) -> bool {
    latest_session_title(session).ok().flatten().is_none()
        && session_user_input_count(session).unwrap_or(0) == 1
}

pub(crate) fn spawn_background(job: SessionTitleJob) -> thread::JoinHandle<()> {
    thread::spawn(move || {
        if let Ok(Some(update)) = generate_and_persist(job.clone())
            && let Some(notifier) = job.notifier
        {
            notifier(update);
        }
    })
}

fn generate_and_persist(job: SessionTitleJob) -> anyhow::Result<Option<SessionTitleUpdate>> {
    let config = load_effective_provider_selection(
        job.paths,
        job.config.provider.as_str(),
        job.config.model.as_str(),
    )?;
    let selection = ProviderSelection::from_config(&config)?;
    let provider = crate::agent::runner::provider_from_selection(&config, &selection)?;
    job.cancellation.check()?;
    let Some(title) = generate_title_cancellable(
        provider.as_ref(),
        &selection.model,
        &job.first_prompt,
        &job.cancellation,
    )?
    else {
        return Ok(None);
    };
    job.cancellation.check()?;
    record_session_title(
        &job.session,
        &job.cwd,
        &title,
        &selection.provider,
        &selection.model,
    )?;
    Ok(Some(SessionTitleUpdate {
        session_id: job.session.id().to_string(),
        title,
    }))
}

pub(crate) fn generate_title_cancellable(
    provider: &dyn Provider,
    model: &str,
    first_prompt: &str,
    cancellation: &AgentCancellation,
) -> anyhow::Result<Option<String>> {
    cancellation.check()?;
    let bounded_context = first_prompt
        .chars()
        .take(TITLE_CONTEXT_MAX_CHARS)
        .collect::<String>();
    let request = ProviderRequest::new_without_tools(
        model.to_string(),
        vec![
            ChatMessage::system(format!(
                "Return one concise friendly session title, maximum {SESSION_TITLE_MAX_CHARS} characters. No quotes. No markdown. No explanation."
            )),
            ChatMessage::user(format!(
                "Infer a title from this initial user request:\n\n{bounded_context}"
            )),
        ],
    );
    let mut raw = String::new();
    provider.stream_cancellable(request, cancellation, &mut |event| {
        cancellation.check()?;
        if let ProviderEvent::TextDelta(delta) = event {
            raw.push_str(&delta);
        }
        cancellation.check()?;
        Ok(())
    })?;
    cancellation.check()?;
    Ok(crate::sessions::sanitize_session_title(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ProviderRequest;
    use std::sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    };

    struct CapturingProvider {
        request: Mutex<Option<ProviderRequest>>,
        deltas: Vec<&'static str>,
    }

    impl Provider for CapturingProvider {
        fn stream(
            &self,
            request: ProviderRequest,
            on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
        ) -> anyhow::Result<()> {
            *self.request.lock().unwrap() = Some(request);
            for delta in &self.deltas {
                on_event(ProviderEvent::TextDelta((*delta).to_string()))?;
            }
            on_event(ProviderEvent::Done)?;
            Ok(())
        }
    }

    #[test]
    fn title_request_is_bounded_and_sanitized() {
        let provider = CapturingProvider {
            request: Mutex::new(None),
            deltas: vec!["  \"Fix parser bug\"\nextra"],
        };
        let title = generate_title_cancellable(
            &provider,
            "title-model",
            &"a".repeat(3000),
            &AgentCancellation::default(),
        )
        .unwrap()
        .unwrap();
        assert_eq!(title, "Fix parser bug extra");
        let request = provider.request.lock().unwrap().clone().unwrap();
        assert_eq!(request.model, "title-model");
        assert!(
            request.messages()[0]
                .content
                .contains("maximum 50 characters")
        );
        assert!(request.messages()[1].content.len() < 2200);
        assert!(request.tool_results().is_empty());
        assert!(!request.tools_enabled());
    }

    #[test]
    fn cancelled_title_generation_does_not_stream_or_append_text() {
        struct PanicProvider;

        impl Provider for PanicProvider {
            fn stream(
                &self,
                _request: ProviderRequest,
                _on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
            ) -> anyhow::Result<()> {
                panic!("stream should not run after cancellation");
            }
        }

        let canceled = Arc::new(AtomicBool::new(true));
        let error = generate_title_cancellable(
            &PanicProvider,
            "title-model",
            "initial prompt",
            &AgentCancellation::new(canceled),
        )
        .unwrap_err();

        assert!(crate::agent::cancellation::is_run_canceled(&error));
    }

    #[test]
    fn title_generation_checks_cancellation_between_deltas() {
        struct CancelAfterFirstDelta {
            flag: Arc<AtomicBool>,
        }

        impl Provider for CancelAfterFirstDelta {
            fn stream(
                &self,
                request: ProviderRequest,
                on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
            ) -> anyhow::Result<()> {
                self.stream_cancellable(request, &AgentCancellation::default(), on_event)
            }

            fn stream_cancellable(
                &self,
                _request: ProviderRequest,
                _cancellation: &AgentCancellation,
                on_event: &mut dyn FnMut(ProviderEvent) -> anyhow::Result<()>,
            ) -> anyhow::Result<()> {
                on_event(ProviderEvent::TextDelta("stale".to_string()))?;
                self.flag.store(true, Ordering::SeqCst);
                on_event(ProviderEvent::TextDelta(" title".to_string()))
            }
        }

        let flag = Arc::new(AtomicBool::new(false));
        let error = generate_title_cancellable(
            &CancelAfterFirstDelta {
                flag: Arc::clone(&flag),
            },
            "title-model",
            "initial prompt",
            &AgentCancellation::new(flag),
        )
        .unwrap_err();

        assert!(crate::agent::cancellation::is_run_canceled(&error));
    }
}
