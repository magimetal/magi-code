use schemars::JsonSchema;
use serde::{Deserialize, Serialize};

use crate::provider_ids::{ANTHROPIC_PROVIDER, is_cli_subscription_provider};
use crate::subagents::{DEFAULT_SUBAGENT_MAX_DEPTH, MAX_SUBAGENT_MAX_DEPTH};

use super::helpers::default_true;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolSettings {
    pub read: ReadToolSettings,
    pub view_image: ViewImageToolSettings,
    pub listen_audio: ListenAudioToolSettings,
    pub edit: EditToolSettings,
    pub write: WriteToolSettings,
    pub grep: GrepToolSettings,
    pub bash: BashToolSettings,
    pub subagents: SubagentsToolSettings,
    pub magi_control: MagiControlToolSettings,
    pub code_mode: CodeModeToolSettings,
    pub disabled: Vec<String>,
}

impl Default for ToolSettings {
    fn default() -> Self {
        Self {
            read: Default::default(),
            view_image: Default::default(),
            listen_audio: Default::default(),
            edit: Default::default(),
            write: Default::default(),
            grep: Default::default(),
            bash: Default::default(),
            subagents: Default::default(),
            magi_control: Default::default(),
            code_mode: Default::default(),
            disabled: default_disabled_tools(),
        }
    }
}

fn default_disabled_tools() -> Vec<String> {
    vec![crate::tools::contract::tool_name::SUBAGENTS.to_string()]
}

fn disabled_tools_are_default(disabled: &[String]) -> bool {
    disabled == default_disabled_tools()
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct ToolSettingsWire {
    #[serde(default, skip_serializing_if = "ReadToolSettings::is_default")]
    #[schemars(!skip_serializing_if)]
    read: ReadToolSettings,
    #[serde(default, skip_serializing_if = "ViewImageToolSettings::is_default")]
    #[schemars(!skip_serializing_if)]
    view_image: ViewImageToolSettings,
    #[serde(default, skip_serializing_if = "ListenAudioToolSettings::is_default")]
    #[schemars(!skip_serializing_if)]
    listen_audio: ListenAudioToolSettings,
    #[serde(
        default,
        alias = "hash_edit",
        skip_serializing_if = "EditToolSettings::is_default"
    )]
    #[schemars(!skip_serializing_if)]
    edit: EditToolSettings,
    #[serde(default, skip_serializing_if = "WriteToolSettings::is_default")]
    #[schemars(!skip_serializing_if)]
    write: WriteToolSettings,
    #[serde(default, skip_serializing_if = "GrepToolSettings::is_default")]
    #[schemars(!skip_serializing_if)]
    grep: GrepToolSettings,
    #[serde(default, skip_serializing_if = "BashToolSettings::is_default")]
    #[schemars(!skip_serializing_if)]
    bash: BashToolSettings,
    #[serde(default, skip_serializing_if = "SubagentsToolSettings::is_default")]
    subagents: SubagentsToolSettings,
    #[serde(default, skip_serializing_if = "MagiControlToolSettings::is_default")]
    magi_control: MagiControlToolSettings,
    #[serde(default, skip_serializing_if = "CodeModeToolSettings::is_default")]
    #[schemars(!skip_serializing_if)]
    code_mode: CodeModeToolSettings,
    #[serde(
        default = "default_disabled_tools",
        skip_serializing_if = "disabled_tools_are_default"
    )]
    #[schemars(!skip_serializing_if)]
    disabled: Vec<String>,
}

impl From<ToolSettingsWire> for ToolSettings {
    fn from(mut wire: ToolSettingsWire) -> Self {
        for name in wire.disabled.iter_mut().chain(&mut wire.code_mode.disabled) {
            if name.trim() == "hash_edit" {
                *name = "edit".into();
            }
        }
        Self {
            read: wire.read,
            view_image: wire.view_image,
            listen_audio: wire.listen_audio,
            edit: wire.edit,
            write: wire.write,
            grep: wire.grep,
            bash: wire.bash,
            subagents: wire.subagents,
            magi_control: wire.magi_control,
            code_mode: wire.code_mode,
            disabled: wire.disabled,
        }
    }
}

