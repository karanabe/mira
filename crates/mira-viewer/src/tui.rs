use crate::{
    AppError,
    files::{Anchor, Destination, RootRelativePath, resolve},
    repository::{Shared, Update},
};
use markdown_ratatui::{DocumentRow, MarkdownView, ViewState, sanitize_terminal_text};
use ratatui::{
    Frame,
    crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers},
    layout::{Constraint, Layout},
    style::{Color, Modifier, Style},
    widgets::{Block, Borders, Clear, List, ListItem, ListState, Paragraph},
};
use std::{
    collections::VecDeque,
    io::{self, IsTerminal},
    time::Duration,
};
use tokio::sync::watch;

const READY_STATUS: &str = "Ready · f Files · Tab Links · ? Help · q Quit";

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
    Help,
}
struct Visit {
    path: RootRelativePath,
    scroll: DocumentRow,
}
struct Browser {
    shared: Shared,
    files: Vec<RootRelativePath>,
    path: Option<RootRelativePath>,
    markdown: Option<MarkdownView>,
    view: ViewState,
    panel: Panel,
    filter: String,
    filtering: bool,
    file_state: ListState,
    history: VecDeque<Visit>,
    status: String,
    notifications: bool,
    width: u16,
    height: u16,
}
impl Browser {
    async fn new(shared: Shared, notifications: bool) -> Result<Self, AppError> {
        let snapshot = shared.access(move |r| r.snapshot(notifications)).await?;
        let path = preferred(&snapshot.files);
        let mut browser = Self {
            shared,
            files: snapshot.files,
            path: None,
            markdown: None,
            view: ViewState::default(),
            panel: Panel::Document,
            filter: String::new(),
            filtering: false,
            file_state: ListState::default(),
            history: VecDeque::new(),
            status: snapshot.issue.unwrap_or_else(|| READY_STATUS.into()),
            notifications,
            width: 80,
            height: 20,
        };
        if let Some(path) = path {
            browser.open(path, None, false).await?;
        } else {
            browser.panel = Panel::Files;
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
            });
            if self.history.len() > 100 {
                self.history.pop_front();
            }
        }
        self.path = Some(path.clone());
        self.view = ViewState::default();
        self.panel = Panel::Document;
        match self.shared.access(move |r| r.document(&path)).await? {
            Ok(document) => {
                self.markdown = Some(MarkdownView::from_document(document));
                if let Some(anchor) = anchor {
                    self.jump(anchor.as_str())?;
                }
            }
            Err(error) => {
                self.markdown = None;
                self.status = format!("Document unavailable: {error}. Press f for Files.");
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
                self.view.clamp(layout, self.height);
            } else {
                self.status = format!("Anchor not found: {anchor}");
            }
        }
        Ok(())
    }
    async fn refresh(&mut self, update: &Update) -> Result<(), AppError> {
        let notifications = self.notifications;
        let snapshot = self
            .shared
            .access(move |r| r.snapshot(notifications))
            .await?;
        let selected = self
            .file_state
            .selected()
            .and_then(|i| self.visible_files().get(i).cloned());
        self.files = snapshot.files;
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
            || self.markdown.is_none()
        {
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
                }
                Err(error) => {
                    self.markdown = None;
                    self.status = format!(
                        "Document unavailable (deleted, renamed, excluded or unreadable): {error}. Press f for Files."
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
        } else {
            self.panel = Panel::Files;
        }
        Ok(())
    }
    async fn key(&mut self, key: KeyEvent) -> Result<bool, AppError> {
        if key.kind == KeyEventKind::Release {
            return Ok(false);
        }
        if key.modifiers.contains(KeyModifiers::CONTROL)
            && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('q'))
        {
            return Ok(true);
        }
        if self.filtering {
            match key.code {
                KeyCode::Esc | KeyCode::Enter => self.filtering = false,
                KeyCode::Backspace => {
                    self.filter.pop();
                    self.file_state.select(Some(0));
                }
                KeyCode::Char(c) if !c.is_control() && self.filter.len() < 512 => {
                    self.filter.push(c);
                    self.file_state.select(Some(0));
                }
                _ => {}
            }
            return Ok(false);
        }
        match key.code {
            KeyCode::Char('q') | KeyCode::Char('Q') => return Ok(true),
            KeyCode::Esc => {
                self.panel = if self.panel == Panel::Document {
                    Panel::Files
                } else {
                    Panel::Document
                };
                return Ok(false);
            }
            KeyCode::Char('?') => {
                self.panel = Panel::Help;
                return Ok(false);
            }
            KeyCode::Char('f') => {
                self.panel = Panel::Files;
                return Ok(false);
            }
            KeyCode::Char('/') => {
                self.panel = Panel::Files;
                self.filtering = true;
                return Ok(false);
            }
            _ => {}
        }
        if self.panel == Panel::Help {
            return Ok(false);
        }
        if self.panel == Panel::Files {
            let visible = self.visible_files();
            let index = self.file_state.selected().unwrap_or(0);
            match key.code {
                KeyCode::Down | KeyCode::Char('j') => self
                    .file_state
                    .select(Some((index + 1).min(visible.len().saturating_sub(1)))),
                KeyCode::Up | KeyCode::Char('k') => {
                    self.file_state.select(Some(index.saturating_sub(1)))
                }
                KeyCode::Home | KeyCode::Char('g') => self.file_state.select(Some(0)),
                KeyCode::End | KeyCode::Char('G') => self
                    .file_state
                    .select(Some(visible.len().saturating_sub(1))),
                KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => {
                    if let Some(path) = visible.get(index) {
                        self.open(path.clone(), None, true).await?;
                    }
                }
                _ => {}
            }
            return Ok(false);
        }
        match key.code {
            KeyCode::Down | KeyCode::Char('j') => self.view.scroll_forward(1),
            KeyCode::Up | KeyCode::Char('k') => self.view.scroll_backward(1),
            KeyCode::PageDown | KeyCode::Char(' ') => self
                .view
                .scroll_forward(usize::from(self.height).saturating_sub(1)),
            KeyCode::PageUp => self
                .view
                .scroll_backward(usize::from(self.height).saturating_sub(1)),
            KeyCode::Home | KeyCode::Char('g') => self.view.scroll_to(DocumentRow::default()),
            KeyCode::End | KeyCode::Char('G') => self.view.scroll_to_end(),
            KeyCode::Tab => self.select_link(false)?,
            KeyCode::BackTab => self.select_link(true)?,
            KeyCode::Enter | KeyCode::Right | KeyCode::Char('l') => self.follow().await?,
            KeyCode::Backspace | KeyCode::Left | KeyCode::Char('b') | KeyCode::Char('h') => {
                self.back().await?
            }
            _ => {}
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
        frame.render_widget(
            Paragraph::new(format!(
                " mira · {}",
                self.path.as_ref().map_or("", RootRelativePath::as_str)
            ))
            .style(
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            header,
        );
        let border = Block::default().borders(Borders::ALL);
        let content = border.inner(body);
        frame.render_widget(border, body);
        self.width = content.width;
        self.height = content.height;
        if let Some(markdown) = &mut self.markdown {
            frame.render_stateful_widget(
                markdown.prepare(content.width)?.widget(),
                content,
                &mut self.view,
            );
        } else {
            frame.render_widget(Paragraph::new(if self.path.is_none() { "No Markdown files. Add a .md or .markdown file under this root.\nPress f for Files; q to quit." } else { "Document unavailable. It may have been deleted, renamed or excluded.\nPress f to choose another document. This path will reopen if it returns." }), content);
        }
        if self.panel == Panel::Files {
            frame.render_widget(Clear, body);
            let title = format!(
                " Files · / Filter: {}{} · Enter Open · Esc Close ",
                sanitize_terminal_text(&self.filter),
                if self.filtering { "▏" } else { "" }
            );
            let visible = self.visible_files();
            if self.file_state.selected().is_none() && !visible.is_empty() {
                self.file_state.select(Some(0));
            }
            let list = List::new(
                visible
                    .iter()
                    .map(|path| ListItem::new(sanitize_terminal_text(path.as_str())))
                    .collect::<Vec<_>>(),
            )
            .block(Block::bordered().title(title))
            .highlight_style(Style::default().bg(Color::Blue).fg(Color::White))
            .highlight_symbol("› ");
            frame.render_stateful_widget(list, body, &mut self.file_state);
            if visible.is_empty() {
                frame.render_widget(Paragraph::new("No matching Markdown files."), content);
            }
        } else if self.panel == Panel::Help {
            frame.render_widget(Clear, body);
            frame.render_widget(
                Paragraph::new(HELP).block(Block::bordered().title(" Help · Esc closes ")),
                body,
            );
        }
        let line = format!(
            " {} · row {}",
            sanitize_terminal_text(&self.status).replace('\n', " "),
            self.view.scroll().index().saturating_add(1)
        );
        frame.render_widget(
            Paragraph::new(line).style(Style::default().fg(Color::DarkGray)),
            status,
        );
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
const HELP: &str = "\n  j/k or ↓/↑      Scroll / select file\n  PageDown/Space  Next page       PageUp  Previous page\n  g/G or Home/End First / last row\n  f               Files          /       Filter filenames\n  Tab/Shift-Tab   Select next / previous link\n  Enter/l/→       Open selected file or link\n  b/h/←/Backspace Back to previous document and position\n  Esc             Close panel / return to Files (never quits)\n  ?               Help\n  q/Q or Ctrl-Q   Quit           Ctrl-C  Quit\n\n  Markdown updates automatically. Notices can be disabled with\n  --no-notifications; automatic reloading continues.\n  Deleted/renamed files remain selected as unavailable until\n  you choose another file or the original path returns.\n";

pub(crate) async fn run(
    shared: Shared,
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
    use crate::{files::Root, repository::Repository};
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
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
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
                r.refresh(None).unwrap();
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
                r.refresh(None).unwrap();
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
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
        let mut browser = Browser::new(shared.clone(), false).await.unwrap();
        std::fs::write(dir.path().join("a.md"), "# After").unwrap();
        let update = shared
            .access(|r| {
                r.refresh(None).unwrap();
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
    async fn unsupported_local_links_do_not_replace_the_document() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(
            dir.path().join("README.md"),
            "# Home\n\n[settings](settings.toml)",
        )
        .unwrap();
        std::fs::write(dir.path().join("settings.toml"), "secret = true").unwrap();
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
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
        let shared = Shared::new(Repository::new(Root::new(dir.path(), false).unwrap()).unwrap());
        let mut browser = Browser::new(shared, false).await.unwrap();
        browser.status = "Reload failed".into();
        browser.refresh(&Update::default()).await.unwrap();
        assert_eq!(browser.status, READY_STATUS);
    }
}
