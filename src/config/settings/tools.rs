use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

use crate::subagents::{DEFAULT_SUBAGENT_MAX_DEPTH, MAX_SUBAGENT_MAX_DEPTH};

use super::helpers::default_true;

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ToolOutputCompressionSettings {
    #[serde(default)]
    pub enabled: bool,
}

impl ToolOutputCompressionSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolSettings {
    pub read: ReadToolSettings,
    pub view_image: ViewImageToolSettings,
    pub hash_edit: HashEditToolSettings,
    pub write: WriteToolSettings,
    pub grep: GrepToolSettings,
    pub find: FindToolSettings,
    pub list_files: ListFilesToolSettings,
    pub repo_map: RepoMapToolSettings,
    pub ast_grep: AstGrepToolSettings,
    pub web_extract: WebExtractToolSettings,
    pub bash: BashToolSettings,
    pub subagents: SubagentsToolSettings,
    pub output_compression: ToolOutputCompressionSettings,
    pub disabled: Vec<String>,
}

#[allow(deprecated)]
impl ToolSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
    #[deprecated(
        note = "provider diagnostics tools were removed; retained only for source compatibility"
    )]
    pub fn diagnostics(&self) -> DiagnosticsToolSettings {
        DiagnosticsToolSettings::default()
    }
    #[deprecated(
        note = "provider references tools were removed; retained only for source compatibility"
    )]
    pub fn references(&self) -> ReferencesToolSettings {
        ReferencesToolSettings::default()
    }
    #[deprecated(
        note = "provider diagnostics tools were removed; retained only for source compatibility"
    )]
    pub fn set_diagnostics(&mut self, _settings: DiagnosticsToolSettings) {}
    #[deprecated(
        note = "provider references tools were removed; retained only for source compatibility"
    )]
    pub fn set_references(&mut self, _settings: ReferencesToolSettings) {}
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct WebExtractToolSettings {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(regex(pattern = r"\S"))]
    pub ax_path: Option<PathBuf>,
}

impl WebExtractToolSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

#[allow(deprecated)]
#[deprecated(
    note = "provider diagnostics tools were removed; retained only for source compatibility"
)]
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct DiagnosticsToolSettings {
    #[serde(default = "default_true")]
    pub absolute_paths: bool,
}

#[allow(deprecated)]
impl Default for DiagnosticsToolSettings {
    fn default() -> Self {
        Self {
            absolute_paths: true,
        }
    }
}

#[allow(deprecated)]
impl DiagnosticsToolSettings {
    pub fn is_default(&self) -> bool {
        self.absolute_paths
    }
}

#[allow(deprecated)]
#[deprecated(
    note = "provider references tools were removed; retained only for source compatibility"
)]
#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
pub struct ReferencesToolSettings {
    #[serde(default = "default_true")]
    pub absolute_paths: bool,
}

#[allow(deprecated)]
impl Default for ReferencesToolSettings {
    fn default() -> Self {
        Self {
            absolute_paths: true,
        }
    }
}

#[allow(deprecated)]
impl ReferencesToolSettings {
    pub fn is_default(&self) -> bool {
        self.absolute_paths
    }
}