impl From<&ToolSettings> for ToolSettingsWire {
    fn from(settings: &ToolSettings) -> Self {
        Self {
            read: settings.read.clone(),
            view_image: settings.view_image.clone(),
            listen_audio: settings.listen_audio.clone(),
            edit: settings.edit.clone(),
            write: settings.write.clone(),
            grep: settings.grep.clone(),
            bash: settings.bash.clone(),
            subagents: settings.subagents.clone(),
            magi_control: settings.magi_control.clone(),
            code_mode: settings.code_mode.clone(),
            disabled: settings.disabled.to_vec(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(default, deny_unknown_fields)]
pub struct CodeModeToolSettings {
    pub enabled: bool,
    /// Only `code_mode`, `magi_control` and `session_history` are direct tools; other tools run inside Code Mode.
    pub code_mode_only: bool,
    pub nudges_enabled: bool,
    /// Tools unavailable inside Code Mode, independent of direct-tool availability.
    pub disabled: Vec<String>,
    /// Direct tools named by --enable-tool for this launch; Code-mode Only still shows them directly.
    #[serde(skip)]
    pub launch_enabled_direct_tools: std::collections::BTreeSet<String>,
    pub limits: crate::code_mode::limits::CodeModeLimits,
}

impl Default for CodeModeToolSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            code_mode_only: false,
            nudges_enabled: true,
            disabled: default_disabled_tools(),
            launch_enabled_direct_tools: Default::default(),
            limits: Default::default(),
        }
    }
}

impl CodeModeToolSettings {
    fn is_default(&self) -> bool {
        self == &Self::default()
    }

    pub(crate) fn validate(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            self.enabled || !self.code_mode_only,
            "capabilities.tools.code_mode.code_mode_only requires code_mode.enabled"
        );
        for name in &self.disabled {
            let canonical = crate::tools::names::canonical_disabled_key(name)?;
            anyhow::ensure!(
                !matches!(canonical.as_str(), "code_mode" | "magi_control"),
                "{canonical} is never available inside Code Mode"
            );
        }
        self.limits.validate()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct MagiControlToolSettings {
    #[serde(default = "default_true")]
    pub compact: bool,
}

impl Default for MagiControlToolSettings {
    fn default() -> Self {
        Self { compact: true }
    }
}

impl MagiControlToolSettings {
    pub(crate) fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

impl Serialize for ToolSettings {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: serde::Serializer,
    {
        ToolSettingsWire::from(self).serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for ToolSettings {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        ToolSettingsWire::deserialize(deserializer).map(Into::into)
    }
}

impl JsonSchema for ToolSettings {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "ToolSettings".into()
    }

