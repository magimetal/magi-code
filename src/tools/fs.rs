use super::{
    args::{
        EditArgs, ReadArgs, WriteArgs, FILE_EDIT_MAX_COUNT, FILE_EDIT_TARGET_MAX_BYTES,
        FILE_EDIT_TEXT_MAX_BYTES, FILE_READ_MAX_BYTES, FILE_READ_MAX_LINES, FILE_WRITE_MAX_BYTES,
    },
    ToolResult, ToolRuntime,
};
use crate::persistence::atomic_write;
use serde_json::json;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

impl ToolRuntime {
    pub(super) fn resolve_existing_with_policy(
        &self,
        path: &str,
        allow_absolute_paths: bool,
        setting_name: &str,
    ) -> anyhow::Result<PathBuf> {
        let user_path = PathBuf::from(path);
        let is_absolute = user_path.is_absolute();
        let candidate = if is_absolute {
            user_path
        } else {
            self.cwd.join(user_path)
        };
        let canonical = candidate.canonicalize()?;
        if !is_absolute || !allow_absolute_paths {
            self.ensure_inside_with_setting(&canonical, setting_name)?;
        }
        Ok(canonical)
    }

    pub(super) fn resolve_existing_for_read(&self, path: &str) -> anyhow::Result<PathBuf> {
        self.resolve_existing_with_policy(
            path,
            self.read_absolute_paths,
            "tools.read.absolute_paths",
        )
    }

    pub(super) fn resolve_for_write(&self, path: &str) -> anyhow::Result<PathBuf> {
        let user_path = PathBuf::from(path);
        let is_absolute = user_path.is_absolute();
        let allow_absolute = self.write_absolute_paths && is_absolute;
        let candidate = if is_absolute {
            user_path
        } else {
            self.cwd.join(user_path)
        };
        if let Ok(metadata) = fs::symlink_metadata(&candidate) {
            if metadata.file_type().is_symlink() {
                anyhow::bail!(
                    "write target '{}' must not be a symlink",
                    candidate.display()
                );
            }
            let canonical = candidate.canonicalize()?;
            if !allow_absolute {
                self.ensure_inside_with_setting(&canonical, "tools.write.absolute_paths")?;
            }
            return Ok(canonical);
        }

        let normalized = lexical_normalize(&candidate);
        if !allow_absolute && !normalized.starts_with(&self.cwd_canonical) {
            anyhow::bail!(
                "path '{}' escapes cwd '{}' (set tools.write.absolute_paths=true to allow absolute paths)",
                normalized.display(),
                self.cwd_canonical.display()
            );
        }

        let parent = normalized
            .parent()
            .ok_or_else(|| anyhow::anyhow!("path has no parent"))?;
        let existing_parent = nearest_existing_ancestor(parent)?;
        let parent_canonical = existing_parent.canonicalize()?;
        if !allow_absolute {
            self.ensure_inside_with_setting(&parent_canonical, "tools.write.absolute_paths")?;
        }
        Ok(normalized)
    }

    pub(super) fn ensure_inside_with_setting(
        &self,
        canonical: &Path,
        setting_name: &str,
    ) -> anyhow::Result<()> {
        if !canonical.starts_with(&self.cwd_canonical) {
            anyhow::bail!(
                "path '{}' escapes cwd '{}' ({} is false)",
                canonical.display(),
                self.cwd_canonical.display(),
                setting_name
            );
        }
        Ok(())
    }

    fn ensure_parent_inside_after_creation(
        &self,
        parent: &Path,
        allow_absolute_paths: bool,
    ) -> anyhow::Result<()> {
        // Pragmatic TOCTOU hardening: re-check after directory creation and just
        // before replacement. This reduces accidental/symlink escapes but is not
        // a full OS sandbox against a malicious concurrent local filesystem race.
        let canonical = parent.canonicalize()?;
        if allow_absolute_paths {
            return Ok(());
        }
        self.ensure_inside_with_setting(&canonical, "tools.write.absolute_paths")
    }

    pub(super) fn file_lock(&self, path: &Path) -> anyhow::Result<Arc<Mutex<()>>> {
        let key = path
            .canonicalize()
            .unwrap_or_else(|_| lexical_normalize(path));
        let mut locks = self
            .mutation_locks
            .lock()
            .map_err(|_| anyhow::anyhow!("tool mutation lock registry mutex poisoned"))?;
        Ok(locks
            .entry(key)
            .or_insert_with(|| Arc::new(Mutex::new(())))
            .clone())
    }

    pub(super) fn read(&self, args: ReadArgs) -> anyhow::Result<ToolResult> {
        let path = self.resolve_existing_for_read(&args.path)?;
        let byte_len = fs::metadata(&path)?.len();
        if byte_len > FILE_READ_MAX_BYTES {
            anyhow::bail!("file is {byte_len} bytes; read limit is {FILE_READ_MAX_BYTES} bytes");
        }
        let text = fs::read_to_string(&path)?;
        let lines = text.lines().collect::<Vec<_>>();
        let offset = args.offset.unwrap_or(1);
        let start = offset.saturating_sub(1);
        let limit = args.limit.unwrap_or(FILE_READ_MAX_LINES);
        let selected = lines
            .iter()
            .skip(start)
            .take(limit)
            .copied()
            .collect::<Vec<_>>()
            .join("\n");
        let truncated = start + limit < lines.len();
        Ok(ToolResult {
            tool_name: "read".to_string(),
            success: true,
            content: selected,
            metadata: json!({"path": path, "offset": offset, "limit": limit, "truncated": truncated, "total_lines": lines.len(), "bytes": byte_len, "byte_limit": FILE_READ_MAX_BYTES, "line_limit": FILE_READ_MAX_LINES}),
        })
    }

