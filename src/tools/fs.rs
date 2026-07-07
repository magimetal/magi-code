use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{
        EditArgs, FILE_EDIT_MAX_COUNT, FILE_EDIT_TARGET_MAX_BYTES, FILE_EDIT_TEXT_MAX_BYTES,
        FILE_READ_MAX_BYTES, FILE_READ_MAX_FILES, FILE_READ_MAX_LINES, FILE_WRITE_MAX_BYTES,
        ReadArgs, WriteArgs,
    },
    contract::{metadata_key as meta, tool_name},
};
use crate::{
    checkpoints::{
        SnapshotEligibility, SnapshotTool, capture_file_snapshot, classify_snapshot_eligibility,
    },
    persistence::{CrossProcessFileLock, atomic_write},
};
use serde_json::json;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

#[derive(Debug, Clone, Copy)]
pub(super) struct ExistingPathPolicy {
    allow_absolute_paths: bool,
    setting_name: &'static str,
}

impl ExistingPathPolicy {
    pub(super) fn read(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.read.absolute_paths",
        }
    }

    pub(super) fn view_image(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.view_image.absolute_paths",
        }
    }

    pub(super) fn edit(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.edit.absolute_paths",
        }
    }

    pub(super) fn grep(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.grep.absolute_paths",
        }
    }

    pub(super) fn find(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.find.absolute_paths",
        }
    }

    pub(super) fn list_files(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.list_files.absolute_paths",
        }
    }

    pub(super) fn repo_map(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.repo_map.absolute_paths",
        }
    }

    pub(super) fn ast_grep(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.ast_grep.absolute_paths",
        }
    }
}

impl ToolRuntime {
    pub(super) fn resolve_existing_path(
        &self,
        path: &str,
        policy: ExistingPathPolicy,
    ) -> anyhow::Result<PathBuf> {
        let user_path = PathBuf::from(path);
        let is_absolute = user_path.is_absolute();
        let candidate = if is_absolute {
            user_path
        } else {
            self.cwd.join(user_path)
        };
        let canonical = candidate.canonicalize()?;
        if !is_absolute || !policy.allow_absolute_paths {
            self.ensure_inside_with_setting(&canonical, policy.setting_name)?;
        }
        Ok(canonical)
    }

    pub(super) fn resolve_existing_for_read(&self, path: &str) -> anyhow::Result<PathBuf> {
        self.resolve_existing_path(path, ExistingPathPolicy::read(self.read_absolute_paths))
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
        let offset = args.offset.unwrap_or(1);
        let limit = args.limit.unwrap_or(FILE_READ_MAX_LINES);
        if !args.is_multi_file() {
            let requested_path = args
                .requested_paths()
                .first()
                .ok_or_else(|| anyhow::anyhow!("read requires paths"))?;
            let file = self.read_one_file(requested_path, offset, limit)?;
            return Ok(ToolResult {
                tool_name: tool_name::READ.to_string(),
                success: true,
                content: file.content,
                metadata: json!({(meta::PATH): file.path, (meta::OFFSET): offset, (meta::LIMIT): limit, (meta::TRUNCATED): file.truncated, (meta::TOTAL_LINES): file.total_lines, (meta::BYTES): file.byte_len, (meta::BYTE_LIMIT): FILE_READ_MAX_BYTES, (meta::LINE_LIMIT): FILE_READ_MAX_LINES}),
                display: ToolResultDisplay::default(),
            });
        }

        let requested_paths = args.requested_paths();
        let mut output = String::new();
        let mut summaries = Vec::with_capacity(requested_paths.len());
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut truncated = false;
        let mut aggregate_truncated = false;

        for requested_path in requested_paths {
            match self.read_one_file(requested_path, offset, limit) {
                Ok(file) => {
                    let body = file.content;
                    if append_multi_read_section(&mut output, requested_path, &body) {
                        succeeded += 1;
                        truncated |= file.truncated;
                        summaries.push(json!({
                            (meta::PATH): file.path,
                            "requested_path": requested_path,
                            "success": true,
                            (meta::BYTES): file.byte_len,
                            (meta::TOTAL_LINES): file.total_lines,
                            (meta::TRUNCATED): file.truncated,
                        }));
                    } else {
                        failed += 1;
                        aggregate_truncated = true;
                        truncated = true;
                        summaries.push(json!({
                            "requested_path": requested_path,
                            "success": false,
                            "error": "aggregate read output limit exceeded",
                        }));
                        break;
                    }
                }
                Err(error) => {
                    let error_text = format!("ERROR: {error}");
                    if !append_multi_read_section(&mut output, requested_path, &error_text) {
                        aggregate_truncated = true;
                        truncated = true;
                        summaries.push(json!({
                            "requested_path": requested_path,
                            "success": false,
                            "error": "aggregate read output limit exceeded",
                        }));
                        failed += 1;
                        break;
                    }
                    failed += 1;
                    summaries.push(json!({
                        "requested_path": requested_path,
                        "success": false,
                        "error": error.to_string(),
                    }));
                }
            }
        }

        Ok(ToolResult {
            tool_name: tool_name::READ.to_string(),
            success: failed == 0 && !aggregate_truncated,
            content: output,
            metadata: json!({
                (meta::PATHS): requested_paths,
                (meta::FILES): requested_paths.len(),
                (meta::SUCCEEDED): succeeded,
                (meta::FAILED): failed,
                (meta::OFFSET): offset,
                (meta::LIMIT): limit,
                (meta::BYTE_LIMIT): FILE_READ_MAX_BYTES,
                (meta::LINE_LIMIT): FILE_READ_MAX_LINES,
                "file_limit": FILE_READ_MAX_FILES,
                (meta::TRUNCATED): truncated,
                "aggregate_truncated": aggregate_truncated,
                "results": summaries,
            }),
            display: ToolResultDisplay::default(),
        })
    }

