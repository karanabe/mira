use crate::files::{FileError, Root, RootRelativePath, Stamp};
use markdown_model::Document;
use serde::Serialize;
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fmt,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(transparent)]
pub(crate) struct Revision(u64);
impl Revision {
    #[cfg(test)]
    pub(crate) const fn new(value: u64) -> Self {
        Self(value)
    }
    #[cfg(test)]
    pub(crate) const fn get(self) -> u64 {
        self.0
    }
    fn advance(&mut self) {
        self.0 = self
            .0
            .checked_add(1)
            .expect("a process cannot produce u64::MAX repository updates");
    }
}
impl fmt::Display for Revision {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub(crate) struct Update {
    pub revision: Revision,
    pub changed: Vec<RootRelativePath>,
    pub issue: Option<String>,
}
#[derive(Serialize)]
pub(crate) struct Snapshot {
    pub revision: Revision,
    pub files: Vec<RootRelativePath>,
    pub issue: Option<String>,
    pub notifications: bool,
}
struct Entry {
    stamp: Stamp,
    digest: Option<blake3::Hash>,
    error: Option<String>,
}
struct Cached {
    path: RootRelativePath,
    digest: blake3::Hash,
    document: Arc<Document>,
}
pub(crate) struct Repository {
    root: Root,
    entries: BTreeMap<RootRelativePath, Entry>,
    cache: VecDeque<Cached>,
    update: Update,
}
impl Repository {
    pub fn new(root: Root) -> Result<Self, FileError> {
        let mut repo = Self {
            root,
            entries: BTreeMap::new(),
            cache: VecDeque::new(),
            update: Update::default(),
        };
        repo.refresh(None)?;
        Ok(repo)
    }
    pub fn root(&self) -> PathBuf {
        self.root.path().to_owned()
    }
    pub fn update(&self) -> Update {
        self.update.clone()
    }
    pub fn snapshot(&self, notifications: bool) -> Snapshot {
        Snapshot {
            revision: self.update.revision,
            files: self
                .entries
                .keys()
                .filter(|path| path.is_markdown())
                .cloned()
                .collect(),
            issue: self.update.issue.clone(),
            notifications,
        }
    }
    pub fn update_issue(&mut self, issue: Option<String>, content_changed: bool) -> bool {
        if self.update.issue == issue {
            return false;
        }
        self.update.issue = issue;
        self.update.revision.advance();
        if !content_changed {
            self.update.changed.clear();
        }
        true
    }
    // One owner serializes scans, cache invalidation and document reads. There are
    // no concurrent parse results that can commit out of order.
    pub fn refresh(&mut self, touched: Option<&HashSet<PathBuf>>) -> Result<bool, FileError> {
        self.refresh_inner(touched, touched.is_none())
    }
    /// Reconcile names and metadata without reading every unchanged file. A
    /// polling watcher complements this with a periodic full-content refresh.
    pub fn reconcile_metadata(&mut self) -> Result<bool, FileError> {
        self.refresh_inner(None, false)
    }
    fn refresh_inner(
        &mut self,
        touched: Option<&HashSet<PathBuf>>,
        verify_all: bool,
    ) -> Result<bool, FileError> {
        let files = self.root.scan()?;
        let mut changed = Vec::new();
        let mut entries = BTreeMap::new();
        for (path, stamp) in files {
            let old = self.entries.get(&path);
            // Explicitly touched paths and periodic full audits are content-
            // verified even if a filesystem reports unchanged metadata.
            let force = verify_all
                || touched.is_some_and(|set| set.contains(&self.root.path().join(path.as_path())));
            if old.is_some_and(|e| e.stamp == stamp && !force && e.error.is_none()) {
                let old = self.entries.remove(&path).expect("entry was found above");
                entries.insert(path, old);
                continue;
            }
            let (digest, error) = match self.read_retry(&path) {
                Ok(bytes) => (Some(blake3::hash(&bytes)), None),
                Err(e) => (None, Some(e.to_string())),
            };
            if old.is_none_or(|e| e.digest != digest || e.error != error) {
                changed.push(path.clone());
            }
            self.entries.remove(&path);
            entries.insert(
                path,
                Entry {
                    stamp,
                    digest,
                    error,
                },
            );
        }
        changed.extend(self.entries.keys().cloned());
        self.entries = entries;
        if changed.is_empty() {
            return Ok(false);
        }
        self.cache.retain(|c| !changed.contains(&c.path));
        self.update.revision.advance();
        self.update.changed = changed;
        Ok(true)
    }
    fn read_retry(&self, path: &RootRelativePath) -> Result<Vec<u8>, FileError> {
        let mut result = self.root.read(path);
        for _ in 0..2 {
            if !matches!(&result, Err(FileError::Io { source, .. }) if matches!(source.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::Interrupted | std::io::ErrorKind::UnexpectedEof))
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
            result = self.root.read(path);
        }
        result
    }
    pub fn document(&mut self, path: &RootRelativePath) -> Result<Arc<Document>, FileError> {
        if !path.is_markdown() || !self.entries.contains_key(path) {
            return Err(FileError::Forbidden(path.to_string()));
        }
        let bytes = self.read_retry(path)?;
        let digest = blake3::hash(&bytes);
        if let Some(index) = self
            .cache
            .iter()
            .position(|cached| &cached.path == path && cached.digest == digest)
        {
            let cached = self.cache.remove(index).expect("cache index exists");
            let document = cached.document.clone();
            self.cache.push_back(cached);
            return Ok(document);
        }
        let source = String::from_utf8(bytes).map_err(FileError::Utf8)?;
        let document = Arc::new(Document::parse(&source)?);
        self.cache.retain(|cached| &cached.path != path);
        while self.cache.len() >= 4 {
            self.cache.pop_front();
        }
        self.cache.push_back(Cached {
            path: path.clone(),
            digest,
            document: document.clone(),
        });
        Ok(document)
    }
    pub fn image(
        &self,
        path: &RootRelativePath,
    ) -> Result<(Vec<u8>, crate::files::ImageFormat), FileError> {
        if !self.entries.contains_key(path) {
            return Err(FileError::Forbidden(path.to_string()));
        }
        let bytes = self.read_retry(path)?;
        let format = crate::files::validate_image(path.as_str(), &bytes)?;
        Ok((bytes, format))
    }
}
#[derive(Clone)]
pub(crate) struct Shared(pub Arc<Mutex<Repository>>);
impl Shared {
    pub fn new(repo: Repository) -> Self {
        Self(Arc::new(Mutex::new(repo)))
    }
    pub async fn access<T: Send + 'static>(
        &self,
        action: impl FnOnce(&mut Repository) -> T + Send + 'static,
    ) -> Result<T, crate::AppError> {
        let shared = self.0.clone();
        tokio::task::spawn_blocking(move || {
            let mut repo = shared.lock().map_err(|_| crate::AppError::StatePoisoned)?;
            Ok(action(&mut repo))
        })
        .await
        .map_err(crate::AppError::Task)?
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn relative(value: &str) -> RootRelativePath {
        RootRelativePath::new(value).unwrap()
    }
    #[test]
    fn content_dedup_changes_and_bounded_cache() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("README.md"), "# first").unwrap();
        let mut repo = Repository::new(Root::new(dir.path(), false).unwrap()).unwrap();
        let original = repo.document(&relative("README.md")).unwrap();
        let revision = repo.update.revision;
        assert!(!repo.refresh(None).unwrap());
        std::fs::write(dir.path().join("README.md"), "# first").unwrap();
        assert!(!repo.refresh(None).unwrap());
        assert_eq!(repo.update.revision, revision);
        assert!(Arc::ptr_eq(
            &original,
            &repo.document(&relative("README.md")).unwrap()
        ));
        std::fs::write(dir.path().join("README.md"), "# final").unwrap();
        assert!(repo.refresh(None).unwrap());
        assert_eq!(
            repo.document(&relative("README.md")).unwrap().headings()[0]
                .id()
                .as_str(),
            "final"
        );
        for i in 0..8 {
            std::fs::write(dir.path().join(format!("{i}.md")), format!("# {i}")).unwrap();
        }
        repo.refresh(None).unwrap();
        for i in 0..8 {
            repo.document(&relative(&format!("{i}.md"))).unwrap();
        }
        assert_eq!(repo.cache.len(), 4);
        std::fs::rename(
            dir.path().join("README.md"),
            dir.path().join("renamed.markdown"),
        )
        .unwrap();
        repo.refresh(None).unwrap();
        assert!(repo.document(&relative("README.md")).is_err());
        assert!(repo.document(&relative("renamed.markdown")).is_ok());
        std::fs::remove_file(dir.path().join("renamed.markdown")).unwrap();
        repo.refresh(None).unwrap();
        assert!(
            !repo
                .snapshot(true)
                .files
                .iter()
                .any(|path| path.as_str() == "renamed.markdown")
        );
    }
    #[tokio::test]
    async fn serialized_reads_cannot_commit_old_parse_results() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# before").unwrap();
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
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

    #[test]
    fn full_audit_catches_same_size_write_with_preserved_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        std::fs::write(&path, "# first").unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let mut repo = Repository::new(Root::new(dir.path(), false).unwrap()).unwrap();

        std::fs::write(&path, "# other").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();

        assert!(!repo.reconcile_metadata().unwrap());
        assert!(repo.refresh(None).unwrap());
        assert_eq!(
            repo.document(&relative("a.md")).unwrap().headings()[0]
                .id()
                .as_str(),
            "other"
        );
    }
}
