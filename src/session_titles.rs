use crate::{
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
    pub(crate) notifier: Option<SessionTitleNotifier>,
}

pub(crate) fn should_start_title_generation(session: &Session) -> bool {
    latest_session_title(session).ok().flatten().is_none()
        && session_user_input_count(session).unwrap_or(0) == 1
}

pub(crate) fn spawn_background(job: SessionTitleJob) {
    thread::spawn(move || {
        if let Ok(Some(update)) = generate_and_persist(job.clone())
            && let Some(notifier) = job.notifier
        {
            notifier(update);
        }
    });
}

fn generate_and_persist(job: SessionTitleJob) -> anyhow::Result<Option<SessionTitleUpdate>> {
    let config = load_effective_provider_selection(
        job.paths,
        job.config.provider.as_str(),
        job.config.model.as_str(),
    )?;
    let selection = ProviderSelection::from_config(&config)?;
    let provider = crate::agent_runner::provider_from_selection(&config, &selection)?;
    let Some(title) = generate_title(provider.as_ref(), &selection.model, &job.first_prompt)?
    else {
        return Ok(None);
    };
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

pub(crate) fn generate_title(
    provider: &dyn Provider,
    model: &str,
    first_prompt: &str,
) -> anyhow::Result<Option<String>> {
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
    provider.stream(request, &mut |event| {
        if let ProviderEvent::TextDelta(delta) = event {
            raw.push_str(&delta);
        }
        Ok(())
    })?;
    Ok(crate::sessions::sanitize_session_title(&raw))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::providers::ProviderRequest;
    use std::sync::Mutex;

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
        let title = generate_title(&provider, "title-model", &"a".repeat(3000))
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
}