#[derive(Serialize, Deserialize, JsonSchema)]
struct ToolSettingsWire {
    #[serde(default, skip_serializing_if = "ReadToolSettings::is_default")]
    read: ReadToolSettings,
    #[serde(default, skip_serializing_if = "ViewImageToolSettings::is_default")]
    view_image: ViewImageToolSettings,
    #[serde(default, skip_serializing_if = "HashEditToolSettings::is_default")]
    hash_edit: HashEditToolSettings,
    #[serde(default, skip_serializing_if = "WriteToolSettings::is_default")]
    write: WriteToolSettings,
    #[serde(
        default,
        alias = "ffgrep",
        skip_serializing_if = "GrepToolSettings::is_default"
    )]
    grep: GrepToolSettings,
    #[serde(
        default,
        alias = "fffind",
        skip_serializing_if = "FindToolSettings::is_default"
    )]
    find: FindToolSettings,
    #[serde(default, skip_serializing_if = "ListFilesToolSettings::is_default")]
    list_files: ListFilesToolSettings,
    #[serde(default, skip_serializing_if = "RepoMapToolSettings::is_default")]
    repo_map: RepoMapToolSettings,
    #[serde(default, skip_serializing_if = "AstGrepToolSettings::is_default")]
    ast_grep: AstGrepToolSettings,
    #[serde(default, skip_serializing_if = "WebExtractToolSettings::is_default")]
    web_extract: WebExtractToolSettings,
    #[serde(default, skip_serializing_if = "BashToolSettings::is_default")]
    bash: BashToolSettings,
    #[serde(
        default,
        alias = "parallel_subagents",
        skip_serializing_if = "SubagentsToolSettings::is_default"
    )]
    subagents: SubagentsToolSettings,
    #[serde(
        default,
        skip_serializing_if = "ToolOutputCompressionSettings::is_default"
    )]
    output_compression: ToolOutputCompressionSettings,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    disabled: Vec<String>,
}

impl From<ToolSettingsWire> for ToolSettings {
    fn from(wire: ToolSettingsWire) -> Self {
        Self {
            read: wire.read,
            view_image: wire.view_image,
            hash_edit: wire.hash_edit,
            write: wire.write,
            grep: wire.grep,
            find: wire.find,
            list_files: wire.list_files,
            repo_map: wire.repo_map,
            ast_grep: wire.ast_grep,
            web_extract: wire.web_extract,
            bash: wire.bash,
            subagents: wire.subagents,
            output_compression: wire.output_compression,
            disabled: wire.disabled,
        }
    }
}

impl From<&ToolSettings> for ToolSettingsWire {
    fn from(settings: &ToolSettings) -> Self {
        Self {
            read: settings.read.clone(),
            view_image: settings.view_image.clone(),
            hash_edit: settings.hash_edit.clone(),
            write: settings.write.clone(),
            grep: settings.grep.clone(),
            find: settings.find.clone(),
            list_files: settings.list_files.clone(),
            repo_map: settings.repo_map.clone(),
            ast_grep: settings.ast_grep.clone(),
            web_extract: settings.web_extract.clone(),
            bash: settings.bash.clone(),
            subagents: settings.subagents.clone(),
            output_compression: settings.output_compression.clone(),
            disabled: settings.disabled.to_vec(),
        }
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
                pub fn is_default(&self) -> bool {
                    self == &Self::default()
                }
            }
        )+
    };
}

absolute_path_tool_settings!(
    ReadToolSettings,
    HashEditToolSettings,
    WriteToolSettings,
    GrepToolSettings,
    FindToolSettings,
    ListFilesToolSettings,
    RepoMapToolSettings,
    AstGrepToolSettings,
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
    pub fn is_default(&self) -> bool {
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
    pub fn is_default(&self) -> bool {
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
    pub fn is_default(&self) -> bool {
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

pub fn default_view_image_max_image_bytes() -> u64 {
    DEFAULT_VIEW_IMAGE_MAX_IMAGE_BYTES
}

pub fn validate_view_image_identifier(field: &str, value: &str) -> anyhow::Result<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        anyhow::bail!("tools.view_image.vision_model.{field} must not be empty");
    }
    if trimmed
        .chars()
        .any(|ch| ch.is_ascii_control() || ch.is_ascii_whitespace())
    {
        anyhow::bail!(
            "tools.view_image.vision_model.{field} must not contain ASCII whitespace or control characters"
        );
    }
    if crate::config::looks_like_secret_value(trimmed) {
        anyhow::bail!("tools.view_image.vision_model.{field} must not look like a secret value");
    }
    Ok(trimmed.to_string())
}

pub fn validate_view_image_max_image_bytes(value: u64) -> anyhow::Result<u64> {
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
