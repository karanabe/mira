//! Debounced, cancellable search across discovered Markdown documents. Each
//! file is read through the repository; layout/search work runs off the UI task.
use super::search::Search;
use crate::{AppError, files::RootRelativePath, repository::Shared};
use markdown_ratatui::MarkdownView;
use std::time::{Duration, Instant};
use tokio::task::JoinHandle;

const DEBOUNCE: Duration = Duration::from_millis(150);
const MAX_RESULTS: usize = 2_000;

#[derive(Clone, Debug)]
pub(super) struct Hit {
    pub path: RootRelativePath,
    pub row: usize,
    pub occurrence: usize,
    pub preview: String,
}
#[derive(Default)]
pub(super) struct Results {
    pub hits: Vec<Hit>,
    pub skipped: usize,
    pub truncated: bool,
}
struct Request {
    shared: Shared,
    files: Vec<RootRelativePath>,
    query: String,
    width: u16,
    ready: Instant,
}
#[derive(Default)]
pub(super) struct WorkspaceSearch {
    pub results: Results,
    pub error: Option<String>,
    pending: Option<Request>,
    task: Option<JoinHandle<Result<Results, AppError>>>,
}
impl Drop for WorkspaceSearch {
    fn drop(&mut self) {
        self.cancel();
    }
}
impl WorkspaceSearch {
    pub fn cancel(&mut self) {
        self.pending = None;
        if let Some(task) = self.task.take() {
            task.abort();
        }
    }
    pub fn schedule(
        &mut self,
        shared: Shared,
        files: Vec<RootRelativePath>,
        query: String,
        width: u16,
    ) {
        self.cancel();
        self.results = Results::default();
        self.error = None;
        if !query.is_empty() {
            self.pending = Some(Request {
                shared,
                files,
                query,
                width: width.max(1),
                ready: Instant::now() + DEBOUNCE,
            });
        }
    }
    pub fn busy(&self) -> bool {
        self.pending.is_some() || self.task.is_some()
    }
    pub async fn poll(&mut self) -> bool {
        if self
            .pending
            .as_ref()
            .is_some_and(|r| Instant::now() >= r.ready)
        {
            let request = self
                .pending
                .take()
                .expect("the debounce deadline was checked");
            self.task = Some(tokio::spawn(scan(request)));
        }
        if self.task.as_ref().is_some_and(JoinHandle::is_finished) {
            let task = self.task.take().expect("the task was checked above");
            match task.await {
                Ok(Ok(results)) => self.results = results,
                Ok(Err(error)) => self.error = Some(error.to_string()),
                Err(error) => self.error = Some(format!("Search failed: {error}")),
            }
            return true;
        }
        false
    }
}
async fn scan(request: Request) -> Result<Results, AppError> {
    let mut results = Results::default();
    for path in request.files {
        let read_path = path.clone();
        let document = match request
            .shared
            .access(move |repo| repo.document(&read_path))
            .await?
        {
            Ok(document) => document,
            Err(_) => {
                results.skipped += 1;
                continue;
            }
        };
        let query = request.query.clone();
        let width = request.width;
        let remaining = MAX_RESULTS - results.hits.len();
        let found = tokio::task::spawn_blocking(move || {
            let mut view = MarkdownView::from_document(document);
            let lines = view.prepare(width)?.plain_lines();
            let mut search = Search {
                query,
                ..Search::default()
            };
            search.rebuild_limited(&lines, remaining + 1);
            let hits = search
                .matches
                .iter()
                .enumerate()
                .map(|(occurrence, found)| {
                    let row = found.start.line();
                    let first = row.saturating_sub(2);
                    let last = (found.end.line() + 3).min(lines.len()).min(first + 7);
                    Hit {
                        path: path.clone(),
                        row,
                        occurrence,
                        preview: lines[first..last]
                            .iter()
                            .enumerate()
                            .map(|(offset, line)| {
                                format!(
                                    "{} {:>5} {}",
                                    if first + offset == row { ">" } else { " " },
                                    first + offset + 1,
                                    line.chars().take(240).collect::<String>()
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("\n"),
                    }
                })
                .collect::<Vec<_>>();
            Ok::<_, markdown_ratatui::LayoutError>(hits)
        })
        .await
        .map_err(AppError::Task)?;
        match found {
            Ok(mut hits) => {
                if hits.len() > remaining {
                    hits.truncate(remaining);
                    results.hits.extend(hits);
                    results.truncated = true;
                    break;
                }
                results.hits.extend(hits);
            }
            Err(_) => results.skipped += 1,
        }
    }
    Ok(results)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{files::Root, repository::Repository};
    #[tokio::test]
    async fn search_uses_discovery_and_reports_limits_and_unavailable_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "First 日本語 and 日本語").unwrap();
        std::fs::write(dir.path().join("b.markdown"), "Second 日本語").unwrap();
        std::fs::write(dir.path().join(".ignore"), "ignored.md\n").unwrap();
        std::fs::write(dir.path().join("ignored.md"), "日本語").unwrap();
        std::fs::write(dir.path().join("code.rs"), "日本語").unwrap();
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
        let files = shared.access(|r| r.snapshot(false).files).await.unwrap();
        let request = |query: &str| Request {
            shared: shared.clone(),
            files: files.clone(),
            query: query.into(),
            width: 60,
            ready: Instant::now(),
        };
        let results = scan(request("日本語")).await.unwrap();
        assert_eq!(results.hits.len(), 3);
        assert_eq!(results.hits[1].occurrence, 1);
        assert_eq!(results.hits[2].path.as_str(), "b.markdown");
        std::fs::remove_file(dir.path().join("b.markdown")).unwrap();
        let results = scan(request("日本語")).await.unwrap();
        assert_eq!(results.skipped, 1);
        assert_eq!(results.hits.len(), 2);
        std::fs::write(dir.path().join("a.md"), "hit ".repeat(MAX_RESULTS + 10)).unwrap();
        let results = scan(request("hit")).await.unwrap();
        assert!(results.truncated);
        assert_eq!(results.hits.len(), MAX_RESULTS);
    }
    #[tokio::test]
    async fn new_query_or_close_cancels_old_results() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "alpha beta").unwrap();
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
        let files = shared.access(|r| r.snapshot(false).files).await.unwrap();
        let mut search = WorkspaceSearch::default();
        search.schedule(shared.clone(), files.clone(), "alpha".into(), 60);
        search.pending.as_mut().unwrap().ready = Instant::now();
        search.poll().await;
        search.schedule(shared, files, "missing".into(), 60);
        search.pending.as_mut().unwrap().ready = Instant::now();
        tokio::time::timeout(Duration::from_secs(3), async {
            while search.busy() {
                search.poll().await;
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap();
        assert!(search.results.hits.is_empty());
        assert!(search.error.is_none());
        search.cancel();
        assert!(!search.busy());
    }
}
