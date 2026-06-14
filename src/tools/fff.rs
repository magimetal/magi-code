use super::{
    ToolResult, ToolResultDisplay, ToolRuntime,
    args::{FFFIND_DEFAULT_LIMIT, FffindArgs, FffindKindArg},
    contract::{metadata_key as meta, tool_name},
};
use ignore::WalkBuilder;
use serde_json::json;
use std::path::{Path, PathBuf};

#[derive(Debug, Default)]
pub(super) struct FffSearchService;

impl FffSearchService {
    pub(super) fn path_search(
        &self,
        request: FffPathSearchRequest,
    ) -> anyhow::Result<FffPathSearchResult> {
        let cwd = request.cwd.canonicalize()?;
        let (search_root, output_prefix) = match request.path_filter.as_ref() {
            Some(path_filter) => {
                let resolved = cwd.join(path_filter).canonicalize()?;
                if !resolved.starts_with(&cwd) {
                    anyhow::bail!("fffind path search path must be under cwd");
                }
                if !resolved.is_dir() {
                    anyhow::bail!("fffind path search path must be a directory");
                }
                let prefix =
                    normalize_filter_prefix(resolved.strip_prefix(&cwd).unwrap_or(&resolved));
                (resolved, prefix)
            }
            None => (cwd.clone(), String::new()),
        };

        let scoped_query = if output_prefix.is_empty() {
            request.query.clone()
        } else {
            query_without_filter_prefix(&request.query, &output_prefix)
                .unwrap_or_else(|| request.query.clone())
        };
        let mut matches = collect_path_matches(
            &cwd,
            &search_root,
            &output_prefix,
            &scoped_query,
            request.kind,
        )?;
        matches.sort_by(|left, right| {
            right
                .score
                .cmp(&left.score)
                .then_with(|| left.item.relative_path.cmp(&right.item.relative_path))
                .then_with(|| path_kind_rank(left.item.kind).cmp(&path_kind_rank(right.item.kind)))
        });
        let total_matched = matches.len();
        let items = matches
            .into_iter()
            .skip(request.offset)
            .take(request.limit)
            .map(|matched| matched.item)
            .collect::<Vec<_>>();
        let truncated = request.offset.saturating_add(items.len()) < total_matched;

        Ok(FffPathSearchResult {
            items,
            total_matched,
            truncated,
            index_ready: true,
        })
    }

    pub(super) fn index_count(&self) -> usize {
        0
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum FffPathKind {
    File,
    Directory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct ScoredPathMatch {
    item: FffPathMatch,
    score: usize,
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

        let result = self.path_search.path_search(FffPathSearchRequest {
            cwd: self.cwd_canonical.clone(),
            query: args.query.clone(),
            path_filter,
            kind,
            offset,
            limit,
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
                (meta::ENGINE): "rust",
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
        let resolved = self.resolve_existing_path(
            path,
            super::fs::ExistingPathPolicy::fffind(self.fffind_absolute_paths),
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

fn collect_path_matches(
    cwd: &Path,
    search_root: &Path,
    output_prefix: &str,
    query: &str,
    kind: FffFindKind,
) -> anyhow::Result<Vec<ScoredPathMatch>> {
    let mut matches = Vec::new();
    let walker = WalkBuilder::new(search_root)
        .standard_filters(true)
        .filter_entry(|entry| {
            let name = entry.file_name().to_string_lossy();
            !(entry
                .file_type()
                .is_some_and(|file_type| file_type.is_dir())
                && (name == ".git" || name == "target"))
        })
        .build();

    for entry in walker.filter_map(Result::ok) {
        let Some(file_type) = entry.file_type() else {
            continue;
        };
        let path = entry.path();
        if path == search_root {
            continue;
        }
        let item_kind = if file_type.is_file() {
            FffPathKind::File
        } else if file_type.is_dir() {
            FffPathKind::Directory
        } else {
            continue;
        };
        if !kind_includes(kind, item_kind) {
            continue;
        }
        let relative = normalize_relative_path(path.strip_prefix(cwd).unwrap_or(path));
        if relative.is_empty() || relative.starts_with('/') || relative.contains(":/") {
            continue;
        }
        if !output_prefix.is_empty() && !path_matches_filter(&relative, output_prefix) {
            continue;
        }
        let Some(score) = fuzzy_score(&relative, query) else {
            continue;
        };
        matches.push(ScoredPathMatch {
            item: FffPathMatch {
                relative_path: relative,
                kind: item_kind,
            },
            score,
        });
    }

    Ok(matches)
}

fn kind_includes(kind: FffFindKind, item_kind: FffPathKind) -> bool {
    matches!(
        (kind, item_kind),
        (FffFindKind::Files, FffPathKind::File)
            | (FffFindKind::Directories, FffPathKind::Directory)
            | (FffFindKind::Mixed, _)
    )
}

fn path_kind_rank(kind: FffPathKind) -> u8 {
    match kind {
        FffPathKind::File => 0,
        FffPathKind::Directory => 1,
    }
}

fn fuzzy_score(path: &str, query: &str) -> Option<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return Some(0);
    }
    let path_lower = path.to_lowercase();
    let mut score = 0usize;
    for token in query.split_whitespace() {
        if token.is_empty() {
            continue;
        }
        if let Some(index) = path_lower.find(token) {
            score = score.saturating_add(10_000usize.saturating_sub(index));
        } else if fuzzy_subsequence_match(&path_lower, token) {
            score = score.saturating_add(token.len());
        } else {
            return None;
        }
    }
    Some(score)
}

fn fuzzy_subsequence_match(path: &str, token: &str) -> bool {
    let mut chars = token.chars();
    let mut current = chars.next();
    if current.is_none() {
        return true;
    }
    for path_char in path.chars() {
        if Some(path_char) == current {
            current = chars.next();
            if current.is_none() {
                return true;
            }
        }
    }
    false
}

fn normalize_relative_path(path: &Path) -> String {
    path.to_string_lossy()
        .replace('\\', "/")
        .trim_matches('/')
        .to_string()
}

fn normalize_filter_prefix(path: &Path) -> String {
    normalize_relative_path(path)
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
    use std::fs;

    #[test]
    fn fffind_path_filter_uses_scoped_search_before_broad_root() {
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
        let service = FffSearchService;

        let scoped = service
            .path_search(FffPathSearchRequest {
                cwd: temp.path().to_path_buf(),
                query: "target".to_string(),
                path_filter: Some(PathBuf::from("aaa_scoped")),
                kind: FffFindKind::Files,
                offset: 0,
                limit: 2,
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
        assert!(scoped.index_ready);
    }

    #[test]
    fn fffind_scoped_query_prefix_is_removed_for_matching() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("src/target_dir")).unwrap();
        fs::write(temp.path().join("src/target_file.txt"), "").unwrap();
        let service = FffSearchService;

        let result = service
            .path_search(FffPathSearchRequest {
                cwd: temp.path().to_path_buf(),
                query: "src target_file".to_string(),
                path_filter: Some(PathBuf::from("src")),
                kind: FffFindKind::Files,
                offset: 0,
                limit: 10,
            })
            .unwrap();

        assert_eq!(result.items[0].relative_path, "src/target_file.txt");
    }
}
