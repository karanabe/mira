use crate::{Repository, Update};
use notify::{Config, EventKind, RecommendedWatcher, RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    io,
    path::PathBuf,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{mpsc, watch};

/// Serializes repository access and watcher scans on Tokio's blocking pool.
/// Available with the `watch` feature.
#[derive(Clone)]
pub struct SharedRepository(Arc<Mutex<Repository>>);

impl SharedRepository {
    /// Shares an existing repository without starting a watcher.
    pub fn new(repo: Repository) -> Self {
        Self(Arc::new(Mutex::new(repo)))
    }

    /// Runs a synchronous operation on a Tokio blocking worker. Do not re-enter
    /// this repository from the closure. Worker failure or a poisoned lock
    /// produces an I/O error. The closure's own result is returned unchanged.
    pub async fn access<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Repository) -> T + Send + 'static,
    ) -> io::Result<T> {
        let shared = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut repo = shared
                .lock()
                .map_err(|_| io::Error::other("repository state was interrupted by a panic"))?;
            Ok(action(&mut repo))
        })
        .await
        .map_err(io::Error::other)?
    }
}

/// File change detection strategy for [`WatchTask`].
#[derive(Clone, Copy, Debug)]
pub enum WatchMode {
    /// Debounce native notifications and fall back to polling on failure.
    Native,
    /// Reconcile names and metadata on each tick.
    Poll,
}

