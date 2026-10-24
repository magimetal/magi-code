use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{
        FILE_READ_DEFAULT_LINES, FILE_READ_MAX_BYTES, FILE_READ_MAX_FILES, FILE_WRITE_MAX_BYTES,
        ReadArgs, WriteArgs,
    },
    contract::{metadata_key as meta, tool_name},
    hash_edit::{
        format::{compute_file_hash, format_hashline_header},
        normalize::normalize_for_snapshot_storage,
    },
    read_selector::{LineSelector, ReadSelector, split_selector_suffix},
    skill_provenance::{SkillReadProvenance, digest_hex},
};
use crate::{
    cancellation::AgentCancellation,
    checkpoints::{
        SnapshotEligibility, SnapshotTool, capture_file_snapshot, classify_snapshot_eligibility,
    },
    persistence::{
        CrossProcessFileLock, atomic_write, open_regular_file, read_regular_file_bounded,
    },
    support::path::lexical_normalize,
};
use serde_json::{Map, Value, json};
use std::{
    fmt::Write as _,
    fs,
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

    pub(super) fn hash_edit(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.hash_edit.absolute_paths",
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

    pub(super) fn ast_grep(allow_absolute_paths: bool) -> Self {
        Self {
            allow_absolute_paths,
            setting_name: "tools.ast_grep.absolute_paths",
        }
    }
}

pub(super) fn resolve_existing_path_with_policy(
    cwd: &Path,
    cwd_canonical: &Path,
    path: &str,
    policy: ExistingPathPolicy,
) -> anyhow::Result<PathBuf> {
    let user_path = PathBuf::from(path);
    let is_absolute = user_path.is_absolute();
    let candidate = if is_absolute {
        user_path
    } else {
        cwd.join(user_path)
    };
    let canonical = candidate.canonicalize()?;
    if (!is_absolute || !policy.allow_absolute_paths) && !canonical.starts_with(cwd_canonical) {
        anyhow::bail!(
            "path '{}' escapes cwd '{}' ({} does not allow this path)",
            canonical.display(),
            cwd_canonical.display(),
            policy.setting_name
        );
    }
    Ok(canonical)
}

impl ToolRuntime {
    pub(super) fn resolve_existing_path(
        &self,
        path: &str,
        policy: ExistingPathPolicy,
    ) -> anyhow::Result<PathBuf> {
        resolve_existing_path_with_policy(&self.cwd, &self.cwd_canonical, path, policy)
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
                "path '{}' escapes cwd '{}' ({} does not allow this path)",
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

    pub(super) fn read(
        &self,
        args: ReadArgs,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ToolResult> {
        if !args.is_multi_file() {
            let requested_path = args
                .requested_paths()
                .first()
                .ok_or_else(|| anyhow::anyhow!("read requires paths"))?;
            let mut resource = self.read_one_resource(requested_path, cancellation)?;
            let delivered_bytes = resource.content.len();
            self.register_read_snapshot(&mut resource, delivered_bytes)?;
            let mut metadata = resource.metadata;
            if let Some(provenance) = resource.provenance {
                metadata.insert("skill_reads".to_string(), json!([provenance]));
            }
            metadata.insert(meta::BYTE_LIMIT.to_string(), json!(FILE_READ_MAX_BYTES));
            metadata.insert(
                "structured_result".to_string(),
                json!({
                    "files": [{
                        "path": requested_path, "text": resource.content,
                        "success": true,
                        "complete": !resource.truncated,
                        "request_complete": resource.request_complete,
                    }],
                    "complete": !resource.truncated,
                    "request_complete": resource.request_complete,
                    "outcome": if resource.request_complete { "complete" } else { "partial" },
                }),
            );
            return Ok(ToolResult {
                tool_name: tool_name::READ.to_string(),
                success: true,
                content: resource.content,
                metadata: Value::Object(metadata),
                display: ToolResultDisplay::default(),
            });
        }

        let requested_paths = args.requested_paths();
        let mut output = String::new();
        let mut summaries = Vec::with_capacity(requested_paths.len());
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        let mut omitted = 0usize;
        let mut truncated = false;
        let mut aggregate_truncated = false;
        let mut skill_reads = Vec::new();
        let mut files = Vec::new();

        for (index, requested_path) in requested_paths.iter().enumerate() {
            match self.read_one_resource(requested_path, cancellation) {
                Ok(mut resource) => {
                    let appended = append_multi_read_section(
                        &mut output,
                        requested_path,
                        &resource.content,
                        index + 1 < requested_paths.len(),
                    );
                    match appended {
                        MultiReadAppend::Complete => {
                            let delivered_bytes = resource.content.len();
                            self.register_read_snapshot(&mut resource, delivered_bytes)?;
                        }
                        MultiReadAppend::Truncated { body_bytes } => {
                            self.register_read_snapshot(&mut resource, body_bytes)?;
                        }
                        MultiReadAppend::Omitted => {}
                    }
                    let body = resource.content;
                    let provenance = resource.provenance;
                    let mut summary = resource.metadata;
                    summary.insert("requested_path".to_string(), json!(requested_path));
                    match appended {
                        MultiReadAppend::Complete => {
                            files.push(json!({"path": requested_path, "text": body,
                                "success": true, "complete": !resource.truncated,
                                "request_complete": resource.request_complete}));
                            succeeded += 1;
                            truncated |= resource.truncated;
                            summary.insert("success".to_string(), json!(true));
                            summaries.push(Value::Object(summary));
                            if let Some(mut provenance) = provenance {
                                provenance.start = output.len() - body.len();
                                provenance.end = output.len();
                                provenance.sha256 = digest_hex(
                                    &output.as_bytes()[provenance.start..provenance.end],
                                );
                                skill_reads.push(provenance);
                            }
                        }
                        MultiReadAppend::Truncated { body_bytes } => {
                            files.push(json!({"path": requested_path, "text": &body[..body_bytes],
                                "success": true, "complete": false, "request_complete": false,
                                "error": "aggregate read output limit exceeded"}));
                            succeeded += 1;
                            omitted = requested_paths.len() - index - 1;
                            aggregate_truncated = true;
                            truncated = true;
                            summary.insert("success".to_string(), json!(true));
                            summary.insert("truncated".to_string(), json!(true));
                            summary.insert("request_complete".to_string(), json!(false));
                            summaries.push(Value::Object(summary));
                            summaries.extend(requested_paths[index + 1..].iter().map(|path| {
                                json!({
                                    "requested_path": path,
                                    "success": false,
                                    "omitted": true,
                                    "error": "aggregate read output limit exceeded",
                                })
                            }));
                            break;
                        }
                        MultiReadAppend::Omitted => {
                            files.push(
                                json!({"path": requested_path, "text": "", "success": false,
                                "omitted": true, "complete": false, "request_complete": false,
                                "error": "aggregate read output limit exceeded"}),
                            );
                            aggregate_truncated = true;
                            truncated = true;
                            omitted = requested_paths.len() - index;
                            summary.insert("success".to_string(), json!(false));
                            summary.insert("omitted".to_string(), json!(true));
                            summary.insert("request_complete".to_string(), json!(false));
                            summary.insert(
                                "error".to_string(),
                                json!("aggregate read output limit exceeded"),
                            );
                            summaries.push(Value::Object(summary));
                            summaries.extend(requested_paths[index + 1..].iter().map(|path| {
                                json!({
                                    "requested_path": path,
                                    "success": false,
                                    "omitted": true,
                                    "error": "aggregate read output limit exceeded",
                                })
                            }));
                            break;
                        }
                    }
                }
                Err(error) => {
                    failed += 1;
                    files.push(json!({"path": requested_path, "text": "", "success": false,
                        "complete": false, "request_complete": false, "error": error.to_string()}));
                    summaries.push(json!({
                        "requested_path": requested_path,
                        "success": false,
                        "error": error.to_string(),
                    }));
                    let error_text = format!("ERROR: {error}");
                    if append_multi_read_section(
                        &mut output,
                        requested_path,
                        &error_text,
                        index + 1 < requested_paths.len(),
                    ) != MultiReadAppend::Complete
                    {
                        aggregate_truncated = true;
                        truncated = true;
                        omitted = requested_paths.len().saturating_sub(index + 1);
                        summaries.extend(requested_paths[index + 1..].iter().map(|path| {
                            json!({
                                "requested_path": path,
                                "success": false,
                                "omitted": true,
                                "error": "aggregate read output limit exceeded",
                            })
                        }));
                        break;
                    }
                }
            }
        }

        files.extend(requested_paths[files.len()..].iter().map(|path| {
            json!({"path": path, "text": "", "success": false, "omitted": true,
                "complete": false, "request_complete": false,
                "error": "aggregate read output limit exceeded"})
        }));

        let request_complete = files.iter().all(|file| file["request_complete"] == true);
        let outcome = if succeeded == 0 {
            "failed"
        } else if request_complete {
            "complete"
        } else {
            "partial"
        };

        if failed > 0 || truncated || aggregate_truncated || skill_reads.len() > 8 {
            skill_reads.clear();
        }
        Ok(ToolResult {
            tool_name: tool_name::READ.to_string(),
            success: succeeded > 0,
            content: output,
            metadata: json!({
                (meta::PATHS): requested_paths,
                (meta::FILES): requested_paths.len(),
                (meta::SUCCEEDED): succeeded,
                (meta::FAILED): failed,
                "omitted": omitted,
                (meta::BYTE_LIMIT): FILE_READ_MAX_BYTES,
                "file_limit": FILE_READ_MAX_FILES,
                (meta::TRUNCATED): truncated,
                "aggregate_truncated": aggregate_truncated,
                "results": summaries,
                "skill_reads": skill_reads,
                "structured_result": {
                    "files": files,
                    "complete": failed == 0 && !truncated && !aggregate_truncated,
                    "request_complete": request_complete,
                    "outcome": outcome,
                },
            }),
            display: ToolResultDisplay::default(),
        })
    }

    fn register_read_snapshot(
        &self,
        resource: &mut ReadResourceOutput,
        delivered_bytes: usize,
    ) -> anyhow::Result<()> {
        let Some((path, text, mut seen_lines)) = resource.snapshot.take() else {
            return Ok(());
        };
        // An aggregate cap can cut through a line. Only complete returned anchors count.
        let mut end = resource.content.split('\n').next().map_or(0, str::len);
        let delivered_lines = resource
            .content
            .split('\n')
            .skip(1)
            .take_while(|line| {
                end += 1 + line.len();
                end <= delivered_bytes
            })
            .count();
        seen_lines.truncate(delivered_lines);
        let tag = self
            .hashline_snapshots
            .lock()
            .map_err(|_| anyhow::anyhow!("hashline snapshot store mutex poisoned"))?
            .record(path, text, seen_lines.clone());
        resource
            .metadata
            .insert("hashline_tag".to_string(), json!(tag));
        resource
            .metadata
            .insert("hashline_seen_lines".to_string(), json!(seen_lines));
        Ok(())
    }

    fn read_one_resource(
        &self,
        requested: &str,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<ReadResourceOutput> {
        cancellation.check()?;
        let (target, selector) = self.split_read_target(requested)?;
        if selector.raw
            && let Some(lines) = selector.lines
            && !target.contains("://")
        {
            let path = self.resolve_existing_for_read(target)?;
            let file = open_regular_file(&path, false)?;
            let bytes = file.metadata()?.len();
            if bytes > FILE_READ_MAX_BYTES {
                let excerpt = super::read_stream::read_raw_excerpt(file, lines, cancellation)?;
                let mut content = excerpt.text;
                if content.ends_with('\n') {
                    content.pop();
                }
                if !excerpt.request_complete {
                    let reason = if excerpt.output_limited {
                        "output byte limit reached"
                    } else {
                        "scan byte limit reached"
                    };
                    write!(
                        content,
                        "\n[READ INCOMPLETE: {reason}; requested range not fully delivered]"
                    )?;
                }
                let metadata = json!({
                    "path": path, "bytes": bytes, "source": target, "kind": "file",
                    "raw": true, "selector": selector.metadata(), "total_lines": null,
                    "truncated": true, "request_complete": excerpt.request_complete,
                    "output_limited": excerpt.output_limited,
                    "bytes_scanned": excerpt.bytes_scanned,
                    "scan_limit_bytes": super::read_stream::SCAN_MAX_BYTES,
                });
                return Ok(ReadResourceOutput {
                    content,
                    metadata: metadata.as_object().expect("read metadata object").clone(),
                    truncated: true,
                    request_complete: excerpt.request_complete,
                    provenance: None,
                    snapshot: None,
                });
            }
        }
        let mut text = self.resolve_read_text(target)?;
        let is_hashline_file = text.kind == "file" && !selector.raw;
        if is_hashline_file {
            let raw = std::mem::take(&mut text.content);
            text.content = normalize_for_snapshot_storage(&raw);
        }
        let mut hashline_seen_lines = None;
        let (content, total_lines, selector_truncated, output_limited) = if is_hashline_file {
            let selection = select_file_lines(&text.content, selector);
            let path = metadata_path(&text.metadata)?;
            let formatted = format_hashline_read(&path, &text.content, &selection)?;
            hashline_seen_lines = Some(formatted.seen_lines);
            (
                formatted.content,
                selection.total_lines,
                selection.truncated || formatted.truncated,
                formatted.truncated,
            )
        } else {
            let (content, total_lines, truncated) = selector.apply(&text.content);
            (content, total_lines, truncated, false)
        };
        let snapshot = if is_hashline_file {
            Some((
                metadata_path(&text.metadata)?,
                std::mem::take(&mut text.content),
                hashline_seen_lines.unwrap_or_default(),
            ))
        } else {
            None
        };
        text.metadata
            .insert(meta::TOTAL_LINES.to_string(), json!(total_lines));
        let truncated = text.truncated || selector_truncated;
        text.metadata
            .insert(meta::TRUNCATED.to_string(), json!(truncated));
        let request_complete = !text.truncated && !output_limited;
        text.metadata
            .insert("request_complete".to_string(), json!(request_complete));
        text.metadata
            .insert("output_limited".to_string(), json!(output_limited));
        text.metadata
            .insert("source".to_string(), json!(text.source.clone()));
        text.metadata
            .insert(meta::KIND.to_string(), json!(text.kind));
        let selector_metadata = selector.metadata();
        text.metadata
            .insert("selector".to_string(), selector_metadata.clone());
        text.metadata.insert("raw".to_string(), json!(selector.raw));
        let provenance = if truncated || content.is_empty() {
            text.metadata.remove("_skill_provenance");
            None
        } else {
            finalize_skill_provenance(
                &mut text.metadata,
                &text.source,
                &selector_metadata,
                selector.raw,
                &content,
            )
        };
        Ok(ReadResourceOutput {
            content,
            metadata: text.metadata,
            truncated,
            request_complete,
            provenance,
            snapshot,
        })
    }

    fn split_read_target<'a>(&self, requested: &'a str) -> anyhow::Result<(&'a str, ReadSelector)> {
        if requested.starts_with("http://") || requested.starts_with("https://") {
            return Ok((requested, ReadSelector::default()));
        }
        if requested.starts_with("skill://") {
            let split = split_selector_suffix(requested)?;
            if split.selector.lines.is_some() {
                anyhow::bail!(
                    "skill resources do not support line selectors; skills and references are always read in full"
                );
            }
            return Ok((split.target, split.selector));
        }
        if requested.contains("://") {
            let split = split_selector_suffix(requested)?;
            return Ok((split.target, split.selector));
        }
        if self.resolve_existing_for_read(requested).is_ok() {
            return Ok((requested, ReadSelector::default()));
        }
        let split = split_selector_suffix(requested)?;
        if split.selector.is_empty() {
            return Ok((requested, ReadSelector::default()));
        }
        Ok((split.target, split.selector))
    }

    fn resolve_read_text(&self, target: &str) -> anyhow::Result<ReadText> {
        if target.starts_with("http://") || target.starts_with("https://") {
            anyhow::bail!("read does not support HTTP(S) URLs; use web open with url instead");
        }
        if let Some(resource) = target.strip_prefix("skill://") {
            if resource.is_empty() {
                anyhow::bail!("skill:// resource requires a skill name");
            }
            let (name, reference) = resource
                .split_once('/')
                .map_or((resource, None), |(name, reference)| {
                    (name, Some(reference))
                });
            if name.is_empty() {
                anyhow::bail!("skill:// resource requires a skill name");
            }
            let result = if let Some(reference) = reference {
                self.load_skill_reference(name, reference)?
            } else {
                self.load_skill_markdown(name)?
            };
            let source = if let Some(reference) = result.reference.as_deref() {
                format!("skill://{name}/{reference}")
            } else {
                format!("skill://{name}")
            };
            return Ok(ReadText {
                source,
                kind: result.kind,
                content: result.content,
                metadata: result.metadata,
                truncated: false,
            });
        }
        if target.contains("://") {
            anyhow::bail!(
                "unsupported read resource scheme; only local files and skill:// are supported"
            );
        }
        self.read_file_text(target)
    }

    fn read_file_text(&self, requested_path: &str) -> anyhow::Result<ReadText> {
        let path = self.resolve_existing_for_read(requested_path)?;
        let file = open_regular_file(&path, false)?;
        let content = String::from_utf8(read_regular_file_bounded(&file, FILE_READ_MAX_BYTES)?)?;
        let byte_len = content.len();
        let mut metadata = Map::new();
        metadata.insert(meta::PATH.to_string(), json!(path));
        metadata.insert(meta::BYTES.to_string(), json!(byte_len));
        Ok(ReadText {
            source: requested_path.to_string(),
            kind: "file",
            content,
            metadata,
            truncated: false,
        })
    }

    pub(super) fn write_file_outcome(
        &self,
        args: WriteArgs,
        cancellation: &AgentCancellation,
    ) -> anyhow::Result<super::dispatch::FilesystemOutcome> {
        self.write_file_with(args, cancellation, atomic_write)
    }

    fn write_file_with(
        &self,
        args: WriteArgs,
        cancellation: &AgentCancellation,
        write: impl FnOnce(&Path, &[u8]) -> anyhow::Result<()>,
    ) -> anyhow::Result<super::dispatch::FilesystemOutcome> {
        cancellation.check()?;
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
        let prose_check = if let Some(protection) = &self.humanize_protection {
            let before = (|| -> anyhow::Result<String> {
                match crate::persistence::open_regular_file(&path, false) {
                    Ok(file) => Ok(String::from_utf8(
                        crate::persistence::read_regular_file_bounded(
                            &file,
                            FILE_WRITE_MAX_BYTES as u64,
                        )?,
                    )?),
                    Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(String::new()),
                    Err(error) => Err(error.into()),
                }
            })();
            Some(match before {
                Ok(before) => protection.check_changes([(
                    path.as_path(),
                    before.as_str(),
                    args.content.as_str(),
                )]),
                Err(error) => protection.unavailable(error),
            })
        } else {
            None
        };
        cancellation.check()?;
        if let Some(result) = prose_check
            .as_ref()
            .and_then(|check| check.blocked_result(tool_name::WRITE))
        {
            return Ok(super::dispatch::FilesystemOutcome {
                result,
                paths: Vec::new(),
            });
        }
        if let Some(parent) = path.parent() {
            cancellation.check()?;
            fs::create_dir_all(parent)?;
            self.ensure_parent_inside_after_creation(
                parent,
                self.write_absolute_paths && PathBuf::from(&args.path).is_absolute(),
            )?;
        }
        cancellation.check()?;
        match write(&path, args.content.as_bytes()) {
            Ok(()) => {}
            Err(error)
                if error
                    .downcast_ref::<crate::persistence::AtomicWriteCommittedButUndurable>()
                    .is_some() =>
            {
                self.record_file_snapshot(
                    SnapshotTool::WriteFile,
                    &path,
                    pre_snapshot.as_deref(),
                    Some(args.content.as_bytes()),
                );
                return Ok(super::dispatch::FilesystemOutcome {
                    result: ToolResult {
                        tool_name: tool_name::WRITE.to_string(),
                        success: false,
                        content: error.to_string(),
                        metadata: json!({
                            (meta::PATH): path,
                            (meta::BYTES): args.content.len(),
                            "outcome": "committed_but_undurable",
                        }),
                        display: ToolResultDisplay::default(),
                    },
                    paths: vec![path],
                });
            }
            Err(error) => return Err(error),
        }
        self.record_file_snapshot(
            SnapshotTool::WriteFile,
            &path,
            pre_snapshot.as_deref(),
            Some(args.content.as_bytes()),
        );
        let mut outcome = super::dispatch::FilesystemOutcome {
            result: ToolResult {
                tool_name: tool_name::WRITE.to_string(),
                success: true,
                content: format!("wrote {} bytes", args.content.len()),
                metadata: json!({(meta::PATH): path, (meta::BYTES): args.content.len()}),
                display: ToolResultDisplay::default(),
            },
            paths: vec![path],
        };
        if let Some(check) = prose_check {
            outcome.result.metadata["humanize_protection"] = check.metadata;
        }
        Ok(outcome)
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

    pub(super) fn pre_snapshot_bytes(&self, path: &Path) -> anyhow::Result<Option<Vec<u8>>> {
        if !path.exists() || !self.snapshot_eligible(path) {
            return Ok(None);
        }
        Ok(Some(fs::read(path)?))
    }

    pub(super) fn record_file_snapshot(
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
struct ReadText {
    source: String,
    kind: &'static str,
    content: String,
    metadata: Map<String, Value>,
    truncated: bool,
}

#[derive(Debug, Clone)]
struct ReadResourceOutput {
    content: String,
    metadata: Map<String, Value>,
    truncated: bool,
    request_complete: bool,
    provenance: Option<SkillReadProvenance>,
    snapshot: Option<(PathBuf, String, Vec<usize>)>,
}

#[derive(Debug)]
struct FileLineSelection {
    start: usize,
    end: usize,
    total_lines: Option<usize>,
    truncated: bool,
}

#[derive(Debug, Clone)]
struct FormattedHashlineRead {
    content: String,
    seen_lines: Vec<usize>,
    truncated: bool,
}

fn finalize_skill_provenance(
    metadata: &mut Map<String, Value>,
    source: &str,
    selector: &Value,
    raw: bool,
    selected: &str,
) -> Option<SkillReadProvenance> {
    let seed = metadata.remove("_skill_provenance")?;
    if source.len() > 1024 || source.chars().any(char::is_control) {
        return None;
    }
    let identity_material = json!({
        "version": 1,
        "access_policy_version": seed.get("access_policy_version")?,
        "descriptor_path_sha256": seed.get("descriptor_path_sha256")?,
        "snapshot_sha256": seed.get("snapshot_sha256")?,
        "skill": seed.get("skill")?,
        "reference": seed.get("reference")?,
        "selector": selector,
        "raw": raw,
    });
    let encoded = serde_json::to_vec(&identity_material).ok()?;
    Some(SkillReadProvenance {
        version: 1,
        identity: digest_hex(&encoded),
        source: source.to_string(),
        start: 0,
        end: selected.len(),
        sha256: digest_hex(selected.as_bytes()),
    })
}

fn metadata_path(metadata: &Map<String, Value>) -> anyhow::Result<PathBuf> {
    let value = metadata
        .get(meta::PATH)
        .ok_or_else(|| anyhow::anyhow!("file read metadata missing path"))?;
    let path = serde_json::from_value::<PathBuf>(value.clone())?;
    Ok(path)
}

fn select_file_lines(normalized_text: &str, selector: ReadSelector) -> FileLineSelection {
    let total = count_lines_lossless(normalized_text);
    let (start, end_limit) = match selector.lines {
        Some(LineSelector::Single(line)) => (line.saturating_sub(1), line),
        Some(LineSelector::Range { start, end }) => (start.saturating_sub(1), end),
        Some(LineSelector::FromStart { end }) => (0, end),
        Some(LineSelector::FromLine { start }) => (start.saturating_sub(1), total),
        Some(LineSelector::Count { start, count }) => {
            let zero = start.saturating_sub(1);
            (zero, zero.saturating_add(count))
        }
        None => (0, FILE_READ_DEFAULT_LINES),
    };
    let end = end_limit.min(total);
    let truncated = end < total || (start > 0 && total > 0);
    let total_lines = if selector.lines.is_some() || !truncated {
        Some(total)
    } else {
        None
    };
    FileLineSelection {
        start,
        end,
        total_lines,
        truncated,
    }
}

fn format_hashline_read(
    path: &Path,
    normalized_text: &str,
    selection: &FileLineSelection,
) -> anyhow::Result<FormattedHashlineRead> {
    let tag = compute_file_hash(normalized_text);
    let path_text = path.to_string_lossy();
    let header = format_hashline_header(&path_text, &tag);
    let capacity = FILE_READ_MAX_BYTES as usize;
    if header.len() > capacity {
        anyhow::bail!("hashline read header exceeds {FILE_READ_MAX_BYTES} byte output limit");
    }

    let mut content = header;
    let mut seen_lines = Vec::new();
    let mut truncated = false;
    for (index, line) in normalized_text.split_inclusive('\n').enumerate() {
        if index < selection.start {
            continue;
        }
        if index >= selection.end {
            break;
        }
        let line = line.strip_suffix('\n').unwrap_or(line);
        let line_number = index + 1;
        let addition_len = 1 + decimal_digits(line_number) + 1 + line.len();
        if content.len().saturating_add(addition_len) > capacity {
            truncated = true;
            break;
        }
        write!(&mut content, "\n{line_number}:{line}")
            .map_err(|_| anyhow::anyhow!("failed to format hashline read"))?;
        seen_lines.push(line_number);
    }
    Ok(FormattedHashlineRead {
        content,
        seen_lines,
        truncated,
    })
}

fn decimal_digits(mut value: usize) -> usize {
    let mut digits = 1;
    while value >= 10 {
        value /= 10;
        digits += 1;
    }
    digits
}

fn count_lines_lossless(text: &str) -> usize {
    text.split_inclusive('\n').count()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum MultiReadAppend {
    Complete,
    Truncated { body_bytes: usize },
    Omitted,
}

fn append_multi_read_section(
    output: &mut String,
    requested_path: &str,
    body: &str,
    has_remaining_resources: bool,
) -> MultiReadAppend {
    let separator = if output.is_empty() { "" } else { "\n\n" };
    let section = format!("{separator}--- FILE: {requested_path} ---\n{body}");
    let capacity = FILE_READ_MAX_BYTES as usize;
    let reserved_notice_bytes = if has_remaining_resources {
        aggregate_truncation_notice(true)
            .len()
            .max(aggregate_omission_notice(true).len())
    } else {
        0
    };
    if output.len() + section.len() + reserved_notice_bytes <= capacity {
        output.push_str(&section);
        return MultiReadAppend::Complete;
    }

    if has_remaining_resources {
        let notice = aggregate_truncation_notice(true);
        let available = capacity
            .saturating_sub(output.len())
            .saturating_sub(notice.len());
        let header_len = separator.len() + "--- FILE:  ---\n".len() + requested_path.len();
        if available > header_len {
            let before = output.len();
            append_prefix_at_char_boundary(output, &section, available);
            let body_bytes = output.len() - before - header_len;
            append_aggregate_notice(output, &notice);
            return MultiReadAppend::Truncated { body_bytes };
        }
    }

    let notice = aggregate_omission_notice(!output.is_empty());
    append_aggregate_notice(output, &notice);
    MultiReadAppend::Omitted
}

fn aggregate_omission_notice(has_output: bool) -> String {
    let separator = if has_output { "\n\n" } else { "" };
    format!(
        "{separator}--- READ OMITTED ---\nERROR: aggregate read output limit is {FILE_READ_MAX_BYTES} bytes; this resource and remaining resources were omitted"
    )
}

fn aggregate_truncation_notice(has_output: bool) -> String {
    let separator = if has_output { "\n\n" } else { "" };
    format!(
        "{separator}--- READ TRUNCATED ---\nERROR: aggregate read output limit is {FILE_READ_MAX_BYTES} bytes; this resource was truncated and remaining resources were omitted"
    )
}

fn append_prefix_at_char_boundary(output: &mut String, text: &str, max_bytes: usize) {
    let mut end = max_bytes.min(text.len());
    while end > 0 && !text.is_char_boundary(end) {
        end -= 1;
    }
    output.push_str(&text[..end]);
}

fn append_aggregate_notice(output: &mut String, notice: &str) {
    let capacity = FILE_READ_MAX_BYTES as usize;
    if output.len() + notice.len() > capacity {
        output.clear();
        output.push_str("ERROR: requested resources were omitted");
        return;
    }
    output.push_str(notice);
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
