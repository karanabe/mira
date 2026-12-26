use crate::{ContentId, DocumentSnapshot, Repository, RootRelativePath};
use std::ops::Range;

/// Hard upper bound on matches returned by one search.
pub const MAX_SEARCH_HITS: usize = 2_000;

/// One literal match in a particular version of a Markdown source.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SearchHit {
    /// Root-relative document path.
    pub path: RootRelativePath,
    /// Identity of the bytes searched.
    pub content_id: ContentId,
    /// Half-open UTF-8 byte offsets in the complete source, including line endings.
    pub range: Range<usize>,
    /// One-based source line where the match starts (LF or CRLF).
    pub line: usize,
    /// Up to 240 UTF-8 bytes of raw source around the start of the match.
    pub preview: String,
}

impl SearchHit {
    /// Borrows the match only if both the path and source version still agree.
    pub fn get<'a>(&self, snapshot: &'a DocumentSnapshot) -> Option<&'a str> {
        if snapshot.path() != &self.path || snapshot.content_id() != self.content_id {
            return None;
        }
        snapshot.source().get(self.range.clone())
    }
}

/// Partial results remain available after cancellation or a file error.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SearchResults {
    /// Matches in path order, then source order.
    pub hits: Vec<SearchHit>,
    /// Files that could not be read, decoded or parsed before the scan stopped.
    pub skipped: Vec<RootRelativePath>,
    /// An additional match was found beyond the effective limit.
    pub truncated: bool,
    /// The cancellation callback requested an early return.
    pub cancelled: bool,
}

impl Repository {
    /// Finds non-overlapping, case-sensitive literals in the original Markdown.
    /// An empty query returns no results. The limit is capped at [`MAX_SEARCH_HITS`].
    /// Checks cancellation before each document and each match. A single file
    /// read or parse runs to completion. Errors skip that document and are
    /// reported by path in [`SearchResults::skipped`].
    pub fn search(
        &mut self,
        query: &str,
        limit: usize,
        mut cancelled: impl FnMut() -> bool,
    ) -> SearchResults {
        let mut results = SearchResults::default();
        if query.is_empty() {
            return results;
        }
        let limit = limit.min(MAX_SEARCH_HITS);
        for path in self.snapshot().files {
            if cancelled() {
                results.cancelled = true;
                break;
            }
            let Ok(snapshot) = self.document_snapshot(&path) else {
                results.skipped.push(path);
                continue;
            };
            let source = snapshot.source();
            let mut line = 1;
            let mut previous = 0;
            for (start, matched) in source.match_indices(query) {
                if cancelled() {
                    results.cancelled = true;
                    return results;
                }
                if results.hits.len() == limit {
                    results.truncated = true;
                    return results;
                }
                line += source[previous..start].matches('\n').count();
                previous = start;
                let left = source.ceil_char_boundary(start.saturating_sub(80));
                let right = source.floor_char_boundary((left + 240).min(source.len()));
                results.hits.push(SearchHit {
                    path: path.clone(),
                    content_id: snapshot.content_id(),
                    range: start..start + matched.len(),
                    line,
                    preview: source[left..right].to_owned(),
                });
            }
        }
        results
    }
}
