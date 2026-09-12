use crate::{
    AppError,
    repository::{Shared, Update},
};
use notify::{RecursiveMode, Watcher};
use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::{mpsc, watch};

#[derive(Clone, Copy, Debug, clap::ValueEnum)]
pub(crate) enum WatchMode {
    Native,
    Poll,
}
/// A single watcher task shared by the chosen UI and every browser connection.
pub(crate) struct WatchTask {
    pub updates: watch::Receiver<Update>,
    stop: watch::Sender<bool>,
    task: tokio::task::JoinHandle<Result<(), AppError>>,
}
impl WatchTask {
    pub async fn start(
        shared: Shared,
        mode: WatchMode,
        interval: Duration,
    ) -> Result<Self, AppError> {
        let initial = shared.access(|r| r.update()).await?;
        let root = shared.access(|r| r.root()).await?;
        let (updates_tx, updates) = watch::channel(initial);
        let (stop, mut stopping) = watch::channel(false);
        let (events_tx, mut events) = mpsc::channel(32);
        let overflow = Arc::new(AtomicBool::new(false));
        let callback_overflow = overflow.clone();
        let mut native = None;
        let mut watcher_issue = None;
        if matches!(mode, WatchMode::Native) {
            match notify::recommended_watcher(move |event| {
                if events_tx.try_send(event).is_err() {
                    callback_overflow.store(true, Ordering::Relaxed);
                }
            }) {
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
            let _native = native;
            if let Some(issue) = &watcher_issue {
                let issue = issue.clone();
                shared
                    .access(move |r| r.update_issue(Some(issue), false))
                    .await?;
                updates_tx.send_replace(shared.access(|r| r.update()).await?);
            }
            let mut ticker = tokio::time::interval(interval);
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut pending = HashSet::<PathBuf>::new();
            let mut dirty = false;
            let mut last_event = tokio::time::Instant::now();
            let mut last_audit = tokio::time::Instant::now();
            let mut channel_open = _native.is_some();
            loop {
                tokio::select! {
                    _ = stopping.changed() => break,
                    event = events.recv(), if channel_open => {
                        match event {
                            Some(Ok(event)) => {
                                // Ignore access/read events caused by our own reads.
                                if matches!(event.kind, notify::EventKind::Access(_)) { continue; }
                                if pending.len() + event.paths.len() > 512 { overflow.store(true, Ordering::Relaxed); pending.clear(); }
                                else { pending.extend(event.paths); }
                                dirty = true; last_event = tokio::time::Instant::now();
                            }
                            Some(Err(error)) => { watcher_issue = Some(format!("File watcher error; polling reconciliation is active: {error}")); dirty = true; }
                            None => { channel_open = false; watcher_issue = Some("File watcher stopped; polling is active".to_owned()); }
                        }
                    }
                    _ = ticker.tick() => {
                        let polling = _native.is_none() || watcher_issue.is_some();
                        let overflowed = overflow.swap(false, Ordering::Relaxed);
                        let audit_due = last_audit.elapsed() >= Duration::from_secs(5);
                        let reconcile = polling || overflowed || audit_due;
                        // Bound debounce under continuous writes: a full reconciliation
                        // still occurs at least every five seconds.
                        if !reconcile && (!dirty || last_event.elapsed() < Duration::from_millis(100)) { continue; }
                        // Polling hashes all content periodically so same-size writes
                        // converge on filesystems with coarse timestamp precision.
                        let verify_all = overflowed || (polling && audit_due);
                        let touched = if reconcile { None } else { Some(std::mem::take(&mut pending)) };
                        let issue = watcher_issue.clone();
                        let update = shared.access(move |repo| {
                            let result = if verify_all {
                                repo.refresh(None)
                            } else if let Some(touched) = touched.as_ref() {
                                repo.refresh(Some(touched))
                            } else {
                                repo.reconcile_metadata()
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
                        if audit_due || overflowed { last_audit = tokio::time::Instant::now(); }
                        dirty = false; pending.clear();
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
    pub async fn shutdown(self) -> Result<(), AppError> {
        let _ = self.stop.send(true);
        self.task.await.map_err(AppError::Task)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        files::{Root, RootRelativePath},
        repository::Repository,
    };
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
        let path = dir.path().join("README.md");
        std::fs::write(&path, "# before").unwrap();
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
        let watcher = WatchTask::start(shared.clone(), mode, Duration::from_millis(100))
            .await
            .unwrap();
        let mut updates = watcher.updates.clone();
        std::fs::write(&path, "# modified").unwrap();
        wait_path(&mut updates, "README.md").await;
        assert_eq!(
            shared
                .access(|r| r.document(&relative("README.md")))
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
        wait_path(&mut updates, "README.md").await;
        assert_eq!(
            shared
                .access(|r| r.document(&relative("README.md")))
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
    async fn polling_real_files_converge() {
        lifecycle(WatchMode::Poll).await;
    }
    #[tokio::test]
    async fn native_real_files_converge() {
        lifecycle(WatchMode::Native).await;
    }
    #[tokio::test]
    async fn root_loss_is_reported_and_recovery_resynchronizes() {
        let parent = tempfile::tempdir().unwrap();
        let dir = parent.path().join("docs");
        std::fs::create_dir(&dir).unwrap();
        std::fs::write(dir.join("a.md"), "a").unwrap();
        let shared = Shared::new(Repository::new(Root::new(&dir, false).unwrap()).unwrap());
        let watcher = WatchTask::start(shared, WatchMode::Poll, Duration::from_millis(100))
            .await
            .unwrap();
        let mut updates = watcher.updates.clone();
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
