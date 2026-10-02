//! Last explicitly selected model and requested thinking; never global defaults.
use super::{SessionEvent, SessionEventKind};
use crate::{config::EffectiveConfig, thinking::ThinkingLevel};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct SessionPreferences {
    pub(crate) provider: String,
    pub(crate) model: String,
    pub(crate) requested_thinking: ThinkingLevel,
}

pub(crate) fn observe(preferences: &mut Option<SessionPreferences>, event: &SessionEvent) {
    let value = match event.kind() {
        Some(SessionEventKind::SessionPreferences) => Some(&event.payload),
        Some(SessionEventKind::Compaction) => event.payload.get("session_preferences"),
        _ => None,
    };
    if let Some(value) = value
        && let Ok(saved) = serde_json::from_value::<SessionPreferences>(value.clone())
        && !saved.provider.trim().is_empty()
        && !saved.model.trim().is_empty()
    {
        *preferences = Some(saved);
    }
}

#[derive(Debug, Clone)]
pub(crate) struct RestoredSessionPreferences {
    pub(crate) saved: SessionPreferences,
    pub(crate) config: EffectiveConfig,
    pub(crate) notice: Option<String>,
}

pub(crate) fn restore(
    destination: &EffectiveConfig,
    saved: SessionPreferences,
) -> RestoredSessionPreferences {
    let selection = crate::model_catalog::resolve_model_with_fast_service_tier(
        &destination.paths,
        &destination.auth_state(),
        &format!("{}/{}", saved.provider, saved.model),
    )
    .and_then(|(provider, model, notice, _)| {
        let config = crate::config::load_effective_provider_selection(
            &destination.paths,
            &provider,
            &model,
        )?;
        anyhow::ensure!(
            config.auth_state().is_ready(),
            "provider '{provider}' is not ready"
        );
        Ok((config, notice))
    });
    let (mut config, mut notice) = match selection {
        Ok(selection) => selection,
        Err(error) => (
            destination.clone(),
            Some(format!(
                "Saved selection {}/{} could not be restored: {error}. Using {}/{}; saved preference retained.",
                saved.provider,
                saved.model,
                destination.provider_id(),
                destination.model.as_deref().unwrap_or_default(),
            )),
        ),
    };
    config.thinking_level = saved.requested_thinking;
    let model = config.model.as_deref().unwrap_or_default();
    let cached = crate::model_catalog::cached_model_thinking_metadata(
        &config.paths,
        config.provider_id(),
        model,
    );
    let levels = crate::thinking::available_thinking_levels(
        config.provider_id(),
        model,
        cached.as_ref(),
        crate::thinking::capability_scope_for_provider(
            &config.custom_providers,
            config.provider_id(),
        ),
    );
    if !levels.contains(&saved.requested_thinking) {
        let fallback = format!(
            "Saved thinking {} is unsupported by {}/{}; using default thinking, saved preference retained.",
            saved.requested_thinking,
            config.provider_id(),
            model
        );
        notice =
            Some(notice.map_or_else(|| fallback.clone(), |notice| format!("{notice} {fallback}")));
    }
    RestoredSessionPreferences {
        saved,
        config,
        notice,
    }
}
