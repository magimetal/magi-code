use super::p4ignore::{P4Environment, P4Matcher};
use crate::cancellation::AgentCancellation;
use ignore::WalkBuilder;
use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

#[derive(Debug, Default)]
pub(super) struct WorkspaceWalker {
    #[cfg(test)]
    forced_diagnostics: WorkspaceWalkDiagnostics,
}

#[cfg(test)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct WorkspaceWalkDiagnostics {
    pub(super) walk_errors: usize,
    pub(super) entries_omitted: usize,
}

#[derive(Debug, Clone, Copy, Default)]
pub(super) struct WorkspaceVisitStatus {
    pub(super) completed: bool,
    pub(super) entries_visited: usize,
    pub(super) entry_limit_reached: bool,
    pub(super) timed_out: bool,
    pub(super) walk_errors: usize,
    pub(super) entries_omitted: usize,
}

fn classify_walk_entry(
    entry: Result<Option<fs::FileType>, ()>,
    status: &mut WorkspaceVisitStatus,
) -> Option<fs::FileType> {
    match entry {
        Ok(Some(file_type)) => Some(file_type),
        Ok(None) => {
            status.completed = false;
            status.entries_omitted = status.entries_omitted.saturating_add(1);
            None
        }
        Err(()) => {
            status.completed = false;
            status.walk_errors = status.walk_errors.saturating_add(1);
            status.entries_omitted = status.entries_omitted.saturating_add(1);
            None
        }
    }
}

pub(super) struct WorkspaceWalkOptions<'a> {
    pub(super) root: &'a Path,
    pub(super) skip_dirs: &'a [&'a str],
    pub(super) cancel_interval: usize,
}

#[derive(Debug, Clone, Copy, Default)]
struct WorkspaceWalkBounds {
    deadline: Option<Instant>,
    max_entries: Option<usize>,
}

impl WorkspaceWalker {
    #[cfg(test)]
    pub(super) fn with_forced_diagnostics(walk_errors: usize, entries_omitted: usize) -> Self {
        Self {
            forced_diagnostics: WorkspaceWalkDiagnostics {
                walk_errors,
                entries_omitted,
            },
        }
    }

    #[cfg(test)]
    pub(super) fn visit_entries<F>(
        &self,
        options: WorkspaceWalkOptions<'_>,
        cancellation: Option<&AgentCancellation>,
        visitor: F,
    ) -> anyhow::Result<()>
    where
        F: FnMut(&Path, fs::FileType) -> anyhow::Result<bool>,
    {
        let _ = self.visit_entries_with_environment(
            options,
            cancellation,
            &P4Environment::process(),
            false,
            visitor,
        )?;
        Ok(())
    }

    pub(super) fn visit_sorted_files_with_diagnostics<F>(
        &self,
        options: WorkspaceWalkOptions<'_>,
        cancellation: Option<&AgentCancellation>,
        mut visitor: F,
    ) -> anyhow::Result<WorkspaceVisitStatus>
    where
        F: FnMut(PathBuf) -> anyhow::Result<bool>,
    {
        self.visit_entries_with_environment(
            options,
            cancellation,
            &P4Environment::process(),
            true,
            |path, ty| {
                if ty.is_file() {
                    visitor(path.to_path_buf())
                } else {
                    Ok(true)
                }
            },
        )
    }

    fn visit_entries_with_environment<F>(
        &self,
        options: WorkspaceWalkOptions<'_>,
        cancellation: Option<&AgentCancellation>,
        environment: &P4Environment,
        sorted: bool,
        visitor: F,
    ) -> anyhow::Result<WorkspaceVisitStatus>
    where
        F: FnMut(&Path, fs::FileType) -> anyhow::Result<bool>,
    {
        self.visit_entries_with_environment_and_bounds(
            options,
            cancellation,
            environment,
            sorted,
            WorkspaceWalkBounds::default(),
            visitor,
        )
    }

