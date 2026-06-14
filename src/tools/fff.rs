use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{
        FFFIND_DEFAULT_LIMIT, FFFIND_DEFAULT_WAIT_MS, FFGREP_OUTPUT_MAX_BYTES, FffindArgs,
        FffindKindArg,
    },
    contract::{metadata_key as meta, tool_name},
};
use fff_search::{
    FFFMode, FilePicker, FilePickerOptions, FuzzySearchOptions, MixedItemRef, PaginationArgs,
    QueryParser, SharedFilePicker, SharedFrecency,
};
use fff_search::{GrepMode, GrepSearchOptions, grep::parse_grep_query};
use serde_json::json;
use std::collections::HashSet;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::Duration,
};

const FFF_INDEX_CACHE_LIMIT: usize = 16;

#[derive(Debug, Default)]
pub(super) struct FffSearchService {
    indexes: Mutex<HashMap<PathBuf, Arc<FffIndex>>>,
    content_indexes: Mutex<HashMap<PathBuf, Arc<FffIndex>>>,
}

impl FffSearchService {
    pub(super) fn path_search(
        &self,
        request: FffPathSearchRequest,
    ) -> anyhow::Result<FffPathSearchResult> {
        let cwd = request.cwd.canonicalize()?;
        let (index_root, output_prefix) = match request.path_filter.as_ref() {
            Some(path_filter) => {
                let resolved = cwd.join(path_filter).canonicalize()?;
                if !resolved.starts_with(&cwd) {
                    anyhow::bail!("fff path search path must be under cwd");
                }
                if !resolved.is_dir() {
                    anyhow::bail!("fff path search path must be a directory");
                }
                (
                    resolved.clone(),
                    normalize_filter_prefix(resolved.strip_prefix(&cwd).unwrap_or(&resolved)),
                )
            }
            None => (cwd.clone(), String::new()),
        };
        let index = self.index_for_cwd(&index_root)?;
        let scoped_query = if output_prefix.is_empty() {
            request.query.clone()
        } else {
            query_without_filter_prefix(&request.query, &output_prefix)
                .unwrap_or_else(|| request.query.clone())
        };
        let scoped_request = FffPathSearchRequest {
            cwd: index_root,
            query: scoped_query,
            path_filter: None,
            kind: request.kind,
            offset: request.offset,
            limit: request.limit,
            wait: request.wait,
        };
        let mut result = index.path_search(&scoped_request)?;
        if !output_prefix.is_empty() {
            for item in &mut result.items {
                item.relative_path = join_relative_prefix(&output_prefix, &item.relative_path);
            }
        }
        Ok(result)
    }

    pub(super) fn content_search(
        &self,
        request: FffContentSearchRequest,
    ) -> anyhow::Result<FffContentSearchResult> {
        let cwd = request.cwd.canonicalize()?;
        let (index_root, output_prefix, path_filter) = match request.path_filter.as_ref() {
            Some(path_filter) => {
                let resolved = cwd.join(path_filter).canonicalize()?;
                if !resolved.starts_with(&cwd) {
                    anyhow::bail!("fff content search path must be under cwd");
                }
                if resolved.is_dir() {
                    (
                        resolved.clone(),
                        normalize_filter_prefix(resolved.strip_prefix(&cwd).unwrap_or(&resolved)),
                        None,
                    )
                } else {
                    let parent = resolved
                        .parent()
                        .ok_or_else(|| anyhow::anyhow!("fff content search path has no parent"))?
                        .to_path_buf();
                    let file_name = resolved
                        .file_name()
                        .and_then(|name| name.to_str())
                        .ok_or_else(|| anyhow::anyhow!("fff content search path is not utf-8"))?
                        .to_string();
                    (
                        parent.clone(),
                        normalize_filter_prefix(parent.strip_prefix(&cwd).unwrap_or(&parent)),
                        Some(file_name),
                    )
                }
            }
            None => (cwd.clone(), String::new(), None),
        };
        let index = self.content_index_for_cwd(&index_root)?;
        index.content_search(&request, &output_prefix, path_filter.as_deref())
    }

