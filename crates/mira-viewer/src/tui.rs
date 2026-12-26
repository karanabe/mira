mod directory;
mod navigation;
mod search;
mod workspace_search;

use crate::AppError;
use directory::Directory;
use markdown_ratatui::{DocumentRow, MarkdownView, ViewState, sanitize_terminal_text};
use mira_core::{
    Anchor, Destination, Revision, RootRelativePath, SharedRepository, Update, resolve,
};
use navigation::Navigation;
use ratatui::{
    Frame,
    crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout, Margin},
    style::{Color, Modifier, Style},
    text::{Line, Span},
    widgets::{Block, Clear, List, ListItem, ListState, Paragraph},
};
use search::Search;
use std::{
    collections::VecDeque,
    io::{self, IsTerminal},
    time::Duration,
};
use tokio::sync::watch;
use unicode_width::UnicodeWidthStr;
use vim_navigation::{Cursor, Motion, Viewport};
use workspace_search::WorkspaceSearch;

const READY_STATUS: &str = "Ready · Space ff Files · Space fg Grep · Space n Tree · / Search";

pub(crate) fn check_terminal() -> Result<(), AppError> {
    if !io::stdin().is_terminal()
        || !io::stdout().is_terminal()
        || std::env::var("TERM").is_ok_and(|t| t == "dumb")
    {
        Err(AppError::NonInteractive)
    } else {
        Ok(())
    }
}
struct Restore;
impl Drop for Restore {
    fn drop(&mut self) {
        ratatui::restore();
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Panel {
    Document,
    Files,
    Workspace,
    Directory,
    Help,
}
#[derive(Clone, Copy)]
enum Leader {
    Root,
    Find,
}

struct Visit {
    path: RootRelativePath,
    scroll: DocumentRow,
    cursor: Cursor,
}
struct Browser {
    shared: SharedRepository,
    revision: Revision,
    files: Vec<RootRelativePath>,
    path: Option<RootRelativePath>,
    markdown: Option<MarkdownView>,
    view: ViewState,
    panel: Panel,
    filter: String,
    filtering: bool,
    file_state: ListState,
    directory: Directory,
    directory_state: ListState,
    workspace: WorkspaceSearch,
    leader: Option<Leader>,
    navigation: Navigation,
    cursor: Cursor,
    desired_column: Option<usize>,
    lines: Vec<String>,
    layout_width: Option<u16>,
    search: Search,
    search_input: Option<(String, bool)>,
    history: VecDeque<Visit>,
    status: String,
    notifications: bool,
    width: u16,
    height: u16,
}
impl Browser {
    async fn new(shared: SharedRepository, notifications: bool) -> Result<Self, AppError> {
        let snapshot = shared.access(|r| r.snapshot()).await?;
        let path = preferred(&snapshot.files);
        let mut browser = Self {
            shared,
            revision: snapshot.revision,
            files: snapshot.files,
            path: None,
            markdown: None,
            view: ViewState::default(),
            panel: Panel::Document,
            filter: String::new(),
            filtering: false,
            file_state: ListState::default(),
            directory: Directory::default(),
            directory_state: ListState::default(),
            workspace: WorkspaceSearch::default(),
            leader: None,
            navigation: Navigation::default(),
            cursor: Cursor::default(),
            desired_column: None,
            lines: Vec::new(),
            layout_width: None,
            search: Search::default(),
            search_input: None,
            history: VecDeque::new(),
            status: snapshot.issue.unwrap_or_else(|| READY_STATUS.into()),
            notifications,
            width: 80,
            height: 20,
        };
        if let Some(path) = path {
            browser.open(path, None, false).await?;
        } else {
            browser.panel = Panel::Directory;
        }
        Ok(browser)
    }
    fn visible_files(&self) -> Vec<RootRelativePath> {
        let filter = self.filter.to_lowercase();
        self.files
            .iter()
            .filter(|path| path.as_str().to_lowercase().contains(&filter))
            .cloned()
            .collect()
    }
    async fn open(
        &mut self,
        path: RootRelativePath,
        anchor: Option<Anchor>,
        remember: bool,
    ) -> Result<(), AppError> {
        if remember && let Some(current) = self.path.clone() {
            self.history.push_back(Visit {
                path: current,
                scroll: self.view.scroll(),
                cursor: self.cursor,
            });
            if self.history.len() > 100 {
                self.history.pop_front();
            }
        }
        self.workspace.cancel();
        self.leader = None;
        self.filtering = false;
        self.path = Some(path.clone());
        self.view = ViewState::default();
        self.cursor = Cursor::default();
        self.desired_column = None;
        self.navigation.reset();
        self.layout_width = None;
        self.search_input = None;
        self.panel = Panel::Document;
        match self.shared.access(move |r| r.document(&path)).await? {
            Ok(document) => {
                self.markdown = Some(MarkdownView::from_document(document));
                if self.status.starts_with("Match ") || self.status.starts_with("No matches:") {
                    self.status = READY_STATUS.into();
                }
                if let Some(anchor) = anchor {
                    self.jump(anchor.as_str())?;
                }
            }
            Err(error) => {
                self.markdown = None;
                self.status =
                    format!("Document unavailable: {error}. Press Space n for the directory list.");
            }
        }
        Ok(())
    }
    fn jump(&mut self, anchor: &str) -> Result<(), AppError> {
        if let Some(markdown) = &mut self.markdown {
            let layout = markdown.prepare(self.width)?;
            if let Some(heading) = layout
                .headings()
                .iter()
                .find(|heading| heading.heading_id().as_str() == anchor)
            {
                self.view.scroll_to(heading.row());
                self.cursor = Cursor::new(heading.row().index(), 0);
                self.view.clamp(layout, self.height);
            } else {
                self.status = format!("Anchor not found: {anchor}");
            }
        }
        Ok(())
    }
    async fn refresh(&mut self, update: &Update) -> Result<(), AppError> {
        let snapshot = self.shared.access(|r| r.snapshot()).await?;
        // The watch channel can coalesce updates. A gap makes the latest
        // changed-path list insufficient to decide which views are stale.
        let gap = update.revision.get().saturating_sub(self.revision.get()) > 1;
        self.revision = update.revision;
        let selected = self
            .file_state
            .selected()
            .and_then(|i| self.visible_files().get(i).cloned());
        let tree_path = self
            .directory
            .entries(&self.files)
            .get(self.directory.selected)
            .map(|entry| entry.path.clone());
        self.files = snapshot.files;
        let entries = self.directory.entries(&self.files);
        self.directory.selected = tree_path
            .and_then(|path| entries.iter().position(|entry| entry.path == path))
            .unwrap_or(0);
        if self.panel == Panel::Workspace && (gap || !update.changed.is_empty()) {
            self.schedule_workspace();
        }
        self.file_state
            .select(selected.and_then(|path| self.visible_files().iter().position(|p| p == &path)));
        if let Some(issue) = snapshot.issue {
            self.status = issue;
        } else if self.notifications && !update.changed.is_empty() {
            self.status = format!(
                "Updated · {}",
                update
                    .changed
                    .iter()
                    .take(3)
                    .map(RootRelativePath::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        } else {
            self.status = READY_STATUS.into();
        }
        if self.path.is_none() {
            if let Some(path) = preferred(&self.files) {
                self.open(path, None, false).await?;
            }
        } else if self
            .path
            .as_ref()
            .is_some_and(|path| update.changed.contains(path))
            || gap
            || self.markdown.is_none()
        {
            let cursor_offset = self
                .cursor
                .line()
                .saturating_sub(self.view.scroll().index());
            let cursor_column = self.cursor.byte_column();
            let retained = if let Some(markdown) = &mut self.markdown {
                markdown
                    .prepare(self.width)?
                    .headings()
                    .iter()
                    .rev()
                    .find(|heading| heading.row() <= self.view.scroll())
                    .map(|heading| {
                        (
                            heading.heading_id().clone(),
                            self.view.scroll().index() - heading.row().index(),
                        )
                    })
            } else {
                None
            };
            let path = self
                .path
                .clone()
                .expect("the selected path was checked above");
            match self.shared.access(move |r| r.document(&path)).await? {
                Ok(document) => {
                    // Preserve link selection by destination/label, not a stale ID.
                    let selected = self
                        .markdown
                        .as_ref()
                        .and_then(|m| {
                            self.view
                                .selected_link()
                                .and_then(|id| m.document().link(id))
                        })
                        .map(|link| (link.destination().clone(), link.text().to_owned()));
                    let selected_link = selected.and_then(|(destination, text)| {
                        document
                            .links()
                            .iter()
                            .find(|link| link.destination() == &destination && link.text() == text)
                            .map(markdown_model::Link::id)
                    });
                    self.view.select_link(selected_link);
                    if let Some(markdown) = &mut self.markdown {
                        markdown.set_document(document);
                    } else {
                        self.markdown = Some(MarkdownView::from_document(document));
                    }
                    let layout = self
                        .markdown
                        .as_mut()
                        .expect("document was just installed")
                        .prepare(self.width)?;
                    if let Some((id, offset)) = retained
                        && let Some(heading) = layout
                            .headings()
                            .iter()
                            .find(|heading| heading.heading_id() == &id)
                    {
                        self.view.scroll_to(DocumentRow::new(
                            heading.row().index().saturating_add(offset),
                        ));
                    }
                    self.view.clamp(layout, self.height);
                    self.layout_width = None;
                    self.cursor = Cursor::new(
                        self.view.scroll().index().saturating_add(cursor_offset),
                        cursor_column,
                    );
                }
                Err(error) => {
                    self.markdown = None;
                    self.layout_width = None;
                    self.status = format!(
                        "Document unavailable (deleted, renamed, excluded or unreadable): {error}. Press Space n for the directory list."
                    );
                }
            }
        }
        Ok(())
    }
    fn select_link(&mut self, backwards: bool) -> Result<(), AppError> {
        if let Some(markdown) = &mut self.markdown {
            let count = markdown.document().links().len();
            if count == 0 {
                return Ok(());
            }
            let index = match self.view.selected_link().map(|id| id.index()) {
                Some(index) if backwards => (index + count - 1) % count,
                Some(index) => (index + 1) % count,
                None if backwards => count - 1,
                None => 0,
            };
            let link = &markdown.document().links()[index];
            let id = link.id();
            self.view.select_link(Some(id));
            let destination = link.destination().clone();
            if let Some(position) = markdown
                .prepare(self.width)?
                .links()
                .iter()
                .find(|position| position.link_id() == id)
            {
                self.view.reveal(position.row(), self.height);
                self.cursor = Cursor::new(position.row().index(), 0);
                self.desired_column = None;
            }
            self.status = format!(
                "Link {}/{} · {} · Enter to open",
                index + 1,
                count,
                sanitize_terminal_text(destination.as_str())
            );
        }
        Ok(())
    }
    async fn follow(&mut self) -> Result<(), AppError> {
        let target = self
            .markdown
            .as_ref()
            .and_then(|m| {
                self.view
                    .selected_link()
                    .and_then(|id| m.document().link(id))
            })
            .map(|link| link.destination().clone());
        if let Some(target) = target {
            let Some(current) = self.path.as_ref() else {
                return Ok(());
            };
            match resolve(current, target.as_str()) {
                Ok(Destination::Local { path, anchor }) if path.is_markdown() => {
                    self.open(path, anchor, true).await?
                }
                Ok(Destination::Local { .. }) => {
                    self.status = "Only .md and .markdown links can be opened in the TUI".into();
                }
                Ok(Destination::External(url)) => match open::that_detached(url.as_str()) {
                    Ok(()) => self.status = format!("Opened {url}"),
                    Err(error) => self.status = format!("Could not open external link: {error}"),
                },
                Err(error) => self.status = error.to_string(),
            }
        }
        Ok(())
    }
    async fn back(&mut self) -> Result<(), AppError> {
        if let Some(visit) = self.history.pop_back() {
            self.open(visit.path, None, false).await?;
            self.view.scroll_to(visit.scroll);
            self.cursor = visit.cursor;
        } else {
            self.show_directory();
        }
        Ok(())
    }
    fn prepare_navigation(&mut self) -> Result<(), AppError> {
        if let Some(markdown) = &mut self.markdown {
            let layout = markdown.prepare(self.width)?;
            self.view.clamp(layout, self.height);
            if self.layout_width != Some(self.width) {
                self.lines = layout.plain_lines();
                self.layout_width = Some(self.width);
                self.search.rebuild(&self.lines);
                self.desired_column = None;
                let lines: Vec<_> = self.lines.iter().map(String::as_str).collect();
                let mut viewport = Viewport::new(
                    self.view.scroll().index(),
                    0,
                    usize::from(self.height),
                    usize::from(self.width),
                    0,
                );
                let row = self.cursor.line().min(lines.len().saturating_sub(1));
                let column = lines
                    .get(row)
                    .and_then(|line| {
                        line.char_indices()
                            .map(|(i, _)| i)
                            .take_while(|&i| i <= self.cursor.byte_column())
                            .last()
                    })
                    .unwrap_or(0);
                self.cursor = Cursor::new(row, column);
                vim_navigation::reveal(&lines, self.cursor, &mut viewport);
                self.view.scroll_to(DocumentRow::new(viewport.top()));
                self.view.clamp(layout, self.height);
            }
            self.view
                .reveal(DocumentRow::new(self.cursor.line()), self.height);
            self.view.clamp(layout, self.height);
        } else {
            self.lines.clear();
            self.search.matches.clear();
        }
        Ok(())
    }
    fn move_document(&mut self, motion: Motion) -> Result<(), AppError> {
        self.prepare_navigation()?;
        let lines: Vec<_> = self.lines.iter().map(String::as_str).collect();
        let mut viewport = Viewport::new(
            self.view.scroll().index(),
            0,
            usize::from(self.height),
            usize::from(self.width),
            0,
        )
        .with_desired_column(self.desired_column);
        self.cursor = vim_navigation::apply(&lines, self.cursor, &mut viewport, motion);
        self.desired_column = viewport.desired_column();
        self.view.scroll_to(DocumentRow::new(viewport.top()));
        if let Some(markdown) = &mut self.markdown {
            let layout = markdown.prepare(self.width)?;
            self.view.clamp(layout, self.height);
            let column = self
                .lines
                .get(self.cursor.line())
                .map_or(0, |line| line[..self.cursor.byte_column()].width());
            self.view.select_link(
                layout
                    .links()
                    .iter()
                    .find(|p| {
                        p.row().index() == self.cursor.line()
                            && p.columns().range().contains(&(column as u16))
                    })
                    .map(|p| p.link_id()),
            );
        }
        Ok(())
    }
    fn find_next(&mut self, reverse: bool, count: usize) -> Result<(), AppError> {
        self.prepare_navigation()?;
        if let Some((index, cursor)) = self.search.next(self.cursor, reverse, count) {
            self.cursor = cursor;
            self.desired_column = None;
            self.view.select_link(None);
            self.view
                .reveal(DocumentRow::new(cursor.line()), self.height);
            self.status = format!(
                "Match {}/{} · {} · n/N next/previous",
                index + 1,
                self.search.matches.len(),
                self.search.query
            );
        } else {
            self.status = if self.search.query.is_empty() {
                "No previous search. Press / to search.".into()
            } else {
                format!("No matches: {}", self.search.query)
            };
        }
        Ok(())
    }
    fn close_panel(&mut self) {
        self.workspace.cancel();
        self.panel = Panel::Document;
        self.filtering = false;
        self.leader = None;
        self.navigation.reset();
    }
    fn show_directory(&mut self) {
        let close = self.panel == Panel::Directory;
        self.close_panel();
        if !close {
            self.panel = Panel::Directory;
            self.directory.reveal(self.path.as_ref(), &self.files);
            self.directory_state = ListState::default();
        }
    }
    fn show_picker(&mut self, panel: Panel) {
        self.close_panel();
        self.panel = panel;
        self.filter.clear();
        self.filtering = true;
        self.file_state = ListState::default();
        if panel == Panel::Workspace {
            self.schedule_workspace();
        }
    }
    fn schedule_workspace(&mut self) {
        self.workspace.schedule(
            self.shared.clone(),
            self.files.clone(),
            self.filter.clone(),
            self.width,
        );
        self.file_state = ListState::default();
    }
    fn picker_len(&self) -> usize {
        if self.panel == Panel::Workspace {
            self.workspace.results.hits.len()
        } else {
            self.visible_files().len()
        }
    }
    fn step_picker(&mut self, backwards: bool) {
        let count = self.picker_len();
        let i = self.file_state.selected().unwrap_or(0);
        self.file_state.select(if count == 0 {
            None
        } else {
            Some(if backwards {
                i.saturating_sub(1)
            } else {
                i.saturating_add(1).min(count - 1)
            })
        });
    }
    async fn open_picker_result(&mut self) -> Result<(), AppError> {
        let index = self.file_state.selected().unwrap_or(0);
        if self.panel == Panel::Files {
            if let Some(path) = self.visible_files().get(index).cloned() {
                self.open(path, None, true).await?;
            }
        } else if let Some(hit) = self.workspace.results.hits.get(index).cloned() {
            let query = self.filter.clone();
            self.open(hit.path, None, true).await?;
            self.search.query = query;
            self.search.backwards = false;
            self.prepare_navigation()?;
            self.search.rebuild(&self.lines);
            if let Some(found) = self.search.matches.get(hit.occurrence) {
                self.cursor = found.start;
                self.desired_column = None;
                self.view
                    .reveal(DocumentRow::new(self.cursor.line()), self.height);
                self.status = format!(
                    "Match {}/{} · {} · n/N next/previous",
                    hit.occurrence + 1,
                    self.search.matches.len(),
                    self.search.query
                );
            } else if self.markdown.is_some() {
                self.status =
                    "Search result changed; use / to search the refreshed document.".into();
            }
        }
        Ok(())
    }
    async fn key(&mut self, key: KeyEvent) -> Result<bool, AppError> {
        if key.kind == KeyEventKind::Release {
            return Ok(false);
        }
        let ctrl = key.modifiers.contains(KeyModifiers::CONTROL);
        if ctrl && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('q')) {
            return Ok(true);
        }
        if let Some((mut draft, backwards)) = self.search_input.take() {
            match key.code {
                KeyCode::Esc => return Ok(false),
                KeyCode::Enter => {
                    if !draft.is_empty() {
                        self.search.query = draft;
                    }
                    self.search.backwards = backwards;
                    self.prepare_navigation()?;
                    self.search.rebuild(&self.lines);
                    self.find_next(false, 1)?;
                    return Ok(false);
                }
                KeyCode::Backspace => {
                    draft.pop();
                }
                KeyCode::Char('u') if ctrl => draft.clear(),
                KeyCode::Char(c)
                    if !ctrl && !c.is_control() && draft.len() + c.len_utf8() <= 512 =>
                {
                    draft.push(c)
                }
                _ => {}
            }
            self.search_input = Some((draft, backwards));
            return Ok(false);
        }
        if self.filtering {
            let before = self.filter.clone();
            match key.code {
                KeyCode::Esc => {
                    self.filtering = false;
                    self.navigation.reset();
                }
                KeyCode::Enter => {
                    self.filtering = false;
                    self.open_picker_result().await?;
                }
                KeyCode::Down => self.step_picker(false),
                KeyCode::Up => self.step_picker(true),
                KeyCode::Char('j' | 'n') if ctrl => self.step_picker(false),
                KeyCode::Char('k' | 'p') if ctrl => self.step_picker(true),
                KeyCode::Backspace => {
                    self.filter.pop();
                }
                KeyCode::Char('u') if ctrl => self.filter.clear(),
                KeyCode::Char(c)
                    if !ctrl && !c.is_control() && self.filter.len() + c.len_utf8() <= 512 =>
                {
                    self.filter.push(c)
                }
                _ => {}
            }
            if before != self.filter {
                self.file_state = ListState::default();
                if self.panel == Panel::Workspace {
                    self.schedule_workspace();
                }
            }
            return Ok(false);
        }
        if self.navigation.awaiting_target() {
            if let Some(Some(motion)) = self.navigation.key(key)
                && self.panel == Panel::Document
            {
                self.move_document(motion)?;
            }
            return Ok(false);
        }
        if ctrl && key.code == KeyCode::Char('n') {
            self.show_directory();
            return Ok(false);
        }
        if let Some(leader) = self.leader.take() {
            if !ctrl {
                match (leader, key.code) {
                    (Leader::Root, KeyCode::Char('f')) => self.leader = Some(Leader::Find),
                    (Leader::Root, KeyCode::Char('n')) => self.show_directory(),
                    (Leader::Find, KeyCode::Char('f')) => self.show_picker(Panel::Files),
                    (Leader::Find, KeyCode::Char('g')) => self.show_picker(Panel::Workspace),
                    _ => {}
                }
            }
            return Ok(false);
        }
        if !ctrl && key.code == KeyCode::Char(' ') {
            self.navigation.reset();
            self.leader = Some(Leader::Root);
            return Ok(false);
        }
        if ctrl && key.code == KeyCode::Char('o') {
            self.navigation.reset();
            self.back().await?;
            return Ok(false);
        }
        if !ctrl {
            match key.code {
                KeyCode::Char('q') | KeyCode::Char('Q') => return Ok(true),
                KeyCode::Esc => {
                    self.navigation.reset();
                    self.close_panel();
                    return Ok(false);
                }
                KeyCode::F(1) => {
                    self.close_panel();
                    self.panel = Panel::Help;
                    return Ok(false);
                }
                KeyCode::Char('/') | KeyCode::Char('?') if self.panel == Panel::Document => {
                    self.navigation.reset();
                    self.search_input = Some((String::new(), key.code == KeyCode::Char('?')));
                    return Ok(false);
                }
                _ => {}
            }
        }
        if self.panel == Panel::Help {
            return Ok(false);
        }
        if self.panel == Panel::Directory {
            let entries = self.directory.entries(&self.files);
            self.directory.selected = self.directory.selected.min(entries.len().saturating_sub(1));
            if !ctrl
                && matches!(
                    key.code,
                    KeyCode::Enter | KeyCode::Right | KeyCode::Char('l')
                )
            {
                self.navigation.reset();
                if let Some(entry) = entries.get(self.directory.selected) {
                    if entry.directory {
                        self.directory.expand(entry, key.code == KeyCode::Enter);
                    } else {
                        self.open(RootRelativePath::new(entry.path.clone())?, None, true)
                            .await?;
                    }
                }
            } else if !ctrl
                && matches!(
                    key.code,
                    KeyCode::Left | KeyCode::Char('h') | KeyCode::Backspace
                )
            {
                self.navigation.reset();
                self.directory.parent(&self.files);
            } else if let Some(Some(motion)) = self.navigation.key(key) {
                let lines: Vec<_> = entries.iter().map(|entry| entry.path.as_str()).collect();
                let mut viewport = Viewport::new(
                    self.directory_state.offset(),
                    0,
                    usize::from(self.height),
                    usize::from(self.width),
                    0,
                );
                self.directory.selected = vim_navigation::apply(
                    &lines,
                    Cursor::new(self.directory.selected, 0),
                    &mut viewport,
                    motion,
                )
                .line();
                self.directory_state
                    .select((!entries.is_empty()).then_some(self.directory.selected));
            }
            return Ok(false);
        }
        if matches!(self.panel, Panel::Files | Panel::Workspace) {
            if !ctrl && key.code == KeyCode::Enter {
                self.navigation.reset();
                self.open_picker_result().await?;
            } else if !ctrl && key.code == KeyCode::Char('i') {
                self.navigation.reset();
                self.filtering = true;
            } else if let Some(Some(motion)) = self.navigation.key(key) {
                // Picker navigation is linewise; the crate still owns counts,
                // gg/G, viewport and page-motion semantics.
                let rows = vec![""; self.picker_len()];
                let mut viewport = Viewport::new(
                    self.file_state.offset(),
                    0,
                    usize::from(self.height.saturating_sub(3))
                        / if self.panel == Panel::Workspace { 2 } else { 1 },
                    usize::from(self.width),
                    0,
                );
                let cursor = vim_navigation::apply(
                    &rows,
                    Cursor::new(self.file_state.selected().unwrap_or(0), 0),
                    &mut viewport,
                    motion,
                );
                self.file_state
                    .select((!rows.is_empty()).then_some(cursor.line()));
            }
            return Ok(false);
        }
        if !ctrl && matches!(key.code, KeyCode::Char('n') | KeyCode::Char('N')) {
            let count = self.navigation.count();
            self.navigation.reset();
            self.find_next(key.code == KeyCode::Char('N'), count)?;
            return Ok(false);
        }
        if let Some(motion) = self.navigation.key(key) {
            if let Some(motion) = motion {
                self.move_document(motion)?;
            }
            return Ok(false);
        }
        self.navigation.reset();
        if !ctrl {
            match key.code {
                KeyCode::Tab => self.select_link(false)?,
                KeyCode::BackTab => self.select_link(true)?,
                KeyCode::Enter => self.follow().await?,
                KeyCode::Backspace => self.back().await?,
                _ => {}
            }
        }
        Ok(false)
    }
    fn draw(&mut self, frame: &mut Frame<'_>) -> Result<(), AppError> {
        let [header, body, status] = Layout::vertical([
            Constraint::Length(1),
            Constraint::Min(0),
            Constraint::Length(1),
        ])
        .areas(frame.area());
        // Keep margins outside the layout so search, links, and Vim columns
        // all share the same origin. Give small windows their cells back.
        let inset = match body.width {
            0..=15 => 0,
            16..=59 => 1,
            width => 3.max(width.saturating_sub(112) / 2),
        };
        let content = body.inner(Margin::new(inset, u16::from(body.height >= 12)));
        let header = header.inner(Margin::new(inset, 0));
        let status = status.inner(Margin::new(inset, 0));
        let accent = Style::default()
            .fg(Color::Cyan)
            .add_modifier(Modifier::BOLD);
        let muted = Style::default().fg(Color::DarkGray);
        let path = self.path.as_ref().map_or("", RootRelativePath::as_str);
        frame.render_widget(
            Line::from(vec![
                Span::styled("mira", accent),
                Span::styled(" · ", muted),
                Span::raw(sanitize_terminal_text(path).replace('\n', " ")),
            ]),
            header,
        );
        if self.width != content.width && self.panel == Panel::Workspace {
            self.width = content.width;
            self.schedule_workspace();
        }
        self.width = content.width;
        self.height = content.height;
        self.prepare_navigation()?;
        if let Some(markdown) = &mut self.markdown {
            frame.render_stateful_widget(
                markdown.prepare(content.width)?.widget(),
                content,
                &mut self.view,
            );
        } else {
            frame.render_widget(Paragraph::new(if self.path.is_none() { "No Markdown files. Add a .md or .markdown file under this root.\nPress Space n for the directory list; q to quit." } else { "Document unavailable. It may have been deleted, renamed or excluded.\nPress Space f f to choose another document. This path will reopen if it returns." }), content);
        }
        if self.panel == Panel::Document {
            for found in &self.search.matches {
                let top = self.view.scroll().index();
                let first = found.start.line().max(top);
                let end_row = found
                    .end
                    .line()
                    .saturating_add(1)
                    .min(top + usize::from(content.height));
                for row in first..end_row {
                    let line = &self.lines[row];
                    let start_byte = if row == found.start.line() {
                        found.start.byte_column()
                    } else {
                        0
                    };
                    let end_byte = if row == found.end.line() {
                        found.end.byte_column()
                    } else {
                        line.len()
                    };
                    let start = line[..start_byte].width().min(usize::from(content.width));
                    let end = line[..end_byte].width().min(usize::from(content.width));
                    for x in start..end {
                        frame.buffer_mut()[(content.x + x as u16, content.y + (row - top) as u16)]
                            .set_style(Style::default().bg(Color::Yellow).fg(Color::Black));
                    }
                }
            }
            if self.search_input.is_none()
                && let Some(line) = self.lines.get(self.cursor.line())
            {
                let y = self
                    .cursor
                    .line()
                    .saturating_sub(self.view.scroll().index());
                let x = line[..self.cursor.byte_column()].width();
                if y < usize::from(content.height) && x < usize::from(content.width) {
                    frame.set_cursor_position((content.x + x as u16, content.y + y as u16));
                }
            }
        }
        if self.panel == Panel::Directory {
            frame.render_widget(Clear, body);
            let entries = self.directory.entries(&self.files);
            self.directory.selected = self.directory.selected.min(entries.len().saturating_sub(1));
            self.directory_state
                .select((!entries.is_empty()).then_some(self.directory.selected));
            let items = entries
                .iter()
                .map(|entry| ListItem::new(sanitize_terminal_text(&self.directory.label(entry))))
                .collect::<Vec<_>>();
            frame.render_stateful_widget(
                List::new(items)
                    .block(Block::bordered().title(
                        " Directories · h Parent · l Expand/Open · Enter Toggle/Open · Esc Close ",
                    ))
                    .highlight_style(Style::default().bg(Color::Blue).fg(Color::White))
                    .highlight_symbol("> "),
                body,
                &mut self.directory_state,
            );
            if entries.is_empty() {
                frame.render_widget(Paragraph::new("No Markdown files."), content);
            }
        } else if matches!(self.panel, Panel::Files | Panel::Workspace) {
            frame.render_widget(Clear, body);
            let [input, results] =
                Layout::vertical([Constraint::Length(3), Constraint::Min(0)]).areas(body);
            let name = if self.panel == Panel::Files {
                "Find files"
            } else {
                "Search all Markdown"
            };
            frame.render_widget(
                Paragraph::new(format!(
                    "{}{}",
                    sanitize_terminal_text(&self.filter),
                    if self.filtering { "▏" } else { "" }
                ))
                .block(Block::bordered().title(format!(
                    " {name} · {} ",
                    if self.filtering { "INPUT" } else { "NORMAL" }
                ))),
                input,
            );
            let (list_area, preview_area) = if self.panel == Panel::Workspace && results.width >= 80
            {
                let [list, preview] =
                    Layout::horizontal([Constraint::Percentage(50), Constraint::Percentage(50)])
                        .areas(results);
                (list, Some(preview))
            } else {
                (results, None)
            };
            let items = if self.panel == Panel::Files {
                self.visible_files()
                    .iter()
                    .map(|path| ListItem::new(sanitize_terminal_text(path.as_str())))
                    .collect::<Vec<_>>()
            } else {
                self.workspace
                    .results
                    .hits
                    .iter()
                    .map(|hit| {
                        let excerpt = hit
                            .preview
                            .lines()
                            .find(|line| line.starts_with('>'))
                            .unwrap_or("");
                        ListItem::new(format!(
                            "{} · row {}\n  {}",
                            sanitize_terminal_text(hit.path.as_str()),
                            hit.row + 1,
                            excerpt
                        ))
                    })
                    .collect::<Vec<_>>()
            };
            let count = items.len();
            self.file_state.select(
                (count > 0).then_some(
                    self.file_state
                        .selected()
                        .unwrap_or(0)
                        .min(count.saturating_sub(1)),
                ),
            );
            let title = if self.panel == Panel::Workspace {
                format!(
                    " {} matches{} · {} skipped{} ",
                    count,
                    if self.workspace.results.truncated {
                        " (limit reached)"
                    } else {
                        ""
                    },
                    self.workspace.results.skipped,
                    if self.workspace.busy() {
                        " · Searching…"
                    } else {
                        ""
                    }
                )
            } else {
                format!(" {count} files ")
            };
            frame.render_stateful_widget(
                List::new(items)
                    .block(Block::bordered().title(title))
                    .highlight_style(Style::default().bg(Color::Blue).fg(Color::White))
                    .highlight_symbol("> "),
                list_area,
                &mut self.file_state,
            );
            if count == 0 {
                let empty = if self.panel == Panel::Files {
                    "No matching Markdown files."
                } else if let Some(error) = &self.workspace.error {
                    error
                } else if self.workspace.busy() {
                    "Searching…"
                } else if self.filter.is_empty() {
                    "Type to search all Markdown files."
                } else {
                    "No matching text."
                };
                frame.render_widget(
                    Paragraph::new(sanitize_terminal_text(empty)),
                    Block::bordered().inner(list_area),
                );
            }
            if let Some(preview) = preview_area {
                let selected = self
                    .file_state
                    .selected()
                    .and_then(|i| self.workspace.results.hits.get(i));
                frame.render_widget(
                    Paragraph::new(selected.map_or("", |hit| hit.preview.as_str()))
                        .block(Block::bordered().title(" Match preview · rendered rows ")),
                    preview,
                );
            }
        } else if self.panel == Panel::Help {
            frame.render_widget(Clear, body);
            frame.render_widget(
                Paragraph::new(HELP).block(Block::bordered().title(" Help · Esc closes ")),
                body,
            );
        }
        let line = if let Some((draft, backwards)) = &self.search_input {
            format!(
                "{}{}▏ · Enter Search · Esc Cancel",
                if *backwards { '?' } else { '/' },
                draft
            )
        } else if let Some(leader) = self.leader {
            match leader {
                Leader::Root => {
                    " Space → f Find (ff files / fg text) · n Directories · Esc Cancel".into()
                }
                Leader::Find => " Space f → f Files · g Search all Markdown · Esc Cancel".into(),
            }
        } else if matches!(self.panel, Panel::Files | Panel::Workspace) {
            if self.filtering {
                " Enter Open · Ctrl-j/k or arrows Select · Esc Normal · Ctrl-U Clear".into()
            } else {
                " j/k Select · Enter Open · i Edit query · Esc Close".into()
            }
        } else {
            let total = self.lines.len();
            let current = self.cursor.line().saturating_add(1).min(total);
            let row = format!("row {current}/{total}");
            let space = usize::from(status.width).saturating_sub(row.width() + 3);
            let message = if self.status == READY_STATUS {
                [
                    READY_STATUS,
                    "Space ff Files · / Search · F1 Help",
                    "/ Search · F1 Help",
                    "F1 Help",
                ]
                .into_iter()
                .find(|hint| hint.width() <= space)
                .unwrap_or_default()
            } else {
                &self.status
            };
            let mut spans = vec![Span::styled(row, accent)];
            if !message.is_empty() {
                spans.push(Span::styled(" · ", muted));
                spans.push(Span::raw(
                    sanitize_terminal_text(message).replace('\n', " "),
                ));
            }
            frame.render_widget(Line::from(spans), status);
            return Ok(());
        };
        frame.render_widget(Paragraph::new(line).style(accent), status);
        Ok(())
    }
}
fn preferred(files: &[RootRelativePath]) -> Option<RootRelativePath> {
    files
        .iter()
        .find(|path| {
            path.as_str().eq_ignore_ascii_case("readme.md")
                || path.as_str().eq_ignore_ascii_case("readme.markdown")
        })
        .or_else(|| {
            files.iter().find(|path| {
                path.as_str().rsplit('/').next().is_some_and(|n| {
                    n.eq_ignore_ascii_case("readme.md") || n.eq_ignore_ascii_case("readme.markdown")
                })
            })
        })
        .or_else(|| files.first())
        .cloned()
}
const HELP: &str = "
  h/j/k/l, arrows Move cursor       w/b/e, W/B/E  Word motions
  gg/G, 12j, 12G  First/last row, counts         0/^/$  Line start/end
  Ctrl-D/U        Half page         Ctrl-F/B, PgDn/Up  Page
  f/F/t/T + char  Find/till character            ;/,  Repeat/reverse
  / or ?          Search current document forward/backward
  n/N             Next/previous match (literal, smart case, wraps)
  Space f f       Find a Markdown file
  Space f g       Search text across all discovered Markdown files
  Space n/Ctrl-N  Toggle directories; h parent/collapse, l expand/open
  Enter           Open selected file/link     Tab/Shift-Tab  Links
  Backspace/Ctrl-O Back to previous document and position
  Esc             Cancel leader / close panel (never quits)
  F1              Help              q/Q, Ctrl-Q/C  Quit

  Pickers: type query; arrows or Ctrl-j/k select; Enter opens.
  Esc enters Normal mode: j/k, gg/G move, i edits, Esc closes.
  Ctrl-U clears input. Space is literal inside search prompts.
  Search respects ignore rules. Results show rendered rows and a
  preview; at most 2000 hits. Unreadable files are counted as skipped.
  Markdown reloads automatically; --no-notifications hides notices.
";

pub(crate) async fn run(
    shared: SharedRepository,
    mut updates: watch::Receiver<Update>,
    notifications: bool,
) -> Result<(), AppError> {
    let mut browser = Browser::new(shared, notifications).await?;
    let _restore = Restore;
    let mut terminal = ratatui::try_init()?; // Installs ratatui's panic restoration hook.
    let mut ticker = tokio::time::interval(Duration::from_millis(33));
    ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    #[cfg(unix)]
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())?;
    let termination = async {
        #[cfg(unix)]
        terminate.recv().await;
        #[cfg(not(unix))]
        std::future::pending::<()>().await;
    };
    tokio::pin!(termination);
    let mut dirty = true;
    loop {
        if dirty {
            let mut result = Ok(());
            terminal.draw(|frame| result = browser.draw(frame))?;
            result?;
            dirty = false;
        }
        tokio::select! {
            _ = &mut termination => break,
            _ = tokio::signal::ctrl_c() => break,
            update = updates.changed() => {
                update.map_err(|_| AppError::WatchStopped)?;
                let update = updates.borrow_and_update().clone(); browser.refresh(&update).await?; dirty = true;
            }
            _ = ticker.tick() => {
                if browser.workspace.poll().await { dirty = true; }
                if event::poll(Duration::ZERO)? {
                    match event::read()? { Event::Key(key) => if browser.key(key).await? { break; }, Event::Resize(_, _) => {}, _ => continue }
                    dirty = true;
                }
            }
        }
    }
    ratatui::try_restore()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use mira_core::Repository;
    async fn type_keys(browser: &mut Browser, keys: &str) {
        for c in keys.chars() {
            assert!(
                !browser
                    .key(KeyEvent::new(KeyCode::Char(c), KeyModifiers::NONE))
                    .await
                    .unwrap()
            );
        }
    }
    async fn press(browser: &mut Browser, key: KeyCode) {
        assert!(
            !browser
                .key(KeyEvent::new(key, KeyModifiers::NONE))
                .await
                .unwrap()
        );
    }
    fn screen(browser: &mut Browser, width: u16, height: u16) -> ratatui::buffer::Buffer {
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height)).unwrap();
        terminal.draw(|frame| browser.draw(frame).unwrap()).unwrap();
        terminal.backend().buffer().clone()
    }
    #[tokio::test]
    async fn centered_document_keeps_link_selection_and_search_on_the_label_after_resize() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("README.md"), "## 日本語 [guide](guide.md)").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared, false).await.unwrap();
        screen(&mut browser, 160, 24);
        press(&mut browser, KeyCode::Tab).await;
        let selected = screen(&mut browser, 160, 24);
        let inset = (160 - browser.width) / 2;
        assert!(inset > 3);
        assert_eq!(selected[(inset + 9, 2)].symbol(), "g");
        assert_eq!(selected[(inset + 9, 2)].bg, Color::Blue);
        type_keys(&mut browser, "/guide").await;
        press(&mut browser, KeyCode::Enter).await;
        for width in [160, 40, 160] {
            let buf = screen(&mut browser, width, 24);
            let x = (width - browser.width) / 2 + 9;
            assert_eq!(buf[(x, 2)].symbol(), "g");
            assert_eq!(buf[(x, 2)].bg, Color::Yellow);
            assert_ne!(buf[(x - 1, 2)].bg, Color::Yellow);
        }
    }

    #[tokio::test]
    async fn vim_cursor_counts_pages_words_and_panel_resets() {
        let dir = tempfile::tempdir().unwrap();
        let source = "alpha 日本語 beta\n\n".repeat(80);
        std::fs::write(dir.path().join("README.md"), &source).unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared, false).await.unwrap();
        screen(&mut browser, 60, 14);
        type_keys(&mut browser, "12j").await;
        assert_eq!(browser.cursor.line(), 12);
        assert!(browser.view.scroll().index() > 0);
        type_keys(&mut browser, "ggw").await;
        assert_eq!(browser.cursor, Cursor::new(0, "alpha ".len()));
        type_keys(&mut browser, "$h0").await;
        assert_eq!(browser.cursor, Cursor::default());
        type_keys(&mut browser, "3G").await;
        assert_eq!(browser.cursor.line(), 2);
        type_keys(&mut browser, "w").await;
        assert_eq!(browser.cursor.byte_column(), "alpha ".len());
        type_keys(&mut browser, "l").await;
        assert_eq!(browser.cursor.byte_column(), "alpha 日".len());
        type_keys(&mut browser, "b").await;
        assert_eq!(browser.cursor.byte_column(), "alpha ".len());
        browser
            .key(KeyEvent::new(KeyCode::Char('d'), KeyModifiers::CONTROL))
            .await
            .unwrap();
        assert!(browser.cursor.line() > 2);
        type_keys(&mut browser, "G").await;
        assert_eq!(browser.cursor.line(), browser.lines.len() - 1);
        type_keys(&mut browser, "g").await;
        assert_eq!(browser.cursor.line(), browser.lines.len() - 1); // gg is a sequence.
        press(&mut browser, KeyCode::Esc).await;
        press(&mut browser, KeyCode::Esc).await;
        type_keys(&mut browser, "g").await;
        assert_eq!(browser.cursor.line(), browser.lines.len() - 1); // no leaked prefix.
        type_keys(&mut browser, "g").await;
        assert_eq!(browser.cursor.line(), 0);
        type_keys(&mut browser, &format!("{}j", "9".repeat(30))).await;
        assert_eq!(browser.cursor.line(), browser.lines.len() - 1);
        for (w, h) in [(1, 1), (8, 5), (40, 12)] {
            screen(&mut browser, w, h);
        }
        assert_eq!(
            std::fs::read_to_string(dir.path().join("README.md")).unwrap(),
            source
        );
    }
    #[tokio::test]
    async fn text_search_wraps_highlights_cancels_and_rebuilds_on_reload_resize() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("README.md"),
            "# Home\n\n日本語 and 日本語\n\nother\n\n日本語",
        )
        .unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared.clone(), false).await.unwrap();
        screen(&mut browser, 60, 14);
        type_keys(&mut browser, "/日本語").await;
        press(&mut browser, KeyCode::Enter).await;
        assert_eq!(browser.search.matches.len(), 3);
        let first = browser.cursor;
        assert!(browser.status.contains("Match 1/3"));
        let buffer = screen(&mut browser, 60, 14);
        assert!(buffer.content().iter().any(|cell| cell.bg == Color::Yellow));
        type_keys(&mut browser, "n").await;
        assert_eq!(browser.cursor.line(), first.line());
        assert!(browser.cursor.byte_column() > first.byte_column());
        type_keys(&mut browser, "N").await;
        assert_eq!(browser.cursor, first);
        type_keys(&mut browser, "3n").await;
        assert_eq!(browser.cursor, first);
        type_keys(&mut browser, "/qjj").await; // input is literal, including q and j.
        press(&mut browser, KeyCode::Esc).await;
        assert_eq!(browser.search.query, "日本語");
        assert_eq!(browser.cursor, first);
        type_keys(&mut browser, "?日本語").await;
        press(&mut browser, KeyCode::Enter).await;
        assert!(browser.cursor.line() > first.line());
        type_keys(&mut browser, "n").await;
        assert_eq!(browser.cursor.line(), first.line());
        screen(&mut browser, 8, 6); // the match spans wrapped rows.
        assert_eq!(browser.search.matches.len(), 3);
        std::fs::write(dir.path().join("README.md"), "# Changed\n\nNo results now").unwrap();
        let update = shared
            .access(|r| {
                r.refresh().unwrap();
                r.update()
            })
            .await
            .unwrap();
        browser.refresh(&update).await.unwrap();
        screen(&mut browser, 40, 14);
        assert!(browser.search.matches.is_empty());
        type_keys(&mut browser, "n").await;
        assert!(browser.status.contains("No matches:"));
    }
    #[tokio::test]
    async fn file_search_accepts_literal_keys_and_vim_selection_handles_empty_results() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["README.md", "日本語.md", "quiet.md", "quick.md"] {
            std::fs::write(dir.path().join(name), "# Document").unwrap();
        }
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared, false).await.unwrap();
        type_keys(&mut browser, " ff").await;
        type_keys(&mut browser, "qui").await;
        press(&mut browser, KeyCode::Esc).await;
        assert_eq!(browser.visible_files().len(), 2);
        type_keys(&mut browser, "G").await;
        assert_eq!(browser.file_state.selected(), Some(1));
        type_keys(&mut browser, "gg").await;
        assert_eq!(browser.file_state.selected(), Some(0));
        press(&mut browser, KeyCode::Enter).await;
        assert_eq!(browser.path.as_ref().unwrap().as_str(), "quick.md");
        type_keys(&mut browser, " ffzzz").await;
        press(&mut browser, KeyCode::Esc).await;
        type_keys(&mut browser, "99jGgg").await;
        press(&mut browser, KeyCode::Enter).await;
        assert_eq!(browser.panel, Panel::Files);
        assert!(browser.visible_files().is_empty());
        type_keys(&mut browser, "i").await;
        browser
            .key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL))
            .await
            .unwrap();
        type_keys(&mut browser, "日本語").await;
        press(&mut browser, KeyCode::Enter).await;
        press(&mut browser, KeyCode::Enter).await;
        assert_eq!(browser.path.as_ref().unwrap().as_str(), "日本語.md");
    }
    async fn finish_workspace(browser: &mut Browser) {
        tokio::time::timeout(Duration::from_secs(5), async {
            while browser.workspace.busy() {
                browser.workspace.poll().await;
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .unwrap();
        assert!(
            browser.workspace.error.is_none(),
            "{:?}",
            browser.workspace.error
        );
    }
    #[tokio::test]
    async fn leaders_and_directory_navigation_do_not_interfere_with_document_search() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("docs/deep")).unwrap();
        std::fs::write(dir.path().join("README.md"), "alpha q beta\n\nalpha").unwrap();
        std::fs::write(dir.path().join("docs/deep/guide.md"), "# Guide").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared, false).await.unwrap();
        screen(&mut browser, 90, 24);
        type_keys(&mut browser, " ").await;
        assert_eq!(browser.cursor, Cursor::default());
        let hint = screen(&mut browser, 90, 24);
        assert!(
            hint.content()
                .iter()
                .map(|c| c.symbol())
                .collect::<String>()
                .contains("Space →")
        );
        type_keys(&mut browser, "f").await;
        press(&mut browser, KeyCode::Esc).await;
        assert!(browser.leader.is_none());
        assert_eq!(browser.panel, Panel::Document);
        type_keys(&mut browser, "fq").await; // f is a motion; its q target cannot quit.
        assert_eq!(browser.cursor.byte_column(), 6);
        type_keys(&mut browser, "/alpha").await;
        press(&mut browser, KeyCode::Enter).await;
        assert_eq!(browser.panel, Panel::Document);
        assert_eq!(browser.search.matches.len(), 2);
        assert!(!browser.workspace.busy());
        type_keys(&mut browser, " n").await;
        assert_eq!(browser.panel, Panel::Directory);
        type_keys(&mut browser, "ggljlj").await;
        let entries = browser.directory.entries(&browser.files);
        assert_eq!(
            entries[browser.directory.selected].path,
            "docs/deep/guide.md"
        );
        press(&mut browser, KeyCode::Enter).await;
        assert_eq!(
            browser.path.as_ref().unwrap().as_str(),
            "docs/deep/guide.md"
        );
        browser
            .key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL))
            .await
            .unwrap();
        assert_eq!(browser.panel, Panel::Directory);
        assert_eq!(
            browser.directory.entries(&browser.files)[browser.directory.selected].path,
            "docs/deep/guide.md"
        );
        type_keys(&mut browser, "hh").await;
        assert!(
            !browser
                .directory
                .entries(&browser.files)
                .iter()
                .any(|e| e.path == "docs/deep/guide.md")
        );
        browser
            .key(KeyEvent::new(KeyCode::Char('n'), KeyModifiers::CONTROL))
            .await
            .unwrap();
        assert_eq!(browser.panel, Panel::Document);
        type_keys(&mut browser, " ffq jj ").await;
        assert!(browser.filtering);
        assert_eq!(browser.filter, "q jj "); // Leader and quit are literal during input.
    }
    #[tokio::test]
    async fn workspace_results_preview_open_exact_match_and_refresh_on_resize_and_changes() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("docs")).unwrap();
        std::fs::write(dir.path().join("README.md"), "# Home\n\nOnly here").unwrap();
        std::fs::write(
            dir.path().join("docs/guide.md"),
            "# Guide\n\n日本語 and 日本語\n\nTail",
        )
        .unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared.clone(), false).await.unwrap();
        screen(&mut browser, 100, 24);
        type_keys(&mut browser, " fg日本語").await;
        assert_eq!(browser.panel, Panel::Workspace);
        assert!(browser.filtering);
        finish_workspace(&mut browser).await;
        assert_eq!(browser.workspace.results.hits.len(), 2);
        let buffer = screen(&mut browser, 100, 24);
        let text = buffer
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect::<String>();
        assert!(text.contains("docs/guide.md"));
        assert!(text.contains("Match preview"));
        browser
            .key(KeyEvent::new(KeyCode::Char('j'), KeyModifiers::CONTROL))
            .await
            .unwrap();
        press(&mut browser, KeyCode::Enter).await;
        assert_eq!(browser.panel, Panel::Document);
        assert_eq!(browser.path.as_ref().unwrap().as_str(), "docs/guide.md");
        assert_eq!(browser.cursor, browser.search.matches[1].start);
        type_keys(&mut browser, "N").await;
        assert_eq!(browser.cursor, browser.search.matches[0].start);
        type_keys(&mut browser, " fg日本語").await;
        screen(&mut browser, 10, 8);
        finish_workspace(&mut browser).await;
        assert_eq!(browser.workspace.results.hits.len(), 2);
        std::fs::write(dir.path().join("docs/guide.md"), "# Removed all matches").unwrap();
        let update = shared
            .access(|r| {
                r.refresh().unwrap();
                r.update()
            })
            .await
            .unwrap();
        browser.refresh(&update).await.unwrap();
        finish_workspace(&mut browser).await;
        assert!(browser.workspace.results.hits.is_empty());
        press(&mut browser, KeyCode::Esc).await;
        type_keys(&mut browser, "i").await;
        browser
            .key(KeyEvent::new(KeyCode::Char('u'), KeyModifiers::CONTROL))
            .await
            .unwrap();
        type_keys(&mut browser, "Only here").await;
        assert!(browser.workspace.busy());
        press(&mut browser, KeyCode::Esc).await;
        press(&mut browser, KeyCode::Esc).await;
        assert_eq!(browser.panel, Panel::Document);
        assert!(!browser.workspace.busy());
    }
    #[tokio::test]
    async fn updates_preserve_position_links_and_notify_in_real_buffer() {
        let dir = tempfile::tempdir().unwrap();
        let text = format!(
            "# Top\n\n{}\n\n## Place\n\n[move](other.md#destination)\n\n{}",
            "paragraph\n\n".repeat(30),
            "tail\n\n".repeat(40)
        );
        std::fs::write(dir.path().join("README.md"), &text).unwrap();
        std::fs::write(dir.path().join("other.md"), "# Destination\n\nsecond").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared.clone(), true).await.unwrap();
        browser.width = 60;
        browser.height = 10;
        browser.jump("place").unwrap();
        let before = browser.view.scroll();
        assert!(before.index() > 0);
        std::fs::write(
            dir.path().join("README.md"),
            text.replace("# Top", "# Top\n\nInserted paragraph"),
        )
        .unwrap();
        let update = shared
            .access(|r| {
                r.refresh().unwrap();
                r.update()
            })
            .await
            .unwrap();
        browser.refresh(&update).await.unwrap();
        assert!(browser.view.scroll() >= before);
        assert!(browser.status.contains("Updated"));
        browser
            .key(KeyEvent::new(KeyCode::Tab, KeyModifiers::NONE))
            .await
            .unwrap();
        assert_eq!(browser.view.selected_link().map(|id| id.index()), Some(0));
        browser
            .key(KeyEvent::new(KeyCode::Enter, KeyModifiers::NONE))
            .await
            .unwrap();
        assert_eq!(browser.path.as_ref().unwrap().as_str(), "other.md");
        browser.back().await.unwrap();
        assert_eq!(browser.path.as_ref().unwrap().as_str(), "README.md");
        assert!(browser.view.scroll() >= before);
        let backend = ratatui::backend::TestBackend::new(64, 14);
        let mut terminal = ratatui::Terminal::new(backend).unwrap();
        terminal.draw(|frame| browser.draw(frame).unwrap()).unwrap();
        let rendered: String = terminal
            .backend()
            .buffer()
            .content()
            .iter()
            .map(|c| c.symbol())
            .collect();
        assert!(rendered.contains("Place"));
        for _ in 0..10 {
            assert!(
                !browser
                    .key(KeyEvent::new(KeyCode::Esc, KeyModifiers::NONE))
                    .await
                    .unwrap()
            );
        }
        std::fs::remove_file(dir.path().join("README.md")).unwrap();
        let update = shared
            .access(|r| {
                r.refresh().unwrap();
                r.update()
            })
            .await
            .unwrap();
        browser.refresh(&update).await.unwrap();
        assert_eq!(browser.path.as_ref().unwrap().as_str(), "README.md");
        assert!(browser.markdown.is_none());
        assert!(browser.status.contains("unavailable"));
    }
    #[tokio::test]
    async fn silent_notifications_still_replace_document() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# Before").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared.clone(), false).await.unwrap();
        std::fs::write(dir.path().join("a.md"), "# After").unwrap();
        let update = shared
            .access(|r| {
                r.refresh().unwrap();
                r.update()
            })
            .await
            .unwrap();
        browser.refresh(&update).await.unwrap();
        assert_eq!(
            browser.markdown.as_ref().unwrap().document().headings()[0]
                .id()
                .as_str(),
            "after"
        );
        assert!(!browser.status.contains("Updated"));
    }

    #[tokio::test]
    async fn coalesced_updates_recheck_the_open_document() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.md"), "# Before").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared.clone(), true).await.unwrap();
        let latest = shared
            .access(|r| {
                std::fs::write(r.root().join("a.md"), "# After").unwrap();
                r.refresh().unwrap();
                std::fs::write(r.root().join("b.md"), "# Other").unwrap();
                r.refresh().unwrap();
                r.update()
            })
            .await
            .unwrap();
        assert_eq!(latest.changed[0].as_str(), "b.md");
        browser.refresh(&latest).await.unwrap();
        assert_eq!(
            browser.markdown.as_ref().unwrap().document().headings()[0].text(),
            "After"
        );
    }

    #[tokio::test]
    async fn unsupported_local_links_do_not_replace_the_document() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("README.md"),
            "# Home\n\n[settings](settings.toml)",
        )
        .unwrap();
        std::fs::write(dir.path().join("settings.toml"), "secret = true").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared, true).await.unwrap();
        browser.select_link(false).unwrap();
        browser.follow().await.unwrap();
        assert_eq!(browser.path.as_ref().unwrap().as_str(), "README.md");
        assert!(browser.history.is_empty());
        assert!(browser.status.contains("Only .md and .markdown"));
    }

    #[tokio::test]
    async fn clearing_an_issue_restores_status_when_notifications_are_silent() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("README.md"), "# Home").unwrap();
        let shared = SharedRepository::new(Repository::open(dir.path(), false).unwrap());
        let mut browser = Browser::new(shared, false).await.unwrap();
        browser.status = "Reload failed".into();
        browser.refresh(&Update::default()).await.unwrap();
        assert_eq!(browser.status, READY_STATUS);
    }
}