    fn visit_entries_with_environment_and_bounds<F>(
        &self,
        options: WorkspaceWalkOptions<'_>,
        cancellation: Option<&AgentCancellation>,
        environment: &P4Environment,
        sorted: bool,
        bounds: WorkspaceWalkBounds,
        mut visitor: F,
    ) -> anyhow::Result<WorkspaceVisitStatus>
    where
        F: FnMut(&Path, fs::FileType) -> anyhow::Result<bool>,
    {
        if let Some(c) = cancellation {
            c.check()?;
        }
        if bounds
            .deadline
            .is_some_and(|deadline| Instant::now() >= deadline)
        {
            return Ok(WorkspaceVisitStatus {
                timed_out: true,
                ..WorkspaceVisitStatus::default()
            });
        }
        let (walker, p4_matcher) = configured_walk(&options, environment, sorted, bounds.deadline)?;
        let mut status = WorkspaceVisitStatus {
            completed: true,
            ..WorkspaceVisitStatus::default()
        };
        let max_entries = bounds.max_entries.unwrap_or(usize::MAX);
        let mut visitor_stopped = false;
        for (index, entry) in walker.take(max_entries).enumerate() {
            status.entries_visited = status.entries_visited.saturating_add(1);
            if bounds
                .deadline
                .is_some_and(|deadline| Instant::now() >= deadline)
            {
                status.completed = false;
                status.timed_out = true;
                break;
            }
            if index % options.cancel_interval.max(1) == 0
                && let Some(c) = cancellation
            {
                c.check()?;
            }
            let entry = match entry {
                Ok(entry) => entry,
                Err(_) => {
                    let _ = classify_walk_entry(Err(()), &mut status);
                    continue;
                }
            };
            let Some(ty) = classify_walk_entry(Ok(entry.file_type()), &mut status) else {
                continue;
            };
            let path = entry.path();
            if path == options.root {
                continue;
            }
            if p4_matcher.is_ignored(path, ty.is_dir()) {
                continue;
            }
            if !visitor(path, ty)? {
                status.completed = false;
                visitor_stopped = true;
                break;
            }
        }
        if !visitor_stopped
            && bounds
                .max_entries
                .is_some_and(|max_entries| status.entries_visited >= max_entries)
        {
            // Do not pull one more directory entry merely to distinguish an exact-boundary
            // completion. Conservatively report a partial scan at the configured budget.
            status.completed = false;
            status.entry_limit_reached = true;
        }
        if let Some(c) = cancellation {
            c.check()?;
        }
        if let Some(error) = p4_matcher.take_error() {
            return Err(error);
        }
        #[cfg(test)]
        {
            status.walk_errors = status
                .walk_errors
                .saturating_add(self.forced_diagnostics.walk_errors);
            status.entries_omitted = status
                .entries_omitted
                .saturating_add(self.forced_diagnostics.entries_omitted);
            if self.forced_diagnostics.walk_errors > 0
                || self.forced_diagnostics.entries_omitted > 0
            {
                status.completed = false;
            }
        }
        Ok(status)
    }

    pub(super) fn visit_files_with_deadline<F>(
        &self,
        options: WorkspaceWalkOptions<'_>,
        cancellation: Option<&AgentCancellation>,
        deadline: Option<Instant>,
        mut visitor: F,
    ) -> anyhow::Result<WorkspaceVisitStatus>
    where
        F: FnMut(PathBuf) -> anyhow::Result<bool>,
    {
        self.visit_entries_with_environment_and_bounds(
            options,
            cancellation,
            &P4Environment::process(),
            false,
            WorkspaceWalkBounds {
                deadline,
                max_entries: None,
            },
            |path, ty| {
                if ty.is_file() {
                    visitor(path.to_path_buf())
                } else {
                    Ok(true)
                }
            },
        )
    }

    pub(super) fn visit_entries_with_bounds<F>(
        &self,
        options: WorkspaceWalkOptions<'_>,
        cancellation: Option<&AgentCancellation>,
        deadline: Instant,
        max_entries: usize,
        visitor: F,
    ) -> anyhow::Result<WorkspaceVisitStatus>
    where
        F: FnMut(&Path, fs::FileType) -> anyhow::Result<bool>,
    {
        self.visit_entries_with_environment_and_bounds(
            options,
            cancellation,
            &P4Environment::process(),
            false,
            WorkspaceWalkBounds {
                deadline: Some(deadline),
                max_entries: Some(max_entries),
            },
            visitor,
        )
    }
}

