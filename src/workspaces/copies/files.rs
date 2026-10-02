use super::{CopyOperation, git};
use crate::workspaces::{WorkspaceRoot, WorkspaceRootKind};
use anyhow::Context;
use cap_fs_ext::DirExt;
use cap_std::fs::Dir;
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    path::{Component, Path, PathBuf},
};

const MAX_ENTRIES: usize = 200_000;
const MAX_BYTES: u64 = 10 * 1024 * 1024 * 1024;

#[derive(Debug, PartialEq, Eq)]
enum Entry {
    Missing,
    Directory(u32),
    File {
        mode: u32,
        bytes: u64,
        hash: [u8; 32],
    },
    Link(PathBuf),
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Snapshot {
    pub(super) git: Option<git::SourceState>,
    entries: BTreeMap<PathBuf, Entry>,
}

impl Snapshot {
    pub(super) fn capture(
        root: &WorkspaceRoot,
        operation: &CopyOperation<'_>,
    ) -> anyhow::Result<Self> {
        operation.check()?;
        anyhow::ensure!(
            fs::canonicalize(&root.source_path)? == root.source_path,
            "source root changed"
        );
        let dir = Dir::open_ambient_dir(&root.source_path, cap_std::ambient_authority())?;
        let git = match root.kind {
            WorkspaceRootKind::Git => {
                Some(git::SourceState::capture(&root.source_path, operation)?)
            }
            WorkspaceRootKind::Directory => None,
        };
        let mut paths = BTreeSet::new();
        if let Some(state) = &git {
            for path in state.paths.split_terminator('\0') {
                let path = PathBuf::from(path);
                validate_relative(&path)?;
                for parent in path
                    .ancestors()
                    .filter(|parent| !parent.as_os_str().is_empty())
                {
                    paths.insert(parent.to_path_buf());
                    anyhow::ensure!(paths.len() <= MAX_ENTRIES, "workspace exceeds entry limit");
                }
            }
        } else {
            walk(&dir, Path::new(""), &mut paths, operation)?;
        }
        anyhow::ensure!(
            paths.len() <= MAX_ENTRIES,
            "workspace exceeds {MAX_ENTRIES} entries"
        );
        let mut bytes = 0;
        let mut entries = BTreeMap::new();
        for path in paths {
            operation.check()?;
            let (parent, name) = match open_parent(&dir, &path) {
                Ok(parent) => parent,
                Err(error)
                    if error.downcast_ref::<std::io::Error>().is_some_and(|error| {
                        matches!(
                            error.kind(),
                            std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory
                        )
                    }) =>
                {
                    entries.insert(path, Entry::Missing);
                    continue;
                }
                Err(error) => return Err(error),
            };
            let metadata = match parent.symlink_metadata(&name) {
                Ok(metadata) => metadata,
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                    entries.insert(path, Entry::Missing);
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            anyhow::ensure!(
                name != Path::new(".git"),
                "nested Git repositories are unsupported"
            );
            let entry = if metadata.is_symlink() {
                let target = parent.read_link(&name)?;
                anyhow::ensure!(
                    !target.is_absolute(),
                    "absolute symlinks are unsupported: {}",
                    path.display()
                );
                let resolved = path.parent().unwrap().join(&target);
                let absolute =
                    crate::path_utils::lexical_normalize(&root.source_path.join(&resolved));
                anyhow::ensure!(
                    absolute.starts_with(&root.source_path),
                    "symlink escapes root: {}",
                    path.display()
                );
                // Capability canonicalization rejects escapes through another link too.
                dir.canonicalize(&resolved)
                    .with_context(|| format!("unsafe or dangling symlink: {}", path.display()))?;
                Entry::Link(target)
            } else if metadata.is_dir() {
                let child = parent.open_dir_nofollow(&name)?;
                anyhow::ensure!(
                    !child.try_exists(".git")?,
                    "nested Git repositories are unsupported"
                );
                Entry::Directory(mode(child.into_std_file().metadata()?.permissions()))
            } else if metadata.is_file() {
                bytes += metadata.len();
                anyhow::ensure!(bytes <= MAX_BYTES, "workspace exceeds copy byte limit");
                let mut file = open_file(&parent, &name)?;
                let before = file.metadata()?;
                let (size, hash) = transfer(&mut file, &mut std::io::sink(), operation)?;
                let after = file.metadata()?;
                anyhow::ensure!(
                    before.len() == after.len()
                        && before.modified()? == after.modified()?
                        && size == before.len(),
                    "source changed while reading {}",
                    path.display()
                );
                Entry::File {
                    mode: mode(before.permissions()),
                    bytes: size,
                    hash,
                }
            } else {
                anyhow::bail!("special files are unsupported: {}", path.display());
            };
            entries.insert(path, entry);
        }
        Ok(Self { git, entries })
    }

    pub(super) fn copy_to(
        &self,
        source: &Path,
        target: &Path,
        operation: &CopyOperation<'_>,
    ) -> anyhow::Result<()> {
        let source = Dir::open_ambient_dir(source, cap_std::ambient_authority())?;
        // Targets are new, owner-private directories; no source link is followed.
        for (path, entry) in &self.entries {
            operation.check()?;
            let destination = target.join(path);
            match entry {
                Entry::Missing => {}
                Entry::Directory(_) => fs::create_dir_all(&destination)?,
                Entry::Link(link) => {
                    #[cfg(unix)]
                    std::os::unix::fs::symlink(link, &destination)?;
                    #[cfg(not(unix))]
                    {
                        let _ = link;
                        anyhow::bail!("copying symlinks requires Unix");
                    }
                }
                Entry::File { mode, bytes, hash } => {
                    let (parent, name) = open_parent(&source, path)?;
                    let mut input = open_file(&parent, &name)?;
                    let mut output = fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(&destination)?;
                    let (size, actual) = transfer(&mut input, &mut output, operation)?;
                    anyhow::ensure!(
                        size == *bytes && actual == *hash && mode_from_file(&input)? == *mode,
                        "source changed while copying {}",
                        path.display()
                    );
                    set_mode(&destination, *mode)?;
                    output.sync_all()?;
                }
            }
        }
        // Apply directory modes after creating their contents (including read-only dirs).
        for (path, entry) in self.entries.iter().rev() {
            if let Entry::Directory(mode) = entry {
                set_mode(&target.join(path), *mode)?;
            }
        }
        Ok(())
    }
}

fn walk(
    dir: &Dir,
    prefix: &Path,
    paths: &mut BTreeSet<PathBuf>,
    operation: &CopyOperation<'_>,
) -> anyhow::Result<()> {
    anyhow::ensure!(
        prefix.components().count() <= 128,
        "workspace directory nesting exceeds limit"
    );
    for entry in dir.entries()? {
        operation.check()?;
        let entry = entry?;
        let name = entry.file_name();
        anyhow::ensure!(name != ".git", "nested Git repositories are unsupported");
        let path = prefix.join(&name);
        paths.insert(path.clone());
        anyhow::ensure!(paths.len() <= MAX_ENTRIES, "workspace exceeds entry limit");
        if entry.file_type()?.is_dir() {
            walk(&dir.open_dir_nofollow(&name)?, &path, paths, operation)?;
        }
    }
    Ok(())
}

fn validate_relative(path: &Path) -> anyhow::Result<()> {
    anyhow::ensure!(
        !path.as_os_str().is_empty()
            && path.components().count() <= 128
            && path
                .components()
                .all(|part| matches!(part, Component::Normal(_))),
        "unsafe relative path: {}",
        path.display()
    );
    Ok(())
}

fn open_parent(dir: &Dir, path: &Path) -> anyhow::Result<(Dir, PathBuf)> {
    validate_relative(path)?;
    let mut parent = dir.try_clone()?;
    for component in path.parent().unwrap().components() {
        parent = parent.open_dir_nofollow(component.as_os_str())?;
    }
    Ok((parent, PathBuf::from(path.file_name().unwrap())))
}

fn open_file(dir: &Dir, name: &Path) -> anyhow::Result<fs::File> {
    let mut options = cap_std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use cap_std::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
    }
    let file = dir.open_with(name, &options)?.into_std();
    anyhow::ensure!(file.metadata()?.is_file(), "source is not a regular file");
    Ok(file)
}

fn transfer(
    input: &mut impl Read,
    output: &mut impl Write,
    operation: &CopyOperation<'_>,
) -> anyhow::Result<(u64, [u8; 32])> {
    let mut hash = Sha256::new();
    let mut bytes = 0;
    let mut buffer = [0; 64 * 1024];
    loop {
        operation.check()?;
        let count = input.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        bytes += count as u64;
        anyhow::ensure!(bytes <= MAX_BYTES, "file exceeds copy byte limit");
        hash.update(&buffer[..count]);
        output.write_all(&buffer[..count])?;
    }
    Ok((bytes, hash.finalize().into()))
}

fn mode_from_file(file: &fs::File) -> anyhow::Result<u32> {
    Ok(mode(file.metadata()?.permissions()))
}
fn mode(permissions: fs::Permissions) -> u32 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.mode() & 0o7777
    }
    #[cfg(not(unix))]
    {
        u32::from(permissions.readonly())
    }
}
fn set_mode(path: &Path, mode: u32) -> anyhow::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(mode))?;
    }
    #[cfg(not(unix))]
    {
        let mut permissions = fs::metadata(path)?.permissions();
        permissions.set_readonly(mode != 0);
        fs::set_permissions(path, permissions)?;
    }
    Ok(())
}

