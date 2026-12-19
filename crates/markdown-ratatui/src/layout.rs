mod table;
mod wrap;
use crate::{MarkdownWidget, sanitize_terminal_text};
use markdown_model::{
    Block, BlockKind, Document, HeadingId, HeadingLevel, Inline, InlineKind, LinkId, ListItem,
    ListKind, TaskState, plain_text,
};
use ratatui_core::style::{Color, Modifier, Style};
use std::{fmt, ops::Range};
use unicode_width::UnicodeWidthStr;
use wrap::Wrap;

/// Caller-provided styles used while preparing and rendering a layout.
///
/// Inline emphasis and selection are combined with these values using
/// [`Style::patch`]. The crate never installs a global theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Theme {
    /// Ordinary text.
    pub text: Style,
    /// Headings, table headers, list markers, and completed tasks.
    pub heading: Style,
    /// Link labels.
    pub link: Style,
    /// Code and inline code.
    pub code: Style,
    /// Rendered Mermaid diagrams, independent of ordinary code blocks.
    pub diagram: Style,
    /// Quote prefixes, unchecked tasks, code borders, and table separators.
    pub muted: Style,
    /// Applied to the selected link by the widget.
    pub selected: Style,
}
impl Default for Theme {
    fn default() -> Self {
        Self {
            text: Style::default(),
            heading: Style::default()
                .fg(Color::Cyan)
                .add_modifier(Modifier::BOLD),
            link: Style::default()
                .fg(Color::LightBlue)
                .add_modifier(Modifier::UNDERLINED),
            code: Style::default().fg(Color::Yellow),
            diagram: Style::default().fg(Color::Magenta),
            muted: Style::default().fg(Color::DarkGray),
            selected: Style::default().bg(Color::Blue).fg(Color::White),
        }
    }
}
/// Controls long code-line behavior during layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CodePolicy {
    /// Wrap long code lines at terminal cell boundaries.
    #[default]
    Wrap,
    /// Clip long lines to the available width without horizontal scrolling.
    Clip,
}
/// Controls table presentation during layout.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TablePolicy {
    /// Wrap long cells within aligned columns, falling back to labeled cells
    /// when the available columns would be too narrow.
    #[default]
    Auto,
    /// Always stack each row's labeled cells.
    Stacked,
}
/// A validated maximum number of retained layout rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LineLimit(usize);
impl LineLimit {
    /// The largest supported retained-row budget.
    pub const MAX: usize = 200_000;
    /// The default retained-row budget.
    pub const DEFAULT: Self = Self(100_000);

    /// Creates a retained-row budget. Zero rejects every non-empty layout.
    ///
    /// # Errors
    /// Returns [`LineLimitError`] when `lines` exceeds [`LineLimit::MAX`].
    pub const fn new(lines: usize) -> Result<Self, LineLimitError> {
        if lines <= Self::MAX {
            Ok(Self(lines))
        } else {
            Err(LineLimitError { requested: lines })
        }
    }

    /// Returns the maximum retained row count.
    pub const fn get(self) -> usize {
        self.0
    }
}
impl Default for LineLimit {
    fn default() -> Self {
        Self::DEFAULT
    }
}
impl fmt::Display for LineLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}
/// An attempted line limit exceeded [`LineLimit::MAX`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LineLimitError {
    requested: usize,
}
impl LineLimitError {
    /// Returns the rejected row count.
    pub const fn requested(self) -> usize {
        self.requested
    }
}
impl fmt::Display for LineLimitError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "line limit {} exceeds the maximum of {}",
            self.requested,
            LineLimit::MAX
        )
    }
}
impl std::error::Error for LineLimitError {}

/// Appearance, wrapping, and resource policy for a [`Layout`].
///
/// [`crate::MarkdownView`] compares the complete value when deciding whether
/// its single cached layout can be reused.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LayoutOptions {
    /// Styles applied during layout and link selection.
    pub theme: Theme,
    /// Code line wrapping.
    pub code: CodePolicy,
    /// Table layout and narrow-width fallback.
    pub tables: TablePolicy,
    /// Maximum retained rows.
    pub line_limit: LineLimit,
}
impl Default for LayoutOptions {
    fn default() -> Self {
        Self {
            theme: Theme::default(),
            code: CodePolicy::Wrap,
            tables: TablePolicy::Auto,
            line_limit: LineLimit::default(),
        }
    }
}
/// An error produced while preparing terminal rows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutError {
    /// Prepared text would exceed the row budget.
    TooManyLines {
        /// Configured retained-row limit.
        limit: LineLimit,
    },
}
impl fmt::Display for LayoutError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyLines { limit } => write!(
                f,
                "layout exceeds {limit} lines; use a wider area or a smaller document"
            ),
        }
    }
}
impl std::error::Error for LayoutError {}

