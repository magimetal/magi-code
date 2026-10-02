use super::*;
use tempfile::TempDir;

pub(super) fn command(path: &Path, args: &[&str]) -> String {
    git::run(
        path,
        args,
        &CopyOperation {
            cancellation: &AgentCancellation::default(),
            deadline: Instant::now() + Duration::from_secs(30),
        },
    )
    .unwrap()
}
pub(super) fn repository(temp: &TempDir, name: &str) -> PathBuf {
    let path = temp.path().join(name);
    fs::create_dir_all(&path).unwrap();
    command(&path, &["init", "-b", "main"]);
    command(&path, &["config", "user.name", "Workspace Test"]);
    command(
        &path,
        &["config", "user.email", "workspace@example.invalid"],
    );
    fs::write(path.join("file"), b"base\n").unwrap();
    command(&path, &["add", "."]);
    command(&path, &["commit", "-m", "base"]);
    fs::canonicalize(path).unwrap()
}
pub(super) fn store(temp: &TempDir) -> WorkspaceStore {
    WorkspaceStore::for_config_root(&temp.path().join("config"))
}
pub(super) fn create(
    store: &WorkspaceStore,
    workspace: &WorkspaceManifest,
    name: &str,
) -> ActiveInstanceManifest {
    store
        .create_isolated_instance(&workspace.id, name, &AgentCancellation::default())
        .unwrap()
}
pub(super) fn root(
    store: &WorkspaceStore,
    instance: &ActiveInstanceManifest,
    index: usize,
) -> PathBuf {
    store
        .instance_root_path(
            &instance.workspace_id,
            &instance.id,
            &instance.roots.roots[index].alias,
        )
        .unwrap()
}

#[test]
fn multi_root_copies_preserve_dirty_index_and_worktree_and_route_by_alias() {
    let temp = TempDir::new().unwrap();
    let first = repository(&temp, "first");
    let second = repository(&temp, "second");
    let folder = temp.path().join("notes");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join(".env"), "ordinary folder content").unwrap();
    fs::create_dir(folder.join("empty")).unwrap();
    fs::write(
        first.join(".gitignore"),
        ".env\nnode_modules/\ntracked-ignored\n",
    )
    .unwrap();
    fs::write(first.join("tracked-ignored"), "tracked").unwrap();
    fs::write(first.join("deleted"), "remove").unwrap();
    fs::write(first.join("rename-me"), "rename").unwrap();
    fs::create_dir(first.join("deleted-directory")).unwrap();
    fs::write(
        first.join("deleted-directory/file"),
        "deleted directory content",
    )
    .unwrap();
    command(&first, &["add", "deleted-directory"]);
    command(&first, &["add", ".gitignore", "deleted", "rename-me"]);
    command(&first, &["add", "-f", "tracked-ignored"]);
    command(&first, &["commit", "-m", "fixtures"]);
    fs::write(first.join("tracked-ignored"), "dirty tracked ignored").unwrap();
    fs::write(first.join("file"), [0, 255, 1, 2]).unwrap();
    fs::write(first.join("addition"), "staged addition").unwrap();
    command(&first, &["add", "file", "addition"]);
    fs::write(first.join("file"), [0, 254, 3, 4]).unwrap();
    fs::write(first.join("addition"), "unstaged addition edit").unwrap();
    fs::remove_file(first.join("deleted")).unwrap();
    fs::remove_dir_all(first.join("deleted-directory")).unwrap();
    command(&first, &["mv", "rename-me", "renamed"]);
    fs::write(first.join("untracked"), [0, 253]).unwrap();
    fs::write(first.join(".env"), "secret ignored").unwrap();
    fs::create_dir(first.join("node_modules")).unwrap();
    fs::write(first.join("node_modules/ignored"), "ignored").unwrap();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::write(first.join("executable"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(first.join("executable"), fs::Permissions::from_mode(0o755)).unwrap();
        std::os::unix::fs::symlink("tracked-ignored", first.join("link")).unwrap();
    }
    let original_status = command(&first, &["status", "--porcelain=v1"]);
    let original_index = command(&first, &["ls-files", "--stage"]);
    let app = store(&temp);
    let workspace = app
        .create_workspace("Product", &[first.clone(), second.clone(), folder.clone()])
        .unwrap();
    let a = create(&app, &workspace, "session-a");
    let b = create(&app, &workspace, "session-b");
    let a_first = root(&app, &a, 0);
    let b_first = root(&app, &b, 0);
    assert_eq!(
        command(&a_first, &["status", "--porcelain=v1"]),
        original_status
    );
    assert_eq!(command(&a_first, &["ls-files", "--stage"]), original_index);
    assert_eq!(fs::read(a_first.join("file")).unwrap(), [0, 254, 3, 4]);
    assert!(!a_first.join(".env").exists());
    assert!(!a_first.join("node_modules").exists());
    assert!(a_first.join("tracked-ignored").exists());
    assert_eq!(
        fs::read(root(&app, &a, 2).join(".env")).unwrap(),
        b"ordinary folder content"
    );
    assert!(root(&app, &a, 2).join("empty").is_dir());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(a_first.join("executable"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o755
        );
        assert_eq!(
            fs::read_link(a_first.join("link")).unwrap(),
            PathBuf::from("tracked-ignored")
        );
    }
    for (index, source) in [first.clone(), second.clone()].iter().enumerate() {
        let copied = root(&app, &a, index);
        assert_eq!(
            command(&copied, &["rev-parse", "HEAD"]),
            command(source, &["rev-parse", "HEAD"])
        );
        assert_eq!(
            command(&copied, &["branch", "--show-current"]).trim(),
            "session-a"
        );
        assert!(command(&copied, &["remote"]).is_empty());
    }
    fs::write(a_first.join("file"), "only A").unwrap();
    command(&a_first, &["add", "-A"]);
    command(&a_first, &["commit", "-m", "A only"]);
    assert_eq!(
        command(&first, &["status", "--porcelain=v1"]),
        original_status
    );
    assert_eq!(
        command(&b_first, &["status", "--porcelain=v1"]),
        original_status
    );
    assert!(
        app.instance_root_path(&workspace.id, &a.id, "missing")
            .is_err()
    );
    fs::remove_dir_all(
        app.workspace_dir(&workspace.id)
            .join(COPIES_DIR)
            .join(a.id.to_string()),
    )
    .unwrap();
    fs::remove_dir_all(first).unwrap();
    fs::remove_dir_all(second).unwrap();
    fs::write(b_first.join("survives"), "B").unwrap();
    command(&b_first, &["diff", "--binary"]);
    command(&b_first, &["add", "-A"]);
    command(&b_first, &["commit", "-m", "B survives"]);
    assert!(command(&b_first, &["status", "--porcelain=v1"]).is_empty());
}

