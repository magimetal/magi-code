use crate::{
    agent::AgentSession,
    config::{load_context_budget, EffectiveConfig, ProviderCredential},
    output::OutputEvent,
    primary_agents::{render_primary_agent_prompt_append, PrimaryAgentProfile},
    providers::{
        OpenAiCodexProvider, OpenAiCompatibleProvider, Provider, ProviderSelection,
        ReqwestHttpTransport, OPENAI_CODEX_PROVIDER,
    },
    sessions::Session,
};
use anyhow::Result;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

pub(crate) struct ProviderRunOptions<'a, 'sink> {
    pub(crate) prompt: &'a str,
    pub(crate) session: Option<&'a Session>,
    pub(crate) cwd: &'a Path,
    pub(crate) output_sink: Option<&'sink mut dyn crate::agent::AgentOutputSink>,
    pub(crate) selected_primary_agent: Option<PrimaryAgentProfile>,
    pub(crate) cancellation: Option<Arc<AtomicBool>>,
    pub(crate) session_title_notifier: Option<crate::session_titles::SessionTitleNotifier>,
}

pub(crate) fn new_parent_agent_with_subagent_profiles(
    model: impl Into<String>,
    prompt_dir: Option<&Path>,
    instructions: &[crate::instructions::InstructionFile],
    skills: &crate::skills::SkillDiscovery,
    discovery: &crate::subagents::profiles::SubagentProfileDiscovery,
) -> Result<AgentSession> {
    let subagents_section =
        crate::subagents::profiles::render_subagent_profiles_prompt(prompt_dir, discovery)?;
    AgentSession::new_with_prompt_dir_and_subagents(
        model,
        prompt_dir,
        instructions,
        skills,
        subagents_section.as_deref(),
    )
}

pub(crate) fn append_primary_agent_to_main_prompt(
    agent: AgentSession,
    selected: Option<&PrimaryAgentProfile>,
) -> AgentSession {
    match selected {
        Some(profile) => {
            agent.with_appended_system_prompt(&render_primary_agent_prompt_append(profile))
        }
        None => agent,
    }
}

pub(crate) fn provider_from_selection(
    config: &EffectiveConfig,
    selection: &ProviderSelection,
) -> Result<Arc<dyn Provider>> {
    let selected_custom_provider = config.custom_providers.get(&selection.provider).cloned();
    if selection.provider.as_str() != OPENAI_CODEX_PROVIDER && selected_custom_provider.is_none() {
        anyhow::bail!(
            "unsupported provider '{}'; supported providers: '{}' and configured custom providers",
            selection.provider,
            OPENAI_CODEX_PROVIDER
        );
    }
    let auth = config.require_auth()?;
    match (selection.provider.as_str(), auth) {
        (OPENAI_CODEX_PROVIDER, ProviderCredential::OAuth { access, account_id }) => Ok(Arc::new(
            OpenAiCodexProvider::new(selection.model.clone(), access, account_id, ReqwestHttpTransport),
        )),
        (OPENAI_CODEX_PROVIDER, ProviderCredential::ApiKey { .. }) => anyhow::bail!(
            "provider 'openai-codex' requires provider-keyed OAuth auth; refusing to send API-key/runtime token to Codex transport"
        ),
        (OPENAI_CODEX_PROVIDER, ProviderCredential::NoAuth) => anyhow::bail!(
            "provider 'openai-codex' requires provider-keyed OAuth auth; refusing no-auth configuration"
        ),
        (provider_id, ProviderCredential::ApiKey { key }) => {
            let Some(custom) = selected_custom_provider else { unreachable!("provider support checked above") };
            Ok(Arc::new(OpenAiCompatibleProvider::custom(
                provider_id.to_string(),
                selection.model.clone(),
                Some(key),
                custom.base_url,
                ReqwestHttpTransport,
            )))
        }
        (provider_id, ProviderCredential::NoAuth) => {
            let Some(custom) = selected_custom_provider else { unreachable!("provider support checked above") };
            Ok(Arc::new(OpenAiCompatibleProvider::custom(
                provider_id.to_string(),
                selection.model.clone(),
                None,
                custom.base_url,
                ReqwestHttpTransport,
            )))
        }
        (provider_id, ProviderCredential::OAuth { .. }) => anyhow::bail!(
            "provider '{provider_id}' requires custom-provider auth mode, not OAuth token"
        ),
    }
}