/// A single watch loop for one shared repository. Dropping the handle requests
/// shutdown. Use [`Self::shutdown`] to wait for the worker to finish.
///
/// ```no_run
/// use mira_core::{Repository, SharedRepository, WatchMode, WatchTask};
/// use std::time::Duration;
///
/// #[tokio::main(flavor = "current_thread")]
/// async fn main() -> Result<(), Box<dyn std::error::Error>> {
///     let repo = tokio::task::spawn_blocking(|| Repository::open(".", false)).await??;
///     let shared = SharedRepository::new(repo);
///     let task = WatchTask::start(
///         shared.clone(), WatchMode::Native, Duration::from_millis(250),
///     ).await?;
///     let mut updates = task.subscribe();
///     updates.changed().await?;
///     let index = shared.access(|r| r.snapshot()).await?;
///     println!("Now at revision {}", index.revision);
///     task.shutdown().await?;
///     Ok(())
/// }
/// ```
#[must_use = "dropping the handle stops change detection"]
pub struct WatchTask {
    updates: watch::Receiver<Update>,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<io::Result<()>>,
}
impl WatchTask {
    /// Starts change detection on a Tokio runtime with time enabled. A zero
    /// interval is rejected. Both modes verify all content on the first tick
    /// after five seconds since the last audit, even if no event arrived.
    pub async fn start(
        shared: SharedRepository,
        mode: WatchMode,
        interval: Duration,
    ) -> io::Result<Self> {
        if interval.is_zero() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "watch interval must be positive",
            ));
        }
        let (initial, root) = shared.access(|r| (r.update(), r.root().to_owned())).await?;
        let (updates_tx, updates) = watch::channel(initial);
        let (stop, mut stopping) = watch::channel(false);
        let (events_tx, mut events) = mpsc::channel(32);
        let overflow = Arc::new(AtomicBool::new(false));
        let callback_overflow = overflow.clone();
        let mut native = None;
        let mut watcher_issue = None;
        if matches!(mode, WatchMode::Native) {
            let config = Config::default().with_follow_symlinks(false);
            match RecommendedWatcher::new(
                move |event: notify::Result<notify::Event>| {
                    // Keep our own reads out of the bounded event queue.
                    if event
                        .as_ref()
                        .is_ok_and(|e| matches!(e.kind, EventKind::Access(_)) && !e.need_rescan())
                    {
                        return;
                    }
                    if events_tx.try_send(event).is_err() {
                        callback_overflow.store(true, Ordering::Relaxed);
                    }
                },
                config,
            ) {
                Ok(mut watcher) => match watcher.watch(&root, RecursiveMode::Recursive) {
                    Ok(()) => native = Some(watcher),
                    Err(e) => {
                        watcher_issue =
                            Some(format!("Native watcher failed; polling is active: {e}"))
                    }
                },
                Err(e) => {
                    watcher_issue = Some(format!(
                        "Native watcher unavailable; polling is active: {e}"
                    ))
                }
            }
        }
        let task = tokio::spawn(async move {
            if let Some(issue) = &watcher_issue {
                let issue = issue.clone();
                let update = shared
                    .access(move |r| {
                        r.update_issue(Some(issue), false);
                        r.update()
                    })
                    .await?;
                updates_tx.send_replace(update);
            }
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut pending = HashSet::<PathBuf>::new();
            let mut dirty = false;
            let mut last_event = tokio::time::Instant::now();
            let mut last_audit = tokio::time::Instant::now();
            let mut channel_open = native.is_some();
            loop {
                tokio::select! {
                    _ = stopping.changed() => break,
                    event = events.recv(), if channel_open => {
                        match event {
                            Some(Ok(event)) => {
                                if event.need_rescan() || pending.len() + event.paths.len() > 512 {
                                    overflow.store(true, Ordering::Relaxed);
                                    pending.clear();
                                } else {
                                    pending.extend(event.paths);
                                }
                                dirty = true;
                                last_event = tokio::time::Instant::now();
                            }
                            Some(Err(error)) => {
                                watcher_issue = Some(format!("File watcher error; polling reconciliation is active: {error}"));
                            }
                            None => {
                                channel_open = false;
                                watcher_issue = Some("File watcher stopped; polling is active".to_owned());
                            }
                        }
                    }
                    _ = ticker.tick() => {
                        let polling = native.is_none() || watcher_issue.is_some();
                        let overflowed = overflow.swap(false, Ordering::Relaxed);
                        let audit_due = last_audit.elapsed() >= Duration::from_secs(5);
                        // A missed notification can leave both size and mtime unchanged.
                        let verify_all = overflowed || audit_due;
                        if !polling && !verify_all && (!dirty || last_event.elapsed() < Duration::from_millis(100)) {
                            continue;
                        }
                        let touched = std::mem::take(&mut pending);
                        let issue = watcher_issue.clone();
                        let update = shared.access(move |repo| {
                            let result = if verify_all {
                                repo.refresh()
                            } else {
                                repo.reconcile_metadata(&touched)
                            };
                            match result {
                                Ok(content_changed) => {
                                    let issue_changed = repo.update_issue(issue, content_changed);
                                    (content_changed || issue_changed).then(|| repo.update())
                                }
                                Err(error) => repo
                                    .update_issue(
                                        Some(format!("Reload failed; retrying: {error}")),
                                        false,
                                    )
                                    .then(|| repo.update()),
                            }
                        }).await?;
                        if let Some(update) = update { updates_tx.send_replace(update); }
                        if verify_all { last_audit = tokio::time::Instant::now(); }
                        dirty = false;
                    }
                }
            }
            Ok(())
        });
        Ok(Self {
            updates,
            stop,
            task,
        })
    }
    /// Subscribes to the latest update. Intermediate changes can coalesce.
    /// Re-read the repository snapshot after a gap in revision numbers.
    pub fn subscribe(&self) -> watch::Receiver<Update> {
        self.updates.clone()
    }

    /// Stops the watcher and waits for pending repository work to finish.
    pub async fn shutdown(self) -> io::Result<()> {
        let _ = self.stop.send(true);
        self.task.await.map_err(io::Error::other)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RootRelativePath;
    fn relative(value: &str) -> RootRelativePath {
        RootRelativePath::new(value).unwrap()
    }
    async fn wait_path(updates: &mut watch::Receiver<Update>, name: &str) {
        tokio::time::timeout(Duration::from_secs(8), async {
            loop {
                updates.changed().await.unwrap();
                if updates
                    .borrow_and_update()
                    .changed
                    .iter()
                    .any(|path| path.as_str() == name)
                {
                    return;
                }
            }
        })
        .await
        .expect("watch event should converge within timeout");
    }
    async fn lifecycle(mode: WatchMode) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("日本語 notes.md");
        std::fs::write(&path, "# before").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let watcher = WatchTask::start(shared.clone(), mode, Duration::from_millis(100))
            .await
            .unwrap();
        let mut updates = watcher.subscribe();
        std::fs::write(&path, "# modified").unwrap();
        wait_path(&mut updates, "日本語 notes.md").await;
        assert_eq!(
            shared
                .access(|r| r.document(&relative("日本語 notes.md")))
                .await
                .unwrap()
                .unwrap()
                .headings()[0]
                .id()
                .as_str(),
            "modified"
        );
        std::fs::write(dir.path().join("new.markdown"), "# new").unwrap();
        wait_path(&mut updates, "new.markdown").await;
        std::fs::rename(
            dir.path().join("new.markdown"),
            dir.path().join("renamed.md"),
        )
        .unwrap();
        wait_path(&mut updates, "renamed.md").await;
        for i in 0..30 {
            std::fs::write(dir.path().join("save.tmp"), format!("# save-{i}")).unwrap();
            std::fs::rename(dir.path().join("save.tmp"), &path).unwrap();
        }
        wait_path(&mut updates, "日本語 notes.md").await;
        assert_eq!(
            shared
                .access(|r| r.document(&relative("日本語 notes.md")))
                .await
                .unwrap()
                .unwrap()
                .headings()[0]
                .id()
                .as_str(),
            "save-29"
        );
        std::fs::write(dir.path().join("picture.png"), b"\x89PNG\r\n\x1a\none").unwrap();
        wait_path(&mut updates, "picture.png").await;
        std::fs::write(dir.path().join("picture.png"), b"\x89PNG\r\n\x1a\ntwo").unwrap();
        wait_path(&mut updates, "picture.png").await;
        std::fs::remove_file(dir.path().join("renamed.md")).unwrap();
        wait_path(&mut updates, "renamed.md").await;
        watcher.shutdown().await.unwrap();
    }
    #[tokio::test]
    async fn serialized_reads_cannot_commit_old_parse_results() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# before").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        shared
            .access(|r| r.document(&relative("a.md")))
            .await
            .unwrap()
            .unwrap();
        std::fs::write(dir.path().join("a.md"), "# after").unwrap();
        let mut tasks = Vec::new();
        for _ in 0..10 {
            let shared = shared.clone();
            tasks.push(tokio::spawn(async move {
                shared
                    .access(|r| r.document(&relative("a.md")))
                    .await
                    .unwrap()
                    .unwrap()
            }));
        }
        for task in tasks {
            assert_eq!(task.await.unwrap().headings()[0].id().as_str(), "after");
        }
    }

    #[tokio::test]
    async fn polling_real_files_converge() {
        lifecycle(WatchMode::Poll).await;
    }
    #[tokio::test]
    async fn native_real_files_converge() {
        lifecycle(WatchMode::Native).await;
    }
    #[tokio::test]
    async fn audit_recovers_a_replacement_missed_before_native_registration() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("note.md");
        std::fs::write(&file, "# old").unwrap();
        let modified = file.metadata().unwrap().modified().unwrap();
        let mut repo = Repository::open(dir.path(), false).unwrap();
        let prior = repo.document_snapshot(&relative("note.md")).unwrap();

        // No native event can be delivered for this replacement.
        let temp = dir.path().join("save.tmp");
        std::fs::write(&temp, "# new").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&temp)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();
        std::fs::rename(temp, file).unwrap();

        let shared = SharedRepository::new(repo);
        let task = WatchTask::start(
            shared.clone(),
            WatchMode::Native,
            Duration::from_millis(100),
        )
        .await
        .unwrap();
        let mut updates = task.subscribe();
        wait_path(&mut updates, "note.md").await;
        let latest = shared
            .access(|r| r.document_snapshot(&relative("note.md")))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(latest.source(), "# new");
        assert_ne!(prior.content_id(), latest.content_id());
        task.shutdown().await.unwrap();
        assert!(updates.changed().await.is_err());
    }

    #[tokio::test]
    async fn dropping_handle_wakes_idle_watcher() {
        let dir = tempfile::tempdir().unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        assert!(
            WatchTask::start(shared.clone(), WatchMode::Poll, Duration::ZERO)
                .await
                .is_err()
        );
        let task = WatchTask::start(shared, WatchMode::Poll, Duration::from_secs(60))
            .await
            .unwrap();
        let mut updates = task.subscribe();
        drop(task);
        assert!(
            tokio::time::timeout(Duration::from_secs(2), updates.changed())
                .await
                .unwrap()
                .is_err()
        );
    }

    // On Windows cap-std pins the open root directory against rename.
    #[cfg(not(windows))]
    #[tokio::test]
    async fn root_loss_is_reported_and_recovery_resynchronizes() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("docs");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "a").unwrap();
        let shared = SharedRepository::new(Repository::open(&dir, false).unwrap());
        let watcher = WatchTask::start(shared, WatchMode::Poll, Duration::from_millis(100))
            .await
            .unwrap();
        let mut updates = watcher.subscribe();
        std::fs::rename(&dir, parent.path().join("moved")).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                updates.changed().await.unwrap();
                if updates.borrow_and_update().issue.is_some() {
                    break;
                }
            }
        })
        .await
        .unwrap();
        std::fs::rename(parent.path().join("moved"), &dir).unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                updates.changed().await.unwrap();
                if updates.borrow_and_update().issue.is_none() {
                    break;
                }
            }
        })
        .await
        .unwrap();
        watcher.shutdown().await.unwrap();
    }
}