#[test]
fn alternates_and_linked_worktrees_become_self_contained() {
    let temp = TempDir::new().unwrap();
    let base = repository(&temp, "base");
    let borrowed = temp.path().join("borrowed");
    command(
        temp.path(),
        &[
            "clone",
            "--shared",
            base.to_str().unwrap(),
            borrowed.to_str().unwrap(),
        ],
    );
    fs::write(
        borrowed.join(".git/objects/info/alternates"),
        "../../../base/.git/objects\n",
    )
    .unwrap();
    command(&borrowed, &["config", "user.name", "Workspace Test"]);
    command(
        &borrowed,
        &["config", "user.email", "workspace@example.invalid"],
    );
    fs::write(borrowed.join("staged"), "index-only object").unwrap();
    command(&borrowed, &["add", "staged"]);
    fs::write(borrowed.join("staged"), "worktree divergence").unwrap();
    let linked = temp.path().join("linked");
    command(
        &base,
        &[
            "worktree",
            "add",
            "-b",
            "linked-source",
            linked.to_str().unwrap(),
        ],
    );
    let app = store(&temp);
    let workspace = app
        .create_workspace("Borrowed", &[borrowed.clone(), linked.clone()])
        .unwrap();
    let instance = create(&app, &workspace, "independent");
    let copied_borrowed = root(&app, &instance, 0);
    let copied_linked = root(&app, &instance, 1);
    assert!(
        !copied_borrowed
            .join(".git/objects/info/alternates")
            .exists()
    );
    fs::remove_dir_all(borrowed).unwrap();
    fs::remove_dir_all(linked).unwrap();
    fs::remove_dir_all(base).unwrap();
    assert_eq!(
        command(&copied_borrowed, &["show", ":staged"]),
        "index-only object"
    );
    assert_eq!(
        fs::read(copied_borrowed.join("staged")).unwrap(),
        b"worktree divergence"
    );
    for path in [copied_borrowed, copied_linked] {
        command(&path, &["fsck", "--full"]);
        command(&path, &["status"]);
        command(&path, &["diff"]);
        fs::write(path.join("survives"), "independent").unwrap();
        command(&path, &["add", "-A"]);
        command(&path, &["commit", "-m", "survives"]);
    }
}

