use anyhow::Context;
use serde_json::json;

use super::{
    ToolRuntime,
    args::ListFilesArgs,
    contract::{metadata_key as meta, tool_name},
    result::{ToolResult, ToolResultDisplay},
};

const MAX_FILES: usize = 1000;

impl ToolRuntime {
    pub(super) fn list_files(&self, args: ListFilesArgs) -> anyhow::Result<ToolResult> {
        let path = self.resolve_existing_path(
            &args.path,
            super::fs::ExistingPathPolicy::list_files(self.list_files_absolute_paths),
        )?;
        if !path.is_dir() {
            anyhow::bail!("list_files path must be a directory");
        }

        let mut files = Vec::new();
        let mut truncated = false;
        for entry in std::fs::read_dir(&path)
            .with_context(|| format!("failed to read directory '{}'", path.display()))?
        {
            let entry = entry.with_context(|| {
                format!("failed to read entry in directory '{}'", path.display())
            })?;
            let file_type = entry.file_type().with_context(|| {
                format!("failed to read file type for '{}'", entry.path().display())
            })?;
            if file_type.is_file() {
                if files.len() == MAX_FILES {
                    truncated = true;
                    break;
                }
                files.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        files.sort();

        Ok(ToolResult {
            tool_name: tool_name::LIST_FILES.to_string(),
            success: true,
            content: files.join("\n"),
            metadata: json!({(meta::PATH): args.path, (meta::FILES): files.len(), (meta::TRUNCATED): truncated}),
            display: ToolResultDisplay::default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::ToolRuntime;
    use std::fs;

    #[test]
    fn list_files_allows_absolute_outside_cwd_when_setting_true() {
        let cwd = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        fs::write(outside.path().join("visible.txt"), "content").unwrap();
        fs::create_dir(outside.path().join("hidden_dir")).unwrap();
        let mut runtime = ToolRuntime::new(cwd.path()).unwrap();
        runtime.list_files_absolute_paths = true;

        let result = runtime
            .list_files(ListFilesArgs {
                path: outside.path().to_string_lossy().into_owned(),
            })
            .unwrap();

        assert_eq!(result.content, "visible.txt");
    }

    #[test]
    fn list_files_rejects_absolute_outside_cwd_when_setting_false() {
        let cwd = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        let mut runtime = ToolRuntime::new(cwd.path()).unwrap();
        runtime.list_files_absolute_paths = false;

        let error = runtime
            .list_files(ListFilesArgs {
                path: outside.path().to_string_lossy().into_owned(),
            })
            .unwrap_err()
            .to_string();

        assert!(error.contains("tools.list_files.absolute_paths"), "{error}");
    }
}