pub(crate) fn run_provider_once_streaming(
    config: &EffectiveConfig,
    instructions: &[crate::instructions::InstructionFile],
    skills: &crate::skills::SkillDiscovery,
    mut options: ProviderRunOptions<'_, '_>,
) -> Result<crate::agent::AgentRunOutput> {
    if options
        .cancellation
        .as_ref()
        .is_some_and(|flag| flag.load(Ordering::SeqCst))
    {
        return Err(crate::agent::AgentRunCanceled.into());
    }
    let mut refreshed_config;
    let config = if config.provider_id() == OPENAI_CODEX_PROVIDER {
        refreshed_config = config.clone();
        let credential = crate::login::codex_credential_from_store(&config.paths)?;
        refreshed_config.auth = Some(credential);
        &refreshed_config
    } else {
        config
    };
    let selection = ProviderSelection::from_config(config)?;
    let selected_custom_provider = config.custom_providers.get(&selection.provider).cloned();
    if selection.provider.as_str() != OPENAI_CODEX_PROVIDER && selected_custom_provider.is_none() {
        anyhow::bail!(
            "unsupported provider '{}'; supported providers: '{}' and configured custom providers",
            selection.provider,
            OPENAI_CODEX_PROVIDER
        );
    }
    let mut context_budget = load_context_budget(config)?;
    if selection.provider == OPENAI_CODEX_PROVIDER || selected_custom_provider.is_some() {
        if let Some(context_window) = crate::model_catalog::cached_model_context_window(
            &config.paths,
            &selection.provider,
            &selection.model,
        ) {
            context_budget.max_tokens = context_window;
        }
    }
    let model = selection.model.clone();
    let subagent_profile_discovery =
        crate::subagents::profiles::discover_subagent_profiles(&config.paths.subagents);
    let agent = AgentSession::new_with_prompt_dir(
        model.clone(),
        Some(&config.paths.prompts),
        instructions,
        skills,
    )?
    .with_provider_id(selection.provider.clone())
    .with_context_budget(context_budget.clone())
    .with_context_cache_dir(config.paths.cache.clone());
    let parent_agent_for_provider = new_parent_agent_with_subagent_profiles(
        model.clone(),
        Some(&config.paths.prompts),
        instructions,
        skills,
        &subagent_profile_discovery,
    )?
    .with_provider_id(selection.provider.clone())
    .with_context_budget(context_budget)
    .with_context_cache_dir(config.paths.cache.clone());
    let parent_agent_for_provider = append_primary_agent_to_main_prompt(
        parent_agent_for_provider,
        options.selected_primary_agent.as_ref(),
    );
    if let Some(sink) = options.output_sink.as_deref_mut() {
        sink.output_event(OutputEvent::SessionHeader {
            session_id: options.session.map(|session| session.id().to_string()),
            model,
            cwd: options.cwd.to_path_buf(),
        })?;
    }
    let provider = provider_from_selection(config, &selection)?;
    let settings = crate::config::read_settings(&config.paths)?;
    let title_job = match settings.session_titles.eligible_config() {
        Ok(Some(title_config)) => {
            options
                .session
                .cloned()
                .map(|session| crate::session_titles::SessionTitleJob {
                    paths: config.paths.clone(),
                    session,
                    cwd: options.cwd.to_path_buf(),
                    config: title_config,
                    first_prompt: options.prompt.to_string(),
                    notifier: options.session_title_notifier.clone(),
                })
        }
        Ok(None) => None,
        Err(message) => {
            let sanitized = crate::output::redact_sensitive_text(&message);
            crate::sessions::try_record_session_event(
                options.session,
                options.cwd,
                "diagnostic",
                serde_json::json!({"level":"warning", "message": sanitized}),
            );
            if let Some(sink) = options.output_sink.as_deref_mut() {
                sink.output_event(OutputEvent::Diagnostic {
                    level: "warning".to_string(),
                    message: sanitized,
                })?;
            }
            None
        }
    };
    let hook_settings = settings.hooks.clone();
    let bash_absolute_paths = settings.tools.bash.absolute_paths;
    let base_tools = crate::tools::ToolRuntime::new_with_settings(options.cwd, settings.tools)?
        .with_skills(skills);
    let subagent_config = crate::subagents::SubagentRunConfig {
        parent_agent: agent.clone(),
        provider: Arc::clone(&provider),
        parent_tools: base_tools.clone(),
        parent_cwd: options.cwd.to_path_buf(),
        profiles: subagent_profile_discovery.profiles,
        sessions_root: options
            .session
            .and_then(|active| active.path().parent().map(std::path::Path::to_path_buf)),
        depth: 0,
        parent_activity_id: None,
        activity_sender: None,
    };
    let tools = base_tools.with_parallel_subagents(move |arguments, context| {
        let mut config = subagent_config.clone();
        config.parent_activity_id = context.parent_activity_id;
        config.activity_sender = context.activity_sender;
        crate::subagents::dispatch_parallel_subagents(arguments, config)
    });
    let cancellation = options
        .cancellation
        .map(crate::agent::AgentCancellation::new)
        .unwrap_or_default();
    let hooks = crate::hooks::HookRuntime::new(options.cwd, hook_settings, bash_absolute_paths)?;
    parent_agent_for_provider.run_print_with_tools_streaming_output_cancellable(
        provider.as_ref(),
        crate::agent::AgentRunRequest {
            prompt: options.prompt,
            tools: Some(&tools),
            hooks: Some(&hooks),
            session: options.session,
            cwd: options.cwd,
            output_sink: options.output_sink,
            cancellation,
            session_title_job: title_job,
        },
    )
}

