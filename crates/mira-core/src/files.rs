use cap_std::fs::Dir;
use std::{
    collections::BTreeMap,
    fmt,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_FILES: usize = 10_000;
const EXCLUDED: &[&str] = &[
    ".git",
    "target",
    "node_modules",
    "vendor",
    "dist",
    "build",
    ".venv",
    "venv",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TargetKind {
    Local,
    External,
    Blocked,
}

fn classify_target(target: &str) -> TargetKind {
    let Ok(decoded) = percent_encoding::percent_decode_str(target).decode_utf8() else {
        return TargetKind::Blocked;
    };
    if decoded
        .chars()
        .any(|character| character.is_control() || character == '\\')
        || decoded.starts_with('/')
        || decoded.trim() != decoded
    {
        return TargetKind::Blocked;
    }
    let prefix = decoded.split(['/', '#', '?']).next().unwrap_or_default();
    if let Some((scheme, _)) = prefix.split_once(':') {
        if !target.starts_with(&format!("{scheme}:")) {
            return TargetKind::Blocked;
        }
        if ["http", "https", "mailto"]
            .iter()
            .any(|allowed| scheme.eq_ignore_ascii_case(allowed))
        {
            TargetKind::External
        } else {
            TargetKind::Blocked
        }
    } else {
        TargetKind::Local
    }
}

/// A UTF-8 path relative to a repository, with `/` separators.
/// Construction checks syntax only. The repository checks discovery and
/// containment again when opening a file.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RootRelativePath(String);
impl RootRelativePath {
    /// Validates a literal path without interpreting percent escapes.
    pub fn new(value: impl Into<String>) -> Result<Self, FileError> {
        let value = value.into();
        let path = Path::new(&value);
        if value.split('/').any(|part| part.is_empty() || part == ".")
            || (cfg!(windows) && value.contains(':'))
            || value.contains('\\')
            || value.chars().any(char::is_control)
            || path
                .components()
                .any(|component| !matches!(component, Component::Normal(_)))
        {
            return Err(FileError::Forbidden(value));
        }
        Ok(Self(value))
    }
    /// Decodes a UTF-8 path once, then validates it as a literal path.
    pub fn from_encoded(value: &str) -> Result<Self, FileError> {
        Self::new(decode(value)?)
    }
    /// Returns the literal, slash-separated path.
    pub fn as_str(&self) -> &str {
        &self.0
    }
    fn as_path(&self) -> &Path {
        Path::new(&self.0)
    }
    /// Recognizes `.md` and `.markdown` case-insensitively.
    pub fn is_markdown(&self) -> bool {
        is_markdown(self.as_str())
    }
}
impl fmt::Display for RootRelativePath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// A decoded fragment, without the leading `#`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Anchor(String);
impl Anchor {
    /// Returns the fragment to compare with a generated heading ID.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// An external HTTP, HTTPS or mailto link. No network request is made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExternalUrl(String);
impl ExternalUrl {
    /// Returns the original URL, including any percent escapes.
    pub fn as_str(&self) -> &str {
        &self.0
    }
}
impl fmt::Display for ExternalUrl {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Discovery, access or validation failed.
#[derive(Debug)]
#[non_exhaustive]
pub enum FileError {
    /// A filesystem operation failed.
    Io {
        /// Path involved in the operation.
        path: PathBuf,
        /// Underlying filesystem error.
        source: io::Error,
    },
    /// Directory traversal failed.
    Walk(ignore::Error),
    /// Invalid target, unsupported path or file outside the discovered set.
    Forbidden(String),
    /// A file exceeded the limit for its type.
    TooLarge {
        /// Root-relative path.
        path: String,
        /// Maximum accepted size in bytes.
        limit: usize,
    },
    /// More than 10,000 supported files were discovered.
    TooManyFiles,
    /// Markdown was not valid UTF-8.
    Utf8(std::str::Utf8Error),
    /// Parsing exceeded the document model's resource limits.
    Parse(markdown_model::ParseError),
    /// The image signature did not match an allowed extension.
    InvalidImage,
}
impl fmt::Display for FileError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, source } => write!(f, "{}: {source}", path.display()),
            Self::Walk(e) => write!(f, "file discovery: {e}"),
            Self::Forbidden(p) => write!(f, "path is outside the allowed file scope: {p}"),
            Self::TooLarge { path, limit } => write!(f, "{path} exceeds the {limit}-byte limit"),
            Self::TooManyFiles => write!(
                f,
                "root contains more than {MAX_FILES} supported files; choose a smaller root directory"
            ),
            Self::Utf8(e) => write!(f, "Markdown must be UTF-8: {e}"),
            Self::Parse(e) => e.fmt(f),
            Self::InvalidImage => {
                write!(f, "image signature does not match an allowed raster format")
            }
        }
    }
}
impl std::error::Error for FileError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::Walk(e) => Some(e),
            Self::Utf8(e) => Some(e),
            Self::Parse(e) => Some(e),
            _ => None,
        }
    }
}
impl From<markdown_model::ParseError> for FileError {
    fn from(e: markdown_model::ParseError) -> Self {
        Self::Parse(e)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub modified: Option<SystemTime>,
    pub bytes: u64,
}

// Windows junctions and other reparse points may look like ordinary directories.
#[cfg(windows)]
const FILE_ATTRIBUTE_REPARSE_POINT: u32 = 0x400;

fn discoverable(entry: &ignore::DirEntry) -> bool {
    if entry.depth() == 0 {
        return true;
    }
    if EXCLUDED.iter().any(|name| entry.file_name() == *name) || entry.path_is_symlink() {
        return false;
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        entry
            .metadata()
            .is_ok_and(|m| m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0)
    }
    #[cfg(not(windows))]
    true
}

pub(crate) struct Root {
    path: PathBuf,
    dir: Dir,
    include_ignored: bool,
}
impl Root {
    pub fn new(path: &Path, include_ignored: bool) -> Result<Self, FileError> {
        let path = path.canonicalize().map_err(|source| FileError::Io {
            path: path.to_owned(),
            source,
        })?;
        let dir = Dir::open_ambient_dir(&path, cap_std::ambient_authority()).map_err(|source| {
            FileError::Io {
                path: path.clone(),
                source,
            }
        })?;
        Ok(Self {
            path,
            dir,
            include_ignored,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn scan(&self) -> Result<BTreeMap<RootRelativePath, Stamp>, FileError> {
        // A walker follows its starting directory even with follow_links(false).
        let metadata = self
            .path
            .symlink_metadata()
            .map_err(|source| FileError::Io {
                path: self.path.clone(),
                source,
            })?;
        if !metadata.is_dir() {
            return Err(FileError::Forbidden(self.path.display().to_string()));
        }
        #[cfg(windows)]
        if std::os::windows::fs::MetadataExt::file_attributes(&metadata)
            & FILE_ATTRIBUTE_REPARSE_POINT
            != 0
        {
            return Err(FileError::Forbidden(self.path.display().to_string()));
        }
        let mut builder = ignore::WalkBuilder::new(&self.path);
        builder
            .hidden(false)
            .follow_links(false)
            .parents(false)
            .git_global(false)
            .require_git(false)
            .git_ignore(!self.include_ignored)
            .git_exclude(!self.include_ignored)
            .ignore(!self.include_ignored)
            .filter_entry(discoverable);
        let mut files = BTreeMap::new();
        for entry in builder.build() {
            let entry = entry.map_err(FileError::Walk)?;
            if !entry.file_type().is_some_and(|t| t.is_file()) {
                continue;
            }
            let relative = entry
                .path()
                .strip_prefix(&self.path)
                .map_err(|_| FileError::Forbidden(entry.path().display().to_string()))?;
            let Some(relative) = relative.to_str() else {
                continue;
            };
            let relative = relative.replace(std::path::MAIN_SEPARATOR, "/");
            if !is_markdown(&relative) && ImageFormat::from_path(&relative).is_none() {
                continue;
            }
            let relative = RootRelativePath::new(relative)?;
            let metadata = entry.metadata().map_err(FileError::Walk)?;
            files.insert(
                relative,
                Stamp {
                    modified: metadata.modified().ok(),
                    bytes: metadata.len(),
                },
            );
            if files.len() > MAX_FILES {
                return Err(FileError::TooManyFiles);
            }
        }
        Ok(files)
    }
    pub fn read(&self, relative: &RootRelativePath) -> Result<Vec<u8>, FileError> {
        let relative_path = relative.as_path();
        // Reject symlinks, including intermediate components. The capability Dir
        // also enforces containment during open, closing the canonicalize/open race.
        let mut path = PathBuf::new();
        for part in relative_path.components() {
            path.push(part);
            let metadata = self
                .dir
                .symlink_metadata(&path)
                .map_err(|source| FileError::Io {
                    path: path.clone(),
                    source,
                })?;
            #[cfg(windows)]
            if cap_std::fs::MetadataExt::file_attributes(&metadata) & FILE_ATTRIBUTE_REPARSE_POINT
                != 0
            {
                return Err(FileError::Forbidden(relative.to_string()));
            }
            if metadata.is_symlink() || (path == relative_path && !metadata.is_file()) {
                return Err(FileError::Forbidden(relative.to_string()));
            }
        }
        let limit = if relative.is_markdown() {
            MAX_DOCUMENT_BYTES
        } else if ImageFormat::from_path(relative.as_str()).is_some() {
            MAX_IMAGE_BYTES
        } else {
            return Err(FileError::Forbidden(relative.to_string()));
        };
        let file = self
            .dir
            .open(relative_path)
            .map_err(|source| FileError::Io {
                path: relative_path.to_owned(),
                source,
            })?;
        let metadata = file.metadata().map_err(|source| FileError::Io {
            path: relative_path.to_owned(),
            source,
        })?;
        if !metadata.is_file() {
            return Err(FileError::Forbidden(relative.to_string()));
        }
        if metadata.len() > limit as u64 {
            return Err(FileError::TooLarge {
                path: relative.to_string(),
                limit,
            });
        }
        let mut bytes = Vec::new();
        file.take(limit as u64 + 1)
            .read_to_end(&mut bytes)
            .map_err(|source| FileError::Io {
                path: relative_path.to_owned(),
                source,
            })?;
        if bytes.len() > limit {
            return Err(FileError::TooLarge {
                path: relative.to_string(),
                limit,
            });
        }
        Ok(bytes)
    }
}
fn is_markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
}
/// Raster formats accepted by the repository.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFormat {
    /// Portable Network Graphics.
    Png,
    /// JPEG (`.jpg` or `.jpeg`).
    Jpeg,
    /// GIF87a or GIF89a.
    Gif,
    /// WebP in a RIFF container.
    Webp,
    /// AV1 Image File Format.
    Avif,
}
impl ImageFormat {
    /// Infers a format from an extension alone. Use [`crate::Repository::image`] to check bytes.
    pub fn from_path(path: &str) -> Option<Self> {
        match Path::new(path)
            .extension()?
            .to_str()?
            .to_ascii_lowercase()
            .as_str()
        {
            "png" => Some(Self::Png),
            "jpg" | "jpeg" => Some(Self::Jpeg),
            "gif" => Some(Self::Gif),
            "webp" => Some(Self::Webp),
            "avif" => Some(Self::Avif),
            _ => None,
        }
    }
    /// Returns the MIME type for this image format.
    pub const fn media_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
            Self::Avif => "image/avif",
        }
    }
    fn matches_signature(self, bytes: &[u8]) -> bool {
        match self {
            Self::Png => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
            Self::Jpeg => bytes.starts_with(b"\xff\xd8\xff"),
            Self::Gif => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
            Self::Webp => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
            Self::Avif => bytes.get(4..12) == Some(b"ftypavif"),
        }
    }
}
pub(crate) fn validate_image(path: &str, bytes: &[u8]) -> Result<ImageFormat, FileError> {
    let format = ImageFormat::from_path(path).ok_or(FileError::InvalidImage)?;
    if format.matches_signature(bytes) {
        Ok(format)
    } else {
        Err(FileError::InvalidImage)
    }
}
/// A classified Markdown destination.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Destination {
    /// A path inside the root, possibly the current document.
    Local {
        /// Resolved path. Existence and access are checked on read.
        path: RootRelativePath,
        /// Optional decoded fragment.
        anchor: Option<Anchor>,
    },
    /// A URL with an allowed external scheme.
    External(ExternalUrl),
}
/// Resolves a Markdown destination relative to the current file without I/O.
/// Local paths and fragments are decoded once. Unsafe schemes, invalid UTF-8
/// escapes, absolute paths and attempts to traverse above the root are rejected.
pub fn resolve(current: &RootRelativePath, target: &str) -> Result<Destination, FileError> {
    match classify_target(target) {
        TargetKind::Blocked => return Err(FileError::Forbidden(target.to_owned())),
        TargetKind::External => {
            return Ok(Destination::External(ExternalUrl(target.to_owned())));
        }
        TargetKind::Local => {}
    }
    let (path, fragment) = target
        .split_once('#')
        .map_or((target, None), |(p, a)| (p, Some(a)));
    let path = decode(path)?;
    if path.contains('?') || path.contains('#') {
        return Err(FileError::Forbidden(target.to_owned()));
    }
    let anchor = fragment.map(decode).transpose()?.map(Anchor);
    if path.is_empty() {
        return Ok(Destination::Local {
            path: current.clone(),
            anchor,
        });
    }
    let mut parts: Vec<&str> = current
        .as_str()
        .rsplit_once('/')
        .map_or(Vec::new(), |(dir, _)| dir.split('/').collect());
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.pop().is_none() {
                    return Err(FileError::Forbidden(target.to_owned()));
                }
            }
            p => parts.push(p),
        }
    }
    Ok(Destination::Local {
        path: RootRelativePath::new(parts.join("/"))?,
        anchor,
    })
}
fn decode(input: &str) -> Result<String, FileError> {
    let value = percent_encoding::percent_decode_str(input)
        .decode_utf8()
        .map_err(|_| FileError::Forbidden(input.to_owned()))?;
    if value.chars().any(char::is_control) || value.contains('\\') {
        return Err(FileError::Forbidden(input.to_owned()));
    }
    Ok(value.into_owned())
}
#[cfg(test)]
mod tests {
    use super::*;
    fn relative(value: &str) -> RootRelativePath {
        RootRelativePath::new(value).unwrap()
    }
    #[test]
    fn discovery_ignore_and_containment_are_separate() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("README.md"), "hello").unwrap();
        std::fs::write(dir.path().join("private.md"), "ignored").unwrap();
        std::fs::write(dir.path().join("ignored.md"), "ignored").unwrap();
        std::fs::write(dir.path().join(".gitignore"), "private.md\nignored.md\n").unwrap();
        std::fs::create_dir(dir.path().join("target")).unwrap();
        std::fs::write(dir.path().join("target/hidden.md"), "build").unwrap();
        let root = Root::new(dir.path(), false).unwrap();
        assert_eq!(
            root.scan()
                .unwrap()
                .keys()
                .map(RootRelativePath::as_str)
                .collect::<Vec<_>>(),
            ["README.md"]
        );
        let inclusive = Root::new(dir.path(), true).unwrap();
        assert_eq!(
            inclusive
                .scan()
                .unwrap()
                .keys()
                .map(RootRelativePath::as_str)
                .collect::<Vec<_>>(),
            ["README.md", "ignored.md", "private.md"]
        );
        for path in [
            "../secret.md",
            "/etc/passwd",
            "./README.md",
            "target/../README.md",
            "a\\b.md",
            "README.md\0",
        ] {
            assert!(RootRelativePath::new(path).is_err(), "{path}");
        }
    }
    #[cfg(unix)]
    #[test]
    fn symlink_files_directories_and_replacement_are_denied() {
        use std::os::unix::fs::symlink;
        let root = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret.md"), "SECRET").unwrap();
        symlink(
            outside.path().join("secret.md"),
            root.path().join("linked.md"),
        )
        .unwrap();
        symlink(outside.path(), root.path().join("dir")).unwrap();
        std::fs::write(root.path().join("safe.md"), "safe").unwrap();
        let scope = Root::new(root.path(), true).unwrap();
        assert_eq!(scope.scan().unwrap().len(), 1);
        assert!(scope.read(&relative("linked.md")).is_err());
        assert!(scope.read(&relative("dir/secret.md")).is_err());
        std::fs::remove_file(root.path().join("safe.md")).unwrap();
        symlink(
            outside.path().join("secret.md"),
            root.path().join("safe.md"),
        )
        .unwrap();
        assert!(scope.read(&relative("safe.md")).is_err());
    }
    #[test]
    fn links_are_relative_and_decoded_once() {
        assert_eq!(
            resolve(&relative("docs/sub/page.md"), "../other.markdown#日本語").unwrap(),
            Destination::Local {
                path: relative("docs/other.markdown"),
                anchor: Some(Anchor("日本語".into()))
            }
        );
        assert_eq!(
            resolve(&relative("docs/page.md"), "#part%20two").unwrap(),
            Destination::Local {
                path: relative("docs/page.md"),
                anchor: Some(Anchor("part two".into()))
            }
        );
        for target in [
            "../../out.md",
            "%2fetc/passwd",
            "%2e%2e/%2e%2e/out.md",
            "javascript:alert(1)",
            "file:///etc/passwd",
            "//example.com/a",
        ] {
            assert!(
                resolve(&relative("docs/page.md"), target).is_err(),
                "{target}"
            );
        }
        let Destination::Local { path, .. } =
            resolve(&relative("page.md"), "%252e%252e/out.md").unwrap()
        else {
            panic!()
        };
        assert_eq!(path.as_str(), "%2e%2e/out.md"); // A literal name, never a second decode.
    }
    #[test]
    fn navigation_policy_rejects_ambiguous_and_unsafe_targets() {
        for target in [
            "javascript:alert(1)",
            "JaVaScRiPt:alert(1)",
            "data:text/html,a",
            "file:///etc/passwd",
            "//evil.test",
            "/etc/passwd",
            "http:\\evil",
            "\x1b]8;;http://evil",
            "java%73cript:alert(1)",
            "%68ttps://evil.test",
            "a%00.md",
        ] {
            assert_eq!(classify_target(target), TargetKind::Blocked, "{target}");
        }
        for target in [
            "https://example.com",
            "HTTP://example.com",
            "mailto:a@example.com",
        ] {
            assert_eq!(classify_target(target), TargetKind::External);
        }
        for target in ["#日本語", "../guide.md#top", "file%20name.md"] {
            assert_eq!(classify_target(target), TargetKind::Local);
        }
    }
    #[test]
    fn oversized_files_and_fake_images_are_explained() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("big.md"),
            vec![b'x'; MAX_DOCUMENT_BYTES + 1],
        )
        .unwrap();
        assert!(matches!(
            Root::new(dir.path(), false)
                .unwrap()
                .read(&relative("big.md")),
            Err(FileError::TooLarge { .. })
        ));
        assert!(validate_image("x.png", b"<svg onload=alert(1)>").is_err());
        assert_eq!(
            validate_image("x.png", b"\x89PNG\r\n\x1a\n").unwrap(),
            ImageFormat::Png
        );
        assert!(ImageFormat::from_path("x.svg").is_none());
    }
}
