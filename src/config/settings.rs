#![allow(deprecated)]

mod agent;
mod core;
mod helpers;
mod json;
mod mutations;
mod persistence;
mod providers;
mod services;
#[cfg(test)]
mod tests;
mod tools;
mod validation;
mod wire;

#[allow(unused_imports)]
pub use agent::{
    AutoCompactionSettings, CompactionSettings, DEFAULT_SUBAGENT_SCHEMA_VALIDATION_MAX_RETRIES,
    DEFAULT_TUI_SUBAGENT_CARD_ROWS, HerdrSettings, InstructionsSettings, IntegrationsSettings,
    MAX_SUBAGENT_SCHEMA_VALIDATION_MAX_RETRIES, MAX_TUI_SUBAGENT_CARD_ROWS,
    MIN_TUI_SUBAGENT_CARD_ROWS, ModelsSettings, SessionTitleSettings, SkillsSettings,
    SubagentsSettings, TuiSettings,
};
#[allow(unused_imports)]
pub use core::{
    AnthropicCacheTtl, DEFAULT_SESSION_RETENTION_DAYS, FastSettings, OpenAiCodexSettings,
    OpenAiResponsesSettings, SessionSettings, Settings, SettingsListKind, SettingsScope,
    TextVerbosity,
};
#[allow(unused_imports)]
pub use providers::{
    DEFAULT_PROVIDER_STREAM_SEMANTIC_PROGRESS_TIMEOUT_SECONDS,
    DEFAULT_SUBAGENT_STREAM_SEMANTIC_PROGRESS_TIMEOUT_SECONDS,
    MAX_PROVIDER_STREAM_SEMANTIC_PROGRESS_TIMEOUT_SECONDS, ProviderStreamSettings,
    SelectedModelSettings, TtsrRuleSetting, TtsrSettings,
};
#[allow(unused_imports)]
pub use services::{
    DEFAULT_LSP_DIAGNOSTICS_WAIT_MS, DEFAULT_LSP_IDLE_SHUTDOWN_MINUTES,
    DEFAULT_MCP_TIMEOUT_SECONDS, LspServerConfig, LspServersSettings, LspSettings,
    MAX_LSP_DIAGNOSTICS_WAIT_MS, MAX_LSP_IDLE_SHUTDOWN_MINUTES, MAX_MCP_TIMEOUT_SECONDS,
    McpHttpServerConfig, McpOAuthConfig, McpServerConfig, McpServersSettings, McpStdioServerConfig,
    default_lsp_diagnostics_wait_ms, default_lsp_idle_shutdown_minutes,
};
#[allow(unused_imports)]
pub use tools::{
    AstGrepToolSettings, BashToolSettings, DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES,
    DiagnosticsToolSettings, FindToolSettings, GrepToolSettings, HashEditToolSettings,
    ListFilesToolSettings, MAX_VIEW_IMAGE_MAX_IMAGE_BYTES, ReadToolSettings,
    ReferencesToolSettings, RepoMapToolSettings, SubagentsToolSettings,
    ToolOutputCompressionSettings, ToolSettings, ViewImageToolSettings,
    ViewImageVisionModelSettings, WebExtractToolSettings, WriteToolSettings,
    default_view_image_max_image_bytes,
};

pub(crate) use agent::{CompactionConfig, SessionTitleConfig};
pub(crate) use core::AppearanceSettings;
#[allow(unused_imports)]
pub(crate) use json::{
    has_path, remove_path, set_path, value_at_path, value_at_path_mut_or_create,
};
#[allow(unused_imports)]
pub(crate) use mutations::{
    disabled_model_ids_from_settings, disabled_names_for_modal_scope,
    disabled_skill_names_from_settings, disabled_subagent_profile_names_from_settings,
    disabled_tool_names_from_settings, fast_mode_enabled, remove_custom_provider,
    scope_has_disabled_list, set_appearance_theme, set_fast_mode, set_mcp_server_enabled,
    set_model_disabled_for_scope, set_selected_model, set_selected_primary_agent,
    set_skill_disabled_for_scope, set_subagent_profile_disabled, set_thinking_level,
    set_tool_disabled, toggle_fast_mode, upsert_custom_provider,
};
#[allow(unused_imports)]
pub(crate) use persistence::{
    load_config_with_settings, load_startup_config_with_settings, read_settings,
    read_settings_document, read_settings_for_scope,
    update_settings_for_scope_preserving_unknown_top_level_fields,
    update_settings_preserving_unknown_top_level_fields,
};
#[allow(unused_imports)]
pub(crate) use tools::{
    clamp_subagent_max_depth, validate_view_image_identifier, validate_view_image_max_image_bytes,
};
#[allow(unused_imports)]
pub(crate) use validation::{
    validate_lsp_settings, validate_mcp_http_url_field, validate_mcp_server_name,
    validate_mcp_servers_settings, validate_settings,
};
#[allow(unused_imports)]
pub(crate) use wire::{SettingsDocument, migrate_settings_value, session_settings_from_value};

#[cfg(test)]
pub(crate) use mutations::{disabled_skill_names, selected_primary_agent, set_skill_disabled};
#[cfg(test)]
pub(crate) use persistence::{ensure_settings_schema_files, write_settings};