fn configured_walk(
    options: &WorkspaceWalkOptions<'_>,
    environment: &P4Environment,
    sorted: bool,
    deadline: Option<Instant>,
) -> anyhow::Result<(ignore::Walk, P4Matcher)> {
    let p4_matcher = P4Matcher::from_root(options.root, environment)?;
    let mut builder = workspace_walk_builder(
        options.root,
        options.skip_dirs,
        deadline,
        Some(&p4_matcher),
        false,
    );
    if sorted {
        builder.sort_by_file_path(|a, b| a.cmp(b));
    }
    Ok((builder.build(), p4_matcher))
}

fn workspace_walk_builder(
    root: &Path,
    skip_dirs: &[&str],
    deadline: Option<Instant>,
    p4_matcher: Option<&P4Matcher>,
    ordinary_paths_only: bool,
) -> WalkBuilder {
    let skip_dirs = skip_dirs
        .iter()
        .map(|name| (*name).to_string())
        .collect::<HashSet<_>>();
    let p4_filter = p4_matcher.cloned();
    let p4_root = root.to_path_buf();
    let mut builder = WalkBuilder::new(root);
    builder
        .standard_filters(p4_matcher.is_some())
        .current_dir(root)
        .follow_links(false);
    builder.filter_entry(move |entry| {
        // Yield an expired entry so the outer loop can stop, rather than
        // rejecting entries and making next() scan the remaining siblings.
        // ignore applies its built-in ignore filters before this callback.
        if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
            return true;
        }
        let is_dir = entry.file_type().is_some_and(|x| x.is_dir());
        let name = entry.file_name().to_string_lossy();
        if name == ".git" || (is_dir && skip_dirs.contains(name.as_ref())) {
            return false;
        }
        if entry.path() == p4_root {
            return true;
        }
        !(is_dir
            && ((ordinary_paths_only && name.starts_with('.'))
                || p4_filter
                    .as_ref()
                    .is_some_and(|matcher| matcher.should_prune(entry.path()))))
    });
    builder
}

/// Collect ordinary paths first so hidden trees cannot consume their budget.
pub(crate) fn autocomplete_file_paths(
    root: &Path,
    respect_ignore_files: bool,
    max_candidates: usize,
    max_visited_entries: usize,
) -> anyhow::Result<Vec<PathBuf>> {
    autocomplete_file_paths_with_environment(
        root,
        respect_ignore_files,
        max_candidates,
        max_visited_entries,
        &P4Environment::process(),
    )
}

