use super::{CopyOperation, files::Snapshot};
use crate::{
    persistence::{open_regular_file, read_regular_file_bounded},
    tools::process::{BoundedChildProcessLimits, run_bounded_child_process},
    workspaces::WorkspaceRoot,
};
use anyhow::Context;
use std::{
    fs,
    path::Path,
    process::{Command, Stdio},
    time::Duration,
};

const MAX_GIT_OUTPUT: usize = 32 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct SourceState {
    pub(super) head: String,
    pub(super) paths: String,
    index: Vec<u8>,
    refs: String,
    config: String,
    remotes: Vec<Remote>,
    identity: Vec<(String, String)>,
}

#[derive(Debug, PartialEq, Eq)]
struct Remote {
    name: String,
    fetch: Vec<String>,
    push: Vec<String>,
}

impl SourceState {
    pub(super) fn capture(source: &Path, operation: &CopyOperation<'_>) -> anyhow::Result<Self> {
        let top = run(source, &["rev-parse", "--show-toplevel"], operation)?;
        anyhow::ensure!(
            fs::canonicalize(top.trim_end_matches('\n'))? == source,
            "Git source must be a repository root"
        );
        anyhow::ensure!(
            run(source, &["rev-parse", "--is-shallow-repository"], operation)?.trim() == "false",
            "shallow repositories are unsupported"
        );
        let config = run(
            source,
            &["config", "--null", "--list", "--local"],
            operation,
        )?;
        for entry in config.split_terminator('\0') {
            let (key, value) = entry
                .split_once('\n')
                .context("invalid Git configuration")?;
            anyhow::ensure!(
                !(key == "extensions.partialclone"
                    || key.ends_with(".promisor")
                    || key == "core.sparsecheckout" && value != "false"
                    || key == "extensions.worktreeconfig"),
                "partial, sparse, and worktree-specific configurations are unsupported"
            );
        }
        anyhow::ensure!(
            run(source, &["rev-parse", "--shared-index-path"], operation)?
                .trim()
                .is_empty(),
            "split indexes are unsupported"
        );
        let stage = run(source, &["ls-files", "--stage", "-z"], operation)?;
        anyhow::ensure!(
            !stage
                .split_terminator('\0')
                .any(|entry| entry.starts_with("160000 ")),
            "submodules are unsupported"
        );
        let flags = run(source, &["ls-files", "-v", "-z"], operation)?;
        anyhow::ensure!(
            !flags
                .split_terminator('\0')
                .any(|entry| entry.starts_with('S')
                    || entry.as_bytes().first().is_some_and(u8::is_ascii_lowercase)),
            "skip-worktree and assume-unchanged indexes are unsupported"
        );
        let index_path = run(
            source,
            &["rev-parse", "--path-format=absolute", "--git-path", "index"],
            operation,
        )?;
        let index = read_regular_file_bounded(
            &open_regular_file(Path::new(index_path.trim_end_matches('\n')), false)?,
            64 * 1024 * 1024,
        )?;
        let head = run(
            source,
            &["rev-parse", "--verify", "HEAD^{commit}"],
            operation,
        )?
        .trim()
        .to_owned();
        let refs = run(source, &["show-ref", "--head"], operation)?;
        let mut paths = run(source, &["ls-files", "--cached", "-z"], operation)?;
        paths.push_str(&run(
            source,
            &["ls-files", "--others", "--exclude-standard", "-z"],
            operation,
        )?);
        let mut remotes = Vec::new();
        for name in run(source, &["remote"], operation)?.lines() {
            let fetch = urls(source, name, false, operation)?;
            let push = urls(source, name, true, operation)?;
            remotes.push(Remote {
                name: name.to_owned(),
                fetch,
                push,
            });
        }
        let mut identity = Vec::new();
        for entry in config.split_terminator('\0') {
            let (key, value) = entry.split_once('\n').unwrap();
            if matches!(key, "user.name" | "user.email") {
                identity.push((key.to_owned(), value.to_owned()));
            }
        }
        Ok(Self {
            head,
            paths,
            index,
            refs,
            config,
            remotes,
            identity,
        })
    }
}

