use super::*;
use serde::{Deserialize, Serialize};
use std::{fs, io::Write};

/// A private, empty config prevents ancestor config discovery and custom library/rule loading.
pub(super) struct IsolatedConfig {
    directory: PathBuf,
}

impl IsolatedConfig {
    pub(super) fn create() -> anyhow::Result<Self> {
        let directory =
            std::env::temp_dir().join(format!("magi-code-outline-{}", uuid::Uuid::new_v4()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&directory)?;
        let config = Self { directory };
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(config.path())?;
        file.write_all(b"ruleDirs: []\n")?;
        Ok(config)
    }

    pub(super) fn path(&self) -> PathBuf {
        self.directory.join("sgconfig.yml")
    }
}

impl Drop for IsolatedConfig {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.path());
        let _ = fs::remove_dir(&self.directory);
    }
}

pub(super) fn configure_command(command: &mut Command, args: &AstGrepArgs, config: Option<&Path>) {
    command
        .arg("outline")
        .arg("--json=stream")
        .arg("--items")
        .arg(args.items.as_deref().unwrap_or("structure"))
        .arg("--view")
        .arg(args.view.as_deref().unwrap_or("digest"));
    if let Some(config) = config {
        command.arg("--config").arg(config);
    }
    if let Some(name) = &args.name {
        command.arg("--match").arg(name);
    }
    if let Some(symbol_type) = &args.symbol_type {
        command.arg("--type").arg(symbol_type);
    }
    if args.pub_members == Some(true) {
        command.arg("--pub-members");
    }
}

#[derive(Deserialize)]
struct OutlineFile {
    path: PathBuf,
    language: String,
    items: Vec<OutlineItem>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutlineItem {
    #[serde(flatten)]
    entry: OutlineEntry,
    is_import: bool,
    is_exported: bool,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    members: Vec<OutlineMember>,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutlineMember {
    #[serde(flatten)]
    entry: OutlineEntry,
    is_public: bool,
}

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
struct OutlineEntry {
    name: String,
    symbol_type: String,
    range: OutlineRange,
    signature: String,
    ast_kind: String,
}

#[derive(Deserialize, Serialize)]
struct OutlineRange {
    start: Position,
    end: Position,
}

#[derive(Deserialize, Serialize, PartialEq, Eq, PartialOrd, Ord)]
struct Position {
    line: u64,
    column: u64,
}

impl OutlineEntry {
    fn one_based(&mut self) -> anyhow::Result<()> {
        anyhow::ensure!(self.range.start <= self.range.end, "invalid outline range");
        for position in [&mut self.range.start, &mut self.range.end] {
            position.line = position
                .line
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("invalid outline line"))?;
            position.column = position
                .column
                .checked_add(1)
                .ok_or_else(|| anyhow::anyhow!("invalid outline column"))?;
        }
        Ok(())
    }
}

pub(super) fn append_output(
    context: &AstGrepBatchContext<'_>,
    batch: &[PathBuf],
    state: &mut AstGrepRunState,
    stdout: &str,
    interrupted: bool,
) -> anyhow::Result<()> {
    for line in stdout.split_inclusive('\n') {
        context.cancellation.check()?;
        if line.trim().is_empty() {
            continue;
        }
        let file = match serde_json::from_str::<OutlineFile>(line) {
            Ok(file) => file,
            Err(_) if interrupted && !line.ends_with('\n') => {
                state.workset_truncated = true;
                break;
            }
            Err(_) => {
                state.outline_error = Some("ast-grep outline returned invalid structured output; update ast-grep to a version supporting outline --json=stream.".into());
                break;
            }
        };
        // Compare to the exact approved arguments, without resolving or opening subprocess-supplied paths.
        let path = if file.path.is_absolute() {
            file.path
        } else {
            context.runtime.cwd.join(file.path)
        };
        if !batch.contains(&path) {
            state.outline_error =
                Some("ast-grep outline returned a path outside the approved file batch.".into());
            break;
        }
        for mut item in file.items {
            context.cancellation.check()?;
            if state.stdout.lines().count() >= context.limit {
                state.workset_truncated = true;
                return Ok(());
            }
            let valid = item.entry.one_based().and_then(|()| {
                item.members
                    .iter_mut()
                    .try_for_each(|member| member.entry.one_based())
            });
            if valid.is_err() {
                state.outline_error =
                    Some("ast-grep outline returned an invalid symbol range.".into());
                return Ok(());
            }
            let entry = serde_json::to_string(
                &json!({"path": path, "language": file.language, "item": item}),
            )?;
            if state
                .stdout
                .len()
                .saturating_add(entry.len())
                .saturating_add(1)
                > AST_GREP_STDOUT_MAX_BYTES
            {
                state.workset_truncated = true;
                return Ok(());
            }
            append_batch_output(&mut state.stdout, &entry);
        }
    }
    Ok(())
}

pub(super) fn result(state: &AstGrepRunState, args: &AstGrepArgs) -> ToolResult {
    let success = state.exit_code == 0
        && !state.timed_out
        && state.cleanup_warning.is_none()
        && state.outline_error.is_none();
    let partial =
        state.stdout_truncated || state.stderr_truncated || state.workset_truncated || !success;
    let mut content = state.stdout.clone();
    if let Some(error) = &state.outline_error {
        append_batch_output(&mut content, error);
    } else if state.exit_code != 0 {
        let unsupported = state.stderr.contains("unrecognized subcommand")
            || state.stderr.contains("unexpected argument")
            || state.stderr.contains("wasn't expected");
        if unsupported {
            append_batch_output(
                &mut content,
                "Installed ast-grep does not support the requested outline options. Update ast-grep (brew upgrade ast-grep | cargo install ast-grep --locked | npm install --global @ast-grep/cli).",
            );
        } else {
            append_batch_output(&mut content, &state.stderr);
        }
    }
    ToolResult {
        tool_name: tool_name::AST_GREP.into(),
        success,
        content,
        metadata: json!({
            meta::ENGINE: "ast-grep", "operation": "outline",
            "items": args.items.as_deref().unwrap_or("structure"),
            "view": args.view.as_deref().unwrap_or("digest"),
            "symbols_returned": state.stdout.lines().count(),
            meta::EXIT_CODE: state.exit_code, meta::TIMED_OUT: state.timed_out,
            meta::TRUNCATED: partial, "partial": partial,
            meta::STDOUT_TRUNCATED: state.stdout_truncated,
            meta::STDERR_TRUNCATED: state.stderr_truncated,
            "workset_truncated": state.workset_truncated,
            "line_base": 1, "column_base": 1,
            meta::CLEANUP_WARNING: state.cleanup_warning,
        }),
        display: ToolResultDisplay::default(),
    }
}
