use crate::{
    output::ToolDispatchContext,
    skills::SkillDiscovery,
    subagents::{DEFAULT_SUBAGENT_MAX_DEPTH, MAX_SUBAGENT_MAX_DEPTH},
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, HashMap},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

mod args;
mod bash;
mod browser;
mod capability;
pub(crate) mod contract;
mod descriptions;
mod exa;
mod fff;
mod fs;
mod grep;
pub(crate) mod process;
mod skill;

use args::{
    BrowserArgs, CodeSearchArgs, FffindArgs, FfgrepArgs, ParallelSubagentsArgs, ReadArgs,
    SkillArgs, WebSearchArgs,
};
pub use capability::ToolCapability;
#[allow(unused_imports)]
pub use capability::mvp_tool_definitions_json;
pub(crate) use capability::{
    MVP_TOOL_CAPABILITIES, mvp_tool_definitions_json_with_parallel_subagents,
};

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolResultDisplay {
    #[serde(default, skip_serializing, skip_deserializing)]
    pub edit_diff: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolResult {
    pub tool_name: String,
    pub success: bool,
    pub content: String,
    pub metadata: Value,
    #[serde(default, skip_serializing, skip_deserializing)]
    pub display: ToolResultDisplay,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolOutputCompressionSettings {
    #[serde(default)]
    pub enabled: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ToolSettings {
    #[serde(default)]
    pub read: ReadToolSettings,
    #[serde(default)]
    pub edit: EditToolSettings,
    #[serde(default)]
    pub write: WriteToolSettings,
    #[serde(default)]
    pub ffgrep: FfgrepToolSettings,
    #[serde(default)]
    pub fffind: FffindToolSettings,
    #[serde(default)]
    pub bash: BashToolSettings,
    #[serde(default)]
    pub parallel_subagents: ParallelSubagentsToolSettings,
    #[serde(default)]
    pub output_compression: ToolOutputCompressionSettings,
}

impl ToolSettings {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
}

macro_rules! absolute_path_tool_settings {
    ($($name:ident),+ $(,)?) => {
        $(
            #[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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
        )+
    };
}

absolute_path_tool_settings!(
    ReadToolSettings,
    EditToolSettings,
    WriteToolSettings,
    FfgrepToolSettings,
    FffindToolSettings,
);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct ParallelSubagentsToolSettings {
    #[serde(default = "default_true")]
    pub absolute_paths: bool,
    #[serde(default = "default_subagent_max_depth")]
    pub max_depth: usize,
}

impl Default for ParallelSubagentsToolSettings {
    fn default() -> Self {
        Self {
            absolute_paths: true,
            max_depth: DEFAULT_SUBAGENT_MAX_DEPTH,
        }
    }
}

fn default_subagent_max_depth() -> usize {
    DEFAULT_SUBAGENT_MAX_DEPTH
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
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

fn default_true() -> bool {
    true
}

#[derive(Clone)]
pub struct ToolRuntime {
    cwd: PathBuf,
    cwd_canonical: PathBuf,
    read_absolute_paths: bool,
    edit_absolute_paths: bool,
    write_absolute_paths: bool,
    ffgrep_absolute_paths: bool,
    fffind_absolute_paths: bool,
    bash_absolute_paths: bool,
    bash_shell_expansion: bool,
    parallel_subagents_absolute_paths: bool,
    parallel_subagents_max_depth: usize,
    output_compression: ToolOutputCompressionSettings,
    subagent_depth: usize,
    mutation_locks: Arc<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>>,
    fff_search: Arc<fff::FffSearchService>,
    skills: Arc<BTreeMap<String, crate::skills::Skill>>,
    parallel_subagents: Option<Arc<dyn Fn(Value, ToolDispatchContext) -> ToolResult + Send + Sync>>,
    browser_state: Arc<Mutex<browser::BrowserRuntimeState>>,
}

impl std::fmt::Debug for ToolRuntime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("ToolRuntime")
            .field("cwd", &self.cwd)
            .field("cwd_canonical", &self.cwd_canonical)
            .field("read_absolute_paths", &self.read_absolute_paths)
            .field("edit_absolute_paths", &self.edit_absolute_paths)
            .field("write_absolute_paths", &self.write_absolute_paths)
            .field("ffgrep_absolute_paths", &self.ffgrep_absolute_paths)
            .field("fffind_absolute_paths", &self.fffind_absolute_paths)
            .field("bash_absolute_paths", &self.bash_absolute_paths)
            .field("bash_shell_expansion", &self.bash_shell_expansion)
            .field(
                "parallel_subagents_absolute_paths",
                &self.parallel_subagents_absolute_paths,
            )
            .field(
                "parallel_subagents_max_depth",
                &self.parallel_subagents_max_depth,
            )
            .field("output_compression", &self.output_compression)
            .field("subagent_depth", &self.subagent_depth)
            .field("fff_index_count", &self.fff_search.index_count())
            .field("skills_count", &self.skills.len())
            .field("has_parallel_subagents", &self.parallel_subagents.is_some())
            .field("browser_state", &self.browser_state)
            .finish_non_exhaustive()
    }
}

impl ToolRuntime {
    // Retained for crate-internal tests and simple callers that construct the default,
    // cwd-scoped built-in tool runtime directly; production paths use
    // `new_with_settings` so settings-root guards stay explicit.
    #[allow(dead_code)]
    pub fn new(cwd: impl Into<PathBuf>) -> anyhow::Result<Self> {
        Self::new_with_settings(cwd, ToolSettings::default())
    }

    pub fn new_with_settings(
        cwd: impl Into<PathBuf>,
        settings: ToolSettings,
    ) -> anyhow::Result<Self> {
        let cwd = cwd.into();
        let cwd_canonical = cwd.canonicalize()?;
        Ok(Self {
            cwd: cwd_canonical.clone(),
            cwd_canonical,
            read_absolute_paths: settings.read.absolute_paths,
            edit_absolute_paths: settings.edit.absolute_paths,
            write_absolute_paths: settings.write.absolute_paths,
            ffgrep_absolute_paths: settings.ffgrep.absolute_paths,
            fffind_absolute_paths: settings.fffind.absolute_paths,
            bash_absolute_paths: settings.bash.absolute_paths,
            bash_shell_expansion: settings.bash.shell_expansion,
            parallel_subagents_absolute_paths: settings.parallel_subagents.absolute_paths,
            parallel_subagents_max_depth: settings
                .parallel_subagents
                .max_depth
                .clamp(1, MAX_SUBAGENT_MAX_DEPTH),
            output_compression: settings.output_compression,
            subagent_depth: 0,
            mutation_locks: Arc::new(Mutex::new(HashMap::new())),
            fff_search: Arc::new(fff::FffSearchService::default()),
            skills: Arc::new(BTreeMap::new()),
            parallel_subagents: None,
            browser_state: Arc::new(Mutex::new(browser::BrowserRuntimeState::new())),
        })
    }

    pub fn with_skills(mut self, skills: &SkillDiscovery) -> Self {
        self.skills = Arc::new(
            skills
                .skills
                .iter()
                .map(|(name, skill)| (name.clone(), skill.metadata_only()))
                .collect(),
        );
        self
    }

    pub fn with_parallel_subagents(
        mut self,
        runner: impl Fn(Value, ToolDispatchContext) -> ToolResult + Send + Sync + 'static,
    ) -> Self {
        self.parallel_subagents = Some(Arc::new(runner));
        self
    }

    pub fn clone_for_cwd_with_subagent_depth(
        &self,
        cwd: &Path,
        depth: usize,
    ) -> anyhow::Result<Self> {
        let cwd_canonical = cwd.canonicalize()?;
        Ok(Self {
            cwd: cwd_canonical.clone(),
            cwd_canonical,
            read_absolute_paths: self.read_absolute_paths,
            edit_absolute_paths: self.edit_absolute_paths,
            write_absolute_paths: self.write_absolute_paths,
            ffgrep_absolute_paths: self.ffgrep_absolute_paths,
            fffind_absolute_paths: self.fffind_absolute_paths,
            bash_absolute_paths: self.bash_absolute_paths,
            bash_shell_expansion: self.bash_shell_expansion,
            parallel_subagents_absolute_paths: self.parallel_subagents_absolute_paths,
            parallel_subagents_max_depth: self.parallel_subagents_max_depth,
            output_compression: self.output_compression.clone(),
            subagent_depth: depth,
            mutation_locks: Arc::clone(&self.mutation_locks),
            fff_search: Arc::clone(&self.fff_search),
            skills: Arc::clone(&self.skills),
            parallel_subagents: None,
            browser_state: Arc::clone(&self.browser_state),
        })
    }

    // Retained for crate-internal tests and simple callers that do not have
    // session/activity output context. The main runtime path remains
    // `dispatch_with_context`.
    #[allow(dead_code)]
    pub fn dispatch(&self, name: &str, arguments: Value) -> ToolResult {
        self.dispatch_with_context(name, arguments, ToolDispatchContext::new(None, None))
    }

    pub(crate) fn parallel_subagents_absolute_paths(&self) -> bool {
        self.parallel_subagents_absolute_paths
    }

    pub(crate) fn parallel_subagents_max_depth(&self) -> usize {
        self.parallel_subagents_max_depth
    }

    pub(crate) fn parallel_subagents_schema_enabled(&self) -> bool {
        self.subagent_depth < self.parallel_subagents_max_depth
    }

    pub(crate) fn output_compression_settings(&self) -> &ToolOutputCompressionSettings {
        &self.output_compression
    }

    pub(crate) fn dispatch_with_context(
        &self,
        name: &str,
        arguments: Value,
        context: ToolDispatchContext,
    ) -> ToolResult {
        match self.dispatch_inner(name, arguments, context) {
            Ok(result) => result,
            Err(error) => ToolResult {
                tool_name: name.to_string(),
                success: false,
                content: error.to_string(),
                metadata: json!({}),
                display: ToolResultDisplay::default(),
            },
        }
    }

    fn dispatch_inner(
        &self,
        name: &str,
        arguments: Value,
        context: ToolDispatchContext,
    ) -> anyhow::Result<ToolResult> {
        context.cancellation.check()?;
        let tool = ToolCapability::from_dispatch_name(name)
            .ok_or_else(|| anyhow::anyhow!("unknown tool '{name}'"))?;
        match tool {
            ToolCapability::Read => {
                self.read(serde_json::from_value::<ReadArgs>(arguments)?.validate()?)
            }
            ToolCapability::Bash => {
                self.bash(serde_json::from_value(arguments)?, &context.cancellation)
            }
            ToolCapability::Browser => self.browser(
                serde_json::from_value::<BrowserArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::Edit => self.edit(serde_json::from_value(arguments)?),
            ToolCapability::Write => self.write_file(serde_json::from_value(arguments)?),
            ToolCapability::Ffgrep => self.ffgrep(
                serde_json::from_value::<FfgrepArgs>(arguments)?.validate()?,
                &context.cancellation,
            ),
            ToolCapability::Fffind => {
                self.fffind(serde_json::from_value::<FffindArgs>(arguments)?.validate()?)
            }
            ToolCapability::Skill => {
                self.skill(serde_json::from_value::<SkillArgs>(arguments)?.validate()?)
            }
            ToolCapability::ParallelSubagents => {
                let tool_args: ParallelSubagentsArgs = serde_json::from_value(arguments)?;
                let runtime_args = crate::subagents::ParallelSubagentsArgs::try_from(tool_args)?;
                let arguments = serde_json::to_value(runtime_args)?;
                self.parallel_subagents
                    .as_ref()
                    .map(|runner| runner(arguments, context))
                    .ok_or_else(|| anyhow::anyhow!("parallel_subagents runtime is not configured"))
            }
            ToolCapability::WebSearch => {
                self.web_search(serde_json::from_value::<WebSearchArgs>(arguments)?.validate()?)
            }
            ToolCapability::CodeSearch => {
                self.code_search(serde_json::from_value::<CodeSearchArgs>(arguments)?.validate()?)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        agent::cancellation::AgentCancellation,
        tools::args::{
            BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, EditArgs, FFGREP_OUTPUT_MAX_BYTES,
            FILE_EDIT_MAX_COUNT, FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_MAX_BYTES,
            FILE_READ_MAX_FILES, FILE_READ_MAX_LINES, FILE_WRITE_MAX_BYTES, FfgrepArgs,
            FfgrepFallbackLimits, WebSearchArgs,
        },
    };
    use serde_json::json;
    use std::{
        fs,
        process::Command,
        thread,
        time::{Duration, Instant},
    };
    use tempfile::TempDir;

    #[cfg(unix)]
    fn make_executable(path: &Path) {
        use std::os::unix::fs::PermissionsExt;
        let mut permissions = fs::metadata(path).unwrap().permissions();
        permissions.set_mode(0o755);
        fs::set_permissions(path, permissions).unwrap();
    }

    fn runtime() -> (TempDir, ToolRuntime) {
        let temp = TempDir::new().unwrap();
        let runtime = ToolRuntime::new(temp.path()).unwrap();
        (temp, runtime)
    }

    #[test]
    fn tool_settings_absolute_paths_default_omitted_and_false_values() {
        let defaults = ToolSettings::default();
        assert!(defaults.read.absolute_paths);
        assert!(defaults.edit.absolute_paths);
        assert!(defaults.write.absolute_paths);
        assert!(defaults.ffgrep.absolute_paths);
        assert!(defaults.fffind.absolute_paths);
        assert!(defaults.bash.absolute_paths);
        assert!(defaults.bash.shell_expansion);
        assert!(defaults.parallel_subagents.absolute_paths);
        assert_eq!(
            defaults.parallel_subagents.max_depth,
            DEFAULT_SUBAGENT_MAX_DEPTH
        );
        assert!(!defaults.output_compression.enabled);

        let omitted: ToolSettings = serde_json::from_value(json!({
            "read": {},
            "edit": {},
            "write": {},
            "ffgrep": {},
            "fffind": {},
            "bash": {},
            "parallel_subagents": {},
            "output_compression": {}
        }))
        .unwrap();
        assert_eq!(omitted, defaults);

        let false_values: ToolSettings = serde_json::from_value(json!({
            "read": {"absolute_paths": false},
            "edit": {"absolute_paths": false},
            "write": {"absolute_paths": false},
            "ffgrep": {"absolute_paths": false},
            "fffind": {"absolute_paths": false},
            "bash": {"absolute_paths": false, "shell_expansion": false},
            "parallel_subagents": {"absolute_paths": false, "max_depth": 1},
            "output_compression": {"enabled": true}
        }))
        .unwrap();
        assert!(!false_values.read.absolute_paths);
        assert!(!false_values.edit.absolute_paths);
        assert!(!false_values.write.absolute_paths);
        assert!(!false_values.ffgrep.absolute_paths);
        assert!(!false_values.fffind.absolute_paths);
        assert!(!false_values.bash.absolute_paths);
        assert!(!false_values.bash.shell_expansion);
        assert!(!false_values.parallel_subagents.absolute_paths);
        assert_eq!(false_values.parallel_subagents.max_depth, 1);
        assert!(false_values.output_compression.enabled);

        let temp = TempDir::new().unwrap();
        let runtime = ToolRuntime::new_with_settings(temp.path(), false_values)
            .unwrap()
            .clone_for_cwd_with_subagent_depth(temp.path(), 1)
            .unwrap();
        assert!(!runtime.read_absolute_paths);
        assert!(!runtime.edit_absolute_paths);
        assert!(!runtime.write_absolute_paths);
        assert!(!runtime.ffgrep_absolute_paths);
        assert!(!runtime.fffind_absolute_paths);
        assert!(!runtime.bash_absolute_paths);
        assert!(!runtime.bash_shell_expansion);
        assert!(!runtime.parallel_subagents_absolute_paths);
        assert_eq!(runtime.parallel_subagents_max_depth, 1);
        assert!(runtime.output_compression_settings().enabled);
        assert!(!runtime.parallel_subagents_schema_enabled());
    }

    #[test]
    fn edit_args_allow_multiple_matches_defaults_false_and_accepts_explicit_values() {
        let omitted: EditArgs = serde_json::from_value(json!({
            "path": "a.txt",
            "edits": [{"oldText": "old", "newText": "new"}]
        }))
        .unwrap();
        assert!(!omitted.allow_multiple_matches);

        let explicit_false: EditArgs = serde_json::from_value(json!({
            "path": "a.txt",
            "allow_multiple_matches": false,
            "edits": [{"oldText": "old", "newText": "new"}]
        }))
        .unwrap();
        assert!(!explicit_false.allow_multiple_matches);

        let explicit_true: EditArgs = serde_json::from_value(json!({
            "path": "a.txt",
            "allow_multiple_matches": true,
            "edits": [{"oldText": "old", "newText": "new"}]
        }))
        .unwrap();
        assert!(explicit_true.allow_multiple_matches);
    }

    #[test]
    fn read_supports_offset_limit_and_rejects_escape() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "one\ntwo\nthree\nfour\n").unwrap();
        let result = runtime.dispatch("read", json!({"paths":["a.txt"],"offset":2,"limit":2}));
        assert!(result.success);
        assert!(result.content.contains("--- FILE: a.txt ---\ntwo\nthree"));
        assert_eq!(result.metadata["truncated"], true);

        let escaped = runtime.dispatch("read", json!({"paths":["../nope"]}));
        assert!(!escaped.success);
    }

    #[test]
    fn read_supports_multiple_paths_in_order_and_shared_range() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "a1\na2\na3\n").unwrap();
        fs::write(temp.path().join("b.txt"), "b1\nb2\nb3\n").unwrap();

        let result = runtime.dispatch(
            "read",
            json!({"paths":["a.txt", "b.txt"], "offset": 2, "limit": 1}),
        );

        assert!(result.success, "{}", result.content);
        assert!(result.content.contains("--- FILE: a.txt ---\na2"));
        assert!(result.content.contains("--- FILE: b.txt ---\nb2"));
        assert!(result.content.find("a.txt").unwrap() < result.content.find("b.txt").unwrap());
        assert_eq!(result.metadata["files"], 2);
        assert_eq!(result.metadata["succeeded"], 2);
        assert_eq!(result.metadata["failed"], 0);
        assert_eq!(result.metadata["offset"], 2);
        assert_eq!(result.metadata["limit"], 1);
    }

    #[test]
    fn read_multi_file_preserves_successes_and_reports_file_errors() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("ok.txt"), "ok").unwrap();

        let result = runtime.dispatch("read", json!({"paths":["ok.txt", "missing.txt"]}));

        assert!(!result.success);
        assert!(result.content.contains("--- FILE: ok.txt ---\nok"));
        assert!(result.content.contains("--- FILE: missing.txt ---\nERROR:"));
        assert_eq!(result.metadata["succeeded"], 1);
        assert_eq!(result.metadata["failed"], 1);
    }

    #[test]
    fn read_multi_file_uses_existing_absolute_path_policy_per_file() {
        let (temp, _runtime) = runtime();
        let outside = TempDir::new().unwrap();
        let outside_file = outside.path().join("outside.txt");
        fs::write(&outside_file, "outside").unwrap();

        let restricted = ToolRuntime::new_with_settings(
            temp.path(),
            ToolSettings {
                read: ReadToolSettings {
                    absolute_paths: false,
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();
        let result = restricted.dispatch("read", json!({"paths":[outside_file]}));

        assert!(!result.success);
        assert!(result.content.contains("ERROR:"), "{}", result.content);
        assert!(result.content.contains("escapes cwd"), "{}", result.content);
    }

    #[test]
    fn read_multi_file_reports_oversized_file_without_hiding_other_files() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("ok.txt"), "ok").unwrap();
        fs::write(
            temp.path().join("big.txt"),
            vec![b'a'; FILE_READ_MAX_BYTES as usize + 1],
        )
        .unwrap();

        let result = runtime.dispatch("read", json!({"paths":["ok.txt", "big.txt"]}));

        assert!(!result.success);
        assert!(result.content.contains("--- FILE: ok.txt ---\nok"));
        assert!(result.content.contains("--- FILE: big.txt ---\nERROR:"));
        assert!(result.content.contains("read limit"));
    }

    #[test]
    fn read_multi_file_aggregate_output_includes_headers_in_byte_cap() {
        let (temp, runtime) = runtime();
        fs::write(
            temp.path().join("big.txt"),
            "x".repeat(FILE_READ_MAX_BYTES as usize),
        )
        .unwrap();
        fs::write(temp.path().join("small.txt"), "small").unwrap();

        let result = runtime.dispatch("read", json!({"paths":["big.txt", "small.txt"]}));

        assert!(!result.success);
        assert!(result.content.len() <= FILE_READ_MAX_BYTES as usize);
        assert!(result.content.contains("aggregate read output limit"));
        assert_eq!(result.metadata["aggregate_truncated"], true);
    }

    #[test]
    fn read_argument_validation_rejects_invalid_path_shapes() {
        let (_temp, runtime) = runtime();
        for args in [
            json!({}),
            json!({"path":"a.txt", "paths":["b.txt"]}),
            json!({"path":"   "}),
            json!({"paths":[]}),
            json!({"paths":["a.txt", ""]}),
            json!({"paths": vec!["a.txt"; FILE_READ_MAX_FILES + 1]}),
            json!({"paths":["a.txt"], "offset":0}),
            json!({"paths":["a.txt"], "limit":0}),
            json!({"paths":["a.txt"], "limit":FILE_READ_MAX_LINES + 1}),
        ] {
            let result = runtime.dispatch("read", args);
            assert!(!result.success, "accepted invalid args: {}", result.content);
        }
    }

    #[test]
    fn read_allows_absolute_paths_by_default_and_can_disable_them() {
        let (temp, runtime) = runtime();
        let outside = TempDir::new().unwrap();
        let outside_file = outside.path().join("outside.txt");
        fs::write(&outside_file, "outside").unwrap();

        let allowed = runtime.dispatch("read", json!({"paths": [outside_file]}));
        assert!(allowed.success, "{}", allowed.content);
        assert!(allowed.content.contains("--- FILE:"));
        assert!(allowed.content.contains("outside"));

        let restricted = ToolRuntime::new_with_settings(
            temp.path(),
            ToolSettings {
                read: ReadToolSettings {
                    absolute_paths: false,
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();
        let blocked = restricted.dispatch(
            "read",
            json!({"paths": [outside.path().join("outside.txt")]}),
        );
        assert!(!blocked.success);
        assert!(
            blocked.content.contains("escapes cwd"),
            "{}",
            blocked.content
        );
    }

    #[test]
    fn absolute_paths_default_for_edit_write_ffgrep_and_false_rejects_outside() {
        let (temp, runtime) = runtime();
        let outside = TempDir::new().unwrap();
        let outside_edit = outside.path().join("edit.txt");
        let outside_write = outside.path().join("write.txt");
        let outside_grep = outside.path().join("grep.txt");
        fs::write(&outside_edit, "alpha beta").unwrap();
        fs::write(&outside_grep, "find me\n").unwrap();

        let edited = runtime.dispatch(
            "edit",
            json!({"path": outside_edit, "edits":[{"oldText":"beta","newText":"gamma"}]}),
        );
        assert!(edited.success, "{}", edited.content);
        assert_eq!(
            fs::read_to_string(outside.path().join("edit.txt")).unwrap(),
            "alpha gamma"
        );

        let written = runtime.dispatch(
            "write",
            json!({"path": outside_write, "content":"outside write"}),
        );
        assert!(written.success, "{}", written.content);
        assert_eq!(
            fs::read_to_string(outside.path().join("write.txt")).unwrap(),
            "outside write"
        );

        let grep = runtime.dispatch("ffgrep", json!({"pattern":"find", "path": outside.path()}));
        assert!(grep.success, "{}", grep.content);
        assert!(grep.content.contains("find me"));

        let restricted = ToolRuntime::new_with_settings(
            temp.path(),
            ToolSettings {
                edit: EditToolSettings {
                    absolute_paths: false,
                },
                write: WriteToolSettings {
                    absolute_paths: false,
                },
                ffgrep: FfgrepToolSettings {
                    absolute_paths: false,
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();
        assert!(!restricted.dispatch("edit", json!({"path": outside.path().join("edit.txt"), "edits":[{"oldText":"gamma","newText":"delta"}]})).success);
        assert!(
            !restricted
                .dispatch(
                    "write",
                    json!({"path": outside.path().join("blocked.txt"), "content":"blocked"})
                )
                .success
        );
        assert!(
            !restricted
                .dispatch("ffgrep", json!({"pattern":"find", "path": outside.path()}))
                .success
        );
        assert!(
            restricted
                .dispatch("write", json!({"path":"inside.txt", "content":"ok"}))
                .success
        );
    }

    #[test]
    fn edit_diff_single_success_is_display_only_and_serialization_skips_it() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "one\ntwo\nthree\n").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"two","newText":"TWO"}]}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "one\nTWO\nthree\n"
        );
        let diff = result.display.edit_diff.as_ref().expect("edit diff");
        assert!(diff.contains("diff --git a/"), "{diff}");
        assert!(diff.contains("--- a/"), "{diff}");
        assert!(diff.contains("+++ b/"), "{diff}");
        assert!(diff.contains("@@ -1,3 +1,3 @@"), "{diff}");
        assert!(diff.contains("-two"), "{diff}");
        assert!(diff.contains("+TWO"), "{diff}");
        let serialized = serde_json::to_string(&result).unwrap();
        assert!(!serialized.contains("edit_diff"), "{serialized}");
        assert!(!serialized.contains("TWO"), "{serialized}");
    }

    #[test]
    fn edit_diff_multiple_edits_merges_nearby_and_splits_unrelated_hunks() {
        let (temp, runtime) = runtime();
        let content = (1..=15)
            .map(|index| format!("line{index}"))
            .collect::<Vec<_>>()
            .join("\n")
            + "\n";
        fs::write(temp.path().join("a.txt"), content).unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[
                {"oldText":"line2","newText":"LINE2"},
                {"oldText":"line4","newText":"LINE4"},
                {"oldText":"line12","newText":"LINE12"}
            ]}),
        );

        assert!(result.success, "{}", result.content);
        let diff = result.display.edit_diff.as_ref().expect("edit diff");
        assert!(
            diff.find("-line2").unwrap() < diff.find("-line4").unwrap(),
            "{diff}"
        );
        assert!(
            diff.find("-line4").unwrap() < diff.find("-line12").unwrap(),
            "{diff}"
        );
        assert_eq!(diff.matches("@@ ").count(), 2, "{diff}");
        assert!(diff.contains("-line2"), "{diff}");
        assert!(diff.contains("+LINE2"), "{diff}");
        assert!(diff.contains("-line12"), "{diff}");
        assert!(diff.contains("+LINE12"), "{diff}");
        assert!(
            !diff.contains(" line8\n line9\n line10\n line11"),
            "unrelated middle context leaked: {diff}"
        );
    }

    #[test]
    fn edit_diff_same_line_multiple_edits_coalesces_changed_region_without_panic() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "alpha beta gamma\n").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[
                {"oldText":"alpha","newText":"ALPHA"},
                {"oldText":"gamma","newText":"GAMMA"}
            ]}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "ALPHA beta GAMMA\n"
        );
        let diff = result.display.edit_diff.as_ref().expect("edit diff");
        assert!(diff.contains("-alpha beta gamma"), "{diff}");
        assert!(diff.contains("+ALPHA beta GAMMA"), "{diff}");
        assert_eq!(diff.matches("@@ ").count(), 1, "{diff}");
    }

    #[test]
    fn edit_diff_prefix_deletion_at_file_start_shows_modified_line() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "prefix body\nnext\n").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"prefix ","newText":""}]}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "body\nnext\n"
        );
        let diff = result.display.edit_diff.as_ref().expect("edit diff");
        assert!(diff.contains("-prefix body"), "{diff}");
        assert!(diff.contains("+body"), "{diff}");
    }

    #[test]
    fn edit_diff_prefix_deletion_at_later_line_start_shows_modified_line() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "before\nprefix body\nafter\n").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"prefix ","newText":""}]}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "before\nbody\nafter\n"
        );
        let diff = result.display.edit_diff.as_ref().expect("edit diff");
        assert!(diff.contains("-prefix body"), "{diff}");
        assert!(diff.contains("+body"), "{diff}");
    }

    #[test]
    fn edit_diff_whole_line_deletion_remains_deletion_only() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "before\nremove me\nafter\n").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"remove me\n","newText":""}]}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "before\nafter\n"
        );
        let diff = result.display.edit_diff.as_ref().expect("edit diff");
        assert!(diff.contains("-remove me"), "{diff}");
        assert!(!diff.contains("+after"), "{diff}");
    }

    #[test]
    fn failed_edit_has_no_display_diff() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "alpha beta").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"missing","newText":"gamma"}]}),
        );

        assert!(!result.success);
        assert!(result.display.edit_diff.is_none());
        let serialized = serde_json::to_string(&result).unwrap();
        assert!(!serialized.contains("gamma"), "{serialized}");
    }

    #[test]
    fn write_creates_parents_and_edit_replaces_unique_text() {
        let (temp, runtime) = runtime();
        let written = runtime.dispatch(
            "write",
            json!({"path":"dir/file.txt","content":"alpha beta"}),
        );
        assert!(written.success, "{}", written.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("dir/file.txt")).unwrap(),
            "alpha beta"
        );

        let nested = runtime.dispatch(
            "write",
            json!({"path":"new/nested/file.txt","content":"allowed"}),
        );
        assert!(nested.success, "{}", nested.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("new/nested/file.txt")).unwrap(),
            "allowed"
        );

        let edited = runtime.dispatch(
            "edit",
            json!({"path":"dir/file.txt","edits":[{"oldText":"beta","newText":"gamma"}]}),
        );
        assert!(edited.success, "{}", edited.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("dir/file.txt")).unwrap(),
            "alpha gamma"
        );
    }

    #[cfg(unix)]
    #[test]
    fn write_rejects_final_symlink_and_symlink_parent_escape() {
        use std::os::unix::fs::symlink;

        let (temp, runtime) = runtime();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("target.txt"), "outside").unwrap();
        fs::write(temp.path().join("inside.txt"), "inside").unwrap();
        symlink(
            temp.path().join("inside.txt"),
            temp.path().join("inside-link.txt"),
        )
        .unwrap();
        symlink(
            outside.path().join("target.txt"),
            temp.path().join("link.txt"),
        )
        .unwrap();

        let inside_final_symlink = runtime.dispatch(
            "write",
            json!({"path":"inside-link.txt","content":"changed"}),
        );
        assert!(!inside_final_symlink.success);
        assert_eq!(
            fs::read_to_string(temp.path().join("inside.txt")).unwrap(),
            "inside"
        );

        let final_symlink =
            runtime.dispatch("write", json!({"path":"link.txt","content":"escaped"}));
        assert!(!final_symlink.success);
        assert_eq!(
            fs::read_to_string(outside.path().join("target.txt")).unwrap(),
            "outside"
        );

        symlink(outside.path(), temp.path().join("outside-dir")).unwrap();
        let parent_symlink = runtime.dispatch(
            "write",
            json!({"path":"outside-dir/new.txt","content":"escaped"}),
        );
        assert!(!parent_symlink.success);
        assert!(!outside.path().join("new.txt").exists());
    }

    #[cfg(unix)]
    #[test]
    fn edit_rejects_final_symlink() {
        use std::os::unix::fs::symlink;

        let (temp, runtime) = runtime();
        fs::write(temp.path().join("target.txt"), "alpha beta").unwrap();
        symlink(temp.path().join("target.txt"), temp.path().join("link.txt")).unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"link.txt","edits":[{"oldText":"beta","newText":"gamma"}]}),
        );

        assert!(!result.success);
        assert!(result.content.contains("symlink"), "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("target.txt")).unwrap(),
            "alpha beta"
        );
    }

    #[test]
    fn write_revalidates_created_parent_inside_cwd() {
        let (temp, runtime) = runtime();
        let result = runtime.dispatch(
            "write",
            json!({"path":"new/nested/file.txt","content":"allowed"}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::canonicalize(temp.path().join("new/nested")).unwrap(),
            temp.path().join("new/nested").canonicalize().unwrap()
        );
        assert_eq!(
            fs::read_to_string(temp.path().join("new/nested/file.txt")).unwrap(),
            "allowed"
        );
    }

    #[test]
    fn write_and_edit_preserve_normal_files() {
        let (temp, runtime) = runtime();
        let write = runtime.dispatch("write", json!({"path":"normal.txt","content":"alpha beta"}));
        assert!(write.success, "{}", write.content);
        let edit = runtime.dispatch(
            "edit",
            json!({"path":"normal.txt","edits":[{"oldText":"beta","newText":"gamma"}]}),
        );
        assert!(edit.success, "{}", edit.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("normal.txt")).unwrap(),
            "alpha gamma"
        );
    }

    #[test]
    fn non_existing_write_paths_share_normalized_mutation_lock() {
        let (temp, runtime) = runtime();
        fs::create_dir(temp.path().join("dir")).unwrap();
        let direct = runtime.resolve_for_write("same.txt").unwrap();
        let equivalent = runtime.resolve_for_write("dir/../same.txt").unwrap();
        assert_eq!(direct, equivalent);
        assert!(Arc::ptr_eq(
            &runtime.file_lock(&direct).unwrap(),
            &runtime.file_lock(&equivalent).unwrap()
        ));
    }

    #[test]
    fn mutation_lock_poisoning_returns_tool_errors() {
        let (temp, runtime) = runtime();
        let registry = Arc::clone(&runtime.mutation_locks);
        let _ = std::thread::spawn(move || {
            let _guard = registry.lock().unwrap();
            panic!("poison mutation lock registry");
        })
        .join();

        let registry_error = runtime.dispatch("write", json!({"path":"a.txt","content":"x"}));
        assert!(!registry_error.success);
        assert!(
            registry_error
                .content
                .contains("mutation lock registry mutex poisoned"),
            "{}",
            registry_error.content
        );

        let file_runtime = ToolRuntime::new(temp.path()).unwrap();
        let target = file_runtime.resolve_for_write("b.txt").unwrap();
        let lock = file_runtime.file_lock(&target).unwrap();
        let poisoned = Arc::clone(&lock);
        let _ = std::thread::spawn(move || {
            let _guard = poisoned.lock().unwrap();
            panic!("poison file mutation lock");
        })
        .join();

        let file_error = file_runtime.dispatch("write", json!({"path":"b.txt","content":"x"}));
        assert!(!file_error.success);
        assert!(
            file_error.content.contains("file mutation lock poisoned"),
            "{}",
            file_error.content
        );
    }

    #[test]
    fn edit_rejects_ambiguous_missing_and_overlap() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "abc abc xyz").unwrap();
        let ambiguous = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"abc","newText":"x"}]}),
        );
        assert!(!ambiguous.success);
        assert!(
            ambiguous.content.contains("ambiguous (2 matches)"),
            "{}",
            ambiguous.content
        );
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "abc abc xyz"
        );

        let missing = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"missing","newText":"x"}]}),
        );
        assert!(!missing.success);
        assert!(missing.content.contains("old_text not found"));
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "abc abc xyz"
        );

        fs::write(temp.path().join("a.txt"), "abcdef").unwrap();
        let overlap = runtime.dispatch("edit", json!({"path":"a.txt","edits":[{"oldText":"abc","newText":"x"},{"oldText":"bcd","newText":"y"}]}));
        assert!(!overlap.success);
        assert!(overlap.content.contains("overlap"));
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "abcdef"
        );
    }

    #[test]
    fn edit_explicit_false_keeps_ambiguous_failure() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "same same").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","allow_multiple_matches":false,"edits":[{"oldText":"same","newText":"other"}]}),
        );

        assert!(!result.success);
        assert!(
            result.content.contains("ambiguous (2 matches)"),
            "{}",
            result.content
        );
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "same same"
        );
    }

    #[test]
    fn edit_allow_multiple_matches_replaces_all_occurrences() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "red blue red blue red").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","allow_multiple_matches":true,"edits":[{"oldText":"red","newText":"green"}]}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "green blue green blue green"
        );
        assert!(
            result
                .content
                .contains("applied 3 replacements across 1 edit"),
            "{}",
            result.content
        );
        assert_eq!(result.metadata["edits"], 1);
        assert_eq!(result.metadata["replacements"], 3);
        let diff = result.display.edit_diff.as_ref().expect("edit diff");
        assert!(diff.contains("-red blue red blue red"), "{diff}");
        assert!(diff.contains("+green blue green blue green"), "{diff}");
    }

    #[test]
    fn edit_allow_multiple_matches_rejects_overlaps_before_write() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "aaaa").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","allow_multiple_matches":true,"edits":[
                {"oldText":"aa","newText":"bb"},
                {"oldText":"aaa","newText":"ccc"}
            ]}),
        );

        assert!(!result.success);
        assert!(result.content.contains("overlap"), "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "aaaa"
        );
    }

    #[test]
    fn edit_single_match_works_with_allow_multiple_matches_true() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "alpha beta").unwrap();

        let result = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","allow_multiple_matches":true,"edits":[{"oldText":"beta","newText":"gamma"}]}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("a.txt")).unwrap(),
            "alpha gamma"
        );
        assert_eq!(result.content, "applied 1 edits");
        assert_eq!(result.metadata["edits"], 1);
        assert_eq!(result.metadata["replacements"], 1);
    }

    #[test]
    fn read_rejects_or_truncates_oversized_files() {
        let (temp, runtime) = runtime();
        fs::write(
            temp.path().join("big.txt"),
            vec![b'a'; FILE_READ_MAX_BYTES as usize + 1],
        )
        .unwrap();
        let result = runtime.dispatch("read", json!({"path":"big.txt"}));
        assert!(!result.success);
        assert!(result.content.contains("read limit"), "{}", result.content);

        fs::write(temp.path().join("lines.txt"), "a\nb\nc\n").unwrap();
        let limited = runtime.dispatch(
            "read",
            json!({"path":"lines.txt", "limit": FILE_READ_MAX_LINES + 1}),
        );
        assert!(!limited.success);
        assert!(
            limited.content.contains("limit must be at most"),
            "{}",
            limited.content
        );
    }

    #[test]
    fn write_and_edit_enforce_content_and_edit_count_bounds() {
        let (temp, runtime) = runtime();
        let too_large_write = runtime.dispatch(
            "write",
            json!({"path":"too-large.txt", "content":"x".repeat(FILE_WRITE_MAX_BYTES + 1)}),
        );
        assert!(!too_large_write.success);
        assert!(
            too_large_write.content.contains("write content"),
            "{}",
            too_large_write.content
        );

        fs::write(temp.path().join("a.txt"), "alpha beta").unwrap();
        let too_many_edits = (0..=FILE_EDIT_MAX_COUNT)
            .map(|index| json!({"oldText": format!("missing-{index}"), "newText":"x"}))
            .collect::<Vec<_>>();
        let edit_count = runtime.dispatch("edit", json!({"path":"a.txt", "edits": too_many_edits}));
        assert!(!edit_count.success);
        assert!(
            edit_count.content.contains("edit count"),
            "{}",
            edit_count.content
        );

        let oversized_text = runtime.dispatch(
            "edit",
            json!({"path":"a.txt", "edits":[{"oldText":"alpha", "newText":"x".repeat(FILE_EDIT_TEXT_MAX_BYTES + 1)}]}),
        );
        assert!(!oversized_text.success);
        assert!(
            oversized_text.content.contains("new_text"),
            "{}",
            oversized_text.content
        );
    }

    #[cfg(unix)]
    #[test]
    fn bash_output_is_bounded() {
        let (_temp, runtime) = runtime();
        let stdout = runtime.dispatch(
            "bash",
            json!({"command": format!("yes x | head -c {}", BASH_STDOUT_MAX_BYTES + 4096)}),
        );
        assert!(!stdout.success);
        assert_eq!(
            stdout.metadata["stdout"].as_str().unwrap().len(),
            BASH_STDOUT_MAX_BYTES
        );
        assert_eq!(stdout.metadata["stdout_truncated"], true);
        assert_eq!(stdout.metadata["stdout_limit_bytes"], BASH_STDOUT_MAX_BYTES);
        assert!(stdout.content.contains("output truncated"));

        let stderr = runtime.dispatch(
            "bash",
            json!({"command": format!("yes err >&2 | head -c {}", BASH_STDERR_MAX_BYTES + 4096)}),
        );
        assert!(!stderr.success);
        assert_eq!(
            stderr.metadata["stderr"].as_str().unwrap().len(),
            BASH_STDERR_MAX_BYTES
        );
        assert_eq!(stderr.metadata["stderr_truncated"], true);
        assert_eq!(stderr.metadata["stderr_limit_bytes"], BASH_STDERR_MAX_BYTES);
    }

    #[cfg(unix)]
    #[test]
    fn bash_captures_stdout_stderr_and_exit_code() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("bash", json!({"command":"echo out; echo err >&2; exit 7"}));
        assert!(!result.success);
        assert_eq!(result.metadata["exit_code"], 7);
        assert!(result.metadata["stdout"].as_str().unwrap().contains("out"));
        assert!(result.metadata["stderr"].as_str().unwrap().contains("err"));
    }

    #[cfg(windows)]
    #[test]
    fn bash_runs_powershell_stdout_stderr_and_exit_code() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch(
            "bash",
            json!({"command":"Write-Output ok; Write-Error err; exit 7"}),
        );
        assert!(!result.success);
        assert_eq!(result.tool_name, "bash");
        assert_eq!(result.metadata["exit_code"], 7);
        assert!(result.metadata["stdout"].as_str().unwrap().contains("ok"));
        assert!(result.metadata["stderr"].as_str().unwrap().contains("err"));
    }

    #[cfg(unix)]
    #[test]
    fn bash_argument_validation_accepts_command_and_cmd_alias() {
        let (_temp, runtime) = runtime();
        let command = runtime.dispatch("bash", json!({"command":"printf command"}));
        assert!(command.success, "{}", command.content);
        assert!(
            command.metadata["stdout"]
                .as_str()
                .unwrap()
                .contains("command")
        );

        let cmd = runtime.dispatch("bash", json!({"cmd":"printf cmd"}));
        assert!(cmd.success, "{}", cmd.content);
        assert!(cmd.metadata["stdout"].as_str().unwrap().contains("cmd"));

        let precedence = runtime.dispatch(
            "bash",
            json!({"command":"printf command", "cmd":"printf cmd"}),
        );
        assert!(precedence.success, "{}", precedence.content);
        assert_eq!(precedence.metadata["stdout"], "command");
    }

    #[test]
    fn bash_argument_validation_rejects_empty_command_and_invalid_timeout() {
        let (_temp, runtime) = runtime();
        let empty = runtime.dispatch("bash", json!({"command":"   "}));
        assert!(!empty.success);
        assert!(empty.content.contains("command must not be empty"));

        let empty_cmd = runtime.dispatch("bash", json!({"cmd":""}));
        assert!(!empty_cmd.success);
        assert!(empty_cmd.content.contains("command must not be empty"));

        for timeout in [0, 301] {
            let result = runtime.dispatch(
                "bash",
                json!({"command":"printf no-run", "timeout": timeout}),
            );
            assert!(!result.success, "accepted timeout {timeout}");
            assert!(result.content.contains("timeout must be between 1 and 300"));
        }
    }

    #[cfg(unix)]
    #[test]
    fn shell_alias_dispatches_to_bash_and_unknown_tool_reports_original_name() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("shell", json!({"command":"echo alias"}));
        assert!(result.success, "{}", result.content);
        assert_eq!(result.tool_name, "bash");
        assert!(
            result.metadata["stdout"]
                .as_str()
                .unwrap()
                .contains("alias")
        );

        let unknown = runtime.dispatch("nope", json!({}));
        assert!(!unknown.success);
        assert_eq!(unknown.tool_name, "nope");
        assert!(unknown.content.contains("unknown tool 'nope'"));
    }

    #[test]
    fn mvp_tool_specs_define_provider_order_and_bash_alias() {
        assert_eq!(
            capability::MVP_TOOL_CAPABILITIES
                .iter()
                .map(|tool| tool.canonical_name())
                .collect::<Vec<_>>(),
            vec![
                "read",
                "bash",
                "browser",
                "edit",
                "write",
                "ffgrep",
                "fffind",
                "skill",
                "parallel_subagents",
                "web_search",
                "code_search"
            ]
        );
        assert_eq!(
            ToolCapability::from_dispatch_name("shell"),
            Some(ToolCapability::Bash)
        );
        assert_eq!(ToolCapability::from_dispatch_name("missing"), None);
        let definitions = mvp_tool_definitions_json();
        let definitions = definitions.as_array().unwrap();
        assert_eq!(definitions.len(), 11);
        assert!(
            !definitions
                .iter()
                .any(|definition| definition["name"] == "shell")
        );
        assert!(
            !definitions
                .iter()
                .any(|definition| definition["name"] == "cmd")
        );
        let read = definitions
            .iter()
            .find(|definition| definition["name"] == "read")
            .unwrap();
        assert!(read["parameters"]["properties"].get("path").is_none());
        assert!(read["parameters"]["properties"].get("paths").is_some());
        assert_eq!(read["parameters"]["required"], json!(["paths"]));
        assert_eq!(read["parameters"]["properties"]["paths"]["minItems"], 1);
        assert_eq!(
            read["parameters"]["properties"]["paths"]["maxItems"],
            FILE_READ_MAX_FILES
        );
        assert_eq!(read["parameters"]["additionalProperties"], false);
        assert!(read["parameters"].get("oneOf").is_none());
        assert!(read["parameters"].get("anyOf").is_none());
        assert!(read["parameters"].get("allOf").is_none());
        assert!(read["parameters"].get("enum").is_none());
        assert!(read["parameters"].get("not").is_none());
        assert_eq!(read["parameters"]["x-maxBytes"], FILE_READ_MAX_BYTES);
        assert_eq!(read["parameters"]["x-maxLines"], FILE_READ_MAX_LINES);
        assert_eq!(read["parameters"]["x-maxFiles"], FILE_READ_MAX_FILES);
        let read_description = read["description"].as_str().unwrap();
        assert!(read_description.contains("files"));
        assert!(read_description.contains("paths"));
        assert!(read_description.contains("ffgrep"));

        let fffind = definitions
            .iter()
            .find(|definition| definition["name"] == "fffind")
            .unwrap();
        assert_eq!(fffind["parameters"]["required"], json!(["query"]));
        assert_eq!(fffind["parameters"]["additionalProperties"], false);
        assert_eq!(
            fffind["parameters"]["properties"]["query"]["maxLength"],
            512
        );
        assert_eq!(
            fffind["parameters"]["properties"]["kind"]["enum"],
            json!(["files", "directories", "mixed"])
        );
        assert_eq!(
            fffind["parameters"]["properties"]["limit"]["maximum"],
            crate::tools::args::FFFIND_MAX_LIMIT
        );
        assert!(
            fffind["description"]
                .as_str()
                .unwrap()
                .contains("Fuzzy-search")
        );

        let skill = definitions
            .iter()
            .find(|definition| definition["name"] == "skill")
            .unwrap();
        assert_eq!(skill["parameters"]["required"], json!(["name"]));
        assert_eq!(skill["parameters"]["additionalProperties"], false);
        assert!(skill["parameters"]["properties"].get("name").is_some());
        assert!(skill["parameters"]["properties"].get("reference").is_some());
        assert_eq!(skill["parameters"]["x-maxBytes"], FILE_READ_MAX_BYTES);

        let bash = definitions
            .iter()
            .find(|definition| definition["name"] == "bash")
            .unwrap();
        assert!(bash["parameters"]["properties"].get("command").is_some());
        assert!(bash["parameters"]["properties"].get("timeout").is_some());
        assert!(bash["parameters"]["properties"].get("cmd").is_none());
        assert!(bash["parameters"].get("anyOf").is_none());
        assert_eq!(bash["parameters"]["required"], json!(["command"]));
        assert_eq!(bash["parameters"]["additionalProperties"], false);
        assert_eq!(bash["parameters"]["x-notSandboxed"], true);
        assert_eq!(
            bash["parameters"]["x-stdoutMaxBytes"],
            BASH_STDOUT_MAX_BYTES
        );
        let bash_description = bash["description"].as_str().unwrap();
        assert!(bash_description.contains("Unix"));
        assert!(bash_description.contains("PowerShell"));
        assert!(bash_description.contains("configurable cwd-scope preflight"));
    }

    #[test]
    fn tool_contract_constants_preserve_provider_names_and_runtime_aliases() {
        assert_eq!(
            MVP_TOOL_CAPABILITIES
                .iter()
                .map(|tool| tool.canonical_name())
                .collect::<Vec<_>>(),
            vec![
                contract::tool_name::READ,
                contract::tool_name::BASH,
                contract::tool_name::BROWSER,
                contract::tool_name::EDIT,
                contract::tool_name::WRITE,
                contract::tool_name::FFGREP,
                contract::tool_name::FFFIND,
                contract::tool_name::SKILL,
                contract::tool_name::PARALLEL_SUBAGENTS,
                contract::tool_name::WEB_SEARCH,
                contract::tool_name::CODE_SEARCH,
            ]
        );
        assert_eq!(
            ToolCapability::Bash.aliases(),
            contract::BASH_DISPATCH_ALIASES
        );
        assert_eq!(
            contract::BASH_COMMAND_ARG_KEYS,
            [contract::arg_key::COMMAND, contract::arg_key::CMD]
        );

        let definitions = mvp_tool_definitions_json();
        let bash = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == contract::tool_name::BASH)
            .unwrap();
        assert!(
            bash["parameters"]["properties"]
                .get(contract::arg_key::COMMAND)
                .is_some()
        );
        assert!(
            bash["parameters"]["properties"]
                .get(contract::arg_key::CMD)
                .is_none()
        );
        assert_eq!(
            ToolCapability::from_dispatch_name(contract::BASH_DISPATCH_ALIASES[0]),
            Some(ToolCapability::Bash)
        );
    }

    #[test]
    fn parallel_subagents_schema_bounds_tasks_and_concurrency() {
        let definitions = mvp_tool_definitions_json();
        let parallel = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "parallel_subagents")
            .unwrap();
        let tasks = &parallel["parameters"]["properties"]["tasks"];
        assert_eq!(tasks["minItems"], 1);
        assert_eq!(tasks["maxItems"], 10);
        assert_eq!(
            parallel["parameters"]["properties"]["concurrency"]["minimum"],
            1
        );
        assert_eq!(
            parallel["parameters"]["properties"]["concurrency"]["maximum"],
            4
        );
        let task_properties = &tasks["items"]["properties"];
        assert_eq!(tasks["items"]["required"], json!(["intent"]));
        assert!(task_properties.get("identity").is_some());
        assert!(
            parallel["description"]
                .as_str()
                .unwrap()
                .contains("identity")
        );
        assert!(
            task_properties["agent"]["description"]
                .as_str()
                .unwrap()
                .contains("not the same as identity")
        );
    }

    #[test]
    fn parallel_subagents_accepts_missing_identity_before_dispatch() {
        let (_temp, runtime) = runtime();
        let captured_arguments = Arc::new(Mutex::new(None));
        let captured_by_runner = Arc::clone(&captured_arguments);
        let runtime = runtime.with_parallel_subagents(move |arguments, _context| {
            *captured_by_runner.lock().unwrap() = Some(arguments);
            ToolResult {
                tool_name: "parallel_subagents".to_string(),
                success: true,
                content: "runner called".to_string(),
                metadata: json!({}),
                display: crate::tools::ToolResultDisplay::default(),
            }
        });

        let result = runtime.dispatch(
            "parallel_subagents",
            json!({"tasks":[{"intent":"inspect"}],"concurrency":1}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(result.content, "runner called");
        let arguments = captured_arguments
            .lock()
            .unwrap()
            .clone()
            .expect("runner should receive validated arguments");
        let task = &arguments["tasks"][0];
        assert_eq!(task["intent"], "inspect");
        assert!(
            task.get("identity").is_none(),
            "missing identity must stay omitted before dispatch: {arguments}"
        );
    }

    #[test]
    fn parallel_subagents_accepts_optional_identity_and_rejects_invalid_identity() {
        let (_temp, runtime) = runtime();
        let valid = runtime.dispatch(
            "parallel_subagents",
            json!({"tasks":[{"intent":"inspect","identity":"frontend-dev_1"}],"concurrency":1}),
        );
        assert!(!valid.success);
        assert!(
            valid.content.contains("runtime is not configured"),
            "{}",
            valid.content
        );

        for identity in ["../frontend", " frontend-dev", "frontend-dev "] {
            let invalid = runtime.dispatch(
                "parallel_subagents",
                json!({"tasks":[{"intent":"inspect","identity":identity}],"concurrency":1}),
            );
            assert!(!invalid.success);
            assert!(
                invalid.content.contains("identity id"),
                "identity {identity:?}: {}",
                invalid.content
            );
        }
    }

    #[test]
    fn parallel_subagents_rejects_whitespace_identity_before_dispatch() {
        let (_temp, runtime) = runtime();
        let runtime = runtime.with_parallel_subagents(|_arguments, _context| ToolResult {
            tool_name: "parallel_subagents".to_string(),
            success: true,
            content: "runner called".to_string(),
            metadata: json!({}),
            display: crate::tools::ToolResultDisplay::default(),
        });

        let result = runtime.dispatch(
            "parallel_subagents",
            json!({"tasks":[{"intent":"inspect","identity":" frontend-dev"}],"concurrency":1}),
        );

        assert!(!result.success);
        assert!(result.content.contains("identity id"), "{}", result.content);
        assert_ne!(result.content, "runner called");
    }

    #[test]
    fn runtime_argument_validation_rejects_empty_tasks() {
        let (_temp, runtime) = runtime();
        let result = runtime.dispatch("parallel_subagents", json!({"tasks":[]}));
        assert!(!result.success);
        assert!(
            result.content.contains("at least one task"),
            "{}",
            result.content
        );
    }

    #[test]
    fn runtime_argument_validation_rejects_unknown_fields() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "alpha").unwrap();

        let read = runtime.dispatch("read", json!({"path":"a.txt", "unexpected": true}));
        assert!(!read.success);
        assert!(read.content.contains("unknown field"), "{}", read.content);

        let bash = runtime.dispatch(
            "bash",
            json!({"command":"printf no-run", "unexpected": true}),
        );
        assert!(!bash.success);
        assert!(bash.content.contains("unknown field"), "{}", bash.content);

        let edit = runtime.dispatch(
            "edit",
            json!({"path":"a.txt","edits":[{"oldText":"alpha","newText":"beta","unexpected":true}]}),
        );
        assert!(!edit.success);
        assert!(edit.content.contains("unknown field"), "{}", edit.content);

        let parallel = runtime.dispatch(
            "parallel_subagents",
            json!({"tasks":[{"intent":"inspect","unexpected":true}],"concurrency":1}),
        );
        assert!(!parallel.success);
        assert!(
            parallel.content.contains("unknown field"),
            "{}",
            parallel.content
        );

        let skill = runtime.dispatch("skill", json!({"name":"test", "unexpected": true}));
        assert!(!skill.success);
        assert!(skill.content.contains("unknown field"), "{}", skill.content);

        let web = runtime.dispatch("web_search", json!({"query":"rust", "unexpected": true}));
        assert!(!web.success);
        assert!(web.content.contains("unknown field"), "{}", web.content);

        let code = runtime.dispatch("code_search", json!({"query":"rust", "unexpected": true}));
        assert!(!code.success);
        assert!(code.content.contains("unknown field"), "{}", code.content);
    }

    #[test]
    fn web_search_schema_and_validation_are_bounded() {
        let definitions = mvp_tool_definitions_json();
        let web = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "web_search")
            .unwrap();
        assert_eq!(web["parameters"]["additionalProperties"], false);
        assert_eq!(web["parameters"]["properties"]["queries"]["maxItems"], 5);
        assert_eq!(web["parameters"]["properties"]["numResults"]["maximum"], 10);
        assert_eq!(
            web["parameters"]["properties"]["recencyFilter"]["enum"],
            json!(["day", "week", "month", "year"])
        );

        let (_temp, runtime) = runtime();

        let duplicate = serde_json::from_value::<WebSearchArgs>(json!({
            "query":"Rust programming language official website",
            "queries":["Rust programming language official website"],
            "numResults":2,
            "includeContent":false,
            "recencyFilter":"year",
            "domainFilter":[]
        }))
        .unwrap()
        .validate()
        .unwrap();
        assert_eq!(
            duplicate.normalized_queries(),
            vec!["Rust programming language official website".to_string()]
        );
        assert!(duplicate.queries.is_none());

        for args in [
            json!({}),
            json!({"query":"   "}),
            json!({"query":"one", "queries":["two"]}),
            json!({"queries":["one", "two", "three", "four", "five", "six"]}),
            json!({"query":"one", "numResults":0}),
            json!({"query":"one", "numResults":11}),
            json!({"query":"one", "recencyFilter":"hour"}),
            json!({"query":"one", "domainFilter":["https://example.com"]}),
            json!({"query":"one", "domainFilter":["example.com/path"]}),
            json!({"query":"one", "domainFilter":["example.com:443"]}),
            json!({"query":"one", "domainFilter":[".example.com"]}),
            json!({"query":"one", "domainFilter":["example.com."]}),
            json!({"query":"one", "domainFilter":["example..com"]}),
            json!({"query":"one", "domainFilter":["bad_domain.com"]}),
            json!({"query":"one", "domainFilter":["*.example.com"]}),
            json!({"query":"one", "domainFilter":["good.-bad.com"]}),
            json!({"query":"one", "domainFilter":["bad-.example.com"]}),
            json!({"query":"one", "domainFilter":[format!("{}.com", "a".repeat(64))]}),
            json!({"query":"one", "domainFilter":["--example.com"]}),
            json!({"query":"one", "domainFilter":["-"]}),
        ] {
            let result = runtime.dispatch("web_search", args);
            assert!(!result.success, "accepted invalid args: {}", result.content);
        }

        let valid_domains = serde_json::from_value::<WebSearchArgs>(json!({
            "query":"one",
            "domainFilter":["example.com", "sub.example-123.com", "-old.example.com"]
        }))
        .unwrap()
        .validate()
        .unwrap();
        assert_eq!(
            valid_domains.domain_filter.unwrap(),
            vec!["example.com", "sub.example-123.com", "-old.example.com"]
        );
    }

    #[test]
    fn code_search_schema_and_validation_are_bounded() {
        let definitions = mvp_tool_definitions_json();
        let code = definitions
            .as_array()
            .unwrap()
            .iter()
            .find(|definition| definition["name"] == "code_search")
            .unwrap();
        assert_eq!(code["parameters"]["required"], json!(["query"]));
        assert_eq!(code["parameters"]["additionalProperties"], false);
        assert_eq!(
            code["parameters"]["properties"]["maxTokens"]["minimum"],
            1000
        );
        assert_eq!(
            code["parameters"]["properties"]["maxTokens"]["maximum"],
            10000
        );

        let (_temp, runtime) = runtime();
        for args in [
            json!({}),
            json!({"query":"   "}),
            json!({"query":"rust", "maxTokens":999}),
            json!({"query":"rust", "maxTokens":10001}),
        ] {
            let result = runtime.dispatch("code_search", args);
            assert!(!result.success, "accepted invalid args: {}", result.content);
        }
    }

    #[test]
    fn bash_rejects_obvious_cwd_escape_constructs_before_execution() {
        let (temp, runtime) = runtime();
        let outside = temp
            .path()
            .parent()
            .unwrap()
            .join("magi-code-outside-marker");
        let _ = fs::remove_file(&outside);

        for command in [
            "pwd > ../magi-code-outside-marker",
            "cat ../magi-code-outside-marker",
            "type ..\\magi-code-outside-marker",
            "type foo\\..\\magi-code-outside-marker",
            "cd .. && pwd",
            "type '..\\magi-code-outside-marker'",
            "type \"..\\magi-code-outside-marker\"",
            "cd subdir && pwd",
        ] {
            let result = runtime.dispatch("bash", json!({"command": command}));
            assert!(!result.success, "accepted unsafe command: {command}");
            assert!(
                result.content.contains("cwd-scope preflight"),
                "unexpected error for {command}: {}",
                result.content
            );
        }
        assert!(!outside.exists());
    }

    #[test]
    fn bash_absolute_paths_are_allowed_by_default_and_rejected_when_disabled() {
        let (_temp, runtime) = runtime();
        assert!(
            crate::shell::runtime::preflight_bash_cwd_scope(
                "cat /tmp/magi-code-marker",
                runtime.bash_absolute_paths,
                runtime.bash_shell_expansion,
            )
            .is_ok()
        );

        let restricted = ToolRuntime::new_with_settings(
            runtime.cwd.clone(),
            ToolSettings {
                bash: BashToolSettings {
                    absolute_paths: false,
                    ..BashToolSettings::default()
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();
        let error = crate::shell::runtime::preflight_bash_cwd_scope(
            "cat /tmp/magi-code-marker",
            restricted.bash_absolute_paths,
            restricted.bash_shell_expansion,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("tools.bash.absolute_paths"), "{error}");
    }

    #[test]
    fn bash_shell_expansion_is_allowed_by_default_and_rejected_when_disabled() {
        let (_temp, runtime) = runtime();
        assert!(
            crate::shell::runtime::preflight_bash_cwd_scope(
                "echo $HOME",
                runtime.bash_absolute_paths,
                runtime.bash_shell_expansion,
            )
            .is_ok()
        );

        let restricted = ToolRuntime::new_with_settings(
            runtime.cwd.clone(),
            ToolSettings {
                bash: BashToolSettings {
                    shell_expansion: false,
                    ..BashToolSettings::default()
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();
        let error = crate::shell::runtime::preflight_bash_cwd_scope(
            "echo $HOME",
            restricted.bash_absolute_paths,
            restricted.bash_shell_expansion,
        )
        .unwrap_err()
        .to_string();
        assert!(error.contains("tools.bash.shell_expansion"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn bash_timeout_terminates_process_tree() {
        let (temp, runtime) = runtime();
        let marker = temp.path().join("late-marker");
        let result = runtime.dispatch(
            "bash",
            json!({"command":"(sleep 2; printf late > late-marker) & sleep 5", "timeout":1}),
        );
        assert!(!result.success);
        assert_eq!(result.metadata["timed_out"], true);
        thread::sleep(Duration::from_millis(1500));
        assert!(
            !marker.exists(),
            "descendant survived timeout and wrote marker"
        );
    }

    #[cfg(unix)]
    #[test]
    fn bash_allows_safe_relative_commands() {
        let (temp, runtime) = runtime();
        let result = runtime.dispatch(
            "bash",
            json!({"command":"mkdir -p dir && printf ok > dir/file.txt && cat dir/file.txt"}),
        );
        assert!(result.success, "{}", result.content);
        assert_eq!(
            fs::read_to_string(temp.path().join("dir/file.txt")).unwrap(),
            "ok"
        );
        assert!(result.metadata["stdout"].as_str().unwrap().contains("ok"));

        let cd_current = runtime.dispatch("bash", json!({"command":"cd . && pwd"}));
        assert!(cd_current.success, "{}", cd_current.content);
    }

    #[cfg(unix)]
    #[test]
    fn ffgrep_rg_with_fake_binary_reports_cleanup_warning_as_failure() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-rg");
        fs::write(
            &fake,
            "#!/bin/sh\ntrap '' PIPE\ni=0\nwhile [ $i -lt 20000 ]; do\n  printf 'file:%s:match\\n' \"$i\" || true\n  i=$((i + 1))\ndone\nsleep 3\n",
        )
        .unwrap();
        make_executable(&fake);
        let start = Instant::now();
        let result = runtime
            .ffgrep_rg_with_bin(
                "match",
                temp.path(),
                Some(5),
                None,
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap()
            .unwrap();
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(!result.success, "{}", result.content);
        assert_eq!(result.content.lines().count(), 5);
        assert_eq!(result.metadata["matches_returned"], 5);
        assert_eq!(result.metadata["truncated"], true);
        assert_eq!(result.metadata["timed_out"], false);
        assert!(
            result.metadata["cleanup_warning"]
                .as_str()
                .is_some_and(|warning| warning.contains("cleanup")),
            "{}",
            result.metadata["cleanup_warning"]
        );
    }

    #[cfg(unix)]
    #[test]
    fn ffgrep_rg_with_fake_binary_times_out() {
        let (temp, runtime) = runtime();
        let fake = temp.path().join("fake-rg-sleep");
        fs::write(&fake, "#!/bin/sh\necho file:1:match\nsleep 10\n").unwrap();
        make_executable(&fake);
        let result = runtime
            .ffgrep_rg_with_bin(
                "match",
                temp.path(),
                Some(10),
                None,
                &fake,
                &AgentCancellation::default(),
            )
            .unwrap()
            .unwrap();
        assert!(!result.success);
        assert_eq!(result.metadata["timed_out"], true);
        assert!(result.content.lines().count() <= 10);
    }

    #[test]
    fn ffgrep_fallback_preserves_context_output() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "one\nmatch\nthree\n").unwrap();
        let result = runtime
            .ffgrep_fallback("match", temp.path(), 10, 1, &AgentCancellation::default())
            .unwrap();
        assert!(result.content.contains("a.txt:1:one"));
        assert!(result.content.contains("a.txt:2:match"));
        assert!(result.content.contains("a.txt:3:three"));
    }

    #[test]
    fn ffgrep_fallback_stops_at_limit_without_scanning_all_matches() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), b"match\nmatch\n\0later match\n").unwrap();
        let result = runtime
            .ffgrep_fallback("match", temp.path(), 2, 0, &AgentCancellation::default())
            .unwrap();
        assert_eq!(result.content.lines().count(), 2);
        assert_eq!(result.metadata["engine"], "rust");
        assert_eq!(result.metadata["matches_returned"], 2);
        assert_eq!(result.metadata["truncated"], true);
        assert_eq!(result.metadata["timed_out"], false);
        assert_eq!(result.metadata["limit_reason"], "matches");
        assert!(result.metadata["files_scanned"].as_u64().unwrap() >= 1);
        assert!(result.metadata["bytes_scanned"].as_u64().unwrap() > 0);
        assert!(result.content.contains("a.txt:1:match"));
        assert!(result.content.contains("a.txt:2:match"));
    }

    #[test]
    fn ffgrep_fallback_reports_file_byte_and_elapsed_bounds() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "match a\n").unwrap();
        fs::write(temp.path().join("b.txt"), "match b\n").unwrap();

        let file_bound = runtime
            .ffgrep_fallback_with_limits(
                "match",
                temp.path(),
                100,
                0,
                FfgrepFallbackLimits {
                    max_elapsed: Duration::from_secs(5),
                    max_files: 1,
                    max_bytes: 1024,
                },
                &AgentCancellation::default(),
            )
            .unwrap();
        assert_eq!(file_bound.metadata["truncated"], true);
        assert_eq!(file_bound.metadata["timed_out"], false);
        assert_eq!(file_bound.metadata["files_scanned"], 1);
        assert_eq!(file_bound.metadata["limit_reason"], "files");

        let byte_bound = runtime
            .ffgrep_fallback_with_limits(
                "match",
                temp.path(),
                100,
                0,
                FfgrepFallbackLimits {
                    max_elapsed: Duration::from_secs(5),
                    max_files: 100,
                    max_bytes: 1,
                },
                &AgentCancellation::default(),
            )
            .unwrap();
        assert_eq!(byte_bound.metadata["truncated"], true);
        assert_eq!(byte_bound.metadata["limit_reason"], "bytes");
        assert!(byte_bound.metadata["bytes_scanned"].as_u64().unwrap() > 1);

        let elapsed_bound = runtime
            .ffgrep_fallback_with_limits(
                "match",
                temp.path(),
                100,
                0,
                FfgrepFallbackLimits {
                    max_elapsed: Duration::ZERO,
                    max_files: 100,
                    max_bytes: 1024,
                },
                &AgentCancellation::default(),
            )
            .unwrap();
        assert!(!elapsed_bound.success);
        assert_eq!(elapsed_bound.metadata["truncated"], true);
        assert_eq!(elapsed_bound.metadata["timed_out"], true);
        assert_eq!(elapsed_bound.metadata["limit_reason"], "elapsed");
    }

    #[test]
    fn ffgrep_fallback_skips_binary_and_unreadable_files() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("bin.dat"), b"early match\n\0hidden").unwrap();
        fs::write(temp.path().join("a.txt"), "visible match\n").unwrap();
        let result = runtime
            .ffgrep_fallback("match", temp.path(), 10, 0, &AgentCancellation::default())
            .unwrap();
        assert!(result.content.contains("visible match"));
        assert!(!result.content.contains("early match"));
        assert!(!result.content.contains("hidden"));
    }

    #[test]
    fn ffgrep_finds_matching_lines() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), "alpha\nbeta\n").unwrap();
        let result = runtime.dispatch("ffgrep", json!({"pattern":"beta","path":".","limit":10}));
        assert!(result.success, "{}", result.content);
        assert!(result.content.contains("beta"));
    }

    fn seed_ffgrep_fff_fixture(temp: &TempDir) {
        fs::create_dir_all(temp.path().join("src")).unwrap();
        fs::write(
            temp.path().join("src/a.rs"),
            "intro\nbefore plain\nneedle_plain alpha\nafter plain one\nafter plain two\ngap\nfn sentinel_alpha() {}\nregex after one\nregex after two\n",
        )
        .unwrap();
        fs::create_dir_all(temp.path().join("src/nested")).unwrap();
        fs::write(
            temp.path().join("src/nested/b.rs"),
            "nested start\nneedle_plain beta\nfn sentinel_beta() {}\n",
        )
        .unwrap();
        fs::write(
            temp.path().join("src/overlap.txt"),
            "overlap before\nneedle_overlap one\noverlap middle\nneedle_overlap two\noverlap after\n",
        )
        .unwrap();
        fs::write(
            temp.path().join("src/binary.png"),
            b"needle_plain hidden_binary\0\n",
        )
        .unwrap();
        fs::write(temp.path().join("outside.rs"), "needle_plain outside\n").unwrap();
    }

    #[cfg(unix)]
    fn seed_unreadable_ffgrep_fff_file(temp: &TempDir) {
        use std::os::unix::fs::PermissionsExt;

        let unreadable = temp.path().join("src/unreadable.txt");
        fs::write(&unreadable, "needle_plain hidden_unreadable\n").unwrap();
        let mut permissions = fs::metadata(&unreadable).unwrap().permissions();
        permissions.set_mode(0o000);
        fs::set_permissions(&unreadable, permissions).unwrap();
    }

    fn rg_available() -> bool {
        Command::new("rg")
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
    }

    fn ffgrep_fff_args(pattern: &str, path: &str, limit: usize, context: usize) -> FfgrepArgs {
        FfgrepArgs {
            pattern: pattern.to_string(),
            path: Some(path.to_string()),
            limit: Some(limit),
            context: Some(context),
        }
    }

    #[test]
    fn ffgrep_fff_adapter_repeat_calls_are_deterministic() {
        let (temp, runtime) = runtime();
        seed_ffgrep_fff_fixture(&temp);

        let deterministic_metadata_keys = [
            "engine",
            "matches_returned",
            "total_matches_seen",
            "truncated",
            "timed_out",
            "index_ready",
            "files_searched",
            "total_files",
            "filtered_file_count",
            "files_with_matches",
            "regex_fallback_error_present",
            "next_file_offset_nonzero",
        ];

        for (case_name, pattern, mode, path, limit, context) in [
            (
                "regex_context_zero",
                "fn sentinel_[a-z]+",
                fff::FffContentSearchMode::Regex,
                "src",
                10,
                0,
            ),
            (
                "regex_context_two",
                "fn sentinel_[a-z]+",
                fff::FffContentSearchMode::Regex,
                "src",
                10,
                2,
            ),
            (
                "plain_context_zero",
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                "src",
                10,
                0,
            ),
            (
                "plain_context_two",
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                "src",
                10,
                2,
            ),
            (
                "plain_context_limit_three",
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                "src",
                3,
                2,
            ),
            (
                "plain_context_limit_one",
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                "src",
                1,
                2,
            ),
            (
                "scoped_nested_path",
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                "src/nested",
                10,
                0,
            ),
        ] {
            let first = runtime
                .ffgrep_fff_adapter(ffgrep_fff_args(pattern, path, limit, context), mode)
                .unwrap();
            assert!(first.success, "{case_name}: {}", first.content);
            assert_eq!(first.metadata["engine"], "fff", "{case_name}");
            assert_eq!(
                first.content.lines().count(),
                first.metadata["matches_returned"].as_u64().unwrap() as usize,
                "{case_name}"
            );
            assert!(
                first.content.lines().count() <= limit,
                "{case_name}: adapter exceeded hard visible limit: {}",
                first.content
            );
            assert!(
                !first
                    .content
                    .contains(temp.path().to_string_lossy().as_ref()),
                "{case_name}: adapter leaked temp root: {}",
                first.content
            );
            for key in deterministic_metadata_keys {
                assert!(
                    !first.metadata[key].is_null(),
                    "{case_name}: missing deterministic metadata key {key}"
                );
            }

            for repeat in 1..=4 {
                let next = runtime
                    .ffgrep_fff_adapter(ffgrep_fff_args(pattern, path, limit, context), mode)
                    .unwrap();
                assert_eq!(
                    next.success, first.success,
                    "{case_name}: success changed on repeat {repeat}"
                );
                assert_eq!(
                    next.content, first.content,
                    "{case_name}: content changed on repeat {repeat}"
                );
                for key in deterministic_metadata_keys {
                    assert_eq!(
                        next.metadata[key], first.metadata[key],
                        "{case_name}: metadata key {key} changed on repeat {repeat}"
                    );
                }
            }
        }
    }

    fn normalize_ffgrep_fixture_output(content: &str, temp: &TempDir) -> Vec<String> {
        let mut roots = [
            temp.path().to_path_buf(),
            temp.path()
                .canonicalize()
                .unwrap_or_else(|_| temp.path().to_path_buf()),
        ]
        .into_iter()
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .collect::<Vec<_>>();
        roots.sort_by_key(|root| std::cmp::Reverse(root.len()));
        roots.dedup();
        content
            .lines()
            .filter(|line| *line != "--")
            .map(|line| {
                let mut line = line.replace('\\', "/");
                for root in &roots {
                    line = line.replace(&format!("{root}/"), "");
                }
                if let Some((path, rest)) = line.split_once('-')
                    && let Some((line_no, text)) = rest.split_once('-')
                    && line_no.parse::<u64>().is_ok()
                {
                    return format!("{path}:{line_no}:{text}");
                }
                line
            })
            .collect::<Vec<_>>()
    }

    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum FfgrepFffAcceptedDivergence {
        None,
        Order,
        ContextLimitSelection,
    }

    fn assert_ffgrep_fixture_contract_or_accepted_divergence(
        adapter_lines: &[String],
        current_lines: &[String],
        pattern: &str,
        context: usize,
        limit: usize,
        accepted_divergence: FfgrepFffAcceptedDivergence,
    ) {
        let mut adapter_sorted = adapter_lines.to_vec();
        adapter_sorted.sort();
        let mut current_sorted = current_lines.to_vec();
        current_sorted.sort();

        match accepted_divergence {
            FfgrepFffAcceptedDivergence::None => {
                assert_eq!(
                    adapter_lines, current_lines,
                    "unexpected ffgrep_fff divergence for pattern={pattern} context={context} limit={limit}"
                );
            }
            FfgrepFffAcceptedDivergence::Order => {
                assert_eq!(
                    adapter_sorted, current_sorted,
                    "accepted order divergence must preserve semantic lines for pattern={pattern} context={context} limit={limit}"
                );
                if adapter_lines != current_lines {
                    eprintln!(
                        "accepted contract divergence: ffgrep_fff output order differs from rg for pattern={pattern} context={context} limit={limit}; semantic lines match unordered; production ffgrep is now FFF-backed with rg/Rust fallback"
                    );
                }
            }
            FfgrepFffAcceptedDivergence::ContextLimitSelection => {
                assert!(
                    adapter_lines.len() <= limit,
                    "adapter exceeded accepted hard visible limit for pattern={pattern} context={context} limit={limit}: {adapter_lines:?}"
                );
                assert!(
                    current_lines.len() <= limit,
                    "direct rg baseline exceeded hard visible limit for pattern={pattern} context={context} limit={limit}: {current_lines:?}"
                );
                assert!(
                    context > 0,
                    "context-limit divergence only expected for context-expanded output"
                );
                if adapter_sorted != current_sorted {
                    eprintln!(
                        "accepted contract divergence: ffgrep_fff context-limit selection differs from rg for pattern={pattern} context={context} limit={limit}; both outputs preserve hard visible limit; production ffgrep is now FFF-backed with rg/Rust fallback; adapter={adapter_lines:?} current={current_lines:?}"
                    );
                } else if adapter_lines != current_lines {
                    eprintln!(
                        "accepted contract divergence: ffgrep_fff output order differs from rg for pattern={pattern} context={context} limit={limit}; semantic lines match unordered; production ffgrep is now FFF-backed with rg/Rust fallback"
                    );
                }
            }
        }
    }

    #[test]
    fn ffgrep_fff_regex_plain_limit_and_scoped_adapter_contract() {
        let (temp, runtime) = runtime();
        seed_ffgrep_fff_fixture(&temp);
        #[cfg(unix)]
        seed_unreadable_ffgrep_fff_file(&temp);

        let regex = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("fn sentinel_[a-z]+", "src", 10, 0),
                fff::FffContentSearchMode::Regex,
            )
            .unwrap();
        assert!(regex.success, "{}", regex.content);
        assert_eq!(regex.metadata["engine"], "fff");
        assert!(regex.content.contains("src/a.rs:7:fn sentinel_alpha() {}"));
        assert!(
            regex
                .content
                .contains("src/nested/b.rs:3:fn sentinel_beta() {}")
        );
        assert!(
            !regex
                .content
                .contains(temp.path().to_string_lossy().as_ref())
        );
        assert!(!regex.content.contains("outside"));

        let plain = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("needle_plain", "src", 10, 2),
                fff::FffContentSearchMode::PlainText,
            )
            .unwrap();
        assert!(plain.success, "{}", plain.content);
        assert!(plain.content.contains("src/a.rs:1:intro"));
        assert!(plain.content.contains("src/a.rs:5:after plain two"));
        assert!(plain.content.contains("src/nested/b.rs:1:nested start"));
        assert!(!plain.content.contains("hidden_binary"));
        assert!(!plain.content.contains("hidden_unreadable"));
        assert!(
            !plain
                .content
                .contains(temp.path().to_string_lossy().as_ref())
        );

        let limited = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("needle_plain", "src", 1, 2),
                fff::FffContentSearchMode::PlainText,
            )
            .unwrap();
        assert_eq!(limited.content.lines().count(), 1, "{}", limited.content);
        assert_eq!(limited.metadata["matches_returned"], 1);
        assert_eq!(limited.metadata["truncated"], true);

        let limited_context = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("needle_plain", "src", 3, 2),
                fff::FffContentSearchMode::PlainText,
            )
            .unwrap();
        assert_eq!(limited_context.content.lines().count(), 3);
        assert_eq!(
            limited_context.content.lines().collect::<Vec<_>>(),
            vec![
                "src/a.rs:1:intro",
                "src/a.rs:2:before plain",
                "src/a.rs:3:needle_plain alpha"
            ]
        );
        assert_eq!(limited_context.metadata["truncated"], true);

        let overlap = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("needle_overlap", "src", 10, 2),
                fff::FffContentSearchMode::PlainText,
            )
            .unwrap();
        assert_eq!(
            overlap.content.lines().collect::<Vec<_>>(),
            vec![
                "src/overlap.txt:1:overlap before",
                "src/overlap.txt:2:needle_overlap one",
                "src/overlap.txt:3:overlap middle",
                "src/overlap.txt:4:needle_overlap two",
                "src/overlap.txt:5:overlap after"
            ]
        );

        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("outside.rs"), "needle_plain outside\n").unwrap();
        let outside_error = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args(
                    "needle_plain",
                    outside.path().join("outside.rs").to_str().unwrap(),
                    10,
                    0,
                ),
                fff::FffContentSearchMode::PlainText,
            )
            .unwrap_err()
            .to_string();
        assert!(outside_error.contains("under cwd"), "{outside_error}");
    }

    #[test]
    fn ffgrep_fff_regex_mode_invalid_regex_fails_instead_of_fallback() {
        let (temp, runtime) = runtime();
        seed_ffgrep_fff_fixture(&temp);

        let error = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("[", "src", 10, 0),
                fff::FffContentSearchMode::Regex,
            )
            .unwrap_err()
            .to_string();

        assert!(error.contains("regex fallback"), "{error}");
    }

    #[test]
    fn ffgrep_fff_default_dispatch_falls_back_to_rg_on_invalid_regex() {
        if !rg_available() {
            eprintln!("skipping ffgrep_fff invalid-regex fallback proof: rg unavailable");
            return;
        }
        let (temp, runtime) = runtime();
        seed_ffgrep_fff_fixture(&temp);

        let result = runtime.dispatch(
            "ffgrep",
            json!({"pattern": "[", "path": "src", "limit": 10}),
        );

        assert!(!result.success);
        assert_eq!(result.metadata["engine"], "rg");
        assert_eq!(result.metadata["exit_code"], 2);
    }

    #[test]
    fn ffgrep_fff_contract_with_direct_rg_documents_accepted_divergence() {
        if !rg_available() {
            eprintln!("skipping ffgrep_fff contract divergence check: rg unavailable");
            return;
        }
        let (temp, runtime) = runtime();
        seed_ffgrep_fff_fixture(&temp);

        for (pattern, mode, context, limit, accepted_divergence) in [
            (
                "fn sentinel_[a-z]+",
                fff::FffContentSearchMode::Regex,
                0,
                10,
                FfgrepFffAcceptedDivergence::Order,
            ),
            (
                "fn sentinel_[a-z]+",
                fff::FffContentSearchMode::Regex,
                2,
                10,
                FfgrepFffAcceptedDivergence::Order,
            ),
            (
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                0,
                10,
                FfgrepFffAcceptedDivergence::Order,
            ),
            (
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                2,
                10,
                FfgrepFffAcceptedDivergence::Order,
            ),
            (
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                2,
                3,
                FfgrepFffAcceptedDivergence::ContextLimitSelection,
            ),
            (
                "needle_plain",
                fff::FffContentSearchMode::PlainText,
                2,
                1,
                FfgrepFffAcceptedDivergence::ContextLimitSelection,
            ),
            (
                "needle_overlap",
                fff::FffContentSearchMode::PlainText,
                2,
                10,
                FfgrepFffAcceptedDivergence::None,
            ),
        ] {
            let current = runtime
                .ffgrep_rg(
                    pattern,
                    &temp.path().join("src"),
                    Some(limit),
                    Some(context),
                    &AgentCancellation::default(),
                )
                .unwrap()
                .expect("direct rg should spawn");
            let adapter = runtime
                .ffgrep_fff_adapter(ffgrep_fff_args(pattern, "src", limit, context), mode)
                .unwrap();
            assert_eq!(current.metadata["engine"], "rg");
            assert_eq!(adapter.metadata["engine"], "fff");
            assert!(
                current.success || !current.content.is_empty(),
                "current rg failed without comparable output: {:?}",
                current.metadata
            );
            assert!(adapter.success, "{}", adapter.content);
            assert!(current.content.lines().count() <= limit);
            assert!(adapter.content.lines().count() <= limit);
            assert!(
                !adapter
                    .content
                    .contains(temp.path().to_string_lossy().as_ref())
            );

            let current_lines = normalize_ffgrep_fixture_output(&current.content, &temp);
            let adapter_lines = normalize_ffgrep_fixture_output(&adapter.content, &temp);
            assert_ffgrep_fixture_contract_or_accepted_divergence(
                &adapter_lines,
                &current_lines,
                pattern,
                context,
                limit,
                accepted_divergence,
            );
        }
    }

    #[test]
    fn ffgrep_fff_adapter_scoped_path_filter_uses_scoped_index_before_broad_root() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("aaa_scoped/deep")).unwrap();
        fs::write(
            temp.path().join("aaa_scoped/deep/target.txt"),
            "scope_stress_token common\n",
        )
        .unwrap();
        fs::create_dir_all(temp.path().join("zzz_broad")).unwrap();
        for index in 0..1100 {
            fs::write(
                temp.path().join(format!("zzz_broad/broad_{index:04}.txt")),
                "scope_stress_token common\n",
            )
            .unwrap();
        }

        let result = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("scope_stress_token", "aaa_scoped", 2, 0),
                fff::FffContentSearchMode::PlainText,
            )
            .unwrap();

        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata["engine"], "fff");
        assert_eq!(
            result.content.lines().collect::<Vec<_>>(),
            vec!["aaa_scoped/deep/target.txt:1:scope_stress_token common"]
        );
        assert_eq!(result.metadata["matches_returned"], 1);
        assert!(
            result.metadata["total_matches_seen"].as_u64().unwrap() <= 2,
            "adapter scoped index must not scan broad root matches: {:?}",
            result.metadata
        );
        assert_eq!(result.metadata["next_file_offset_nonzero"], false);
        assert!(!result.content.contains("zzz_broad"));
        assert!(
            !result
                .content
                .contains(temp.path().to_string_lossy().as_ref())
        );
    }

    #[test]
    fn ffgrep_fff_default_dispatch_uses_fff_backend() {
        let (temp, runtime) = runtime();
        seed_ffgrep_fff_fixture(&temp);

        let result = runtime.dispatch(
            "ffgrep",
            json!({"pattern": "needle_plain", "path": "src", "limit": 3}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata["engine"], "fff");
        assert!(result.content.lines().count() <= 3);
        assert!(result.content.lines().count() > 0);
        assert!(
            !result
                .content
                .contains(temp.path().to_string_lossy().as_ref())
        );
    }

    #[test]
    fn ffgrep_fff_output_respects_byte_cap_for_huge_lines() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("src")).unwrap();
        let huge_line = format!("needle_cap {}", "x".repeat(512));
        for index in 0..1000 {
            fs::write(
                temp.path().join(format!("src/huge_{index:03}.txt")),
                format!("{huge_line}\n"),
            )
            .unwrap();
        }

        let result = runtime
            .ffgrep_fff_adapter(
                ffgrep_fff_args("needle_cap", "src", 1000, 0),
                fff::FffContentSearchMode::PlainText,
            )
            .unwrap();

        assert!(result.success, "{}", result.content);
        assert_eq!(result.metadata["engine"], "fff");
        assert!(
            result.content.len() <= FFGREP_OUTPUT_MAX_BYTES,
            "content bytes {} exceeded cap {}",
            result.content.len(),
            FFGREP_OUTPUT_MAX_BYTES
        );
        assert_eq!(result.metadata["truncated"], true);
        assert_eq!(result.metadata["output_byte_truncated"], true);
        assert_eq!(
            result.metadata["output_byte_limit"],
            FFGREP_OUTPUT_MAX_BYTES
        );
        assert_eq!(result.metadata["output_bytes"], result.content.len());
        assert!(result.content.lines().count() <= 1000);
        assert!(
            !result
                .content
                .contains(temp.path().to_string_lossy().as_ref())
        );
    }

    const FFGREP_FFF_ADAPTER_BENCH_PREFIX: &str = "ffgrep_fff_adapter_benchmark ";
    const FFGREP_FFF_ADAPTER_BENCH_DEFAULT_REPETITIONS: usize = 10;

    #[derive(Debug, Clone, Copy)]
    enum FfgrepFffAdapterBenchEngine {
        DirectRg,
        FffAdapter(fff::FffContentSearchMode),
    }

    #[derive(Debug)]
    struct FfgrepFffAdapterBenchObservation {
        elapsed: Vec<Duration>,
        successes: u64,
        failures: u64,
        engine_metadata: String,
        matches_returned: u64,
        content_lines: u64,
        output_bytes: u64,
        truncated: bool,
        timed_out: bool,
        exit_code: Option<i64>,
        index_ready: Option<bool>,
        files_searched: Option<u64>,
        total_files: Option<u64>,
        filtered_file_count: Option<u64>,
        files_with_matches: Option<u64>,
        regex_fallback_error_present: Option<bool>,
        next_file_offset_nonzero: Option<bool>,
    }

    #[derive(Debug, Clone)]
    struct FfgrepFffAdapterBenchCase {
        scenario: String,
        pattern_label: String,
        pattern: String,
        mode_label: &'static str,
        adapter_mode: fff::FffContentSearchMode,
        path: String,
        limit: usize,
        context: usize,
    }

    fn ffgrep_fff_adapter_bench_env_list(name: &str) -> Option<Vec<String>> {
        std::env::var(name).ok().map(|value| {
            value
                .split(',')
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(ToOwned::to_owned)
                .collect::<Vec<_>>()
        })
    }

    fn ffgrep_fff_adapter_bench_usize_list(
        name: &str,
        default: &[usize],
        min: usize,
    ) -> Vec<usize> {
        let mut values = ffgrep_fff_adapter_bench_env_list(name)
            .map(|values| {
                values
                    .into_iter()
                    .filter_map(|value| value.parse::<usize>().ok())
                    .filter(|value| *value >= min)
                    .collect::<Vec<_>>()
            })
            .filter(|values| !values.is_empty())
            .unwrap_or_else(|| default.to_vec());
        values.sort_unstable();
        values.dedup();
        values
    }

    fn sanitize_ffgrep_fff_adapter_bench_path(path: &str) -> anyhow::Result<String> {
        let path = Path::new(path);
        if path.is_absolute() {
            anyhow::bail!("absolute paths are not allowed");
        }
        let mut parts = Vec::new();
        for component in path.components() {
            match component {
                std::path::Component::Normal(part) => {
                    let part = part
                        .to_str()
                        .ok_or_else(|| anyhow::anyhow!("non-utf8 paths are not allowed"))?;
                    parts.push(part.to_string());
                }
                std::path::Component::CurDir => {}
                std::path::Component::ParentDir => {
                    anyhow::bail!("parent-directory paths are not allowed");
                }
                std::path::Component::RootDir | std::path::Component::Prefix(_) => {
                    anyhow::bail!("rooted paths are not allowed");
                }
            }
        }
        if parts.is_empty() {
            anyhow::bail!("empty paths are not allowed");
        }
        Ok(parts.join("/"))
    }

    fn ffgrep_fff_adapter_bench_paths(root: &Path, defaults: &[&str]) -> Vec<String> {
        ffgrep_fff_adapter_bench_env_list("FFF_FFGREP_ADAPTER_BENCH_PATHS")
            .unwrap_or_else(|| defaults.iter().map(|value| (*value).to_string()).collect())
            .into_iter()
            .enumerate()
            .map(|(index, path)| {
                sanitize_ffgrep_fff_adapter_bench_path(&path).unwrap_or_else(|error| {
                    panic!(
                        "invalid FFF_FFGREP_ADAPTER_BENCH_PATHS entry {}: {error}",
                        index + 1
                    )
                })
            })
            .filter(|path| {
                let exists = root.join(path).exists();
                if !exists {
                    eprintln!(
                        "ffgrep_fff_adapter_benchmark warning=missing_path path={path:?} action=skipped"
                    );
                }
                exists
            })
            .collect()
    }

    fn ffgrep_fff_adapter_bench_patterns(
        env_name: &str,
        defaults: &[&str],
    ) -> Vec<(String, String)> {
        ffgrep_fff_adapter_bench_env_list(env_name)
            .unwrap_or_else(|| defaults.iter().map(|value| (*value).to_string()).collect())
            .into_iter()
            .enumerate()
            .map(|(index, pattern)| (format!("pattern_{:02}", index + 1), pattern))
            .collect()
    }

    fn ffgrep_fff_adapter_bench_cases(
        root: &Path,
        external_root: bool,
    ) -> Vec<FfgrepFffAdapterBenchCase> {
        let default_paths = &["src"][..];
        let plain_defaults = if external_root {
            &["function", "const ", "class ", "import "][..]
        } else {
            &["needle_plain"][..]
        };
        let regex_defaults = if external_root {
            &[
                "fn [a-zA-Z0-9_]+",
                "function [a-zA-Z0-9_]+",
                "class [A-Za-z0-9_]+",
            ][..]
        } else {
            &["fn sentinel_[a-z]+"]
        };
        let limits = ffgrep_fff_adapter_bench_usize_list(
            "FFF_FFGREP_ADAPTER_BENCH_LIMITS",
            if external_root { &[20] } else { &[1, 10] },
            1,
        );
        let contexts = ffgrep_fff_adapter_bench_usize_list(
            "FFF_FFGREP_ADAPTER_BENCH_CONTEXTS",
            if external_root { &[0] } else { &[0, 2] },
            0,
        );
        let paths = ffgrep_fff_adapter_bench_paths(root, default_paths);
        let mut cases = Vec::new();

        for (mode_label, adapter_mode, patterns) in [
            (
                "plain",
                fff::FffContentSearchMode::PlainText,
                ffgrep_fff_adapter_bench_patterns(
                    "FFF_FFGREP_ADAPTER_BENCH_PATTERNS_PLAIN",
                    plain_defaults,
                ),
            ),
            (
                "regex",
                fff::FffContentSearchMode::Regex,
                ffgrep_fff_adapter_bench_patterns(
                    "FFF_FFGREP_ADAPTER_BENCH_PATTERNS_REGEX",
                    regex_defaults,
                ),
            ),
        ] {
            for path in &paths {
                for (pattern_label, pattern) in &patterns {
                    for limit in &limits {
                        for context in &contexts {
                            cases.push(FfgrepFffAdapterBenchCase {
                                scenario: format!(
                                    "{}_{}_p{}_l{}_c{}",
                                    if external_root { "target" } else { "synthetic" },
                                    mode_label,
                                    pattern_label.trim_start_matches("pattern_"),
                                    limit,
                                    context
                                ),
                                pattern_label: pattern_label.clone(),
                                pattern: pattern.clone(),
                                mode_label,
                                adapter_mode,
                                path: path.clone(),
                                limit: *limit,
                                context: *context,
                            });
                        }
                    }
                }
            }
        }

        cases
    }

    fn ffgrep_fff_adapter_bench_repetitions() -> usize {
        std::env::var("FFF_FFGREP_ADAPTER_BENCH_REPETITIONS")
            .ok()
            .and_then(|value| value.parse::<usize>().ok())
            .filter(|value| *value > 0)
            .unwrap_or(FFGREP_FFF_ADAPTER_BENCH_DEFAULT_REPETITIONS)
    }

    fn ffgrep_fff_adapter_metadata_u64(metadata: &Value, key: &str) -> u64 {
        metadata
            .get(key)
            .and_then(Value::as_u64)
            .unwrap_or_default()
    }

    fn ffgrep_fff_adapter_metadata_bool(metadata: &Value, key: &str) -> bool {
        metadata.get(key).and_then(Value::as_bool).unwrap_or(false)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_ffgrep_fff_adapter_bench_observation(
        runtime: &ToolRuntime,
        engine: FfgrepFffAdapterBenchEngine,
        pattern: &str,
        path: &str,
        limit: usize,
        context: usize,
        iterations: usize,
        absolute_root: &str,
    ) -> FfgrepFffAdapterBenchObservation {
        let mut elapsed = Vec::with_capacity(iterations);
        let mut successes = 0;
        let mut failures = 0;
        let mut engine_metadata = String::new();
        let mut matches_returned = 0;
        let mut content_lines = 0;
        let mut output_bytes = 0;
        let mut truncated = false;
        let mut timed_out = false;
        let mut exit_code = None;
        let mut index_ready = None;
        let mut files_searched = None;
        let mut total_files = None;
        let mut filtered_file_count = None;
        let mut files_with_matches = None;
        let mut regex_fallback_error_present = None;
        let mut next_file_offset_nonzero = None;

        for _ in 0..iterations {
            let started = Instant::now();
            let result = match engine {
                FfgrepFffAdapterBenchEngine::DirectRg => runtime
                    .ffgrep_rg(
                        pattern,
                        &runtime.cwd_canonical.join(path),
                        Some(limit),
                        Some(context),
                        &AgentCancellation::default(),
                    )
                    .expect("ffgrep fff adapter benchmark direct rg dispatch")
                    .expect("ffgrep fff adapter benchmark rg should spawn"),
                FfgrepFffAdapterBenchEngine::FffAdapter(mode) => runtime
                    .ffgrep_fff_adapter(ffgrep_fff_args(pattern, path, limit, context), mode)
                    .expect("ffgrep fff adapter benchmark dispatch"),
            };
            elapsed.push(started.elapsed());

            if matches!(engine, FfgrepFffAdapterBenchEngine::FffAdapter(_)) {
                assert!(
                    !result.content.contains(absolute_root),
                    "fff adapter benchmark observed absolute root in adapter content"
                );
            }
            let current_lines = result.content.lines().count() as u64;
            assert!(
                current_lines <= limit as u64,
                "ffgrep adapter benchmark visible limit exceeded"
            );
            assert_eq!(
                result.metadata["matches_returned"]
                    .as_u64()
                    .unwrap_or_default(),
                current_lines,
                "ffgrep adapter benchmark matches_returned/content line mismatch"
            );

            if result.success {
                successes += 1;
            } else {
                failures += 1;
            }
            engine_metadata = result
                .metadata
                .get("engine")
                .and_then(Value::as_str)
                .unwrap_or("unknown")
                .to_string();
            matches_returned =
                ffgrep_fff_adapter_metadata_u64(&result.metadata, "matches_returned");
            content_lines = current_lines;
            output_bytes = result.content.len() as u64;
            truncated |= ffgrep_fff_adapter_metadata_bool(&result.metadata, "truncated");
            timed_out |= ffgrep_fff_adapter_metadata_bool(&result.metadata, "timed_out");
            exit_code = result.metadata.get("exit_code").and_then(Value::as_i64);
            index_ready = result.metadata.get("index_ready").and_then(Value::as_bool);
            files_searched = result
                .metadata
                .get("files_searched")
                .and_then(Value::as_u64);
            total_files = result.metadata.get("total_files").and_then(Value::as_u64);
            filtered_file_count = result
                .metadata
                .get("filtered_file_count")
                .and_then(Value::as_u64);
            files_with_matches = result
                .metadata
                .get("files_with_matches")
                .and_then(Value::as_u64);
            regex_fallback_error_present = result
                .metadata
                .get("regex_fallback_error_present")
                .and_then(Value::as_bool);
            next_file_offset_nonzero = result
                .metadata
                .get("next_file_offset_nonzero")
                .and_then(Value::as_bool);
        }

        FfgrepFffAdapterBenchObservation {
            elapsed,
            successes,
            failures,
            engine_metadata,
            matches_returned,
            content_lines,
            output_bytes,
            truncated,
            timed_out,
            exit_code,
            index_ready,
            files_searched,
            total_files,
            filtered_file_count,
            files_with_matches,
            regex_fallback_error_present,
            next_file_offset_nonzero,
        }
    }

    fn ffgrep_fff_adapter_bench_duration_stats(durations: &[Duration]) -> Value {
        let mut millis = durations
            .iter()
            .map(|duration| duration.as_secs_f64() * 1000.0)
            .collect::<Vec<_>>();
        millis.sort_by(f64::total_cmp);
        json!({
            "min": round_ffgrep_fff_adapter_bench_millis(millis.first().copied().unwrap_or_default()),
            "p50": round_ffgrep_fff_adapter_bench_millis(ffgrep_fff_adapter_bench_percentile(&millis, 0.50)),
            "p95": round_ffgrep_fff_adapter_bench_millis(ffgrep_fff_adapter_bench_percentile(&millis, 0.95)),
            "max": round_ffgrep_fff_adapter_bench_millis(millis.last().copied().unwrap_or_default()),
        })
    }

    fn ffgrep_fff_adapter_bench_percentile(sorted: &[f64], percentile: f64) -> f64 {
        if sorted.is_empty() {
            return 0.0;
        }
        let rank = (percentile * sorted.len() as f64).ceil() as usize;
        sorted[rank.saturating_sub(1).min(sorted.len() - 1)]
    }

    fn ffgrep_fff_adapter_bench_p95(durations: &[Duration]) -> f64 {
        let mut millis = durations
            .iter()
            .map(|duration| duration.as_secs_f64() * 1000.0)
            .collect::<Vec<_>>();
        millis.sort_by(f64::total_cmp);
        ffgrep_fff_adapter_bench_percentile(&millis, 0.95)
    }

    fn round_ffgrep_fff_adapter_bench_millis(value: f64) -> f64 {
        (value * 1000.0).round() / 1000.0
    }

    fn hash_ffgrep_fff_adapter_bench_value(value: &str) -> String {
        use sha2::{Digest, Sha256};
        let mut hasher = Sha256::new();
        hasher.update(value.as_bytes());
        format!("{:x}", hasher.finalize())[..16].to_string()
    }

    #[allow(clippy::too_many_arguments)]
    fn ffgrep_fff_adapter_benchmark_line(
        scenario: &str,
        root_label: &str,
        root_hash: &str,
        pattern_label: &str,
        pattern: &str,
        path_label: &str,
        mode: &str,
        engine: &str,
        limit: usize,
        context: usize,
        observation: &FfgrepFffAdapterBenchObservation,
    ) -> Value {
        json!({
            "schema": 1,
            "scenario": scenario,
            "root_label": root_label,
            "root_hash": root_hash,
            "pattern_label": pattern_label,
            "pattern_hash": hash_ffgrep_fff_adapter_bench_value(pattern),
            "path_label": path_label,
            "mode": mode,
            "engine": engine,
            "engine_metadata": observation.engine_metadata,
            "iterations": observation.elapsed.len(),
            "limit": limit,
            "context": context,
            "elapsed_ms": ffgrep_fff_adapter_bench_duration_stats(&observation.elapsed),
            "successes": observation.successes,
            "failures": observation.failures,
            "matches_returned": observation.matches_returned,
            "content_lines": observation.content_lines,
            "output_bytes": observation.output_bytes,
            "truncated": observation.truncated,
            "timed_out": observation.timed_out,
            "exit_code": observation.exit_code,
            "index_ready": observation.index_ready,
            "files_searched": observation.files_searched,
            "total_files": observation.total_files,
            "filtered_file_count": observation.filtered_file_count,
            "files_with_matches": observation.files_with_matches,
            "regex_fallback_error_present": observation.regex_fallback_error_present,
            "next_file_offset_nonzero": observation.next_file_offset_nonzero,
        })
    }

    fn print_ffgrep_fff_adapter_benchmark_line(value: Value, forbidden_absolute_root: &str) {
        let line = format!("{FFGREP_FFF_ADAPTER_BENCH_PREFIX}{value}");
        let json_part = line
            .strip_prefix(FFGREP_FFF_ADAPTER_BENCH_PREFIX)
            .expect("ffgrep fff adapter benchmark prefix");
        let parsed: Value = serde_json::from_str(json_part).expect("parse benchmark JSON line");
        assert!(parsed.is_object(), "benchmark output must be a JSON object");
        assert!(
            !line.contains(forbidden_absolute_root),
            "benchmark output leaked absolute root"
        );
        assert!(
            !line.contains("sentinel_alpha")
                && !line.contains("sentinel_beta")
                && !line.contains("needle_plain")
                && !line.contains("hidden_binary")
                && !line.contains("hidden_unreadable"),
            "benchmark output leaked matched content or raw pattern text"
        );
        assert!(
            !line.contains("Bearer ")
                && !line.contains("refresh_token")
                && !line.contains("access_token"),
            "benchmark output leaked credential-shaped text"
        );
        println!("{line}");
    }

    #[test]
    #[ignore = "diagnostic-only ffgrep adapter benchmark; run explicitly with --ignored --nocapture"]
    fn ffgrep_fff_adapter_benchmark() {
        if !rg_available() {
            eprintln!("skipping ffgrep_fff_adapter_benchmark: rg unavailable");
            return;
        }

        let synthetic = TempDir::new().unwrap();
        let (root, external_root) = std::env::var("FFF_FFGREP_ADAPTER_BENCH_ROOT")
            .ok()
            .map(|root| {
                PathBuf::from(root)
                    .canonicalize()
                    .map(|root| (root, true))
                    .expect("canonical FFF_FFGREP_ADAPTER_BENCH_ROOT")
            })
            .unwrap_or_else(|| {
                seed_ffgrep_fff_fixture(&synthetic);
                (
                    synthetic
                        .path()
                        .canonicalize()
                        .unwrap_or_else(|_| synthetic.path().to_path_buf()),
                    false,
                )
            });
        let runtime = ToolRuntime::new(&root).expect("ffgrep adapter benchmark runtime");
        let absolute_root = root.to_string_lossy().replace('\\', "/");
        let root_label = root
            .file_name()
            .and_then(|name| name.to_str())
            .filter(|name| !name.is_empty())
            .unwrap_or(if external_root { "target" } else { "synthetic" })
            .to_string();
        let root_hash = hash_ffgrep_fff_adapter_bench_value(&absolute_root);
        let repetitions = ffgrep_fff_adapter_bench_repetitions();
        let cases = ffgrep_fff_adapter_bench_cases(&root, external_root);
        assert!(
            !cases.is_empty(),
            "ffgrep fff adapter benchmark has no existing paths to run"
        );

        let mut scenario_count = 0usize;
        let mut adapter_wins = 0usize;
        let mut paired_ratios = Vec::new();

        for case in cases {
            let current_pattern = if case.mode_label == "plain" {
                regex::escape(&case.pattern)
            } else {
                case.pattern.clone()
            };

            let _current_warmup = run_ffgrep_fff_adapter_bench_observation(
                &runtime,
                FfgrepFffAdapterBenchEngine::DirectRg,
                &current_pattern,
                &case.path,
                case.limit,
                case.context,
                1,
                &absolute_root,
            );
            let _adapter_warmup = run_ffgrep_fff_adapter_bench_observation(
                &runtime,
                FfgrepFffAdapterBenchEngine::FffAdapter(case.adapter_mode),
                &case.pattern,
                &case.path,
                case.limit,
                case.context,
                1,
                &absolute_root,
            );

            let (current, adapter) = if scenario_count.is_multiple_of(2) {
                let current = run_ffgrep_fff_adapter_bench_observation(
                    &runtime,
                    FfgrepFffAdapterBenchEngine::DirectRg,
                    &current_pattern,
                    &case.path,
                    case.limit,
                    case.context,
                    repetitions,
                    &absolute_root,
                );
                let adapter = run_ffgrep_fff_adapter_bench_observation(
                    &runtime,
                    FfgrepFffAdapterBenchEngine::FffAdapter(case.adapter_mode),
                    &case.pattern,
                    &case.path,
                    case.limit,
                    case.context,
                    repetitions,
                    &absolute_root,
                );
                (current, adapter)
            } else {
                let adapter = run_ffgrep_fff_adapter_bench_observation(
                    &runtime,
                    FfgrepFffAdapterBenchEngine::FffAdapter(case.adapter_mode),
                    &case.pattern,
                    &case.path,
                    case.limit,
                    case.context,
                    repetitions,
                    &absolute_root,
                );
                let current = run_ffgrep_fff_adapter_bench_observation(
                    &runtime,
                    FfgrepFffAdapterBenchEngine::DirectRg,
                    &current_pattern,
                    &case.path,
                    case.limit,
                    case.context,
                    repetitions,
                    &absolute_root,
                );
                (current, adapter)
            };

            assert_eq!(
                current.engine_metadata, "rg",
                "benchmark direct rg baseline must report rg engine"
            );
            let current_value = ffgrep_fff_adapter_benchmark_line(
                &case.scenario,
                &root_label,
                &root_hash,
                &case.pattern_label,
                &case.pattern,
                &case.path,
                case.mode_label,
                "direct_rg_baseline",
                case.limit,
                case.context,
                &current,
            );
            print_ffgrep_fff_adapter_benchmark_line(current_value, &absolute_root);

            assert_eq!(adapter.engine_metadata, "fff");
            let adapter_value = ffgrep_fff_adapter_benchmark_line(
                &case.scenario,
                &root_label,
                &root_hash,
                &case.pattern_label,
                &case.pattern,
                &case.path,
                case.mode_label,
                "fff_adapter",
                case.limit,
                case.context,
                &adapter,
            );
            print_ffgrep_fff_adapter_benchmark_line(adapter_value, &absolute_root);

            let current_p95 = ffgrep_fff_adapter_bench_p95(&current.elapsed);
            let adapter_p95 = ffgrep_fff_adapter_bench_p95(&adapter.elapsed);
            if adapter_p95 < current_p95 {
                adapter_wins += 1;
            }
            if adapter_p95 > 0.0 {
                paired_ratios.push(current_p95 / adapter_p95);
            }
            scenario_count += 1;
        }

        paired_ratios.sort_by(f64::total_cmp);
        let median_speedup = paired_ratios
            .get(paired_ratios.len().saturating_sub(1) / 2)
            .copied()
            .map(round_ffgrep_fff_adapter_bench_millis);
        let summary = json!({
            "schema": 1,
            "scenario": "summary",
            "root_label": root_label,
            "root_hash": root_hash,
            "iterations": repetitions,
            "excluded_warmup_iterations": 1,
            "balanced_engine_order": true,
            "plain_patterns_escaped_for_current_rg": true,
            "scenario_pairs": scenario_count,
            "adapter_p95_wins": adapter_wins,
            "paired_p95_speedup_median": median_speedup,
            "production_default_changed": true,
            "gate": {
                "benchmark_output_safe": true,
                "direct_rg_baseline": true,
                "production_default_fff": true
            }
        });
        print_ffgrep_fff_adapter_benchmark_line(summary, &absolute_root);
    }

    #[test]
    fn fffind_rejects_empty_query_and_invalid_limit() {
        let (_temp, runtime) = runtime();
        for args in [
            json!({"query":""}),
            json!({"query":"   "}),
            json!({"query":"lib", "limit":0}),
            json!({"query":"lib", "limit":crate::tools::args::FFFIND_MAX_LIMIT + 1}),
            json!({"query":"lib", "unknown":true}),
        ] {
            let result = runtime.dispatch("fffind", args);
            assert!(
                !result.success,
                "accepted invalid fffind args: {}",
                result.content
            );
        }
    }

    #[test]
    fn fffind_returns_fuzzy_relative_file_paths() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("src")).unwrap();
        fs::create_dir_all(temp.path().join("docs")).unwrap();
        fs::write(temp.path().join("src/lib.rs"), "").unwrap();
        fs::write(temp.path().join("docs/readme.md"), "").unwrap();

        let result = runtime.dispatch("fffind", json!({"query":"lib", "limit":10}));

        assert!(result.success, "{}", result.content);
        assert!(
            result.content.lines().any(|line| line == "src/lib.rs"),
            "{}",
            result.content
        );
        assert!(
            !result
                .content
                .contains(temp.path().to_string_lossy().as_ref())
        );
        assert_eq!(result.metadata["engine"], "fff");
        assert_eq!(
            result.metadata["matches_returned"].as_u64().unwrap() as usize,
            result.content.lines().count()
        );
    }

    #[test]
    fn fffind_directory_kind_returns_directory_paths_with_slash() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("src/components")).unwrap();
        fs::write(temp.path().join("src/components/button.rs"), "").unwrap();

        let result = runtime.dispatch(
            "fffind",
            json!({"query":"components", "kind":"directories", "limit":10}),
        );

        assert!(result.success, "{}", result.content);
        assert!(
            result.content.lines().any(|line| line == "src/components/"),
            "{}",
            result.content
        );
    }

    #[test]
    fn fffind_mixed_kind_returns_files_and_directories() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("src/widget")).unwrap();
        fs::write(temp.path().join("src/widget.rs"), "").unwrap();
        fs::write(temp.path().join("src/widget/mod.rs"), "").unwrap();

        let result = runtime.dispatch(
            "fffind",
            json!({"query":"widget", "kind":"mixed", "limit":20}),
        );

        assert!(result.success, "{}", result.content);
        assert!(
            result.content.lines().any(|line| line == "src/widget.rs"),
            "{}",
            result.content
        );
        assert!(
            result.content.lines().any(|line| line == "src/widget/"),
            "{}",
            result.content
        );
    }

    #[test]
    fn fffind_path_filter_scopes_results_to_directory() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("src")).unwrap();
        fs::create_dir_all(temp.path().join("docs")).unwrap();
        fs::write(temp.path().join("src/main.rs"), "").unwrap();
        fs::write(temp.path().join("docs/main.md"), "").unwrap();

        let result = runtime.dispatch("fffind", json!({"query":"main", "path":"src", "limit":20}));

        assert!(result.success, "{}", result.content);
        assert!(
            result.content.lines().any(|line| line == "src/main.rs"),
            "{}",
            result.content
        );
        assert!(
            !result.content.contains("docs/main.md"),
            "{}",
            result.content
        );
    }

    #[test]
    fn fffind_path_filter_searches_filtered_universe_before_limit() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("scoped/deep/nested")).unwrap();
        for index in 0..25 {
            fs::write(temp.path().join(format!("needle_{index:02}.rs")), "").unwrap();
        }
        fs::write(temp.path().join("scoped/deep/nested/needle_target.rs"), "").unwrap();

        let result = runtime.dispatch(
            "fffind",
            json!({"query":"needle", "path":"scoped", "limit":1}),
        );

        assert!(result.success, "{}", result.content);
        assert_eq!(
            result.content.lines().collect::<Vec<_>>(),
            vec!["scoped/deep/nested/needle_target.rs"]
        );
        assert_eq!(result.metadata["matches_returned"], 1);
        assert_eq!(result.metadata["total_matched"], 1);
        assert_eq!(result.metadata["truncated"], false);
    }

    #[test]
    fn fffind_path_filter_offset_pages_filtered_results() {
        let (temp, runtime) = runtime();
        fs::create_dir_all(temp.path().join("scoped")).unwrap();
        for index in 0..25 {
            fs::write(temp.path().join(format!("needle_{index:02}.rs")), "").unwrap();
        }
        for name in ["alpha", "beta", "gamma"] {
            fs::write(temp.path().join(format!("scoped/needle-{name}.rs")), "").unwrap();
        }

        let first_page = runtime.dispatch(
            "fffind",
            json!({"query":"needle", "path":"scoped", "limit":3}),
        );
        assert!(first_page.success, "{}", first_page.content);
        let first_page_paths = first_page.content.lines().collect::<Vec<_>>();
        assert_eq!(first_page_paths.len(), 3, "{}", first_page.content);
        assert_eq!(first_page.metadata["total_matched"], 3);

        let offset_page = runtime.dispatch(
            "fffind",
            json!({"query":"needle", "path":"scoped", "limit":1, "offset":1}),
        );

        assert!(offset_page.success, "{}", offset_page.content);
        assert_eq!(
            offset_page.content.lines().collect::<Vec<_>>(),
            vec![first_page_paths[1]]
        );
        assert_eq!(offset_page.metadata["matches_returned"], 1);
        assert_eq!(offset_page.metadata["total_matched"], 3);
        assert_eq!(offset_page.metadata["truncated"], true);
    }

    #[test]
    fn fffind_rejects_file_path_and_outside_absolute_path_when_disabled() {
        let (temp, _runtime) = runtime();
        fs::write(temp.path().join("file.txt"), "").unwrap();
        let outside = TempDir::new().unwrap();
        fs::write(outside.path().join("outside.txt"), "").unwrap();
        let restricted = ToolRuntime::new_with_settings(
            temp.path(),
            ToolSettings {
                fffind: FffindToolSettings {
                    absolute_paths: false,
                },
                ..ToolSettings::default()
            },
        )
        .unwrap();

        let file_result = restricted.dispatch("fffind", json!({"query":"file", "path":"file.txt"}));
        assert!(!file_result.success);
        assert!(
            file_result
                .content
                .contains("fffind path must be a directory")
        );

        let outside_result =
            restricted.dispatch("fffind", json!({"query":"outside", "path": outside.path()}));
        assert!(!outside_result.success);
        assert!(
            outside_result.content.contains("escapes cwd"),
            "{}",
            outside_result.content
        );
    }

    #[test]
    fn cloned_runtimes_share_fff_index_service() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("lib.rs"), "").unwrap();
        let cloned = runtime
            .clone_for_cwd_with_subagent_depth(temp.path(), 1)
            .unwrap();

        let first = runtime.dispatch("fffind", json!({"query":"lib"}));
        let second = cloned.dispatch("fffind", json!({"query":"lib"}));

        assert!(first.success, "{}", first.content);
        assert!(second.success, "{}", second.content);
        assert!(Arc::ptr_eq(&runtime.fff_search, &cloned.fff_search));
    }

    #[test]
    fn cloned_runtimes_serialize_mutations_to_same_path() {
        let (temp, runtime) = runtime();
        let left = runtime.clone();
        let right = runtime.clone();
        let a = std::thread::spawn(move || {
            left.dispatch("write", json!({"path":"same.txt","content":"a"}))
        });
        let b = std::thread::spawn(move || {
            right.dispatch("write", json!({"path":"same.txt","content":"b"}))
        });
        assert!(a.join().unwrap().success);
        assert!(b.join().unwrap().success);
        let final_text = fs::read_to_string(temp.path().join("same.txt")).unwrap();
        assert!(final_text == "a" || final_text == "b");
    }
}