    pub(super) fn index_count(&self) -> usize {
        self.indexes
            .lock()
            .map(|indexes| indexes.len())
            .unwrap_or(0)
    }

    #[cfg(test)]
    pub(super) fn content_index_count(&self) -> usize {
        self.content_indexes
            .lock()
            .map(|indexes| indexes.len())
            .unwrap_or(0)
    }

    fn index_for_cwd(&self, cwd: &Path) -> anyhow::Result<Arc<FffIndex>> {
        let mut indexes = self
            .indexes
            .lock()
            .map_err(|_| anyhow::anyhow!("fff index cache mutex poisoned"))?;
        if let Some(index) = indexes.get(cwd) {
            return Ok(Arc::clone(index));
        }
        evict_one_index_if_full(&mut indexes, cwd);
        let index = Arc::new(FffIndex::new(cwd.to_path_buf(), false)?);
        indexes.insert(cwd.to_path_buf(), Arc::clone(&index));
        Ok(index)
    }

    fn content_index_for_cwd(&self, cwd: &Path) -> anyhow::Result<Arc<FffIndex>> {
        let mut indexes = self
            .content_indexes
            .lock()
            .map_err(|_| anyhow::anyhow!("fff content index cache mutex poisoned"))?;
        if let Some(index) = indexes.get(cwd) {
            return Ok(Arc::clone(index));
        }
        evict_one_index_if_full(&mut indexes, cwd);
        let index = Arc::new(FffIndex::new(cwd.to_path_buf(), true)?);
        indexes.insert(cwd.to_path_buf(), Arc::clone(&index));
        Ok(index)
    }
}

