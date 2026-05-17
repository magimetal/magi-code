use super::{
    args::{EditArgs, ReadArgs, WriteArgs},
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
    pub(super) fn resolve_existing(&self, path: &str) -> anyhow::Result<PathBuf> {
        let candidate = self.join_user_path(path);
        let canonical = candidate.canonicalize()?;
        self.ensure_inside(&canonical)?;
        Ok(canonical)
    }

    pub(super) fn resolve_for_write(&self, path: &str) -> anyhow::Result<PathBuf> {
        let candidate = self.join_user_path(path);
        if fs::symlink_metadata(&candidate).is_ok() {
            let canonical = candidate.canonicalize()?;
            self.ensure_inside(&canonical)?;
            return Ok(canonical);
        }

        let normalized = lexical_normalize(&candidate);
        if !normalized.starts_with(&self.cwd_canonical) {
            anyhow::bail!(
                "path '{}' escapes cwd '{}'",
                normalized.display(),
                self.cwd_canonical.display()
            );
        }

        let parent = normalized
            .parent()
            .ok_or_else(|| anyhow::anyhow!("path has no parent"))?;
        let existing_parent = nearest_existing_ancestor(parent)?;
        let parent_canonical = existing_parent.canonicalize()?;
        self.ensure_inside(&parent_canonical)?;
        Ok(normalized)
    }

    pub(super) fn join_user_path(&self, path: &str) -> PathBuf {
        let path = PathBuf::from(path);
        if path.is_absolute() {
            path
        } else {
            self.cwd.join(path)
        }
    }

    pub(super) fn ensure_inside(&self, canonical: &Path) -> anyhow::Result<()> {
        if !canonical.starts_with(&self.cwd_canonical) {
            anyhow::bail!(
                "path '{}' escapes cwd '{}'",
                canonical.display(),
                self.cwd_canonical.display()
            );
        }
        Ok(())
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
        let path = self.resolve_existing(&args.path)?;
        let text = fs::read_to_string(&path)?;
        let lines = text.lines().collect::<Vec<_>>();
        let offset = args.offset.unwrap_or(1);
        let start = offset.saturating_sub(1);
        let limit = args.limit.unwrap_or(2000);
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
            metadata: json!({"path": path, "offset": offset, "limit": limit, "truncated": truncated, "total_lines": lines.len()}),
        })
    }

    pub(super) fn write_file(&self, args: WriteArgs) -> anyhow::Result<ToolResult> {
        let path = self.resolve_for_write(&args.path)?;
        let lock = self.file_lock(&path)?;
        let _guard = lock
            .lock()
            .map_err(|_| anyhow::anyhow!("file mutation lock poisoned for '{}'", path.display()))?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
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
        let path = self.resolve_existing(&args.path)?;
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
