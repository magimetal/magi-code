use crate::{
    appearance::RuntimeAppearance,
    config::{EffectiveConfig, Settings},
    herdr::HerdrReporter,
    output::{OutputMode, output_mode},
    sessions::{
        Session,
        titles::{SessionTitleNotifier, SessionTitleUpdate},
    },
};

use anyhow::Result;
use std::{
    io::{self, Write},
    path::Path,
    sync::Arc,
};

fn session_title_notifier(
    session: Option<&Session>,
    reporter: Option<HerdrReporter>,
) -> Option<SessionTitleNotifier> {
    let session_id = session.map(|session| session.id().to_string())?;
    let reporter = reporter?;
    Some(Arc::new(move |update: SessionTitleUpdate| {
        if update.session_id == session_id {
            reporter.report_title(Some(&update.title));
        }
    }))
}

#[allow(clippy::too_many_arguments)]
pub(super) fn run_print_mode(
    config: &EffectiveConfig,
    instructions: &[crate::instructions::InstructionFile],
    skills: &crate::skills::SkillDiscovery,
    settings: &Settings,
    prompt: &[String],
    session: Option<&Session>,
    cwd: &Path,
    appearance: Option<&RuntimeAppearance>,
    herdr_reporter: Option<HerdrReporter>,
) -> Result<()> {
    let prompt = prompt.join(" ");
    if prompt.trim().is_empty() {
        anyhow::bail!("print mode requires a prompt");
    }
    if !config.can_prepare_provider_auth()? {
        crate::agent::report_preflight_blocked(
            crate::output::InvocationMode::Print,
            herdr_reporter.clone(),
        );
        let error = config.missing_auth_error();
        super::diagnostics::record_error(session, cwd, &error.to_string())?;
        return Err(error.into());
    }
    let stdout = io::stdout();
    let mut writer = stdout.lock();
    let mut sink_mode = appearance.map(RuntimeAppearance::output_mode);
    let title_notifier = session_title_notifier(session, herdr_reporter.clone());
    if sink_mode.is_none() {
        sink_mode = Some(output_mode(false, !config.no_color, false));
    }
    let mode = sink_mode.expect("print output mode");
    run_print_mode_streaming_with_mode_and_appearance(
        &mut writer,
        mode,
        appearance,
        session,
        cwd,
        |session, cwd, sink| {
            crate::agent::runner::run_provider_once_streaming(
                config,
                instructions,
                skills,
                crate::agent::runner::ProviderRunOptions {
                    settings: Some(settings.clone()),
                    prompt: &prompt,
                    session,
                    cwd,
                    output_sink: Some(sink),
                    selected_primary_agent: None,
                    cancellation: None,
                    session_title_notifier: title_notifier.clone(),
                    herdr_reporter: herdr_reporter.clone(),
                    invocation_mode: crate::output::InvocationMode::Print,
                    disabled_tools: None,
                    disabled_subagent_profiles: None,
                    subagent_profile_discovery: None,
                    mcp: None,
                },
            )
        },
    )
    .map(|_| ())
}

#[cfg(test)]
pub(super) fn run_print_mode_streaming_with_runner<W: Write>(
    writer: &mut W,
    session: Option<&Session>,
    cwd: &Path,
    runner: impl FnOnce(
        Option<&Session>,
        &Path,
        &mut dyn crate::agent::AgentOutputSink,
    ) -> Result<crate::agent::AgentRunOutput>,
) -> Result<crate::agent::AgentRunOutput> {
    run_print_mode_streaming_with_mode(writer, OutputMode::Plain, session, cwd, runner)
}

#[cfg(test)]
pub(super) fn run_print_mode_streaming_with_mode<W: Write>(
    writer: &mut W,
    mode: OutputMode,
    session: Option<&Session>,
    cwd: &Path,
    runner: impl FnOnce(
        Option<&Session>,
        &Path,
        &mut dyn crate::agent::AgentOutputSink,
    ) -> Result<crate::agent::AgentRunOutput>,
) -> Result<crate::agent::AgentRunOutput> {
    run_print_mode_streaming_with_mode_and_appearance(writer, mode, None, session, cwd, runner)
}

fn run_print_mode_streaming_with_mode_and_appearance<W: Write>(
    writer: &mut W,
    mode: OutputMode,
    appearance: Option<&RuntimeAppearance>,
    session: Option<&Session>,
    cwd: &Path,
    runner: impl FnOnce(
        Option<&Session>,
        &Path,
        &mut dyn crate::agent::AgentOutputSink,
    ) -> Result<crate::agent::AgentRunOutput>,
) -> Result<crate::agent::AgentRunOutput> {
    let mut sink = match appearance {
        Some(appearance) => super::CliOutputSink::with_appearance(writer, appearance),
        None => super::CliOutputSink::with_mode(writer, mode),
    };
    let result =
        run_print_mode_with_runner(session, cwd, |session, cwd| runner(session, cwd, &mut sink));
    sink.finish_line()?;
    result
}

pub(super) fn run_print_mode_with_runner(
    session: Option<&Session>,
    cwd: &Path,
    runner: impl FnOnce(Option<&Session>, &Path) -> Result<crate::agent::AgentRunOutput>,
) -> Result<crate::agent::AgentRunOutput> {
    match runner(session, cwd) {
        Ok(output) => Ok(output),
        Err(error) => {
            super::diagnostics::record_error(session, cwd, &error.to_string())?;
            Err(error)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::herdr::HerdrOwner;
    use tempfile::TempDir;

    #[test]
    fn title_notifier_reports_only_matching_selected_session_updates() {
        let temp = TempDir::new().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let (owner, lines) = HerdrOwner::new_for_test();
        let notifier = session_title_notifier(Some(&session), Some(owner.reporter())).unwrap();

        notifier(SessionTitleUpdate {
            session_id: "other-session".to_string(),
            title: "stale title".to_string(),
        });
        assert!(lines.lock().unwrap().is_empty());

        notifier(SessionTitleUpdate {
            session_id: session.id().to_string(),
            title: "current title".to_string(),
        });
        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 1);
        let report: serde_json::Value = serde_json::from_str(&lines[0]).unwrap();
        assert_eq!(report["method"], "pane.report_metadata");
        assert_eq!(report["params"]["title"], "current title");
    }

    #[test]
    fn title_notifier_late_callback_is_fenced_after_owner_release() {
        let temp = TempDir::new().unwrap();
        let session = crate::sessions::SessionManager::new(temp.path().join("sessions"))
            .create()
            .unwrap();
        let (owner, lines) = HerdrOwner::new_for_test();
        let notifier = session_title_notifier(Some(&session), Some(owner.reporter())).unwrap();

        owner.release();
        notifier(SessionTitleUpdate {
            session_id: session.id().to_string(),
            title: "late title".to_string(),
        });

        let lines = lines.lock().unwrap();
        assert_eq!(lines.len(), 2);
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&lines[0]).unwrap()["method"],
            "pane.report_metadata"
        );
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&lines[1]).unwrap()["method"],
            "pane.release_agent"
        );
    }
}