#[derive(Debug)]
pub(super) struct FffPathSearchRequest {
    pub(super) cwd: PathBuf,
    pub(super) query: String,
    pub(super) path_filter: Option<PathBuf>,
    pub(super) kind: FffFindKind,
    pub(super) offset: usize,
    pub(super) limit: usize,
    pub(super) wait: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FffFindKind {
    Files,
    Directories,
    Mixed,
}

impl FffFindKind {
    fn as_str(self) -> &'static str {
        match self {
            Self::Files => "files",
            Self::Directories => "directories",
            Self::Mixed => "mixed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FffPathSearchResult {
    pub(super) items: Vec<FffPathMatch>,
    pub(super) total_matched: usize,
    pub(super) truncated: bool,
    pub(super) index_ready: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FffPathMatch {
    pub(super) relative_path: String,
    pub(super) kind: FffPathKind,
}

#[derive(Debug)]
pub(super) struct FffContentSearchRequest {
    pub(super) cwd: PathBuf,
    pub(super) path_filter: Option<PathBuf>,
    pub(super) pattern: String,
    pub(super) mode: FffContentSearchMode,
    pub(super) limit: usize,
    pub(super) context: usize,
    pub(super) wait: Duration,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FffContentSearchMode {
    Regex,
    #[cfg(test)]
    PlainText,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct FffContentSearchResult {
    pub(super) lines: Vec<String>,
    pub(super) matches_returned: usize,
    pub(super) total_matches_seen: usize,
    pub(super) truncated: bool,
    pub(super) timed_out: bool,
    pub(super) index_ready: bool,
    pub(super) files_searched: usize,
    pub(super) total_files: usize,
    pub(super) filtered_file_count: usize,
    pub(super) files_with_matches: usize,
    pub(super) output_bytes: usize,
    pub(super) output_byte_limit: usize,
    pub(super) output_byte_truncated: bool,
    pub(super) regex_fallback_error_present: bool,
    pub(super) next_file_offset_nonzero: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FffPathKind {
    File,
    Directory,
}

fn evict_one_index_if_full(indexes: &mut HashMap<PathBuf, Arc<FffIndex>>, next_key: &Path) {
    if indexes.len() < FFF_INDEX_CACHE_LIMIT || indexes.contains_key(next_key) {
        return;
    }
    let Some(evicted) = indexes.keys().next().cloned() else {
        return;
    };
    indexes.remove(&evicted);
}

#[derive(Debug)]
struct FffIndex {
    shared_picker: SharedFilePicker,
    _shared_frecency: SharedFrecency,
}

impl FffIndex {
    fn new(cwd: PathBuf, enable_content_indexing: bool) -> anyhow::Result<Self> {
        let shared_picker = SharedFilePicker::default();
        let shared_frecency = if enable_content_indexing {
            SharedFrecency::noop()
        } else {
            SharedFrecency::default()
        };
        FilePicker::new_with_shared_state(
            shared_picker.clone(),
            shared_frecency.clone(),
            FilePickerOptions {
                base_path: cwd.display().to_string(),
                mode: FFFMode::Ai,
                enable_mmap_cache: false,
                enable_content_indexing,
                watch: !enable_content_indexing,
                ..Default::default()
            },
        )
        .map_err(|error| anyhow::anyhow!("failed to initialize fff index: {error}"))?;
        Ok(Self {
            shared_picker,
            _shared_frecency: shared_frecency,
        })
    }

    fn path_search(&self, request: &FffPathSearchRequest) -> anyhow::Result<FffPathSearchResult> {
        let index_ready = self.shared_picker.wait_for_scan(request.wait);
        let guard = self
            .shared_picker
            .read()
            .map_err(|error| anyhow::anyhow!("failed to read fff index: {error}"))?;
        let picker = guard
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("fff index is unavailable"))?;
        let query = QueryParser::default().parse(&request.query);
        let search = |offset, limit| {
            let options = FuzzySearchOptions {
                max_threads: 0,
                current_file: None,
                pagination: PaginationArgs { offset, limit },
                ..Default::default()
            };

            match request.kind {
                FffFindKind::Files => {
                    let result = picker.fuzzy_search(&query, None, options);
                    let items = result
                        .items
                        .into_iter()
                        .map(|item| FffPathMatch {
                            relative_path: normalize_relative_path(item.relative_path(picker)),
                            kind: FffPathKind::File,
                        })
                        .collect::<Vec<_>>();
                    (items, result.total_matched)
                }
                FffFindKind::Directories => {
                    let result = picker.fuzzy_search_directories(&query, options);
                    let items = result
                        .items
                        .into_iter()
                        .map(|item| FffPathMatch {
                            relative_path: normalize_directory_path(item.relative_path(picker)),
                            kind: FffPathKind::Directory,
                        })
                        .collect::<Vec<_>>();
                    (items, result.total_matched)
                }
                FffFindKind::Mixed => {
                    let result = picker.fuzzy_search_mixed(&query, None, options);
                    let items = result
                        .items
                        .into_iter()
                        .map(|item| match item {
                            MixedItemRef::File(file) => FffPathMatch {
                                relative_path: normalize_relative_path(file.relative_path(picker)),
                                kind: FffPathKind::File,
                            },
                            MixedItemRef::Dir(dir) => FffPathMatch {
                                relative_path: normalize_directory_path(dir.relative_path(picker)),
                                kind: FffPathKind::Directory,
                            },
                        })
                        .collect::<Vec<_>>();
                    (items, result.total_matched)
                }
            }
        };

        let (items, total_matched) = if let Some(filter) = request.path_filter.as_ref() {
            let (_, total_unfiltered) = search(0, 1);
            let (all_items, _) = if total_unfiltered == 0 {
                (Vec::new(), 0)
            } else {
                search(0, total_unfiltered)
            };
            let prefix = normalize_filter_prefix(filter);
            let filtered = all_items
                .into_iter()
                .filter(|item| path_matches_filter(&item.relative_path, &prefix))
                .collect::<Vec<_>>();
            let total_filtered = filtered.len();
            let page = filtered
                .into_iter()
                .skip(request.offset)
                .take(request.limit)
                .collect();
            (page, total_filtered)
        } else {
            search(request.offset, request.limit)
        };
        let truncated = request.offset.saturating_add(items.len()) < total_matched;

        Ok(FffPathSearchResult {
            items,
            total_matched,
            truncated,
            index_ready,
        })
    }

    fn content_search(
        &self,
        request: &FffContentSearchRequest,
        output_prefix: &str,
        path_filter: Option<&str>,
    ) -> anyhow::Result<FffContentSearchResult> {
        let index_ready = self.shared_picker.wait_for_indexing_complete(request.wait);
        let guard = self
            .shared_picker
            .read()
            .map_err(|error| anyhow::anyhow!("failed to read fff content index: {error}"))?;
        let picker = guard
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("fff content index is unavailable"))?;
        let parsed = parse_grep_query(&request.pattern);
        let search_limit = request.limit;
        let mut options = GrepSearchOptions {
            max_matches_per_file: search_limit,
            page_limit: search_limit,
            before_context: request.context,
            after_context: request.context,
            mode: match request.mode {
                FffContentSearchMode::Regex => GrepMode::Regex,
                #[cfg(test)]
                FffContentSearchMode::PlainText => GrepMode::PlainText,
            },
            time_budget_ms: 5000,
            smart_case: false,
            trim_whitespace: false,
            classify_definitions: false,
            ..Default::default()
        };
        let mut raw_match_count = 0usize;
        let mut lines = Vec::new();
        let mut seen_lines = HashSet::new();
        let mut files_searched = 0usize;
        let mut total_files = 0usize;
        let mut filtered_file_count = 0usize;
        let mut files_with_matches = 0usize;
        let mut regex_fallback_error_present = false;
        let mut next_file_offset_nonzero = false;

        loop {
            let result = picker.grep(&parsed, &options);
            raw_match_count = raw_match_count.saturating_add(result.matches.len());
            files_searched = files_searched.saturating_add(result.total_files_searched);
            total_files = total_files.max(result.total_files);
            filtered_file_count = filtered_file_count.max(result.filtered_file_count);
            files_with_matches = files_with_matches.saturating_add(result.files_with_matches);
            if matches!(request.mode, FffContentSearchMode::Regex)
                && result.regex_fallback_error.is_some()
            {
                anyhow::bail!("fff regex search failed; regex fallback error present");
            }
            regex_fallback_error_present |= result.regex_fallback_error.is_some();
            next_file_offset_nonzero |= result.next_file_offset != 0;

            for matched in &result.matches {
                let Some(file) = result.files.get(matched.file_index) else {
                    continue;
                };
                let index_relative_path = normalize_relative_path(file.relative_path(picker));
                if path_filter
                    .is_some_and(|filter| !path_matches_filter(&index_relative_path, filter))
                {
                    continue;
                }
                let relative_path = join_relative_prefix(output_prefix, &index_relative_path);
                if relative_path.starts_with('/') || relative_path.contains(":/") {
                    continue;
                }

                let before_len = matched.context_before.len() as u64;
                for (index, line) in matched.context_before.iter().enumerate() {
                    let line_no = matched
                        .line_number
                        .saturating_sub(before_len)
                        .saturating_add(index as u64);
                    insert_content_line(&mut lines, &mut seen_lines, &relative_path, line_no, line);
                }
                insert_content_line(
                    &mut lines,
                    &mut seen_lines,
                    &relative_path,
                    matched.line_number,
                    &matched.line_content,
                );
                for (index, line) in matched.context_after.iter().enumerate() {
                    insert_content_line(
                        &mut lines,
                        &mut seen_lines,
                        &relative_path,
                        matched.line_number.saturating_add(index as u64 + 1),
                        line,
                    );
                }
            }

            if path_filter.is_none() || lines.len() >= request.limit || result.next_file_offset == 0
            {
                break;
            }
            if result.next_file_offset <= options.file_offset {
                break;
            }
            options.file_offset = result.next_file_offset;
        }

        let total_visible_lines = lines.len();
        let lines = lines.into_iter().take(request.limit).collect::<Vec<_>>();
        let line_truncated = total_visible_lines > lines.len();
        let (lines, output_byte_truncated) =
            cap_ffgrep_content_lines(lines, FFGREP_OUTPUT_MAX_BYTES);
        let output_bytes = joined_content_len(&lines);
        let truncated = line_truncated || output_byte_truncated || next_file_offset_nonzero;

        Ok(FffContentSearchResult {
            matches_returned: lines.len(),
            lines,
            total_matches_seen: raw_match_count,
            truncated,
            timed_out: false,
            index_ready,
            files_searched,
            total_files,
            filtered_file_count,
            files_with_matches,
            output_bytes,
            output_byte_limit: FFGREP_OUTPUT_MAX_BYTES,
            output_byte_truncated,
            regex_fallback_error_present,
            next_file_offset_nonzero,
        })
    }
}

impl ToolRuntime {
    pub(super) fn fffind(&self, args: FffindArgs) -> anyhow::Result<ToolResult> {
        let kind = match args.kind.unwrap_or(FffindKindArg::Files) {
            FffindKindArg::Files => FffFindKind::Files,
            FffindKindArg::Directories => FffFindKind::Directories,
            FffindKindArg::Mixed => FffFindKind::Mixed,
        };
        let limit = args.limit.unwrap_or(FFFIND_DEFAULT_LIMIT);
        let offset = args.offset.unwrap_or(0);
        let path_filter = args
            .path
            .as_deref()
            .map(|path| self.fffind_path_filter(path))
            .transpose()?;

        let result = self.fff_search.path_search(FffPathSearchRequest {
            cwd: self.cwd_canonical.clone(),
            query: args.query.clone(),
            path_filter,
            kind,
            offset,
            limit,
            wait: Duration::from_millis(FFFIND_DEFAULT_WAIT_MS),
        })?;
        let output = result
            .items
            .iter()
            .map(|item| match item.kind {
                FffPathKind::File => item.relative_path.clone(),
                FffPathKind::Directory => format!("{}/", item.relative_path),
            })
            .collect::<Vec<_>>()
            .join("\n");

        Ok(ToolResult {
            tool_name: tool_name::FFFIND.to_string(),
            success: true,
            content: output,
            metadata: json!({
                (meta::ENGINE): "fff",
                (meta::QUERY): args.query,
                (meta::PATH): args.path,
                (meta::KIND): kind.as_str(),
                (meta::LIMIT): limit,
                (meta::OFFSET): offset,
                (meta::MATCHES_RETURNED): result.items.len(),
                (meta::TOTAL_MATCHED): result.total_matched,
                (meta::TRUNCATED): result.truncated,
                (meta::INDEX_READY): result.index_ready,
            }),
            display: ToolResultDisplay::default(),
        })
    }

    fn fffind_path_filter(&self, path: &str) -> anyhow::Result<PathBuf> {
        let resolved = self.resolve_existing_with_policy(
            path,
            self.fffind_absolute_paths,
            "tools.fffind.absolute_paths",
        )?;
        if !resolved.is_dir() {
            anyhow::bail!("fffind path must be a directory");
        }
        if !resolved.starts_with(&self.cwd_canonical) {
            anyhow::bail!("fffind path must be under cwd");
        }
        Ok(resolved
            .strip_prefix(&self.cwd_canonical)
            .unwrap_or(Path::new(""))
            .to_path_buf())
    }
}

fn normalize_relative_path(path: String) -> String {
    path.replace('\\', "/").trim_matches('/').to_string()
}

fn insert_content_line(
    lines: &mut Vec<String>,
    seen_lines: &mut HashSet<(String, u64)>,
    relative_path: &str,
    line_no: u64,
    line: &str,
) {
    if seen_lines.insert((relative_path.to_string(), line_no)) {
        lines.push(format!("{relative_path}:{line_no}:{line}"));
    }
}

fn cap_ffgrep_content_lines(lines: Vec<String>, byte_limit: usize) -> (Vec<String>, bool) {
    let mut capped = Vec::new();
    let mut used = 0usize;

    for line in lines {
        let separator_bytes = usize::from(!capped.is_empty());
        if used
            .saturating_add(separator_bytes)
            .saturating_add(line.len())
            <= byte_limit
        {
            used += separator_bytes + line.len();
            capped.push(line);
            continue;
        }

        let remaining = byte_limit.saturating_sub(used.saturating_add(separator_bytes));
        if remaining > 0 {
            capped.push(utf8_prefix(&line, remaining).to_string());
        }
        return (capped, true);
    }

    (capped, false)
}

fn utf8_prefix(value: &str, max_bytes: usize) -> &str {
    if value.len() <= max_bytes {
        return value;
    }
    let mut end = max_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    &value[..end]
}

fn joined_content_len(lines: &[String]) -> usize {
    lines
        .iter()
        .map(String::len)
        .sum::<usize>()
        .saturating_add(lines.len().saturating_sub(1))
}

fn join_relative_prefix(prefix: &str, relative_path: &str) -> String {
    if prefix.is_empty() {
        relative_path.to_string()
    } else if relative_path.is_empty() {
        prefix.to_string()
    } else {
        format!("{prefix}/{relative_path}")
    }
}

fn normalize_directory_path(path: String) -> String {
    normalize_relative_path(path)
}

fn normalize_filter_prefix(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_matches('/')
        .to_string()
}

fn path_matches_filter(relative_path: &str, prefix: &str) -> bool {
    prefix.is_empty()
        || relative_path == prefix
        || relative_path
            .strip_prefix(prefix)
            .is_some_and(|suffix| suffix.starts_with('/'))
}

fn query_without_filter_prefix(query: &str, prefix: &str) -> Option<String> {
    let prefix = prefix.trim_matches('/');
    if prefix.is_empty() {
        return None;
    }

    let query = query.trim_start();
    let rest = query.strip_prefix(prefix)?;
    if rest.is_empty() {
        return Some(String::new());
    }
    if let Some(rest) = rest.strip_prefix('/') {
        return Some(rest.trim_start_matches('/').trim_start().to_string());
    }
    if rest.chars().next().is_some_and(char::is_whitespace) {
        return Some(rest.trim_start().to_string());
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, time::Duration};

    #[test]
    fn service_reuses_indexes_by_canonical_cwd() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("lib.rs"), "").unwrap();
        let service = FffSearchService::default();
        let request = |cwd: PathBuf| FffPathSearchRequest {
            cwd,
            query: "lib".to_string(),
            path_filter: None,
            kind: FffFindKind::Files,
            offset: 0,
            limit: 10,
            wait: Duration::from_secs(2),
        };

        service
            .path_search(request(temp.path().to_path_buf()))
            .unwrap();
        service.path_search(request(temp.path().join("."))).unwrap();

        assert_eq!(service.index_count(), 1);
    }

    #[test]
    fn service_bounds_path_index_cache() {
        let temp = tempfile::TempDir::new().unwrap();
        let service = FffSearchService::default();

        for index in 0..(FFF_INDEX_CACHE_LIMIT + 2) {
            let dir = temp.path().join(format!("scope-{index}"));
            fs::create_dir(&dir).unwrap();
            service
                .path_search(FffPathSearchRequest {
                    cwd: dir,
                    query: "none".to_string(),
                    path_filter: None,
                    kind: FffFindKind::Files,
                    offset: 0,
                    limit: 1,
                    wait: Duration::from_millis(1),
                })
                .unwrap();
        }

        assert_eq!(service.index_count(), FFF_INDEX_CACHE_LIMIT);
    }

    #[test]
    fn service_bounds_content_index_cache() {
        let temp = tempfile::TempDir::new().unwrap();
        let service = FffSearchService::default();

        for index in 0..(FFF_INDEX_CACHE_LIMIT + 2) {
            let dir = temp.path().join(format!("scope-{index}"));
            fs::create_dir(&dir).unwrap();
            fs::write(dir.join("file.txt"), "needle\n").unwrap();
            service
                .content_search(FffContentSearchRequest {
                    cwd: dir,
                    path_filter: None,
                    pattern: "needle".to_string(),
                    mode: FffContentSearchMode::PlainText,
                    limit: 1,
                    context: 0,
                    wait: Duration::from_millis(1),
                })
                .unwrap();
        }

        assert_eq!(service.content_index_count(), FFF_INDEX_CACHE_LIMIT);
    }

    #[test]
    fn fffind_path_filter_uses_scoped_index_before_broad_root() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("aaa_scoped/deep")).unwrap();
        fs::write(temp.path().join("aaa_scoped/deep/target.txt"), "").unwrap();
        fs::create_dir_all(temp.path().join("zzz_broad")).unwrap();
        for index in 0..1100 {
            fs::write(
                temp.path().join(format!("zzz_broad/target_{index:04}.txt")),
                "",
            )
            .unwrap();
        }
        let service = FffSearchService::default();