    fn json_schema(generator: &mut schemars::SchemaGenerator) -> schemars::Schema {
        ToolSettingsWire::json_schema(generator)
    }
}

macro_rules! absolute_path_tool_settings {
    ($($name:ident),+ $(,)?) => {
        $(
            #[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
            pub struct $name {
                #[serde(default = "default_true")]
                pub absolute_paths: bool,
            }

            impl Default for $name {
                fn default() -> Self {
                    Self {
                        absolute_paths: true,
                    }
                }
            }
            impl $name {
                pub(crate) fn is_default(&self) -> bool {
                    self == &Self::default()
                }
            }
        )+
    };
}

absolute_path_tool_settings!(
    ReadToolSettings,
    EditToolSettings,
    WriteToolSettings,
    GrepToolSettings,
);

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct SubagentsToolSettings {
    #[serde(default = "default_true")]
    pub absolute_paths: bool,
    #[serde(default = "default_subagent_max_depth")]
    pub max_depth: usize,
}

impl Default for SubagentsToolSettings {
    fn default() -> Self {
        Self {
            absolute_paths: true,
            max_depth: DEFAULT_SUBAGENT_MAX_DEPTH,
        }
    }
}

impl SubagentsToolSettings {
    pub(crate) fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

fn default_subagent_max_depth() -> usize {
    DEFAULT_SUBAGENT_MAX_DEPTH
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct BashToolSettings {
    #[serde(default = "default_true")]
    pub absolute_paths: bool,
    #[serde(default = "default_true")]
    pub shell_expansion: bool,
}

impl Default for BashToolSettings {
    fn default() -> Self {
        Self {
            absolute_paths: true,
            shell_expansion: true,
        }
    }
}

impl BashToolSettings {
    pub(crate) fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

pub const DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_VIEW_IMAGE_MAX_IMAGE_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ViewImageToolSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vision_model: Option<ViewImageVisionModelSettings>,
    #[serde(default = "default_true")]
    pub absolute_paths: bool,
    #[serde(default = "default_view_image_max_image_bytes")]
    pub max_image_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ViewImageVisionModelSettings {
    pub provider: String,
    pub model: String,
}

impl ViewImageToolSettings {
    pub(crate) fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

impl Default for ViewImageToolSettings {
    fn default() -> Self {
        Self {
            vision_model: None,
            absolute_paths: true,
            max_image_bytes: DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES,
        }
    }
}

pub const DEFAULT_LISTEN_AUDIO_MAX_AUDIO_BYTES: u64 = 5 * 1024 * 1024;
pub const MAX_LISTEN_AUDIO_MAX_AUDIO_BYTES: u64 = 20 * 1024 * 1024;

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ListenAudioToolSettings {
    /// The tool stays off until a model is chosen.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio_model: Option<ListenAudioModelSettings>,
    /// Off by default, unlike other tools: recordings leave this machine.
    #[serde(default)]
    pub absolute_paths: bool,
    #[serde(default = "default_listen_audio_max_audio_bytes")]
    pub max_audio_bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ListenAudioModelSettings {
    pub provider: String,
    pub model: String,
}

impl ListenAudioToolSettings {
    pub(crate) fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

impl Default for ListenAudioToolSettings {
    fn default() -> Self {
        Self {
            audio_model: None,
            absolute_paths: false,
            max_audio_bytes: DEFAULT_LISTEN_AUDIO_MAX_AUDIO_BYTES,
        }
    }
}

fn default_listen_audio_max_audio_bytes() -> u64 {
    DEFAULT_LISTEN_AUDIO_MAX_AUDIO_BYTES
}

pub(crate) fn provider_accepts_audio(provider: &str) -> bool {
    provider != ANTHROPIC_PROVIDER && !is_cli_subscription_provider(provider)
}

/// Return the trimmed selection, rejecting providers that cannot receive audio.
pub(crate) fn validate_listen_audio_model(
    selection: &ListenAudioModelSettings,
) -> anyhow::Result<ListenAudioModelSettings> {
    let field = |name: &str, value: &str| {
        validate_model_identifier(&format!("tools.listen_audio.audio_model.{name}"), value)
    };
    let provider = field("provider", &selection.provider)?;
    let model = field("model", &selection.model)?;
    anyhow::ensure!(
        provider_accepts_audio(&provider),
        "listen_audio provider '{provider}' does not accept audio; choose openai-codex, openai, or an OpenAI-compatible custom provider"
    );
    Ok(ListenAudioModelSettings { provider, model })
}

pub(crate) fn validate_listen_audio_max_audio_bytes(value: u64) -> anyhow::Result<u64> {
    if !(1..=MAX_LISTEN_AUDIO_MAX_AUDIO_BYTES).contains(&value) {
        anyhow::bail!(
            "tools.listen_audio.max_audio_bytes must be between 1 and {MAX_LISTEN_AUDIO_MAX_AUDIO_BYTES}"
        );
    }
    Ok(value)
}

pub(crate) fn default_view_image_max_image_bytes() -> u64 {
    DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES
}

pub(crate) fn validate_view_image_identifier(field: &str, value: &str) -> anyhow::Result<String> {
    validate_model_identifier(&format!("tools.view_image.vision_model.{field}"), value)
}

pub(super) fn validate_model_identifier(field: &str, value: &str) -> anyhow::Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        anyhow::bail!("{field} must not be empty");
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_ascii_control() || ch.is_ascii_whitespace())
    {
        anyhow::bail!("{field} must not contain ASCII whitespace or control characters");
    }
    if crate::config::looks_like_secret_value(trimmed) {
        anyhow::bail!("{field} must not look like a secret value");
    }
    Ok(trimmed.to_string())
}

pub(crate) fn validate_view_image_max_image_bytes(value: u64) -> anyhow::Result<u64> {
    if !(1..=MAX_VIEW_IMAGE_MAX_IMAGE_BYTES).contains(&value) {
        anyhow::bail!(
            "tools.view_image.max_image_bytes must be between 1 and {MAX_VIEW_IMAGE_MAX_IMAGE_BYTES}"
        );
    }
    Ok(value)
}

pub(crate) fn clamp_subagent_max_depth(max_depth: usize) -> usize {
    max_depth.clamp(1, MAX_SUBAGENT_MAX_DEPTH)
}
