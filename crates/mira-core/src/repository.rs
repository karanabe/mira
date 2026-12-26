use crate::files::{FileError, ImageFormat, Root, RootRelativePath, Stamp, validate_image};
use markdown_model::Document;
use std::{
    collections::{BTreeMap, HashSet, VecDeque},
    fmt,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

/// Monotonic generation of one repository's file index and watch status.
/// A read can observe a newer file before the next scan. Compare [`ContentId`]
/// when reusing byte offsets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Revision(u64);
impl Revision {
    /// Restores a previously recorded generation number.
    pub const fn new(value: u64) -> Self {
        Self(value)
    }
    /// Returns the generation number.
    pub const fn get(self) -> u64 {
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

/// Most recent change observed by a scan or watcher.
#[derive(Clone, Debug, Default)]
pub struct Update {
    /// Generation after this change.
    pub revision: Revision,
    /// Added, modified or removed documents and images in this update only.
    pub changed: Vec<RootRelativePath>,
    /// Current watch or reload problem, cleared on recovery.
    pub issue: Option<String>,
}

/// Discovered files at the last successful scan, sorted by relative path.
#[derive(Clone, Debug)]
pub struct Snapshot {
    /// Generation of this index and watch status.
    pub revision: Revision,
    /// Markdown files, including those that may fail to read or parse.
    pub files: Vec<RootRelativePath>,
    /// Image candidates. [`Repository::image`] checks the signature on read.
    pub images: Vec<RootRelativePath>,
    /// Current watch or reload problem, if any.
    pub issue: Option<String>,
}

/// BLAKE3 identity of the exact source bytes, independent of the scan generation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ContentId(blake3::Hash);

/// An immutable read of a single file. Retaining this snapshot keeps the
/// original source and all document-local spans valid across edits and eviction.
#[derive(Debug)]
pub struct DocumentSnapshot {
    path: RootRelativePath,
    content_id: ContentId,
    source: String,
    document: Arc<Document>,
}

impl DocumentSnapshot {
    /// Returns the path at the time of the read.
    pub fn path(&self) -> &RootRelativePath {
        &self.path
    }

    /// Identifies the source used to build this document.
    pub fn content_id(&self) -> ContentId {
        self.content_id
    }

    /// Returns the exact UTF-8 source, including original line endings.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// Returns the model parsed from [`Self::source`].
    pub fn document(&self) -> &Document {
        &self.document
    }
}

struct Entry {
    stamp: Stamp,
    digest: Option<blake3::Hash>,
    error: Option<String>,
}
/// A read-only directory index with a four-document LRU cache.
/// Opening and reading are synchronous and start no background tasks.
pub struct Repository {
    root: Root,
    entries: BTreeMap<RootRelativePath, Entry>,
    cache: VecDeque<Arc<DocumentSnapshot>>,
    update: Update,
}
impl Repository {
    /// Opens a directory and scans it. `include_ignored` bypasses `.gitignore`
    /// and `.ignore` while keeping built-in exclusions and containment checks.
    pub fn open(path: impl AsRef<Path>, include_ignored: bool) -> Result<Self, FileError> {
        let root = Root::new(path.as_ref(), include_ignored)?;
        let mut repo = Self {
            root,
            entries: BTreeMap::new(),
            cache: VecDeque::new(),
            update: Update::default(),
        };
        repo.refresh()?;
        Ok(repo)
    }
    /// Returns the canonical root directory.
    pub fn root(&self) -> &Path {
        self.root.path()
    }
    /// Returns the last update. Unchanged scans keep this value intact.
    pub fn update(&self) -> Update {
        self.update.clone()
    }
    /// Lists the current index without touching the filesystem.
    pub fn snapshot(&self) -> Snapshot {
        let (files, images) = self
            .entries
            .keys()
            .cloned()
            .partition(RootRelativePath::is_markdown);
        Snapshot {
            revision: self.update.revision,
            files,
            images,
            issue: self.update.issue.clone(),
        }
    }
    #[cfg(feature = "watch")]
    pub(crate) fn update_issue(&mut self, issue: Option<String>, content_changed: bool) -> bool {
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
    /// Rescans names and verifies all file contents, even with unchanged size
    /// and modification time. Returns whether the index changed. On a scan
    /// failure, retains the previous index for a later retry.
    pub fn refresh(&mut self) -> Result<bool, FileError> {
        self.refresh_inner(None)
    }
    /// Rescans names and metadata, hashing paths reported by a native watcher.
    #[cfg(any(feature = "watch", test))]
    pub(crate) fn reconcile_metadata(
        &mut self,
        touched: &HashSet<PathBuf>,
    ) -> Result<bool, FileError> {
        self.refresh_inner(Some(touched))
    }
    fn refresh_inner(&mut self, touched: Option<&HashSet<PathBuf>>) -> Result<bool, FileError> {
        let files = self.root.scan()?;
        let mut changed = Vec::new();
        let mut entries = BTreeMap::new();
        for (path, stamp) in files {
            let old = self.entries.get(&path);
            // Explicitly touched paths and periodic full audits are content-
            // verified even if a filesystem reports unchanged metadata.
            let force =
                touched.is_none_or(|set| set.contains(&self.root.path().join(path.as_str())));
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
        use std::io::ErrorKind;

        let mut result = self.root.read(path);
        for _ in 0..2 {
            let Err(FileError::Io { source, .. }) = &result else {
                break;
            };
            // A Windows editor may briefly hold the replacement exclusively
            // (ERROR_SHARING_VIOLATION or ERROR_LOCK_VIOLATION).
            let locked = cfg!(windows) && matches!(source.raw_os_error(), Some(32 | 33));
            if !locked
                && !matches!(
                    source.kind(),
                    ErrorKind::NotFound | ErrorKind::Interrupted | ErrorKind::UnexpectedEof
                )
            {
                break;
            }
            std::thread::sleep(Duration::from_millis(25));
            result = self.root.read(path);
        }
        result
    }
    /// Reads the source and model together. A cache hit still checks the
    /// current bytes. The file must belong to the last discovered Markdown set.
    pub fn document_snapshot(
        &mut self,
        path: &RootRelativePath,
    ) -> Result<Arc<DocumentSnapshot>, FileError> {
        if !path.is_markdown() || !self.entries.contains_key(path) {
            return Err(FileError::Forbidden(path.to_string()));
        }
        let bytes = self.read_retry(path)?;
        if let Some(index) = self
            .cache
            .iter()
            .position(|cached| &cached.path == path && cached.source.as_bytes() == bytes)
        {
            let cached = self.cache.remove(index).expect("cache index exists");
            self.cache.push_back(cached.clone());
            return Ok(cached);
        }
        let source = String::from_utf8(bytes).map_err(|e| FileError::Utf8(e.utf8_error()))?;
        let snapshot = Arc::new(DocumentSnapshot {
            path: path.clone(),
            content_id: ContentId(blake3::hash(source.as_bytes())),
            document: Arc::new(Document::parse(&source)?),
            source,
        });
        self.cache.retain(|cached| &cached.path != path);
        if self.cache.len() == 4 {
            self.cache.pop_front();
        }
        self.cache.push_back(snapshot.clone());
        Ok(snapshot)
    }
    /// Returns just the cached model from [`Self::document_snapshot`].
    pub fn document(&mut self, path: &RootRelativePath) -> Result<Arc<Document>, FileError> {
        Ok(self.document_snapshot(path)?.document.clone())
    }
    /// Reads a discovered local raster image after size, containment and
    /// signature checks. This does not decode pixels.
    pub fn image(&self, path: &RootRelativePath) -> Result<(Vec<u8>, ImageFormat), FileError> {
        if path.is_markdown() || !self.entries.contains_key(path) {
            return Err(FileError::Forbidden(path.to_string()));
        }
        let bytes = self.read_retry(path)?;
        let format = validate_image(path.as_str(), &bytes)?;
        Ok((bytes, format))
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
        let mut repo = Repository::open(dir.path(), false).unwrap();
        let original = repo.document(&relative("README.md")).unwrap();
        let revision = repo.update.revision;
        assert!(!repo.refresh().unwrap());
        std::fs::write(dir.path().join("README.md"), "# first").unwrap();
        assert!(!repo.refresh().unwrap());
        assert_eq!(repo.update.revision, revision);
        assert!(Arc::ptr_eq(
            &original,
            &repo.document(&relative("README.md")).unwrap()
        ));
        std::fs::write(dir.path().join("README.md"), "# final").unwrap();
        assert!(repo.refresh().unwrap());
        assert_eq!(
            repo.document(&relative("README.md")).unwrap().headings()[0]
                .id()
                .as_str(),
            "final"
        );
        for i in 0..8 {
            std::fs::write(dir.path().join(format!("{i}.md")), format!("# {i}")).unwrap();
        }
        repo.refresh().unwrap();
        for i in 0..8 {
            repo.document(&relative(&format!("{i}.md"))).unwrap();
        }
        assert_eq!(repo.cache.len(), 4);
        std::fs::rename(
            dir.path().join("README.md"),
            dir.path().join("renamed.markdown"),
        )
        .unwrap();
        repo.refresh().unwrap();
        assert!(repo.document(&relative("README.md")).is_err());
        assert!(repo.document(&relative("renamed.markdown")).is_ok());
        std::fs::remove_file(dir.path().join("renamed.markdown")).unwrap();
        repo.refresh().unwrap();
        assert!(
            !repo
                .snapshot()
                .files
                .iter()
                .any(|path| path.as_str() == "renamed.markdown")
        );
    }
    #[test]
    fn full_audit_catches_same_size_write_with_preserved_mtime() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.md");
        std::fs::write(&path, "# first").unwrap();
        let modified = std::fs::metadata(&path).unwrap().modified().unwrap();
        let mut repo = Repository::open(dir.path(), false).unwrap();

        std::fs::write(&path, "# other").unwrap();
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(modified))
            .unwrap();

        assert!(!repo.reconcile_metadata(&HashSet::new()).unwrap());
        assert!(repo.refresh().unwrap());
        assert_eq!(
            repo.document(&relative("a.md")).unwrap().headings()[0]
                .id()
                .as_str(),
            "other"
        );
    }
}
