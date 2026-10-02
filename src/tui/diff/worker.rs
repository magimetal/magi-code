use super::{DiffPage, PreparedSnapshot};
use crate::{
    cancellation::{AgentCancellation, AgentCancellationHandle},
    diff_review::{self, CommentChange},
};
use std::sync::Arc;
use std::{
    path::{Path, PathBuf},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

enum Outcome {
    Review {
        snapshot: Result<Arc<PreparedSnapshot>, String>,
        mutation: Option<Result<(), String>>,
        fingerprint: Result<(usize, u64), String>,
    },
    Notification(Result<(usize, u64), String>),
}

#[derive(Default)]
pub(crate) struct DiffWorker {
    task: Option<JoinHandle<Outcome>>,
    cancel: Option<AgentCancellationHandle>,
    refresh_invalidated: bool,
    full_refresh_pending: bool,
    mutation_in_flight: bool,
    cwd: PathBuf,
    next_refresh: Option<Instant>,
    notification_only: bool,
    active: bool,
    cache: Arc<std::sync::Mutex<diff_review::SnapshotCache>>,
    projections: Arc<std::sync::Mutex<super::projection::ProjectionCache>>,
    instance: Option<Arc<crate::workspaces::runtime::InstanceContext>>,
    state_dir: PathBuf,
}

impl DiffWorker {
    pub(crate) fn is_pending(&self) -> bool {
        self.task.is_some()
    }
    pub(crate) fn bind_paths(&mut self, paths: &crate::config::McPaths) {
        self.instance = paths.instance.clone();
        self.state_dir = paths.state.clone();
    }
    pub(crate) fn poll(&mut self, page: &mut DiffPage, cwd: &Path, active: bool) -> bool {
        let mut changed = false;
        if active && page.has_unseen_changes {
            page.has_unseen_changes = false;
            changed = true;
        }
        if active != self.active {
            self.active = active;
            self.next_refresh = None;
        }
        if std::mem::take(&mut page.full_refresh_requested) {
            self.full_refresh_pending = true;
            self.next_refresh = None;
            if self.task.is_some() {
                self.refresh_invalidated = true;
                // A comment save must finish and be acknowledged, even when its
                // accompanying snapshot has been superseded by a manual scan.
                if !self.mutation_in_flight
                    && let Some(cancel) = &self.cancel
                {
                    cancel.cancel();
                }
            }
            changed = true;
        }
        if !active
            && !self.notification_only
            && !page.saving
            && let Some(cancel) = &self.cancel
        {
            cancel.cancel();
            self.refresh_invalidated = true;
        }
        if self.cwd != cwd {
            if let Some(cancel) = &self.cancel {
                cancel.cancel();
                self.refresh_invalidated = true;
            }
            self.next_refresh = None;
        }
        if self.task.as_ref().is_some_and(|task| task.is_finished()) {
            let result = self.task.take().expect("finished worker").join();
            self.cancel = None;
            self.mutation_in_flight = false;
            let refresh_invalidated = std::mem::take(&mut self.refresh_invalidated);
            if self.cwd == cwd {
                match result {
                    Ok(Outcome::Notification(result)) => {
                        if !refresh_invalidated {
                            apply_change_fingerprint(page, result, active);
                        }
                    }
                    Ok(Outcome::Review {
                        snapshot,
                        mutation,
                        fingerprint,
                    }) => {
                        if mutation.is_none()
                            && !refresh_invalidated
                            && snapshot.is_ok()
                            && page.dialog.is_none()
                        {
                            page.error = None;
                        }
                        if let Some(result) = mutation {
                            page.saving = false;
                            match result {
                                Ok(()) => {
                                    page.dialog = None;
                                    page.error = None;
                                }
                                Err(error) => page.error = Some(error),
                            }
                        }
                        if !refresh_invalidated {
                            apply_change_fingerprint(page, fingerprint, active);
                            match snapshot {
                                Ok(snapshot) => page.apply_snapshot(snapshot),
                                Err(error) if active => page.error = Some(error),
                                Err(_) => {}
                            }
                        }
                    }
                    Err(_) => {
                        page.saving = false;
                        page.error = Some("Diff worker stopped unexpectedly".into());
                    }
                }
                changed = true;
            }
            // A hidden or superseded refresh is not a failed current request.
            // Reopening must start fresh without displaying its cancellation.
            self.next_refresh =
                (!(refresh_invalidated || active && self.notification_only)).then(|| {
                    Instant::now()
                        + if active
                            && page
                                .snapshot
                                .as_ref()
                                .is_some_and(|s| s.highlighting_pending)
                        {
                            Duration::from_millis(16)
                        } else {
                            Duration::from_secs(1)
                        }
                });
        }
        if self.task.is_some() {
            return changed;
        }
        if self.cwd != cwd {
            self.cwd = cwd.to_path_buf();
            *page = DiffPage::default();
            self.next_refresh = None;
            changed = true;
        }
        if page.pending.is_none() && self.next_refresh.is_some_and(|next| Instant::now() < next) {
            return changed;
        }
        let change: Option<CommentChange> = page.pending.take();
        let mutation_requested = change.is_some();
        self.notification_only = !active && !mutation_requested;
        let notification_only = self.notification_only;
        // Hidden badge scans must leave a requested full review pending.
        let full_refresh = !notification_only && std::mem::take(&mut self.full_refresh_pending);
        if full_refresh {
            // Replace caches only after joining old work. Never lock a cache
            // held by a Git/highlighting worker on the UI thread.
            self.cache = Arc::default();
            self.projections = Arc::default();
        }
        let path = cwd.to_path_buf();
        let (token, cancel) = AgentCancellation::default().child_token();
        let previous = page.snapshot.clone();
        let selected_path = previous
            .as_ref()
            .and_then(|snapshot| snapshot.files.get(page.selected))
            .map(|file| file.path.clone());
        let cache = Arc::clone(&self.cache);
        let projections = Arc::clone(&self.projections);
        let instance = self.instance.clone();
        let state_dir = self.state_dir.clone();
        match thread::Builder::new()
            .name("magi-diff-review".into())
            .spawn(move || {
                if notification_only {
                    return Outcome::Notification(if let Some(instance) = &instance {
                        diff_review::instance::instance_fingerprint(instance, &token)
                    } else {
                        diff_review::change_fingerprint(&path, &token)
                    });
                }
                let mutation = change.map(|change| {
                    if token.is_canceled() {
                        Err("Comment update canceled".into())
                    } else if let Some(instance) = &instance {
                        diff_review::instance::save_instance_comment(
                            instance, &state_dir, change, &token,
                        )
                    } else {
                        diff_review::save_comment(&path, change, &token)
                    }
                });
                let prepare = |source| {
                    let mut projections = projections
                        .lock()
                        .map_err(|_| "Diff projection cache lock poisoned".to_owned())?;
                    PreparedSnapshot::prepare(
                        source,
                        if full_refresh {
                            None
                        } else {
                            previous.as_deref()
                        },
                        selected_path.as_deref(),
                        &token,
                        &mut projections,
                    )
                    .map_err(|error| error.to_string())
                };
                let snapshot = if token.is_canceled() {
                    Err("Diff refresh canceled".into())
                } else if let Some(instance) = &instance {
                    diff_review::instance::load_instance_snapshot(instance, &state_dir, &token)
                        .and_then(|(source, fingerprint)| {
                            Ok((Arc::new(prepare(source)?), fingerprint))
                        })
                } else {
                    cache
                        .lock()
                        .map_err(|_| "Diff cache lock poisoned".to_owned())
                        .and_then(|mut cache| {
                            load_and_prepare_snapshot(&path, &token, &mut cache, prepare)
                        })
                };
                let (snapshot, fingerprint) = match snapshot {
                    Ok((snapshot, fingerprint)) => (Ok(snapshot), Ok(fingerprint)),
                    Err(error) => (Err(error.clone()), Err(error)),
                };
                Outcome::Review {
                    snapshot,
                    mutation,
                    fingerprint,
                }
            }) {
            Ok(task) => {
                self.task = Some(task);
                self.cancel = Some(cancel);
                self.mutation_in_flight = mutation_requested;
            }
            Err(error) => {
                self.full_refresh_pending |= full_refresh;
                page.saving = false;
                page.error = Some(format!("Cannot start diff worker: {error}"));
                self.next_refresh = Some(Instant::now() + Duration::from_secs(1));
                changed = true;
            }
        }
        changed || mutation_requested
    }
}

fn load_and_prepare_snapshot(
    path: &Path,
    token: &AgentCancellation,
    cache: &mut diff_review::SnapshotCache,
    prepare: impl FnOnce(diff_review::ReviewSnapshot) -> Result<PreparedSnapshot, String>,
) -> Result<(Arc<PreparedSnapshot>, (usize, u64)), String> {
    let source = diff_review::load_snapshot(path, token, cache)?;
    // Never scan again after capture: preparation may overlap a worktree edit.
    let fingerprint = cache.fingerprint;
    token.check().map_err(|error| error.to_string())?;
    let snapshot = prepare(source)?;
    token.check().map_err(|error| error.to_string())?;
    Ok((Arc::new(snapshot), fingerprint))
}

fn apply_change_fingerprint(
    page: &mut DiffPage,
    result: Result<(usize, u64), String>,
    active: bool,
) {
    if let Ok((count, fingerprint)) = result {
        let changed = page
            .last_change_fingerprint
            .map_or(count > 0, |previous| previous != fingerprint);
        page.has_unseen_changes = !active && (page.has_unseen_changes || changed);
        page.last_change_fingerprint = Some(fingerprint);
    }
}

impl Drop for DiffWorker {
    fn drop(&mut self) {
        if let Some(cancel) = &self.cancel {
            cancel.cancel();
        }
        if let Some(task) = self.task.take() {
            let _ = task.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diff_notification_tracks_content_and_clears_when_viewed() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        std::fs::write(directory.path().join("first.txt"), "first\n").unwrap();
        let mut worker = DiffWorker::default();
        let mut page = DiffPage::default();
        let refresh = |worker: &mut DiffWorker, page: &mut DiffPage, active| {
            worker.next_refresh = None;
            worker.poll(page, directory.path(), active);
            wait_for_task(worker);
            worker.poll(page, directory.path(), active);
        };
        refresh(&mut worker, &mut page, false);
        assert!(
            page.has_unseen_changes,
            "existing changes have not been viewed"
        );
        refresh(&mut worker, &mut page, true);
        assert!(!page.has_unseen_changes);
        refresh(&mut worker, &mut page, false);
        assert!(
            !page.has_unseen_changes,
            "unchanged refresh stays acknowledged"
        );
        std::fs::write(directory.path().join("first.txt"), "first\n").unwrap();
        refresh(&mut worker, &mut page, false);
        assert!(
            !page.has_unseen_changes,
            "rewriting identical content does not notify"
        );
        std::fs::write(directory.path().join("first.txt"), "other\n").unwrap();
        refresh(&mut worker, &mut page, false);
        assert_eq!(page.snapshot.as_ref().unwrap().files.len(), 1);
        assert!(
            page.has_unseen_changes,
            "same-size content edit must notify"
        );
        refresh(&mut worker, &mut page, false);
        assert!(
            page.has_unseen_changes,
            "refresh does not acknowledge changes"
        );
        refresh(&mut worker, &mut page, true);
        std::fs::write(directory.path().join("first.txt"), "third\n").unwrap();
        refresh(&mut worker, &mut page, true);
        refresh(&mut worker, &mut page, false);
        assert!(
            !page.has_unseen_changes,
            "visible updates stay acknowledged"
        );
        std::fs::remove_file(directory.path().join("first.txt")).unwrap();
        refresh(&mut worker, &mut page, false);
        assert!(
            page.has_unseen_changes,
            "returning to clean is also a change"
        );
        refresh(&mut worker, &mut page, true);
        refresh(&mut worker, &mut page, false);
        assert!(!page.has_unseen_changes);
    }

    #[test]
    fn edit_after_source_capture_remains_unseen_after_snapshot_is_displayed() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        let path = directory.path().join("file.txt");
        std::fs::write(&path, "captured\n").unwrap();
        let token = AgentCancellation::default();
        let mut cache = diff_review::SnapshotCache::default();
        let (snapshot, captured_fingerprint) =
            load_and_prepare_snapshot(directory.path(), &token, &mut cache, |source| {
                assert_eq!(source.files[0].current, "captured\n");
                // Force an edit between source capture and display preparation.
                std::fs::write(&path, "not displayed\n").unwrap();
                PreparedSnapshot::prepare(
                    source,
                    None,
                    None,
                    &token,
                    &mut super::super::projection::ProjectionCache::default(),
                )
                .map_err(|error| error.to_string())
            })
            .unwrap();
        let mut page = DiffPage::default();
        page.apply_snapshot(snapshot);
        apply_change_fingerprint(&mut page, Ok(captured_fingerprint), true);
        assert!(!page.has_unseen_changes);
        apply_change_fingerprint(
            &mut page,
            diff_review::change_fingerprint(directory.path(), &token),
            false,
        );
        assert!(page.has_unseen_changes, "the edit was never displayed");
    }

    #[test]
    fn failed_notification_scan_preserves_last_success_and_notification() {
        let mut page = DiffPage::default();
        apply_change_fingerprint(&mut page, Ok((0, 0)), false);
        assert!(
            !page.has_unseen_changes,
            "initial clean worktree needs no dot"
        );
        for unseen in [false, true] {
            page.has_unseen_changes = unseen;
            apply_change_fingerprint(&mut page, Err("scan failed".into()), false);
            assert_eq!(page.has_unseen_changes, unseen);
            apply_change_fingerprint(&mut page, Ok((0, 0)), false);
            assert_eq!(page.has_unseen_changes, unseen);
        }
    }

    #[test]
    fn partial_snapshot_schedules_automatic_continuation() {
        let source = diff_review::ReviewSnapshot {
            root: "/review".into(),
            files: vec![diff_review::ReviewFile {
                path: "file.rs".into(),
                change: Some(diff_review::ReviewFileChange::Edited),
                original: "fn original() {}".into(),
                current: "fn current() {}".into(),
                rows: vec![],
                notice: None,
            }],
            comments: vec![],
        };
        let token = AgentCancellation::default();
        let mut worker = DiffWorker::default();
        worker.cwd = "/review".into();
        let snapshot = PreparedSnapshot::with_budget(
            source,
            None,
            None,
            &crate::rendering::highlight::SourceHighlightBudget {
                deadline: Instant::now(),
                cancellation: &token,
            },
            &mut worker.projections.lock().unwrap(),
            1,
        )
        .unwrap();
        worker.task = Some(thread::spawn(move || Outcome::Review {
            fingerprint: Err("not scanned".into()),
            snapshot: Ok(Arc::new(snapshot)),
            mutation: None,
        }));
        wait_for_task(&worker);
        let mut page = DiffPage::default();
        assert!(worker.poll(&mut page, Path::new("/review"), true));
        assert!(page.snapshot.as_ref().unwrap().highlighting_pending);
        assert!(
            worker
                .next_refresh
                .unwrap()
                .saturating_duration_since(Instant::now())
                <= Duration::from_millis(16)
        );
        assert!(worker.task.is_none());
    }

    fn isolate_review_storage(
        env: &crate::test_support::env::EnvGuard,
    ) -> (tempfile::TempDir, crate::test_support::env::SavedEnvVar<'_>) {
        let directory = tempfile::tempdir().unwrap();
        let saved_home = env.save("MC_HOME");
        env.set_var("MC_HOME", directory.path().canonicalize().unwrap());
        (directory, saved_home)
    }

    fn wait_for_task(worker: &DiffWorker) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !worker.task.as_ref().unwrap().is_finished() {
            assert!(Instant::now() < deadline, "diff worker did not finish");
            thread::yield_now();
        }
    }

    fn repository() -> tempfile::TempDir {
        let directory = tempfile::tempdir().unwrap();
        assert!(
            std::process::Command::new("git")
                .args(["init", "--quiet"])
                .current_dir(directory.path())
                .status()
                .unwrap()
                .success()
        );
        std::fs::write(directory.path().join("first.txt"), "first change\n").unwrap();
        directory
    }

    fn blocked_refresh(worker: &mut DiffWorker, cwd: &Path) -> std::sync::mpsc::SyncSender<()> {
        let (release, wait) = std::sync::mpsc::sync_channel(1);
        let (token, cancel) = AgentCancellation::default().child_token();
        worker.cwd = cwd.to_path_buf();
        worker.cancel = Some(cancel);
        worker.task = Some(thread::spawn(move || {
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            Outcome::Review {
                fingerprint: Err("not scanned".into()),
                snapshot: Err(token.check().unwrap_err().to_string()),
                mutation: None,
            }
        }));
        release
    }

    #[test]
    fn manual_refresh_cancels_old_scan_and_rebuilds_unchanged_projections() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        let mut worker = DiffWorker::default();
        let mut page = DiffPage::default();
        worker.poll(&mut page, directory.path(), true);
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        let old_snapshot = page.snapshot.clone().unwrap();
        let old_cache = Arc::clone(&worker.cache);
        let old_projections = Arc::clone(&worker.projections);
        let release = blocked_refresh(&mut worker, directory.path());
        page.full_refresh_requested = true;
        worker.poll(&mut page, directory.path(), true);
        release.send(()).unwrap();
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        assert!(page.error.is_none());
        assert!(worker.is_pending());
        assert!(!Arc::ptr_eq(&old_cache, &worker.cache));
        assert!(!Arc::ptr_eq(&old_projections, &worker.projections));
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        let snapshot = page.snapshot.as_ref().unwrap();
        assert_eq!(snapshot.files[0].current, "first change\n");
        assert!(!Arc::ptr_eq(
            &old_snapshot.files_display[0],
            &snapshot.files_display[0]
        ));
    }

    #[test]
    fn hidden_count_scan_preserves_manual_refresh_until_reopening() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        let mut worker = DiffWorker::default();
        let mut page = DiffPage::default();
        worker.poll(&mut page, directory.path(), true);
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        let old_snapshot = page.snapshot.clone().unwrap();

        page.full_refresh_requested = true;
        worker.poll(&mut page, directory.path(), false);
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), false);
        assert!(!page.has_unseen_changes);
        assert!(Arc::ptr_eq(page.snapshot.as_ref().unwrap(), &old_snapshot));
        assert!(!worker.is_pending());

        worker.poll(&mut page, directory.path(), true);
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        assert!(page.error.is_none());
        assert!(!Arc::ptr_eq(
            &old_snapshot.files_display[0],
            &page.snapshot.as_ref().unwrap().files_display[0]
        ));
    }

    #[test]
    fn manual_refresh_waits_for_comment_save_and_acknowledges_it() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        let mut worker = DiffWorker::default();
        worker.cwd = directory.path().to_path_buf();
        let mut page = DiffPage {
            saving: true,
            ..Default::default()
        };
        let (release, wait) = std::sync::mpsc::sync_channel(1);
        let (token, cancel) = AgentCancellation::default().child_token();
        worker.cancel = Some(cancel);
        worker.mutation_in_flight = true;
        worker.task = Some(thread::spawn(move || {
            wait.recv_timeout(Duration::from_secs(10)).unwrap();
            Outcome::Review {
                fingerprint: Err("not scanned".into()),
                mutation: Some(token.check().map_err(|error| error.to_string())),
                snapshot: Err("superseded snapshot must not be displayed".into()),
            }
        }));
        page.full_refresh_requested = true;
        worker.poll(&mut page, directory.path(), true);
        assert!(page.saving);
        release.send(()).unwrap();
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        assert!(!page.saving);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert!(worker.is_pending());
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        assert_eq!(page.snapshot.unwrap().files[0].path, "first.txt");
    }

    #[test]
    fn first_open_loads_without_canceling_its_token() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        let mut worker = DiffWorker::default();
        let mut page = DiffPage::default();
        worker.poll(&mut page, directory.path(), false);
        assert!(worker.is_pending());
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), false);
        assert!(page.has_unseen_changes);
        assert!(page.snapshot.is_none());
        worker.poll(&mut page, directory.path(), true);
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        assert!(page.error.is_none(), "{:?}", page.error);
        let snapshot = page.snapshot.clone().unwrap();
        assert_eq!(snapshot.files[0].path, "first.txt");
        std::fs::write(directory.path().join("second.txt"), "second\n").unwrap();
        worker.poll(&mut page, directory.path(), false);
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), false);
        assert!(page.has_unseen_changes);
        assert!(Arc::ptr_eq(page.snapshot.as_ref().unwrap(), &snapshot));
    }

    #[test]
    fn hidden_diff_refreshes_notification_without_loading_projections_or_comments() {
        let directory = repository();
        let mut worker = DiffWorker::default();
        let mut page = DiffPage::default();
        for expected in [1, 2, 0] {
            match expected {
                2 => std::fs::write(directory.path().join("second.txt"), "second\n").unwrap(),
                0 => {
                    std::fs::remove_file(directory.path().join("first.txt")).unwrap();
                    std::fs::remove_file(directory.path().join("second.txt")).unwrap();
                }
                _ => {}
            }
            worker.next_refresh = None;
            worker.poll(&mut page, directory.path(), false);
            assert!(worker.notification_only);
            // Repeated hidden polling must not cancel the notification scan.
            worker.poll(&mut page, directory.path(), false);
            if worker.is_pending() {
                wait_for_task(&worker);
                worker.poll(&mut page, directory.path(), false);
            }
            assert!(page.has_unseen_changes);
            assert!(page.snapshot.is_none());
            assert!(!worker.is_pending());
            assert!(worker.next_refresh.is_some());
        }
    }

    #[test]
    fn reopening_retries_canceled_first_refresh_without_showing_an_error() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        let mut worker = DiffWorker::default();
        let mut page = DiffPage::default();
        // Gate completion so cancellation is delivered after reactivation,
        // regardless of thread scheduling. The replacement scans real Git data.
        let release = blocked_refresh(&mut worker, directory.path());
        worker.poll(&mut page, directory.path(), false);
        worker.poll(&mut page, directory.path(), true);
        release.send(()).unwrap();
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert!(worker.is_pending(), "reopening must retry immediately");
        wait_for_task(&worker);
        worker.poll(&mut page, directory.path(), true);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert_eq!(page.snapshot.unwrap().files[0].path, "first.txt");
    }

    #[test]
    fn current_refresh_errors_are_not_hidden() {
        let cwd = PathBuf::from("/review");
        for error in ["Git review timed out", "prompt canceled"] {
            let mut worker = DiffWorker::default();
            worker.cwd = cwd.clone();
            worker.task = Some(thread::spawn(move || Outcome::Review {
                fingerprint: Err("not scanned".into()),
                snapshot: Err(error.into()),
                mutation: None,
            }));
            let mut page = DiffPage::default();
            wait_for_task(&worker);
            worker.poll(&mut page, &cwd, true);
            assert_eq!(page.error.as_deref(), Some(error));
            assert!(!worker.is_pending());
        }
    }

    #[test]
    fn cwd_change_during_first_refresh_loads_the_new_repository() {
        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let first = repository();
        let second = repository();
        let mut worker = DiffWorker::default();
        let mut page = DiffPage::default();
        let release = blocked_refresh(&mut worker, first.path());
        worker.poll(&mut page, second.path(), true);
        release.send(()).unwrap();
        wait_for_task(&worker);
        worker.poll(&mut page, second.path(), true);
        assert!(page.error.is_none());
        assert!(worker.is_pending());
        wait_for_task(&worker);
        worker.poll(&mut page, second.path(), true);
        assert!(page.error.is_none(), "{:?}", page.error);
        assert_eq!(
            page.snapshot.unwrap().root.canonicalize().unwrap(),
            second.path().canonicalize().unwrap()
        );
    }

    #[test]
    fn refreshed_pane_focus_changes_borders_not_empty_backgrounds() {
        use crate::tui::state::{MissionControlState, RightColumnTab, TuiFocusPane};
        use ratatui::{Terminal, backend::TestBackend};

        let env = crate::test_support::env::env_lock();
        let (_storage, _saved_home) = isolate_review_storage(&env);
        let directory = repository();
        let mut worker = DiffWorker::default();
        let mut state = MissionControlState::default();
        state.select_right_column_tab(RightColumnTab::Diff);
        worker.poll(&mut state.diff, directory.path(), true);
        wait_for_task(&worker);
        worker.poll(&mut state.diff, directory.path(), true);
        assert!(state.diff.snapshot.is_some());
        let mut terminal = Terminal::new(TestBackend::new(100, 12)).unwrap();
        for focus in 1..=3 {
            state.focus_pane = TuiFocusPane::Transcript;
            state.diff.focus = focus;
            terminal
                .draw(|frame| super::super::render::draw(frame, frame.area(), &state))
                .unwrap();
            let focused = terminal.backend().buffer().clone();
            state.focus_pane = TuiFocusPane::Prompt;
            terminal
                .draw(|frame| super::super::render::draw(frame, frame.area(), &state))
                .unwrap();
            let unfocused = terminal.backend().buffer();
            for (index, column) in super::super::render::columns(focused.area)
                .iter()
                .enumerate()
            {
                for x in column.x + 1..column.right() - 1 {
                    assert_eq!(
                        focused[(x, 10)],
                        unfocused[(x, 10)],
                        "pane {index}, focus {focus}"
                    );
                }
                let border = (column.x, 5);
                if index + 1 == focus {
                    assert_ne!(focused[border].fg, unfocused[border].fg);
                } else {
                    assert_eq!(focused[border], unfocused[border]);
                }
            }
        }
    }

    #[test]
    fn retained_mutation_ack_is_applied_even_after_tab_is_closed() {
        let cwd = PathBuf::from("/review");
        let mut worker = DiffWorker::default();
        worker.cwd = cwd.clone();
        worker.task = Some(thread::spawn(|| Outcome::Review {
            fingerprint: Err("not scanned".into()),
            snapshot: Err("refresh failed after save".into()),
            mutation: Some(Ok(())),
        }));
        wait_for_task(&worker);
        let mut page = DiffPage {
            saving: true,
            ..Default::default()
        };
        assert!(worker.poll(&mut page, &cwd, false));
        assert!(!page.saving);
        assert!(!worker.is_pending());
    }

    #[test]
    fn failed_comment_write_keeps_draft_for_retry() {
        let cwd = PathBuf::from("/review");
        let mut worker = DiffWorker::default();
        worker.cwd = cwd.clone();
        worker.task = Some(thread::spawn(|| Outcome::Review {
            fingerprint: Err("not scanned".into()),
            snapshot: Ok(Arc::new(PreparedSnapshot::new(
                crate::diff_review::ReviewSnapshot {
                    root: "/review".into(),
                    files: vec![],
                    comments: vec![],
                },
                None,
            ))),
            mutation: Some(Err("disk is read-only".into())),
        }));
        wait_for_task(&worker);
        let mut page = DiffPage {
            saving: true,
            ..Default::default()
        };
        page.dialog = Some(super::super::CommentDialog::from_comment(
            &crate::diff_review::ReviewComment {
                id: "comment".into(),
                path: "file.rs".into(),
                side: crate::diff_review::ReviewSide::Changed,
                line: 1,
                anchor: "source".into(),
                text: "keep this draft".into(),
                stale: false,
                resolved: false,
            },
        ));
        assert!(worker.poll(&mut page, &cwd, true));
        assert!(!page.saving);
        assert_eq!(page.error.as_deref(), Some("disk is read-only"));
        assert_eq!(
            page.dialog.as_ref().unwrap().editor.text(),
            "keep this draft"
        );
        assert!(!worker.is_pending());
    }
}