fn autocomplete_file_paths_with_environment(
    root: &Path,
    respect_ignore_files: bool,
    max_candidates: usize,
    max_visited_entries: usize,
    environment: &P4Environment,
) -> anyhow::Result<Vec<PathBuf>> {
    let p4_matcher = respect_ignore_files
        .then(|| P4Matcher::from_root(root, environment))
        .transpose()?;
    let mut paths = Vec::new();
    let mut visited = 0;
    for ordinary_paths_only in [true, false] {
        if paths.len() >= max_candidates || visited >= max_visited_entries {
            break;
        }
        let mut builder =
            workspace_walk_builder(root, &[], None, p4_matcher.as_ref(), ordinary_paths_only);
        builder
            .hidden(false)
            .require_git(false)
            .sort_by_file_path(|left, right| left.cmp(right));
        for entry in builder.build().take(max_visited_entries - visited) {
            visited += 1;
            let Ok(entry) = entry else { continue };
            if !entry.file_type().is_some_and(|ty| ty.is_file()) {
                continue;
            }
            let path = entry.path();
            let Ok(relative) = path.strip_prefix(root) else {
                continue;
            };
            let in_dotfolder = relative.parent().is_some_and(|parent| {
                parent
                    .components()
                    .any(|component| component.as_os_str().to_string_lossy().starts_with('.'))
            });
            if in_dotfolder == ordinary_paths_only
                || p4_matcher
                    .as_ref()
                    .is_some_and(|matcher| matcher.is_ignored(path, false))
            {
                continue;
            }
            paths.push(path.to_path_buf());
            if paths.len() >= max_candidates {
                break;
            }
        }
        if let Some(error) = p4_matcher.as_ref().and_then(|matcher| matcher.take_error()) {
            return Err(error);
        }
    }
    Ok(paths)
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn names(paths: &[PathBuf]) -> Vec<String> {
        let mut names = paths
            .iter()
            .map(|path| path.file_name().unwrap().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        names.sort();
        names
    }

    #[test]
    fn autocomplete_file_paths_apply_configured_perforce_rules_and_negations() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("generated")).unwrap();
        fs::write(
            temp.path().join("custom.ignore"),
            "generated/\n!generated/keep.rs\n",
        )
        .unwrap();
        fs::write(temp.path().join("generated/drop.rs"), "generated").unwrap();
        fs::write(temp.path().join("generated/keep.rs"), "kept").unwrap();
        let environment = P4Environment::with_vars([("P4IGNORE".into(), "custom.ignore".into())]);
        let collect = |respect_ignores| {
            autocomplete_file_paths_with_environment(
                temp.path(),
                respect_ignores,
                100,
                100,
                &environment,
            )
            .unwrap()
        };
        let filtered = names(&collect(true));
        assert!(filtered.contains(&"keep.rs".to_string()));
        assert!(!filtered.contains(&"drop.rs".to_string()));
        assert!(names(&collect(false)).contains(&"drop.rs".to_string()));
    }

    #[test]
    fn classify_walk_entry_records_walk_errors_and_missing_file_types() {
        let mut walk_error = WorkspaceVisitStatus {
            completed: true,
            ..WorkspaceVisitStatus::default()
        };
        assert!(classify_walk_entry(Err(()), &mut walk_error).is_none());
        assert_eq!(walk_error.walk_errors, 1);
        assert_eq!(walk_error.entries_omitted, 1);
        assert!(!walk_error.completed);

        let mut missing_file_type = WorkspaceVisitStatus {
            completed: true,
            ..WorkspaceVisitStatus::default()
        };
        assert!(classify_walk_entry(Ok(None), &mut missing_file_type).is_none());
        assert_eq!(missing_file_type.walk_errors, 0);
        assert_eq!(missing_file_type.entries_omitted, 1);
        assert!(!missing_file_type.completed);
    }

    #[test]
    fn directory_only_walk_reports_expired_deadline() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir_all(temp.path().join("nested/empty")).unwrap();
        fs::create_dir_all(temp.path().join(".hidden/empty")).unwrap();
        let walk = |deadline| {
            WorkspaceWalker::default()
                .visit_files_with_deadline(
                    WorkspaceWalkOptions {
                        root: temp.path(),
                        skip_dirs: &[],
                        cancel_interval: 32,
                    },
                    None,
                    deadline,
                    |_| panic!("directory-only tree must not visit files"),
                )
                .unwrap()
        };
        assert!(walk(None).completed);
        assert!(!walk(None).timed_out);
        let status = walk(Some(Instant::now()));
        assert!(!status.completed);
        assert!(status.timed_out);
        assert_eq!(status.walk_errors, 0);
        assert_eq!(status.entries_omitted, 0);
    }

    #[test]
    fn visit_files_respects_gitignore() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        fs::write(temp.path().join(".gitignore"), "ignored.txt\n").unwrap();
        fs::write(temp.path().join("ignored.txt"), "hidden").unwrap();
        fs::write(temp.path().join("visible.txt"), "shown").unwrap();
        let mut paths = Vec::new();
        WorkspaceWalker::default()
            .visit_files_with_deadline(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &[],
                    cancel_interval: 32,
                },
                None,
                None,
                |path| {
                    paths.push(path);
                    Ok(true)
                },
            )
            .unwrap();

        let names = names(&paths);
        assert!(names.contains(&"visible.txt".to_string()));
        assert!(!names.contains(&"ignored.txt".to_string()));
    }

    #[test]
    fn visit_files_includes_root_and_nested_agents_files() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::write(temp.path().join("AGENTS.md"), "root").unwrap();
        fs::create_dir(temp.path().join("nested")).unwrap();
        fs::write(temp.path().join("nested/AGENTS.md"), "nested").unwrap();
        let mut paths = Vec::new();
        WorkspaceWalker::default()
            .visit_files_with_deadline(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &[],
                    cancel_interval: 32,
                },
                None,
                None,
                |path| {
                    paths.push(path);
                    Ok(true)
                },
            )
            .unwrap();

        paths.sort();
        assert_eq!(
            paths,
            vec![
                temp.path().join("AGENTS.md"),
                temp.path().join("nested/AGENTS.md"),
            ]
        );
    }

    #[test]
    fn configured_skip_dirs_are_excluded() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir(temp.path().join("target")).unwrap();
        fs::write(temp.path().join("target/hidden.txt"), "hidden").unwrap();
        fs::create_dir(temp.path().join("node_modules")).unwrap();
        fs::write(temp.path().join("node_modules/visible.txt"), "shown").unwrap();
        let mut target_only = Vec::new();
        WorkspaceWalker::default()
            .visit_entries(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &["target"],
                    cancel_interval: 32,
                },
                None,
                |path, _| {
                    target_only.push(path.to_path_buf());
                    Ok(true)
                },
            )
            .unwrap();
        let target_names = names(&target_only);
        assert!(!target_names.contains(&"hidden.txt".to_string()));
        assert!(target_names.contains(&"visible.txt".to_string()));

        let mut both = Vec::new();
        WorkspaceWalker::default()
            .visit_entries(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &["target", "node_modules"],
                    cancel_interval: 32,
                },
                None,
                |path, _| {
                    both.push(path.to_path_buf());
                    Ok(true)
                },
            )
            .unwrap();
        let names = names(&both);
        assert!(!names.contains(&"hidden.txt".to_string()));
        assert!(!names.contains(&"visible.txt".to_string()));
    }

    #[test]
    fn p4ignore_defaults_and_nested_precedence_prune_directories() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir(temp.path().join("build")).unwrap();
        fs::create_dir(temp.path().join("nested")).unwrap();
        fs::create_dir(temp.path().join("nested/build")).unwrap();
        fs::write(temp.path().join(".p4ignore"), "build/\n!important.txt\n").unwrap();
        fs::write(temp.path().join("build/hidden.txt"), "").unwrap();
        fs::write(temp.path().join("nested/.p4ignore"), "!build/\n").unwrap();
        fs::write(temp.path().join("nested/build/visible.txt"), "").unwrap();
        fs::write(temp.path().join("visible.txt"), "").unwrap();
        let mut visited = Vec::new();
        WorkspaceWalker::default()
            .visit_entries_with_environment(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &[],
                    cancel_interval: 32,
                },
                None,
                &P4Environment::with_vars([]),
                false,
                |path, _| {
                    visited.push(path.to_path_buf());
                    Ok(true)
                },
            )
            .unwrap();
        let paths = visited
            .iter()
            .map(|path| {
                path.strip_prefix(temp.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect::<Vec<_>>();
        assert!(paths.contains(&"nested/build/visible.txt".to_string()));
        assert!(!paths.contains(&"build/hidden.txt".to_string()));
        assert!(paths.contains(&"visible.txt".to_string()));
    }

    #[test]
    fn p4ignore_git_compatible_syntax_is_applied_by_shared_walker() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir(temp.path().join("src")).unwrap();
        fs::create_dir(temp.path().join("logs")).unwrap();
        fs::write(
            temp.path().join(".p4ignore"),
            "# comment\n/*.tmp\n*.cache\nlogs/\n**/deep.txt\n",
        )
        .unwrap();
        for file in ["#kept.txt", "root.tmp", "data.cache", "src/deep.txt"] {
            if let Some(parent) = temp.path().join(file).parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(temp.path().join(file), "").unwrap();
        }
        fs::write(temp.path().join("logs/ignored.txt"), "").unwrap();
        fs::write(temp.path().join("src/kept.txt"), "").unwrap();
        let mut visited = Vec::new();
        WorkspaceWalker::default()
            .visit_entries_with_environment(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &[],
                    cancel_interval: 32,
                },
                None,
                &P4Environment::with_vars([]),
                false,
                |path, ty| {
                    if ty.is_file() {
                        visited.push(path.to_path_buf());
                    }
                    Ok(true)
                },
            )
            .unwrap();
        let paths = visited
            .iter()
            .map(|path| {
                path.strip_prefix(temp.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect::<Vec<_>>();
        assert!(paths.contains(&"src/kept.txt".to_string()));
        assert!(!paths.contains(&"root.tmp".to_string()));
        assert!(!paths.contains(&"data.cache".to_string()));
        assert!(!paths.contains(&"src/deep.txt".to_string()));
        assert!(!paths.contains(&"logs/ignored.txt".to_string()));
    }

    #[test]
    fn p4_negation_does_not_override_gitignore() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir(temp.path().join(".git")).unwrap();
        fs::write(temp.path().join(".gitignore"), "secret.txt\n").unwrap();
        fs::write(temp.path().join(".p4ignore"), "!secret.txt\n").unwrap();
        fs::write(temp.path().join("secret.txt"), "secret").unwrap();
        let mut paths = Vec::new();
        WorkspaceWalker::default()
            .visit_entries_with_environment(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &[],
                    cancel_interval: 32,
                },
                None,
                &P4Environment::with_vars([]),
                false,
                |path, ty| {
                    if ty.is_file() {
                        paths.push(path.to_path_buf());
                    }
                    Ok(true)
                },
            )
            .unwrap();
        assert!(!names(&paths).contains(&"secret.txt".to_string()));
    }

    #[test]
    fn ignored_directory_is_pruned_before_nested_p4ignore_is_loaded() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir(temp.path().join("generated")).unwrap();
        fs::write(temp.path().join(".p4ignore"), "generated/\n").unwrap();
        fs::write(temp.path().join("generated/.p4ignore"), "[\n").unwrap();
        fs::write(temp.path().join("generated/large.txt"), "large").unwrap();
        let mut paths = Vec::new();
        WorkspaceWalker::default()
            .visit_entries_with_environment(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &[],
                    cancel_interval: 32,
                },
                None,
                &P4Environment::with_vars([]),
                false,
                |path, _| {
                    paths.push(path.to_path_buf());
                    Ok(true)
                },
            )
            .unwrap();
        assert!(!names(&paths).contains(&"large.txt".to_string()));
    }

    #[test]
    fn descendant_negation_descends_without_returning_ignored_directory() {
        let temp = tempfile::TempDir::new().unwrap();
        fs::create_dir(temp.path().join("cache")).unwrap();
        fs::write(temp.path().join(".p4ignore"), "cache/\n!cache/keep.rs\n").unwrap();
        fs::write(temp.path().join("cache/generated.rs"), "").unwrap();
        fs::write(temp.path().join("cache/keep.rs"), "").unwrap();
        let mut visited = Vec::new();
        WorkspaceWalker::default()
            .visit_entries_with_environment(
                WorkspaceWalkOptions {
                    root: temp.path(),
                    skip_dirs: &[],
                    cancel_interval: 32,
                },
                None,
                &P4Environment::with_vars([]),
                false,
                |path, _| {
                    visited.push(path.to_path_buf());
                    Ok(true)
                },
            )
            .unwrap();
        let paths = visited
            .iter()
            .map(|path| {
                path.strip_prefix(temp.path())
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/")
            })
            .collect::<Vec<_>>();
        assert!(paths.contains(&"cache/keep.rs".to_string()));
        assert!(!paths.contains(&"cache".to_string()));
        assert!(!paths.contains(&"cache/generated.rs".to_string()));
    }
}