#[cfg(test)]
mod primary_agent_tests {
    use super::*;
    use crate::{instructions::InstructionFile, skills::SkillDiscovery};
    use std::path::PathBuf;

    fn profile() -> PrimaryAgentProfile {
        PrimaryAgentProfile {
            id: "tars".to_string(),
            name: "TARS".to_string(),
            description: "Tactical".to_string(),
            path: PathBuf::new(),
            prompt: "PRIMARY BODY".to_string(),
        }
    }

    fn base_agent() -> AgentSession {
        AgentSession::new(
            "gpt-test",
            &[] as &[InstructionFile],
            &SkillDiscovery::default(),
        )
    }

    #[test]
    fn primary_agent_none_preserves_main_prompt() {
        let agent = base_agent();
        let before = agent.system_prompt().to_string();
        let after = append_primary_agent_to_main_prompt(agent, None);
        assert_eq!(after.system_prompt(), before);
    }

    #[test]
    fn selected_primary_agent_appends_to_provider_parent_prompt() {
        let agent = base_agent();
        let after = append_primary_agent_to_main_prompt(agent, Some(&profile()));
        assert!(after
            .system_prompt()
            .contains("Primary agent profile (TARS):"));
        assert!(after.system_prompt().contains("PRIMARY BODY"));
    }

    #[test]
    fn selected_primary_agent_is_excluded_from_subagent_base_prompt() {
        let agent = base_agent();
        let plain = agent.clone();
        let provider = append_primary_agent_to_main_prompt(agent, Some(&profile()));
        assert!(provider.system_prompt().contains("PRIMARY BODY"));
        assert!(!plain.system_prompt().contains("PRIMARY BODY"));
    }

    #[test]
    fn system_prompt_modal_includes_selected_primary_agent_for_main_prompt() {
        let agent = append_primary_agent_to_main_prompt(base_agent(), Some(&profile()));
        assert!(agent.system_prompt().contains("PRIMARY BODY"));
    }

    #[test]
    fn system_prompt_modal_none_preserves_existing_prompt() {
        let agent = base_agent();
        let before = agent.system_prompt().to_string();
        let agent = append_primary_agent_to_main_prompt(agent, None);
        assert_eq!(agent.system_prompt(), before);
    }
}