#[test]
fn relative_named_fetch_and_push_destinations_keep_original_meaning() {
    let temp = TempDir::new().unwrap();
    let source = repository(&temp, "source");
    command(temp.path(), &["init", "--bare", "fetch.git"]);
    command(temp.path(), &["init", "--bare", "push.git"]);
    command(&source, &["remote", "add", "upstream", "../fetch.git"]);
    command(
        &source,
        &["remote", "set-url", "--push", "upstream", "../push.git"],
    );
    command(
        &source,
        &[
            "remote",
            "add",
            "network",
            // This URL stays a network destination; tests never contact it.
            "https://example.invalid/repository.git",
        ],
    );
    command(&source, &["remote", "add", "future", "../future.git"]);
    let app = store(&temp);
    let workspace = app.create_workspace("Remotes", &[source]).unwrap();
    let instance = create(&app, &workspace, "remote-session");
    let path = root(&app, &instance, 0);
    for (push, destination) in [(false, "fetch.git"), (true, "push.git")] {
        let args = if push {
            vec!["remote", "get-url", "--push", "upstream"]
        } else {
            vec!["remote", "get-url", "upstream"]
        };
        let url = command(&path, &args);
        assert!(Path::new(url.trim()).is_absolute());
        assert_eq!(
            fs::canonicalize(url.trim()).unwrap(),
            fs::canonicalize(temp.path().join(destination)).unwrap()
        );
    }
    command(&path, &["fetch", "upstream"]);
    command(
        &path,
        &["push", "upstream", "HEAD:refs/heads/remote-session"],
    );
    assert_eq!(
        command(
            &temp.path().join("push.git"),
            &["rev-parse", "refs/heads/remote-session"]
        ),
        command(&path, &["rev-parse", "HEAD"])
    );
    fs::remove_dir_all(&workspace.roots.roots[0].source_path).unwrap();
    command(&path, &["fetch", "upstream"]);
    command(
        &path,
        &["push", "upstream", "HEAD:refs/heads/after-source-removal"],
    );
    command(temp.path(), &["init", "--bare", "future.git"]);
    command(&path, &["push", "future", "HEAD:refs/heads/future"]);
    assert_eq!(
        command(&path, &["remote", "get-url", "network"]).trim(),
        "https://example.invalid/repository.git"
    );
    assert!(
        !command(&path, &["remote"])
            .lines()
            .any(|name| name == "origin")
    );
}

#[test]
fn unsupported_git_layouts_and_branch_collisions_never_publish_instances() {
    for layout in [
        "shallow",
        "partial",
        "sparse",
        "split",
        "collision",
        "non-head-collision",
        "invalid-branch",
    ] {
        let temp = TempDir::new().unwrap();
        let source = repository(&temp, "source");
        match layout {
            "shallow" => fs::write(
                source.join(".git/shallow"),
                command(&source, &["rev-parse", "HEAD"]),
            )
            .unwrap(),
            "partial" => {
                command(&source, &["config", "remote.origin.promisor", "true"]);
            }
            "sparse" => {
                command(&source, &["sparse-checkout", "init", "--cone"]);
            }
            "split" => {
                command(&source, &["update-index", "--split-index"]);
            }
            "non-head-collision" => {
                command(&source, &["branch", "copy"]);
            }
            _ => {}
        }
        let app = store(&temp);
        let workspace = app.create_workspace("Reject", &[source]).unwrap();
        let name = match layout {
            "collision" => "main",
            "invalid-branch" => "bad name",
            _ => "copy",
        };
        assert!(
            app.create_isolated_instance(&workspace.id, name, &AgentCancellation::default())
                .is_err(),
            "{layout}"
        );
        assert!(app.list_instances(&workspace.id).unwrap().0.is_empty());
        let parent = app.workspace_dir(&workspace.id).join(COPIES_DIR);
        if parent.exists() {
            assert_eq!(fs::read_dir(parent).unwrap().count(), 0);
        }
    }
}

#[test]
fn nested_roots_and_configuration_overlap_are_rejected() {
    let temp = TempDir::new().unwrap();
    let outer = temp.path().join("outer");
    let inner = outer.join("inner");
    fs::create_dir_all(&inner).unwrap();
    let app = store(&temp);
    for roots in [
        vec![outer, inner],
        vec![temp.path().to_path_buf()],
        vec![temp.path().join("config")],
    ] {
        let workspace = app.create_workspace("Overlap", &roots).unwrap();
        assert!(
            app.create_isolated_instance(&workspace.id, "copy", &AgentCancellation::default())
                .is_err()
        );
        assert!(app.list_instances(&workspace.id).unwrap().0.is_empty());
    }
}

#[cfg(unix)]
#[test]
fn root_n_failure_and_escaping_symlinks_leave_no_ready_instance() {
    let temp = TempDir::new().unwrap();
    let source = repository(&temp, "first");
    let folder = temp.path().join("second");
    fs::create_dir(&folder).unwrap();
    fs::write(temp.path().join("outside"), "do not copy").unwrap();
    std::os::unix::fs::symlink("../outside", folder.join("escape")).unwrap();
    let app = store(&temp);
    let workspace = app.create_workspace("Failure", &[source, folder]).unwrap();
    let error = app
        .create_isolated_instance(&workspace.id, "copy", &AgentCancellation::default())
        .unwrap_err();
    assert!(
        format!("{error:#}").contains("symlink escapes root"),
        "{error:#}"
    );
    assert!(app.list_instances(&workspace.id).unwrap().0.is_empty());
    assert_eq!(
        fs::read_dir(app.workspace_dir(&workspace.id).join(COPIES_DIR))
            .unwrap()
            .count(),
        0
    );
}