fn urls(
    source: &Path,
    name: &str,
    push: bool,
    operation: &CopyOperation<'_>,
) -> anyhow::Result<Vec<String>> {
    let mut args = vec!["remote", "get-url", "--all"];
    if push {
        args.push("--push");
    }
    args.push(name);
    run(source, &args, operation)?
        .lines()
        .map(|url| {
            // Resolve existing ancestors before relocation, including symlinks. Missing
            // destination suffixes remain unchanged (for example, a future push repo).
            if !url.contains(':') && !Path::new(url).is_absolute() && !url.starts_with('~') {
                let path = source.join(url);
                for ancestor in path.ancestors() {
                    match fs::canonicalize(ancestor) {
                        Ok(base) => {
                            return Ok(base
                                .join(path.strip_prefix(ancestor)?)
                                .to_string_lossy()
                                .into_owned());
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
                        Err(error) => return Err(error.into()),
                    }
                }
                anyhow::bail!("cannot resolve local Git destination");
            }
            Ok(url.to_owned())
        })
        .collect()
}

pub(super) fn copy_repository(
    root: &WorkspaceRoot,
    target: &Path,
    name: &str,
    snapshot: &Snapshot,
    operation: &CopyOperation<'_>,
) -> anyhow::Result<String> {
    let state = snapshot.git.as_ref().context("missing Git snapshot")?;
    run(
        &root.source_path,
        &["check-ref-format", "--branch", name],
        operation,
    )?;
    let branch = format!("refs/heads/{name}");
    anyhow::ensure!(
        !state.refs.lines().any(|line| line
            .split_once(' ')
            .is_some_and(|(_, reference)| reference == branch)),
        "session branch already exists: {name}"
    );
    // Local clones copy dirty index objects too. Alternates are temporary dependencies;
    // repack with the copied index installed imports everything used by refs and index.
    let source = root
        .source_path
        .to_str()
        .context("non-UTF-8 repository paths are unsupported")?;
    let target_text = target
        .to_str()
        .context("non-UTF-8 copy paths are unsupported")?;
    super::create_private_dir(target)?;
    run(
        &root.source_path,
        &[
            "clone",
            "--local",
            "--no-hardlinks",
            "--no-checkout",
            "--template=",
            "--",
            source,
            target_text,
        ],
        operation,
    )?;
    let existing = run(target, &["for-each-ref", "--format=%(refname)"], operation)?;
    anyhow::ensure!(
        !existing.lines().any(|reference| reference == branch),
        "session branch already exists: {name}"
    );
    run(target, &["update-ref", &branch, &state.head], operation)?;
    run(target, &["symbolic-ref", "HEAD", &branch], operation)?;
    run(target, &["config", "core.fsmonitor", "false"], operation)?;
    // Install an unmodified index; Git decides staged state independently of copied bytes.
    fs::write(target.join(".git/index"), &state.index)?;
    snapshot.copy_to(&root.source_path, target, operation)?;
    run(target, &["repack", "-a", "-d"], operation)?;
    for file in ["alternates", "http-alternates"] {
        let path = target.join(".git/objects/info").join(file);
        if path.try_exists()? {
            fs::remove_file(path)?;
        }
    }
    verify_owned_objects(&target.join(".git/objects"), operation)?;
    run(target, &["fsck", "--full", "--no-reflogs"], operation)?;
    run(target, &["remote", "remove", "origin"], operation)?;
    for remote in &state.remotes {
        for url in &remote.fetch {
            run(
                target,
                &[
                    "config",
                    "--add",
                    &format!("remote.{}.url", remote.name),
                    url,
                ],
                operation,
            )?;
        }
        for url in &remote.push {
            run(
                target,
                &[
                    "config",
                    "--add",
                    &format!("remote.{}.pushurl", remote.name),
                    url,
                ],
                operation,
            )?;
        }
        run(
            target,
            &[
                "config",
                "--add",
                &format!("remote.{}.fetch", remote.name),
                &format!("+refs/heads/*:refs/remotes/{}/*", remote.name),
            ],
            operation,
        )?;
    }
    // No synthetic origin: a source without remotes remains without remotes.
    for (key, value) in &state.identity {
        run(target, &["config", key, value], operation)?;
    }
    fs::File::open(target.join(".git/index"))?.sync_all()?;
    Ok(state.head.clone())
}

fn verify_owned_objects(path: &Path, operation: &CopyOperation<'_>) -> anyhow::Result<()> {
    fn verify(path: &Path, operation: &CopyOperation<'_>, depth: usize) -> anyhow::Result<()> {
        anyhow::ensure!(depth <= 128, "Git object directory nesting exceeds limit");
        for entry in fs::read_dir(path)? {
            operation.check()?;
            let entry = entry?;
            let metadata = fs::symlink_metadata(entry.path())?;
            anyhow::ensure!(
                !metadata.is_symlink(),
                "Git object storage contains a symlink"
            );
            if metadata.is_dir() {
                verify(&entry.path(), operation, depth + 1)?;
            } else {
                anyhow::ensure!(
                    metadata.is_file(),
                    "Git object storage contains a special file"
                );
                #[cfg(unix)]
                {
                    use std::os::unix::fs::MetadataExt;
                    anyhow::ensure!(
                        metadata.nlink() == 1,
                        "Git object storage contains shared hardlinks"
                    );
                }
            }
        }
        Ok(())
    }
    verify(path, operation, 0)
}

pub(super) fn run(
    cwd: &Path,
    args: &[&str],
    operation: &CopyOperation<'_>,
) -> anyhow::Result<String> {
    operation.check()?;
    let mut command = Command::new("git");
    command
        .current_dir(cwd)
        .args([
            "--no-pager",
            "--literal-pathspecs",
            "-c",
            "core.fsmonitor=false",
            "-c",
            "core.hooksPath=/dev/null",
            "-c",
            "core.sparseCheckout=false",
        ])
        .args(args);
    for (name, _) in std::env::vars_os() {
        if name.to_string_lossy().starts_with("GIT_") {
            command.env_remove(name);
        }
    }
    command
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("LC_ALL", "C")
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    let output = run_bounded_child_process(
        command.spawn()?,
        BoundedChildProcessLimits {
            stdout_max_bytes: MAX_GIT_OUTPUT,
            stderr_max_bytes: 16 * 1024,
            timeout: operation
                .deadline
                .saturating_duration_since(std::time::Instant::now()),
            poll_interval: Duration::from_millis(10),
        },
        operation.cancellation,
    )?;
    operation.check()?;
    anyhow::ensure!(
        !output.timed_out && output.status.is_some_and(|status| status.success()),
        "Git {} failed: {}",
        args.first().unwrap_or(&""),
        output.stderr.trim()
    );
    anyhow::ensure!(
        !output.stdout_truncated && !output.stdout.contains('\u{fffd}'),
        "Git output is too large or not UTF-8"
    );
    anyhow::ensure!(
        output.cleanup_warning.is_none(),
        "Git process cleanup incomplete"
    );
    Ok(output.stdout)
}