    fn read_one_file(
        &self,
        requested_path: &str,
        offset: usize,
        limit: usize,
    ) -> anyhow::Result<ReadFile> {
        let path = self.resolve_existing_for_read(requested_path)?;
        let byte_len = fs::metadata(&path)?.len();
        if byte_len > FILE_READ_MAX_BYTES {
            anyhow::bail!("file is {byte_len} bytes; read limit is {FILE_READ_MAX_BYTES} bytes");
        }
        let file = fs::File::open(&path)?;
        let reader = BufReader::new(file);
        let start = offset.saturating_sub(1);
        let end = start.saturating_add(limit);
        let mut selected = Vec::new();
        let mut total_lines = Some(0usize);
        let mut truncated = false;
        for (index, line) in reader.lines().enumerate() {
            let line = line?;
            if index >= end {
                truncated = true;
                total_lines = None;
                break;
            }
            if index >= start {
                selected.push(line);
            }
            total_lines = Some(index + 1);
        }
        Ok(ReadFile {
            path,
            content: selected.join("\n"),
            byte_len,
            total_lines,
            truncated,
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
        let _cross_process_guard = CrossProcessFileLock::acquire(&path)?;
        let pre_snapshot = self.pre_snapshot_bytes(&path)?;
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
            self.ensure_parent_inside_after_creation(
                parent,
                self.write_absolute_paths && PathBuf::from(&args.path).is_absolute(),
            )?;
        }
        atomic_write(&path, args.content.as_bytes())?;
        self.record_file_snapshot(
            SnapshotTool::WriteFile,
            &path,
            pre_snapshot.as_deref(),
            Some(args.content.as_bytes()),
        );
        Ok(ToolResult {
            tool_name: tool_name::WRITE.to_string(),
            success: true,
            content: format!("wrote {} bytes", args.content.len()),
            metadata: json!({(meta::PATH): path, (meta::BYTES): args.content.len()}),
            display: ToolResultDisplay::default(),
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
        let path = self.resolve_existing_path(
            &args.path,
            ExistingPathPolicy::edit(self.edit_absolute_paths),
        )?;
        let lock = self.file_lock(&path)?;
        let _guard = lock
            .lock()
            .map_err(|_| anyhow::anyhow!("file mutation lock poisoned for '{}'", path.display()))?;
        let _cross_process_guard = CrossProcessFileLock::acquire(&path)?;
        let target_bytes = fs::metadata(&path)?.len();
        if target_bytes > FILE_EDIT_TARGET_MAX_BYTES {
            anyhow::bail!(
                "edit target is {target_bytes} bytes; limit is {FILE_EDIT_TARGET_MAX_BYTES} bytes"
            );
        }
        let original = fs::read_to_string(&path)?;
        let pre_snapshot = self
            .snapshot_eligible(&path)
            .then(|| original.as_bytes().to_vec());
        let missing_edits = args
            .edits
            .iter()
            .enumerate()
            .filter(|(_, edit)| !edit.old_text.is_empty() && !original.contains(&edit.old_text))
            .map(|(index, edit)| (index, edit.old_text.as_str()))
            .collect::<Vec<_>>();
        if !missing_edits.is_empty() {
            let details = missing_edits
                .iter()
                .map(|(index, old_text)| {
                    format!(
                        "edit {index}: \"{}\"",
                        truncate_old_text_preview(old_text, 80)
                    )
                })
                .collect::<Vec<_>>()
                .join("; ");
            anyhow::bail!(
                "{} edit(s) old_text not found: {details}",
                missing_edits.len()
            );
        }
        let mut ranges = Vec::new();
        for (index, edit) in args.edits.iter().enumerate() {
            if edit.old_text.is_empty() {
                anyhow::bail!("edit {index} old_text must not be empty");
            }
            let matches = original.match_indices(&edit.old_text).collect::<Vec<_>>();
            if !args.allow_multiple_matches && matches.len() > 1 {
                anyhow::bail!(
                    "edit {index} old_text is ambiguous ({} matches)",
                    matches.len()
                );
            }
            let selected_matches = if args.allow_multiple_matches {
                matches.as_slice()
            } else {
                &matches[..1]
            };
            for (start, _) in selected_matches {
                let start = *start;
                let end = start + edit.old_text.len();
                ranges.push((start, end, index));
            }
        }
        let replacement_count = ranges.len();
        ranges.sort_by_key(|range| range.0);
        for pair in ranges.windows(2) {
            if pair[0].1 > pair[1].0 {
                anyhow::bail!("edits {} and {} overlap", pair[0].2, pair[1].2);
            }
        }
        let mut next = String::with_capacity(original.len());
        let mut cursor = 0;
        let mut applied_edits = Vec::new();
        for (start, end, index) in ranges {
            next.push_str(&original[cursor..start]);
            let new_start = next.len();
            next.push_str(&args.edits[index].new_text);
            let new_end = next.len();
            applied_edits.push(AppliedEdit {
                old_start: start,
                old_end: end,
                new_start,
                new_end,
            });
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
        let edit_diff = edit_unified_diff(&path, &original, &next, &applied_edits);
        atomic_write(&path, next.as_bytes())?;
        self.record_file_snapshot(
            SnapshotTool::Edit,
            &path,
            pre_snapshot.as_deref(),
            Some(next.as_bytes()),
        );
        Ok(ToolResult {
            tool_name: tool_name::EDIT.to_string(),
            success: true,
            content: edit_success_content(args.edits.len(), replacement_count),
            metadata: json!({(meta::PATH): path, (meta::EDITS): args.edits.len(), (meta::REPLACEMENTS): replacement_count}),
            display: ToolResultDisplay {
                edit_diff: Some(edit_diff),
            },
        })
    }
    fn snapshot_eligible(&self, path: &Path) -> bool {
        let Some(context) = self.checkpoint_context() else {
            return false;
        };
        matches!(
            classify_snapshot_eligibility(path, &self.cwd_canonical, &context.paths),
            SnapshotEligibility::Eligible
        )
    }

    fn pre_snapshot_bytes(&self, path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
        if !path.exists() || !self.snapshot_eligible(path) {
            return Ok(None);
        }
        Ok(Some(fs::read(path)?))
    }

    fn record_file_snapshot(
        &self,
        tool: SnapshotTool,
        path: &Path,
        pre: Option<&[u8]>,
        post: Option<&[u8]>,
    ) {
        let Some(context) = self.checkpoint_context() else {
            return;
        };
        if let Err(error) =
            capture_file_snapshot(&context, &self.cwd_canonical, tool, path, pre, post)
        {
            eprintln!(
                "warning: checkpoint snapshot failed: {}",
                crate::output::redact_sensitive_text(&error.to_string())
            );
        }
    }
}

#[derive(Debug, Clone)]
struct ReadFile {
    path: PathBuf,
    content: String,
    byte_len: u64,
    total_lines: Option<usize>,
    truncated: bool,
}

fn append_multi_read_section(output: &mut String, requested_path: &str, body: &str) -> bool {
    let separator = if output.is_empty() { "" } else { "\n\n" };
    let section = format!("{separator}--- FILE: {requested_path} ---\n{body}");
    if output.len() + section.len() <= FILE_READ_MAX_BYTES as usize {
        output.push_str(&section);
        return true;
    }

    let notice = format!(
        "{separator}--- FILE: {requested_path} ---\nERROR: aggregate read output limit is {FILE_READ_MAX_BYTES} bytes; this file and remaining files were omitted"
    );
    append_notice_with_cap(output, &notice);
    false
}

fn append_notice_with_cap(output: &mut String, notice: &str) {
    let capacity = FILE_READ_MAX_BYTES as usize;
    let remaining = capacity.saturating_sub(output.len());
    if remaining == 0 {
        return;
    }
    if notice.len() <= remaining {
        output.push_str(notice);
        return;
    }
    let mut end = remaining;
    while end > 0 && !notice.is_char_boundary(end) {
        end -= 1;
    }
    output.push_str(&notice[..end]);
}

fn truncate_old_text_preview(text: &str, max_chars: usize) -> String {
    text.chars().take(max_chars).collect()
}

fn edit_success_content(edit_count: usize, replacement_count: usize) -> String {
    if edit_count == replacement_count {
        return format!("applied {edit_count} edits");
    }
    let edit_unit = if edit_count == 1 { "edit" } else { "edits" };
    format!("applied {replacement_count} replacements across {edit_count} {edit_unit}")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct AppliedEdit {
    old_start: usize,
    old_end: usize,
    new_start: usize,
    new_end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct DiffRegion {
    old_start: usize,
    old_end: usize,
    new_start: usize,
    new_end: usize,
}

fn edit_unified_diff(path: &Path, original: &str, next: &str, edits: &[AppliedEdit]) -> String {
    const CONTEXT_LINES: usize = 3;
    let old_lines = diff_lines(original);
    let new_lines = diff_lines(next);
    let mut regions = edits
        .iter()
        .map(|edit| diff_region_for_edit(original, next, edit, old_lines.len(), new_lines.len()))
        .collect::<Vec<_>>();
    coalesce_diff_regions(&mut regions);

    let mut hunks: Vec<DiffRegion> = Vec::new();
    for region in regions.iter().copied() {
        let window = DiffRegion {
            old_start: region.old_start.saturating_sub(CONTEXT_LINES),
            old_end: (region.old_end + CONTEXT_LINES).min(old_lines.len()),
            new_start: region.new_start.saturating_sub(CONTEXT_LINES),
            new_end: (region.new_end + CONTEXT_LINES).min(new_lines.len()),
        };
        if let Some(previous) = hunks.last_mut()
            && (window.old_start <= previous.old_end || window.new_start <= previous.new_end)
        {
            previous.old_end = previous.old_end.max(window.old_end);
            previous.new_end = previous.new_end.max(window.new_end);
            continue;
        }
        hunks.push(window);
    }

    let display_path = path.display();
    let mut output = format!(
        "diff --git a/{display_path} b/{display_path}\n--- a/{display_path}\n+++ b/{display_path}"
    );
    for hunk in hunks {
        output.push('\n');
        output.push_str(&format!(
            "@@ -{},{} +{},{} @@",
            hunk.old_start + 1,
            hunk.old_end.saturating_sub(hunk.old_start),
            hunk.new_start + 1,
            hunk.new_end.saturating_sub(hunk.new_start)
        ));
        let changed = regions
            .iter()
            .copied()
            .filter(|region| region.old_start < hunk.old_end && region.old_end > hunk.old_start)
            .collect::<Vec<_>>();
        let mut old_cursor = hunk.old_start;
        for region in changed {
            for line in &old_lines[old_cursor..region.old_start] {
                output.push('\n');
                output.push(' ');
                output.push_str(line);
            }
            for line in &old_lines[region.old_start..region.old_end] {
                output.push('\n');
                output.push('-');
                output.push_str(line);
            }
            for line in &new_lines[region.new_start..region.new_end] {
                output.push('\n');
                output.push('+');
                output.push_str(line);
            }
            old_cursor = region.old_end;
        }
        for line in &old_lines[old_cursor..hunk.old_end] {
            output.push('\n');
            output.push(' ');
            output.push_str(line);
        }
    }
    output
}

fn coalesce_diff_regions(regions: &mut Vec<DiffRegion>) {
    regions.sort_by_key(|region| (region.old_start, region.new_start));
    let mut merged: Vec<DiffRegion> = Vec::with_capacity(regions.len());
    for region in regions.drain(..) {
        if let Some(previous) = merged.last_mut()
            && (region.old_start <= previous.old_end || region.new_start <= previous.new_end)
        {
            previous.old_end = previous.old_end.max(region.old_end);
            previous.new_end = previous.new_end.max(region.new_end);
            continue;
        }
        merged.push(region);
    }
    *regions = merged;
}
fn diff_region_for_edit(
    original: &str,
    next: &str,
    edit: &AppliedEdit,
    old_line_count: usize,
    new_line_count: usize,
) -> DiffRegion {
    let old_start = line_index_at_byte(original, edit.old_start);
    let old_end = line_exclusive_at_byte(original, edit.old_end, old_line_count);
    let new_start = line_index_at_byte(next, edit.new_start);
    let mut new_end = line_exclusive_at_byte(next, edit.new_end, new_line_count);
    if edit.new_start == edit.new_end
        && !deletion_removed_complete_lines(original, edit.old_start, edit.old_end)
        && new_start < new_line_count
    {
        new_end = (new_start + 1).min(new_line_count);
    }
    DiffRegion {
        old_start,
        old_end,
        new_start,
        new_end,
    }
}

fn deletion_removed_complete_lines(original: &str, old_start: usize, old_end: usize) -> bool {
    is_line_start(original, old_start)
        && (old_end == original.len() || original[..old_end].ends_with('\n'))
}

fn is_line_start(text: &str, byte: usize) -> bool {
    byte == 0 || text[..byte].ends_with('\n')
}

fn diff_lines(text: &str) -> Vec<String> {
    if text.is_empty() {
        return Vec::new();
    }
    text.split_inclusive('\n')
        .map(|line| {
            let line = line.strip_suffix('\n').unwrap_or(line);
            line.strip_suffix('\r').unwrap_or(line).to_string()
        })
        .collect()
}

fn line_index_at_byte(text: &str, byte: usize) -> usize {
    text[..byte].bytes().filter(|byte| *byte == b'\n').count()
}

fn line_exclusive_at_byte(text: &str, byte: usize, total_lines: usize) -> usize {
    if byte == 0 {
        return 0;
    }
    let before = &text[..byte];
    let newlines = before.bytes().filter(|byte| *byte == b'\n').count();
    let exclusive = if before.ends_with('\n') {
        newlines
    } else {
        newlines + 1
    };
    exclusive.min(total_lines)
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        checkpoints::{CheckpointStore, SnapshotContext},
        config::McPaths,
        tools::args::{TextEdit, WriteArgs},
    };
    use std::{path::Path, thread, time::Duration};

    fn runtime_with_checkpoints(dir: &Path, mc_root: &Path) -> ToolRuntime {
        let runtime = ToolRuntime::new(dir).expect("runtime");
        let paths = McPaths::from_root(mc_root.to_path_buf());
        runtime
            .set_checkpoint_context(Some(SnapshotContext {
                store: CheckpointStore::from_paths(&paths),
                paths,
                session_id: "session".to_string(),
                user_turn: 1,
            }))
            .unwrap();
        runtime
    }

    #[test]
    fn write_file_records_snapshot_for_existing_file() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mc = tempfile::tempdir().expect("mc");
        fs::write(dir.path().join("file.txt"), "old").unwrap();
        let runtime = runtime_with_checkpoints(dir.path(), mc.path());

        runtime
            .write_file(WriteArgs {
                path: "file.txt".to_string(),
                content: "new".to_string(),
            })
            .unwrap();

        let store = runtime.checkpoint_context().unwrap().store;
        let records = store.read_records("session").records;
        assert_eq!(records.len(), 1);
        assert!(records[0].event.pre.is_some());
        assert!(records[0].event.post.is_some());
    }

    #[test]
    fn write_file_records_created_file_snapshot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mc = tempfile::tempdir().expect("mc");
        let runtime = runtime_with_checkpoints(dir.path(), mc.path());

        runtime
            .write_file(WriteArgs {
                path: "file.txt".to_string(),
                content: "new".to_string(),
            })
            .unwrap();

        let records = runtime
            .checkpoint_context()
            .unwrap()
            .store
            .read_records("session")
            .records;
        assert_eq!(records.len(), 1);
        assert!(records[0].event.pre.is_none());
        assert!(records[0].event.post.is_some());
    }

    #[test]
    fn write_file_does_not_snapshot_auth_json() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mc = tempfile::tempdir().expect("mc");
        let runtime = runtime_with_checkpoints(dir.path(), dir.path());

        runtime
            .write_file(WriteArgs {
                path: "auth.json".to_string(),
                content: "topsecret-marker".to_string(),
            })
            .unwrap();

        let records = runtime
            .checkpoint_context()
            .unwrap()
            .store
            .read_records("session")
            .records;
        assert_eq!(records.len(), 1);
        assert!(records[0].event.pre.is_none());
        assert!(records[0].event.post.is_none());
        assert!(
            !fs::read_to_string(
                runtime
                    .checkpoint_context()
                    .unwrap()
                    .paths
                    .checkpoints
                    .join("ledgers/session.jsonl")
            )
            .unwrap()
            .contains("topsecret-marker")
        );
        drop(mc);
    }

    #[test]
    fn edit_records_pre_and_post_snapshot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mc = tempfile::tempdir().expect("mc");
        fs::write(dir.path().join("file.txt"), "old").unwrap();
        let runtime = runtime_with_checkpoints(dir.path(), mc.path());

        runtime
            .edit(EditArgs {
                path: "file.txt".to_string(),
                allow_multiple_matches: false,
                edits: vec![TextEdit {
                    old_text: "old".to_string(),
                    new_text: "new".to_string(),
                }],
            })
            .unwrap();

        let records = runtime
            .checkpoint_context()
            .unwrap()
            .store
            .read_records("session")
            .records;
        assert_eq!(records.len(), 1);
        assert!(records[0].event.pre.is_some());
        assert!(records[0].event.post.is_some());
    }

    #[test]
    fn failed_edit_does_not_record_snapshot() {
        let dir = tempfile::tempdir().expect("tempdir");
        let mc = tempfile::tempdir().expect("mc");
        fs::write(dir.path().join("file.txt"), "old").unwrap();
        let runtime = runtime_with_checkpoints(dir.path(), mc.path());

        assert!(
            runtime
                .edit(EditArgs {
                    path: "file.txt".to_string(),
                    allow_multiple_matches: false,
                    edits: vec![TextEdit {
                        old_text: "missing".to_string(),
                        new_text: "new".to_string(),
                    }],
                })
                .is_err()
        );

        assert!(
            runtime
                .checkpoint_context()
                .unwrap()
                .store
                .read_records("session")
                .records
                .is_empty()
        );
    }

    #[test]
    fn write_waits_for_cross_process_file_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("file.txt");
        let held_lock = CrossProcessFileLock::acquire(&path).expect("hold lock");
        let runtime = ToolRuntime::new(dir.path()).expect("runtime");

        let writer = thread::spawn(move || {
            runtime.write_file(WriteArgs {
                path: "file.txt".to_string(),
                content: "new".to_string(),
            })
        });

        thread::sleep(Duration::from_millis(100));
        assert!(
            !path.exists(),
            "write ran while cross-process lock was held"
        );
        drop(held_lock);

        writer
            .join()
            .expect("writer thread")
            .expect("write succeeds");
        assert_eq!(fs::read_to_string(&path).expect("read written file"), "new");
    }

    #[test]
    fn edit_waits_for_cross_process_file_lock() {
        let dir = tempfile::tempdir().expect("tempdir");
        let path = dir.path().join("file.txt");
        fs::write(&path, "old").expect("write original");
        let held_lock = CrossProcessFileLock::acquire(&path).expect("hold lock");
        let runtime = ToolRuntime::new(dir.path()).expect("runtime");

        let editor = thread::spawn(move || {
            runtime.edit(EditArgs {
                path: "file.txt".to_string(),
                allow_multiple_matches: false,
                edits: vec![TextEdit {
                    old_text: "old".to_string(),
                    new_text: "new".to_string(),
                }],
            })
        });

        thread::sleep(Duration::from_millis(100));
        assert_eq!(
            fs::read_to_string(&path).expect("read unchanged file"),
            "old",
            "edit ran while cross-process lock was held"
        );
        drop(held_lock);

        editor
            .join()
            .expect("editor thread")
            .expect("edit succeeds");
        assert_eq!(fs::read_to_string(&path).expect("read edited file"), "new");
    }
}