#[test]
fn recovery_removes_unpublished_copies_but_retains_ready_and_incompatible_records() {
    let temp = TempDir::new().unwrap();
    let source = repository(&temp, "source");
    let app = store(&temp);
    let workspace = app.create_workspace("Recover", &[source]).unwrap();
    let instance = create(&app, &workspace, "ready");
    let path = root(&app, &instance, 0);
    let parent = app.workspace_dir(&workspace.id).join(COPIES_DIR);
    create_private_dir(&parent.join(format!(
        "{COPY_STAGING_PREFIX}{}",
        ActiveInstanceId::generate()
    )))
    .unwrap();
    create_private_dir(&parent.join(ActiveInstanceId::generate().to_string())).unwrap();
    let unknown = ActiveInstanceId::generate();
    create_private_dir(&parent.join(unknown.to_string())).unwrap();
    fs::write(
        app.instance_path(&workspace.id, &unknown),
        br#"{"format_version":999}"#,
    )
    .unwrap();
    let report = app.recover().unwrap();
    assert_eq!(report.removed_staging_dirs, 2);
    assert!(path.is_dir());
    assert!(parent.join(unknown.to_string()).is_dir());
}

#[test]
fn changed_sources_fail_copy_validation_and_cancellation_publishes_nothing() {
    let temp = TempDir::new().unwrap();
    let source = repository(&temp, "source");
    let app = store(&temp);
    let workspace = app
        .create_workspace("Change", std::slice::from_ref(&source))
        .unwrap();
    let cancellation = AgentCancellation::default();
    let error = app
        .create_isolated_instance_with_progress(&workspace.id, "changed", &cancellation, |_| {
            fs::write(source.join("file"), "changed during copy")?;
            Ok(())
        })
        .unwrap_err();
    assert!(format!("{error:#}").contains("source changed during copy"));
    assert!(app.list_instances(&workspace.id).unwrap().0.is_empty());
    assert_eq!(
        fs::read_dir(app.workspace_dir(&workspace.id).join(COPIES_DIR))
            .unwrap()
            .count(),
        0
    );
    let (canceled, handle) = cancellation.child_token();
    handle.cancel();
    assert!(
        app.create_isolated_instance(&workspace.id, "cancel", &canceled)
            .is_err()
    );
    assert!(app.list_instances(&workspace.id).unwrap().0.is_empty());
}

#[cfg(unix)]
#[test]
fn injected_io_failure_at_root_n_cleans_read_only_copies_and_allows_retry() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempDir::new().unwrap();
    let first = temp.path().join("first");
    fs::create_dir_all(first.join("read-only")).unwrap();
    fs::write(first.join("read-only/file"), "original").unwrap();
    fs::set_permissions(first.join("read-only"), fs::Permissions::from_mode(0o555)).unwrap();
    let second = repository(&temp, "second");
    let app = store(&temp);
    let workspace = app
        .create_workspace("I/O failure", &[first.clone(), second])
        .unwrap();
    for code in [libc::ENOSPC, libc::EACCES] {
        let mut completed = Vec::new();
        let error = app
            .create_isolated_instance_with_progress(
                &workspace.id,
                "failure",
                &AgentCancellation::default(),
                |alias| {
                    completed.push(alias.to_owned());
                    if alias == "second" {
                        return Err(io::Error::from_raw_os_error(code).into());
                    }
                    Ok(())
                },
            )
            .unwrap_err();
        assert_eq!(
            error.downcast_ref::<io::Error>().unwrap().raw_os_error(),
            Some(code)
        );
        assert_eq!(completed, ["first", "second"]);
        assert!(app.list_instances(&workspace.id).unwrap().0.is_empty());
        assert_eq!(
            fs::read_dir(app.workspace_dir(&workspace.id).join(COPIES_DIR))
                .unwrap()
                .count(),
            0
        );
        assert_eq!(
            fs::metadata(first.join("read-only"))
                .unwrap()
                .permissions()
                .mode()
                & 0o777,
            0o555
        );
    }
    let instance = create(&app, &workspace, "retry");
    assert_eq!(
        fs::read(root(&app, &instance, 0).join("read-only/file")).unwrap(),
        b"original"
    );
    fs::set_permissions(first.join("read-only"), fs::Permissions::from_mode(0o755)).unwrap();
    files::remove_tree(&app.workspace_dir(&workspace.id).join(COPIES_DIR)).unwrap();
}