/// Sync held handles without following copied symlinks before publishing any manifest.
pub(super) fn sync_tree(path: &Path, operation: &CopyOperation<'_>) -> anyhow::Result<()> {
    fn sync(dir: &Dir, operation: &CopyOperation<'_>, depth: usize) -> anyhow::Result<()> {
        anyhow::ensure!(depth <= 132, "copied directory nesting exceeds limit");
        for entry in dir.entries()? {
            operation.check()?;
            let entry = entry?;
            let name = entry.file_name();
            let kind = entry.file_type()?;
            if kind.is_dir() {
                sync(&dir.open_dir_nofollow(&name)?, operation, depth + 1)?;
            } else if kind.is_file() {
                open_file(dir, Path::new(&name))?.sync_all()?;
            } else {
                anyhow::ensure!(kind.is_symlink(), "special file in copied root");
            }
        }
        dir.try_clone()?.into_std_file().sync_all()?;
        Ok(())
    }
    sync(
        &Dir::open_ambient_dir(path, cap_std::ambient_authority())?,
        operation,
        0,
    )
}

/// Copied read-only directory modes must not make rollback/recovery impossible.
pub(super) fn remove_tree(path: &Path) -> anyhow::Result<()> {
    fn make_writable(dir: &Dir, depth: usize) -> anyhow::Result<()> {
        anyhow::ensure!(
            depth <= 132,
            "cleanup directory nesting exceeds limit; remove manually"
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            dir.try_clone()?
                .into_std_file()
                .set_permissions(fs::Permissions::from_mode(0o700))?;
        }
        for entry in dir.entries()? {
            let entry = entry?;
            if entry.file_type()?.is_dir() {
                make_writable(&dir.open_dir_nofollow(entry.file_name())?, depth + 1)?;
            }
        }
        Ok(())
    }
    match Dir::open_ambient_dir(path, cap_std::ambient_authority()) {
        Ok(dir) => make_writable(&dir, 0)?,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }
    fs::remove_dir_all(path)?;
    Ok(())
}
