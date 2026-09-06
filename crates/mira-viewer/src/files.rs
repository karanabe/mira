use cap_std::fs::Dir;
use mira_markdown::{TargetKind, classify_target};
use std::{
    collections::BTreeMap,
    fmt,
    io::{self, Read},
    path::{Component, Path, PathBuf},
    time::SystemTime,
};

pub(crate) const MAX_DOCUMENT_BYTES: usize = 2 * 1024 * 1024;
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

#[derive(Debug)]
pub(crate) enum FileError {
    Io { path: PathBuf, source: io::Error },
    Walk(ignore::Error),
    Forbidden(String),
    TooLarge { path: String, limit: usize },
    TooManyFiles,
    Utf8(std::string::FromUtf8Error),
    Parse(mira_markdown::ParseError),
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
                "root contains more than {MAX_FILES} supported files; choose a smaller --root"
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
impl From<mira_markdown::ParseError> for FileError {
    fn from(e: mira_markdown::ParseError) -> Self {
        Self::Parse(e)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub modified: Option<SystemTime>,
    pub bytes: u64,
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
    pub fn scan(&self) -> Result<BTreeMap<String, Stamp>, FileError> {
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
            .filter_entry(|e| {
                e.depth() == 0 || !EXCLUDED.iter().any(|name| e.file_name() == *name)
            });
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
            if !is_markdown(&relative) && image_type(&relative).is_none() {
                continue;
            }
            if relative.chars().any(char::is_control) || relative.contains('\\') {
                continue;
            }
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
    pub fn read(&self, relative: &str) -> Result<Vec<u8>, FileError> {
        let relative_path = Path::new(relative);
        if relative.is_empty()
            || relative.contains('\\')
            || relative.chars().any(char::is_control)
            || relative_path
                .components()
                .any(|c| !matches!(c, Component::Normal(_)))
        {
            return Err(FileError::Forbidden(relative.to_owned()));
        }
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
            if metadata.is_symlink() {
                return Err(FileError::Forbidden(relative.to_owned()));
            }
        }
        let limit = if is_markdown(relative) {
            MAX_DOCUMENT_BYTES
        } else if image_type(relative).is_some() {
            MAX_IMAGE_BYTES
        } else {
            return Err(FileError::Forbidden(relative.to_owned()));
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
            return Err(FileError::Forbidden(relative.to_owned()));
        }
        if metadata.len() > limit as u64 {
            return Err(FileError::TooLarge {
                path: relative.to_owned(),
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
                path: relative.to_owned(),
                limit,
            });
        }
        Ok(bytes)
    }
}
pub(crate) fn is_markdown(path: &str) -> bool {
    Path::new(path)
        .extension()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.eq_ignore_ascii_case("md") || s.eq_ignore_ascii_case("markdown"))
}
pub(crate) fn image_type(path: &str) -> Option<&'static str> {
    match Path::new(path)
        .extension()?
        .to_str()?
        .to_ascii_lowercase()
        .as_str()
    {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        "avif" => Some("image/avif"),
        _ => None,
    }
}
pub(crate) fn validate_image(path: &str, bytes: &[u8]) -> Result<&'static str, FileError> {
    let mime = image_type(path).ok_or(FileError::InvalidImage)?;
    let valid = match mime {
        "image/png" => bytes.starts_with(b"\x89PNG\r\n\x1a\n"),
        "image/jpeg" => bytes.starts_with(b"\xff\xd8\xff"),
        "image/gif" => bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a"),
        "image/webp" => bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP"),
        "image/avif" => bytes.get(4..12) == Some(b"ftypavif"),
        _ => false,
    };
    if valid {
        Ok(mime)
    } else {
        Err(FileError::InvalidImage)
    }
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Destination {
    Local {
        path: String,
        anchor: Option<String>,
    },
    External(String),
}
/// Interpret a Markdown destination exactly once, relative to the current document.
pub(crate) fn resolve(current: &str, target: &str) -> Result<Destination, FileError> {
    match classify_target(target) {
        TargetKind::Blocked => return Err(FileError::Forbidden(target.to_owned())),
        TargetKind::External => return Ok(Destination::External(target.to_owned())),
        TargetKind::Local => {}
    }
    let (path, fragment) = target
        .split_once('#')
        .map_or((target, None), |(p, a)| (p, Some(a)));
    let path = decode(path)?;
    if path.contains('?') || path.contains('#') {
        return Err(FileError::Forbidden(target.to_owned()));
    }
    let anchor = fragment.map(decode).transpose()?;
    if path.is_empty() {
        return Ok(Destination::Local {
            path: current.to_owned(),
            anchor,
        });
    }
    let mut parts: Vec<&str> = current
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
        path: parts.join("/"),
        anchor,
    })
}
pub(crate) fn decode(input: &str) -> Result<String, FileError> {
    let value = percent_encoding::percent_decode_str(input)
        .decode_utf8()
        .map_err(|_| FileError::Forbidden(input.to_owned()))?;
    if value.chars().any(char::is_control) || value.contains('\\') {
        return Err(FileError::Forbidden(input.to_owned()));
    }
    Ok(value.into_owned())
}
pub(crate) fn encode(input: &str) -> String {
    percent_encoding::utf8_percent_encode(input, percent_encoding::NON_ALPHANUMERIC).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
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
            root.scan().unwrap().keys().cloned().collect::<Vec<_>>(),
            ["README.md"]
        );
        let inclusive = Root::new(dir.path(), true).unwrap();
        assert_eq!(
            inclusive
                .scan()
                .unwrap()
                .keys()
                .cloned()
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
            assert!(root.read(path).is_err(), "{path}");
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
        assert!(scope.read("linked.md").is_err());
        assert!(scope.read("dir/secret.md").is_err());
        std::fs::remove_file(root.path().join("safe.md")).unwrap();
        symlink(
            outside.path().join("secret.md"),
            root.path().join("safe.md"),
        )
        .unwrap();
        assert!(scope.read("safe.md").is_err());
    }
    #[test]
    fn links_are_relative_and_decoded_once() {
        assert_eq!(
            resolve("docs/sub/page.md", "../other.markdown#日本語").unwrap(),
            Destination::Local {
                path: "docs/other.markdown".into(),
                anchor: Some("日本語".into())
            }
        );
        assert_eq!(
            resolve("docs/page.md", "#part%20two").unwrap(),
            Destination::Local {
                path: "docs/page.md".into(),
                anchor: Some("part two".into())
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
            assert!(resolve("docs/page.md", target).is_err(), "{target}");
        }
        let Destination::Local { path, .. } = resolve("page.md", "%252e%252e/out.md").unwrap()
        else {
            panic!()
        };
        assert_eq!(path, "%2e%2e/out.md"); // A literal name, never a second decode.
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
            Root::new(dir.path(), false).unwrap().read("big.md"),
            Err(FileError::TooLarge { .. })
        ));
        assert!(validate_image("x.png", b"<svg onload=alert(1)>").is_err());
        assert_eq!(
            validate_image("x.png", b"\x89PNG\r\n\x1a\n").unwrap(),
            "image/png"
        );
        assert!(image_type("x.svg").is_none());
    }
}
