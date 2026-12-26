#![doc = include_str!("../README.md")]
#![deny(missing_docs)]

mod files;
mod repository;
mod search;
#[cfg(feature = "watch")]
mod watch;

pub use files::{
    Anchor, Destination, ExternalUrl, FileError, ImageFormat, RootRelativePath, resolve,
};
pub use markdown_model as model;
pub use repository::{ContentId, DocumentSnapshot, Repository, Revision, Snapshot, Update};
pub use search::{MAX_SEARCH_HITS, SearchHit, SearchResults};
#[cfg(feature = "watch")]
pub use watch::{SharedRepository, WatchMode, WatchTask};