/// The terminal cells occupied by one styled run of a link.
///
/// Wrapping always produces multiple entries. A style change inside a link can
/// also produce adjacent entries on the same row with the same ID.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkPosition {
    id: LinkId,
    row: DocumentRow,
    columns: CellRange,
}
impl LinkPosition {
    /// Returns the identity from [`markdown_model::Document::links`].
    pub const fn link_id(&self) -> LinkId {
        self.id
    }
    /// Returns the zero-based document row before scrolling.
    pub const fn row(&self) -> DocumentRow {
        self.row
    }
    /// Returns the half-open terminal-cell columns within the row.
    pub const fn columns(&self) -> CellRange {
        self.columns
    }
}
/// The document row at which a shared heading anchor starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HeadingPosition {
    id: HeadingId,
    row: DocumentRow,
}
impl HeadingPosition {
    /// Returns the anchor ID from [`markdown_model::Document::headings`].
    pub const fn heading_id(&self) -> &HeadingId {
        &self.id
    }
    /// Returns the zero-based row before scrolling.
    pub const fn row(&self) -> DocumentRow {
        self.row
    }
}
/// A zero-based row in a prepared Markdown document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct DocumentRow(usize);
impl DocumentRow {
    /// Creates a document-relative row.
    pub const fn new(index: usize) -> Self {
        Self(index)
    }
    /// Returns the zero-based row index.
    pub const fn index(self) -> usize {
        self.0
    }
}
/// A half-open range of terminal cells within one prepared row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CellRange {
    start: u16,
    end: u16,
}
impl CellRange {
    fn new(start: u16, end: u16) -> Self {
        debug_assert!(start <= end);
        Self { start, end }
    }
    /// Returns the inclusive starting cell.
    pub const fn start(self) -> u16 {
        self.start
    }
    /// Returns the exclusive ending cell.
    pub const fn end(self) -> u16 {
        self.end
    }
    /// Returns the number of terminal cells in the range.
    pub const fn len(self) -> u16 {
        self.end - self.start
    }
    /// Returns whether the range contains no terminal cells.
    pub const fn is_empty(self) -> bool {
        self.start == self.end
    }
    /// Returns an ordinary cell range.
    pub const fn range(self) -> Range<u16> {
        self.start..self.end
    }
}
#[derive(Clone, Debug)]
pub(crate) struct Run {
    pub text: String,
    pub style: Style,
    pub link: Option<LinkId>,
}
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub runs: Vec<Run>,
    // Draw the far edge without retaining padding or adding it to search
    // results and cursor motions.
    pub edge: Option<(u16, Style)>,
}
/// Prepared terminal rows and document-relative navigation positions.
///
/// A layout owns its rendered text and styles, so the source [`Document`] and
/// [`LayoutOptions`] can be dropped after construction. Rendering never wraps or
/// reparses it. Prepare a new layout when the content-area width changes.
#[derive(Clone, Debug)]
pub struct Layout {
    width: u16,
    pub(crate) lines: Vec<Line>,
    links: Vec<LinkPosition>,
    headings: Vec<HeadingPosition>,
    pub(crate) selected: Style,
}
impl Layout {
    /// Lays out a parsed document synchronously for `width` terminal cells.
    ///
    /// Unicode grapheme clusters are measured by display width. Width zero
    /// produces an empty layout. A grapheme wider than the available content
    /// width becomes `�`; a wide grapheme is never split across cells.
    ///
    /// # Errors
    /// Returns [`LayoutError::TooManyLines`] before retaining more than the
    /// configured [`LayoutOptions::line_limit`] budget.
    pub fn new(
        document: &Document,
        width: u16,
        options: &LayoutOptions,
    ) -> Result<Self, LayoutError> {
        let mut builder = Builder {
            layout: Self {
                width,
                lines: Vec::new(),
                links: Vec::new(),
                headings: Vec::new(),
                selected: options.theme.selected,
            },
            options,
        };
        if width != 0 {
            builder.blocks(document.blocks(), "", 0)?;
        }
        let mut links = Vec::new();
        for (row, line) in builder.layout.lines.iter().enumerate() {
            let mut column = 0;
            for run in &line.runs {
                let end = column + UnicodeWidthStr::width(run.text.as_str()) as u16;
                if let Some(id) = run.link {
                    links.push(LinkPosition {
                        id,
                        row: DocumentRow::new(row),
                        columns: CellRange::new(column, end),
                    });
                }
                column = end;
            }
        }
        builder.layout.links = links;
        Ok(builder.layout)
    }
    /// Width in terminal cells for which this layout was prepared.
    pub fn width(&self) -> u16 {
        self.width
    }
    /// Total row count after wrapping, including block spacing.
    pub fn line_count(&self) -> usize {
        self.lines.len()
    }
    /// Returns document-relative link cells after wrapping.
    ///
    /// Positions use the IDs assigned by [`markdown_model::Document::links`].
    /// Widget offsets and scroll state are not included.
    pub fn links(&self) -> &[LinkPosition] {
        &self.links
    }
    /// Returns heading anchors and their document-relative rows.
    pub fn headings(&self) -> &[HeadingPosition] {
        &self.headings
    }
    /// Allocates the plain text of every prepared row.
    ///
    /// Right-hand code borders and their padding are drawn by the widget
    /// and excluded from the text used for searching and cursor movement.
    ///
    /// This is useful for tests, export, and accessibility adapters. Render
    /// [`Layout::widget`] when styles are needed or the allocation is unwanted.
    pub fn plain_lines(&self) -> Vec<String> {
        self.lines
            .iter()
            .map(|line| line.runs.iter().map(|run| run.text.as_str()).collect())
            .collect()
    }
    /// Borrows this layout as a [`MarkdownWidget`].
    pub fn widget(&self) -> MarkdownWidget<'_> {
        MarkdownWidget { layout: self }
    }
}
struct Builder<'a> {
    layout: Layout,
    options: &'a LayoutOptions,
}
fn run(text: impl Into<String>, style: Style) -> Run {
    Run {
        text: text.into(),
        style,
        link: None,
    }
}
impl Builder<'_> {
    fn push(&mut self, runs: Vec<Run>) -> Result<(), LayoutError> {
        self.push_line(Line { runs, edge: None })
    }

    fn push_line(&mut self, line: Line) -> Result<(), LayoutError> {
        let limit = self.options.line_limit;
        if self.layout.lines.len() >= limit.get() {
            return Err(LayoutError::TooManyLines { limit });
        }
        self.layout.lines.push(line);
        Ok(())
    }

    // All generated prefixes use single-cell characters. Leave room for a
    // wide glyph even inside deeply nested lists on narrow terminals.
    fn prefix(&self, prefix: &str) -> String {
        prefix
            .chars()
            .take(usize::from(self.layout.width.saturating_sub(2)))
            .collect()
    }

    fn gap(&mut self, prefix: &str) -> Result<(), LayoutError> {
        let prefix = prefix.trim_end();
        if prefix.is_empty() {
            self.push(Vec::new())
        } else {
            self.push(vec![run(prefix, self.options.theme.muted)])
        }
    }

    fn text(&mut self, runs: Vec<Run>, prefix: &str) -> Result<(), LayoutError> {
        self.hanging(runs, prefix, run("", self.options.theme.muted))
    }

    fn hanging(&mut self, runs: Vec<Run>, prefix: &str, marker: Run) -> Result<(), LayoutError> {
        let available = usize::from(self.layout.width) - prefix.width();
        let mut marker =
            (marker.text.width() + 2 <= available && !marker.text.is_empty()).then_some(marker);
        let indent = marker.as_ref().map_or(0, |m| m.text.width());
        let muted = self.options.theme.muted;
        wrap::lines(runs, available - indent, Wrap::Prose, |mut line| {
            if let Some(marker) = marker.take() {
                line.insert(0, marker);
            } else if indent > 0 {
                line.insert(0, run(" ".repeat(indent), muted));
            }
            if !prefix.is_empty() {
                line.insert(0, run(prefix, muted));
            }
            self.push(line)
        })
    }

    fn blocks(
        &mut self,
        blocks: &[Block],
        prefix: &str,
        list_depth: usize,
    ) -> Result<(), LayoutError> {
        let theme = &self.options.theme;
        for (index, block) in blocks.iter().enumerate() {
            // Only siblings introduce spacing. Closing a container never
            // adds another empty row after its final child.
            if index > 0 {
                self.gap(prefix)?;
            }
            match block.kind() {
                BlockKind::Paragraph(content) => {
                    self.text(inlines(content, theme.text, theme, None), prefix)?;
                }
                BlockKind::Heading { level, id, content } => {
                    let start = self.layout.lines.len();
                    self.layout.headings.push(HeadingPosition {
                        id: id.clone(),
                        row: DocumentRow::new(start),
                    });
                    let marker = match level {
                        HeadingLevel::H1 => "",
                        HeadingLevel::H2 => "▌ ",
                        HeadingLevel::H3 => "▎ ",
                        HeadingLevel::H4 => "▪ ",
                        HeadingLevel::H5 => "▫ ",
                        HeadingLevel::H6 => "· ",
                    };
                    self.hanging(
                        inlines(content, theme.heading, theme, None),
                        prefix,
                        run(marker, theme.heading),
                    )?;
                    if *level == HeadingLevel::H1 {
                        let length = self.layout.lines[start..]
                            .iter()
                            .map(|line| wrap::width(&line.runs) - prefix.width())
                            .max()
                            .unwrap_or_default();
                        self.push(vec![
                            run(prefix, theme.muted),
                            run("━".repeat(length), theme.heading),
                        ])?;
                    }
                }
                BlockKind::Quote(children) => {
                    let quoted = self.prefix(&format!("{prefix}│ "));
                    self.blocks(children, &quoted, list_depth)?;
                }
                BlockKind::List { kind, items } => {
                    self.list(*kind, items, prefix, list_depth)?;
                }
                BlockKind::Code { kind, text } => {
                    let info = kind.info().unwrap_or_default();
                    if info
                        .split_whitespace()
                        .next()
                        .is_some_and(|s| s.eq_ignore_ascii_case("mermaid"))
                    {
                        let width = usize::from(self.layout.width) - prefix.width();
                        match crate::mermaid::render(text, width) {
                            Ok(lines) => {
                                for line in lines {
                                    self.push(vec![
                                        run(prefix, theme.muted),
                                        run(line, theme.diagram),
                                    ])?;
                                }
                                continue;
                            }
                            Err(reason) => self.text(
                                vec![run(format!("Mermaid source ({reason})"), theme.muted)],
                                prefix,
                            )?,
                        }
                    }
                    self.code(text, info, prefix)?;
                }
                BlockKind::Literal(text) => {
                    self.text(vec![run(text.trim_end_matches('\n'), theme.text)], prefix)?
                }
                BlockKind::Rule => self.push(vec![
                    run(prefix, theme.muted),
                    run(
                        "─".repeat(usize::from(self.layout.width) - prefix.width()),
                        theme.muted,
                    ),
                ])?,
                BlockKind::Table(table) => self.table(table, prefix)?,
            }
        }
        Ok(())
    }

    fn list(
        &mut self,
        kind: ListKind,
        items: &[ListItem],
        prefix: &str,
        list_depth: usize,
    ) -> Result<(), LayoutError> {
        let theme = &self.options.theme;
        let digits = match kind {
            ListKind::Ordered { start } => start
                .saturating_add(items.len().saturating_sub(1) as u64)
                .to_string()
                .len(),
            ListKind::Unordered => 0,
        };
        for (index, item) in items.iter().enumerate() {
            let number = match kind {
                ListKind::Unordered => String::new(),
                ListKind::Ordered { start } => {
                    format!("{:>digits$}. ", start.saturating_add(index as u64))
                }
            };
            let marker = match item.task() {
                TaskState::Checked => run(format!("{number}☑ "), theme.heading),
                TaskState::Unchecked => run(format!("{number}☐ "), theme.muted),
                TaskState::Plain if number.is_empty() => {
                    let bullet = match list_depth {
                        0 => "• ",
                        1 => "◦ ",
                        _ => "▪ ",
                    };
                    run(bullet, theme.heading)
                }
                TaskState::Plain => run(number, theme.heading),
            };
            let rest = self.prefix(&format!("{prefix}{}", " ".repeat(marker.text.width())));
            let (head, tail) = if let Some((block, tail)) = item.blocks().split_first()
                && let BlockKind::Paragraph(content) = block.kind()
            {
                (inlines(content, theme.text, theme, None), tail)
            } else {
                (Vec::new(), item.blocks())
            };
            self.hanging(head, prefix, marker)?;
            if tail
                .first()
                .is_some_and(|b| matches!(b.kind(), BlockKind::Paragraph(_)))
            {
                self.gap(prefix)?;
            }
            self.blocks(tail, &rest, list_depth + 1)?;
        }
        Ok(())
    }

    fn code(&mut self, text: &str, info: &str, prefix: &str) -> Result<(), LayoutError> {
        let theme = &self.options.theme;
        let available = usize::from(self.layout.width) - prefix.width();
        let info = sanitize_terminal_text(info);
        let framed = available >= 8;
        let width = if framed {
            let longest = text
                .lines()
                .map(|l| sanitize_terminal_text(l).width())
                .max()
                .unwrap_or(0);
            (available - 4).min(longest.max(info.width() + 2).max(20))
        } else {
            available
        };
        let mut gutter = prefix.to_owned();
        let caption_fits = framed && info.width() < width;
        if !info.is_empty() && !caption_fits {
            // Long fence metadata wraps above the frame instead of breaking its edges.
            self.text(vec![run(&info, theme.muted)], prefix)?;
        }
        if framed {
            gutter.push_str("│ ");
            let mut top = vec![run(format!("{prefix}╭─"), theme.muted)];
            let mut remaining = width + 1;
            if !info.is_empty() && caption_fits {
                top.push(run(
                    format!(" {info} "),
                    theme.code.add_modifier(Modifier::BOLD),
                ));
                remaining -= info.width() + 2;
            }
            top.push(run(format!("{}╮", "─".repeat(remaining)), theme.muted));
            self.push(top)?;
        }
        let mode = match self.options.code {
            CodePolicy::Clip => Wrap::Clip,
            CodePolicy::Wrap => Wrap::Literal,
        };
        let edge = framed.then(|| ((prefix.width() + width + 3) as u16, theme.muted));
        for source in text.lines() {
            wrap::lines(vec![run(source, theme.code)], width, mode, |mut line| {
                line.insert(0, run(&gutter, theme.muted));
                self.push_line(Line { runs: line, edge })
            })?;
        }
        if framed {
            self.push(vec![run(
                format!("{prefix}╰{}╯", "─".repeat(width + 2)),
                theme.muted,
            )])?;
        }
        Ok(())
    }
}
fn inlines(content: &[Inline], style: Style, theme: &Theme, link: Option<LinkId>) -> Vec<Run> {
    let mut out = Vec::new();
    for inline in content {
        let (text, style) = match inline.kind() {
            InlineKind::Text(s) => (s.clone(), style),
            InlineKind::Code(s) => (s.clone(), style.patch(theme.code)),
            InlineKind::SoftBreak => (" ".to_owned(), style),
            InlineKind::HardBreak => ("\n".to_owned(), style),
            InlineKind::Emphasis(c) => {
                out.extend(inlines(
                    c,
                    style.add_modifier(Modifier::ITALIC),
                    theme,
                    link,
                ));
                continue;
            }
            InlineKind::Strong(c) => {
                out.extend(inlines(c, style.add_modifier(Modifier::BOLD), theme, link));
                continue;
            }
            InlineKind::Strikethrough(c) => {
                out.extend(inlines(
                    c,
                    style.add_modifier(Modifier::CROSSED_OUT),
                    theme,
                    link,
                ));
                continue;
            }
            InlineKind::Link { id, content } => {
                let children = if content.is_empty() {
                    vec![run("[link]", theme.link)]
                } else {
                    inlines(content, style.patch(theme.link), theme, Some(*id))
                };
                out.extend(children.into_iter().map(|mut r| {
                    r.link = Some(*id);
                    r
                }));
                continue;
            }
            InlineKind::Image { alt, .. } => (
                format!("[image: {}]", plain_text(alt)),
                style.patch(theme.muted),
            ),
        };
        out.push(Run { text, style, link });
    }
    out
}
