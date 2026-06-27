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
            super::fs::ExistingPathPolicy::find(self.find_absolute_paths),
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
