mod cli;
mod files;
mod html;
mod repository;
mod tui;
mod watch;
mod web;

use clap::Parser;
use cli::{Args, Ui};
use repository::{Repository, Shared};
use std::{fmt, io};

#[derive(Debug)]
pub(crate) enum AppError {
    Io(io::Error),
    File(files::FileError),
    Layout(markdown_ratatui::LayoutError),
    Task(tokio::task::JoinError),
    StatePoisoned,
    NonInteractive,
    WatchStopped,
}
impl fmt::Display for AppError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(e) => e.fmt(f),
            Self::File(e) => e.fmt(f),
            Self::Layout(e) => e.fmt(f),
            Self::Task(e) => write!(f, "background task failed: {e}"),
            Self::StatePoisoned => write!(f, "repository state was interrupted by a panic"),
            Self::NonInteractive => write!(
                f,
                "TUI requires an interactive terminal. Start Web mode with: mira --ui web"
            ),
            Self::WatchStopped => write!(f, "file watcher stopped unexpectedly; restart mira"),
        }
    }
}
impl std::error::Error for AppError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(e) => Some(e),
            Self::File(e) => Some(e),
            Self::Layout(e) => Some(e),
            Self::Task(e) => Some(e),
            _ => None,
        }
    }
}
impl From<io::Error> for AppError {
    fn from(e: io::Error) -> Self {
        Self::Io(e)
    }
}
impl From<files::FileError> for AppError {
    fn from(e: files::FileError) -> Self {
        Self::File(e)
    }
}
impl From<markdown_ratatui::LayoutError> for AppError {
    fn from(e: markdown_ratatui::LayoutError) -> Self {
        Self::Layout(e)
    }
}

#[tokio::main]
async fn main() -> std::process::ExitCode {
    match run(Args::parse()).await {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(error) => {
            eprintln!(
                "mira: {}",
                markdown_ratatui::sanitize_terminal_text(&error.to_string())
            );
            std::process::ExitCode::FAILURE
        }
    }
}
async fn run(args: Args) -> Result<(), AppError> {
    if matches!(args.ui, Ui::Tui) {
        tui::check_terminal()?;
    }
    let root = files::Root::new(&args.root, args.include_ignored)?;
    let repo = tokio::task::spawn_blocking(move || Repository::new(root))
        .await
        .map_err(AppError::Task)??;
    let shared = Shared::new(repo);
    let watcher =
        watch::WatchTask::start(shared.clone(), args.watch, args.poll_interval.duration()).await?;
    let result = match args.ui {
        Ui::Web => web::run(shared, watcher.updates.clone(), &args).await,
        Ui::Tui => tui::run(shared, watcher.updates.clone(), !args.no_notifications).await,
    };
    let shutdown = watcher.shutdown().await;
    result.and(shutdown)
}