        let scoped = service
            .path_search(FffPathSearchRequest {
                cwd: temp.path().to_path_buf(),
                query: "target".to_string(),
                path_filter: Some(PathBuf::from("aaa_scoped")),
                kind: FffFindKind::Files,
                offset: 0,
                limit: 2,
                wait: Duration::from_secs(5),
            })
            .unwrap();

        assert_eq!(
            scoped.items,
            vec![FffPathMatch {
                relative_path: "aaa_scoped/deep/target.txt".to_string(),
                kind: FffPathKind::File,
            }]
        );
        assert_eq!(scoped.total_matched, 1);
        assert_eq!(service.index_count(), 1);
    }

    #[test]
    fn fffind_scoped_index_matches_filtered_root_output_and_metadata() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("src/target_dir")).unwrap();
        fs::create_dir_all(temp.path().join("elsewhere")).unwrap();
        fs::write(temp.path().join("src/target_file.txt"), "").unwrap();
        fs::write(temp.path().join("src/target_dir/target_nested.txt"), "").unwrap();
        fs::write(temp.path().join("elsewhere/target_outside.txt"), "").unwrap();
        let service = FffSearchService::default();
        let legacy_root_index = FffIndex::new(temp.path().to_path_buf(), false).unwrap();

        for kind in [
            FffFindKind::Files,
            FffFindKind::Directories,
            FffFindKind::Mixed,
        ] {
            let request = || FffPathSearchRequest {
                cwd: temp.path().to_path_buf(),
                query: "target".to_string(),
                path_filter: Some(PathBuf::from("src")),
                kind,
                offset: 0,
                limit: 10,
                wait: Duration::from_secs(5),
            };

            let expected = legacy_root_index.path_search(&request()).unwrap();
            let actual = service.path_search(request()).unwrap();

            assert_eq!(actual, expected, "kind={kind:?}");
        }
    }

    #[test]
    fn fffind_scoped_index_matches_root_filter_when_query_contains_filter_prefix() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("src/target_dir")).unwrap();
        fs::create_dir_all(temp.path().join("elsewhere/src_target_decoy")).unwrap();
        fs::write(temp.path().join("src/target_file.txt"), "").unwrap();
        fs::write(temp.path().join("src/target_dir/target_nested.txt"), "").unwrap();
        fs::write(
            temp.path().join("elsewhere/src_target_decoy/outside.txt"),
            "",
        )
        .unwrap();
        let service = FffSearchService::default();
        let legacy_root_index = FffIndex::new(temp.path().to_path_buf(), false).unwrap();

        for (kind, query) in [
            (FffFindKind::Files, "src target_file"),
            (FffFindKind::Directories, "src target_dir"),
            (FffFindKind::Mixed, "src target_file"),
        ] {
            let request = || FffPathSearchRequest {
                cwd: temp.path().to_path_buf(),
                query: query.to_string(),
                path_filter: Some(PathBuf::from("src")),
                kind,
                offset: 0,
                limit: 10,
                wait: Duration::from_secs(5),
            };

            let expected = legacy_root_index.path_search(&request()).unwrap();
            assert!(!expected.items.is_empty(), "kind={kind:?} query={query}");
            let actual = service.path_search(request()).unwrap();

            assert_eq!(actual, expected, "kind={kind:?} query={query}");
        }
        assert_eq!(service.index_count(), 1);
    }

    #[test]
    fn ffgrep_fff_content_index_is_separate_from_path_index() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("lib.rs"), "needle_plain\n").unwrap();
        let service = FffSearchService::default();

        let path_result = service
            .path_search(FffPathSearchRequest {
                cwd: temp.path().to_path_buf(),
                query: "lib".to_string(),
                path_filter: None,
                kind: FffFindKind::Files,
                offset: 0,
                limit: 10,
                wait: Duration::from_secs(2),
            })
            .unwrap();
        let content_result = service
            .content_search(FffContentSearchRequest {
                cwd: temp.path().to_path_buf(),
                path_filter: None,
                pattern: "needle_plain".to_string(),
                mode: FffContentSearchMode::PlainText,
                limit: 10,
                context: 0,
                wait: Duration::from_secs(5),
            })
            .unwrap();

        assert!(
            path_result
                .items
                .iter()
                .any(|item| item.relative_path == "lib.rs")
        );
        assert!(
            content_result
                .lines
                .iter()
                .any(|line| line == "lib.rs:1:needle_plain")
        );
        assert_eq!(service.index_count(), 1);
        assert_eq!(service.content_index_count(), 1);
        assert_eq!(content_result.matches_returned, content_result.lines.len());
    }

    #[test]
    fn ffgrep_fff_content_index_is_keyed_by_canonical_search_scope() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("src")).unwrap();
        fs::write(temp.path().join("src/lib.rs"), "needle_plain scoped\n").unwrap();
        fs::write(temp.path().join("root.rs"), "needle_plain root\n").unwrap();
        let service = FffSearchService::default();

        let unfiltered = service
            .content_search(FffContentSearchRequest {
                cwd: temp.path().to_path_buf(),
                path_filter: None,
                pattern: "needle_plain".to_string(),
                mode: FffContentSearchMode::PlainText,
                limit: 10,
                context: 0,
                wait: Duration::from_secs(5),
            })
            .unwrap();
        let scoped = service
            .content_search(FffContentSearchRequest {
                cwd: temp.path().join("."),
                path_filter: Some(PathBuf::from("src")),
                pattern: "needle_plain".to_string(),
                mode: FffContentSearchMode::PlainText,
                limit: 10,
                context: 0,
                wait: Duration::from_secs(5),
            })
            .unwrap();

        assert!(
            unfiltered
                .lines
                .iter()
                .any(|line| line == "root.rs:1:needle_plain root")
        );
        assert_eq!(
            scoped.lines,
            vec!["src/lib.rs:1:needle_plain scoped".to_string()]
        );
        assert_eq!(service.content_index_count(), 2);
    }

    #[test]
    fn ffgrep_fff_content_search_path_filter_uses_scoped_index_before_broad_root() {
        let temp = tempfile::TempDir::new().unwrap();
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
        let service = FffSearchService::default();

        let scoped = service
            .content_search(FffContentSearchRequest {
                cwd: temp.path().to_path_buf(),
                path_filter: Some(PathBuf::from("aaa_scoped")),
                pattern: "scope_stress_token".to_string(),
                mode: FffContentSearchMode::PlainText,
                limit: 2,
                context: 0,
                wait: Duration::from_secs(5),
            })
            .unwrap();

        assert_eq!(
            scoped.lines,
            vec!["aaa_scoped/deep/target.txt:1:scope_stress_token common".to_string()]
        );
        assert_eq!(scoped.matches_returned, 1);
        assert!(
            scoped.total_matches_seen <= 2,
            "scoped index must not scan broad root matches: {scoped:?}"
        );
        assert!(
            !scoped.next_file_offset_nonzero,
            "scoped index should finish without paging through broad root matches: {scoped:?}"
        );
    }

    #[test]
    fn ffgrep_fff_content_search_rejects_outside_path_filter() {
        let temp = tempfile::TempDir::new().unwrap();
        let outside = tempfile::TempDir::new().unwrap();
        fs::write(outside.path().join("outside.rs"), "needle_plain outside\n").unwrap();
        let service = FffSearchService::default();

        let error = service
            .content_search(FffContentSearchRequest {
                cwd: temp.path().to_path_buf(),
                path_filter: Some(outside.path().join("outside.rs")),
                pattern: "needle_plain".to_string(),
                mode: FffContentSearchMode::PlainText,
                limit: 10,
                context: 0,
                wait: Duration::from_secs(5),
            })
            .unwrap_err()
            .to_string();

        assert!(error.contains("under cwd"), "{error}");
        assert_eq!(service.content_index_count(), 0);
    }
}
