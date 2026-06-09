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
mod capability;
pub(crate) mod contract;
mod exa;
mod fs;
mod grep;
pub(crate) mod process;
mod skill;

use args::{CodeSearchArgs, FfgrepArgs, ParallelSubagentsArgs, ReadArgs, SkillArgs, WebSearchArgs};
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
    bash_absolute_paths: bool,
    bash_shell_expansion: bool,
    parallel_subagents_absolute_paths: bool,
    parallel_subagents_max_depth: usize,
    output_compression: ToolOutputCompressionSettings,
    subagent_depth: usize,
    mutation_locks: Arc<Mutex<HashMap<PathBuf, Arc<Mutex<()>>>>>,
    skills: Arc<BTreeMap<String, crate::skills::Skill>>,
    parallel_subagents: Option<Arc<dyn Fn(Value, ToolDispatchContext) -> ToolResult + Send + Sync>>,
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
            .field("skills_count", &self.skills.len())
            .field("has_parallel_subagents", &self.parallel_subagents.is_some())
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
            skills: Arc::new(BTreeMap::new()),
            parallel_subagents: None,
        })
    }

    pub fn with_skills(mut self, skills: &SkillDiscovery) -> Self {
        self.skills = Arc::new(skills.skills.clone());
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
            bash_absolute_paths: self.bash_absolute_paths,
            bash_shell_expansion: self.bash_shell_expansion,
            parallel_subagents_absolute_paths: self.parallel_subagents_absolute_paths,
            parallel_subagents_max_depth: self.parallel_subagents_max_depth,
            output_compression: self.output_compression.clone(),
            subagent_depth: depth,
            mutation_locks: Arc::clone(&self.mutation_locks),
            skills: Arc::clone(&self.skills),
            parallel_subagents: None,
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
        let tool = ToolCapability::from_dispatch_name(name)
            .ok_or_else(|| anyhow::anyhow!("unknown tool '{name}'"))?;
        match tool {
            ToolCapability::Read => {
                self.read(serde_json::from_value::<ReadArgs>(arguments)?.validate()?)
            }
            ToolCapability::Bash => self.bash(serde_json::from_value(arguments)?),
            ToolCapability::Edit => self.edit(serde_json::from_value(arguments)?),
            ToolCapability::Write => self.write_file(serde_json::from_value(arguments)?),
            ToolCapability::Ffgrep => {
                self.ffgrep(serde_json::from_value::<FfgrepArgs>(arguments)?.validate()?)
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
    use crate::tools::args::{
        BASH_STDERR_MAX_BYTES, BASH_STDOUT_MAX_BYTES, EditArgs, FILE_EDIT_MAX_COUNT,
        FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_MAX_BYTES, FILE_READ_MAX_FILES, FILE_READ_MAX_LINES,
        FILE_WRITE_MAX_BYTES, FfgrepFallbackLimits, WebSearchArgs,
    };
    use serde_json::json;
    use std::{
        fs, thread,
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
            "bash": {"absolute_paths": false, "shell_expansion": false},
            "parallel_subagents": {"absolute_paths": false, "max_depth": 1},
            "output_compression": {"enabled": true}
        }))
        .unwrap();
        assert!(!false_values.read.absolute_paths);
        assert!(!false_values.edit.absolute_paths);
        assert!(!false_values.write.absolute_paths);
        assert!(!false_values.ffgrep.absolute_paths);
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
                "edit",
                "write",
                "ffgrep",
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
        assert_eq!(definitions.len(), 9);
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
                contract::tool_name::EDIT,
                contract::tool_name::WRITE,
                contract::tool_name::FFGREP,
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
            .ffgrep_rg_with_bin("match", temp.path(), Some(5), None, &fake)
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
            .ffgrep_rg_with_bin("match", temp.path(), Some(10), None, &fake)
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
            .ffgrep_fallback("match", temp.path(), 10, 1)
            .unwrap();
        assert!(result.content.contains("a.txt:1:one"));
        assert!(result.content.contains("a.txt:2:match"));
        assert!(result.content.contains("a.txt:3:three"));
    }

    #[test]
    fn ffgrep_fallback_stops_at_limit_without_scanning_all_matches() {
        let (temp, runtime) = runtime();
        fs::write(temp.path().join("a.txt"), b"match\nmatch\n\0later match\n").unwrap();
        let result = runtime.ffgrep_fallback("match", temp.path(), 2, 0).unwrap();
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
            .ffgrep_fallback("match", temp.path(), 10, 0)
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