    pub(super) fn write_file(&self, args: WriteArgs) -> anyhow::Result<ToolResult> {
        if args.content.len() > FILE_WRITE_MAX_BYTES {
            anyhow::bail!(
                "write content is {} bytes; limit is {FILE_WRITE_MAX_BYTES} bytes",
                args.content.len()
            );
        }
        let path = self.resolve_for_write(&args.path)?;
        let lock = self.file_lock(&path)?;
        let _guard = lock
            .lock()
            .map_err(|_| anyhow::anyhow!("file mutation lock poisoned for '{}'", path.display()))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            self.ensure_parent_inside_after_creation(
                parent,
                self.write_absolute_paths && PathBuf::from(&args.path).is_absolute(),
            )?;
        }
        atomic_write(&path, args.content.as_bytes())?;
        Ok(ToolResult {
            tool_name: "write".to_string(),
            success: true,
            content: format!("wrote {} bytes", args.content.len()),
            metadata: json!({"path": path, "bytes": args.content.len()}),
        })
    }

    pub(super) fn edit(&self, args: EditArgs) -> anyhow::Result<ToolResult> {
        if args.edits.is_empty() {
            anyhow::bail!("edits must not be empty");
        }
        if args.edits.len() > FILE_EDIT_MAX_COUNT {
            anyhow::bail!(
                "edit count is {}; limit is {FILE_EDIT_MAX_COUNT}",
                args.edits.len()
            );
        }
        for (index, edit) in args.edits.iter().enumerate() {
            if edit.old_text.len() > FILE_EDIT_TEXT_MAX_BYTES {
                anyhow::bail!(
                    "edit {index} old_text is {} bytes; limit is {FILE_EDIT_TEXT_MAX_BYTES} bytes",
                    edit.old_text.len()
                );
            }
            if edit.new_text.len() > FILE_EDIT_TEXT_MAX_BYTES {
                anyhow::bail!(
                    "edit {index} new_text is {} bytes; limit is {FILE_EDIT_TEXT_MAX_BYTES} bytes",
                    edit.new_text.len()
                );
            }
        }
        let user_path = PathBuf::from(&args.path);
        let candidate = if user_path.is_absolute() {
            user_path.clone()
        } else {
            self.cwd.join(&user_path)
        };
        if fs::symlink_metadata(&candidate)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            anyhow::bail!(
                "edit target '{}' must not be a symlink",
                candidate.display()
            );
        }
        let path = self.resolve_existing_with_policy(
            &args.path,
            self.edit_absolute_paths,
            "tools.edit.absolute_paths",
        )?;
        let target_bytes = fs::metadata(&path)?.len();
        if target_bytes > FILE_EDIT_TARGET_MAX_BYTES {
            anyhow::bail!(
                "edit target is {target_bytes} bytes; limit is {FILE_EDIT_TARGET_MAX_BYTES} bytes"
            );
        }
        let lock = self.file_lock(&path)?;
        let _guard = lock
            .lock()
            .map_err(|_| anyhow::anyhow!("file mutation lock poisoned for '{}'", path.display()))?;
        let original = fs::read_to_string(&path)?;
        let mut ranges = Vec::new();
        for (index, edit) in args.edits.iter().enumerate() {
            if edit.old_text.is_empty() {
                anyhow::bail!("edit {index} old_text must not be empty");
            }
            let matches = original.match_indices(&edit.old_text).collect::<Vec<_>>();
            if matches.is_empty() {
                anyhow::bail!("edit {index} old_text not found");
            }
            if matches.len() > 1 {
                anyhow::bail!(
                    "edit {index} old_text is ambiguous ({} matches)",
                    matches.len()
                );
            }
            let start = matches[0].0;
            let end = start + edit.old_text.len();
            ranges.push((start, end, index));
        }
        ranges.sort_by_key(|range| range.0);
        for pair in ranges.windows(2) {
            if pair[0].1 > pair[1].0 {
                anyhow::bail!("edits {} and {} overlap", pair[0].2, pair[1].2);
            }
        }
        let mut next = String::with_capacity(original.len());
        let mut cursor = 0;
        for (start, end, index) in ranges {
            next.push_str(&original[cursor..start]);
            next.push_str(&args.edits[index].new_text);
            cursor = end;
        }
        next.push_str(&original[cursor..]);
        if next.len() > FILE_WRITE_MAX_BYTES {
            anyhow::bail!(
                "edited content is {} bytes; write limit is {FILE_WRITE_MAX_BYTES} bytes",
                next.len()
            );
        }
        if let Some(parent) = path.parent() {
            self.ensure_parent_inside_after_creation(
                parent,
                self.edit_absolute_paths && PathBuf::from(&args.path).is_absolute(),
            )?;
        }
        atomic_write(&path, next.as_bytes())?;
        Ok(ToolResult {
            tool_name: "edit".to_string(),
            success: true,
            content: format!("applied {} edits", args.edits.len()),
            metadata: json!({"path": path, "edits": args.edits.len()}),
        })
    }
}

fn nearest_existing_ancestor(path: &Path) -> anyhow::Result<PathBuf> {
    let mut cursor = path;
    loop {
        if cursor.exists() {
            return Ok(cursor.to_path_buf());
        }
        cursor = cursor
            .parent()
            .ok_or_else(|| anyhow::anyhow!("no existing ancestor for '{}'", path.display()))?;
    }
}

fn lexical_normalize(path: &Path) -> PathBuf {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                normalized.pop();
            }
            other => normalized.push(other.as_os_str()),
        }
    }
    normalized
}
