use std::ops::Range;

/// An owned, immutable Markdown document and its navigation indexes.
///
/// Construct a document with [`Document::parse`] or
/// [`Document::parse_with_limits`]. Blocks, headings, and links all refer to
/// the same parse, so renderers can share heading IDs and link IDs without
/// rebuilding indexes. Cloning a document performs a deep clone; use
/// [`std::sync::Arc`] when several consumers should share one allocation.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    pub(crate) blocks: Vec<Block>,
    pub(crate) headings: Vec<Heading>,
    pub(crate) links: Vec<Link>,
}

impl Document {
    /// Returns the top-level semantic blocks in source order.
    ///
    /// Blocks nested inside quotations and list items are available through
    /// [`BlockKind::Quote`] and [`ListItem::blocks`].
    pub fn blocks(&self) -> &[Block] {
        &self.blocks
    }
    /// Returns the heading index in source order.
    ///
    /// Each entry has the same ID and source range as its corresponding
    /// [`BlockKind::Heading`].
    pub fn headings(&self) -> &[Heading] {
        &self.headings
    }
    /// Returns links in parse traversal order.
    ///
    /// IDs are contiguous from zero, and every [`InlineKind::Link`] ID indexes
    /// this slice.
    pub fn links(&self) -> &[Link] {
        &self.links
    }
}

/// A semantic block and its range in the original source.
#[derive(Clone, Debug, PartialEq)]
pub struct Block {
    /// Semantic content.
    pub kind: BlockKind,
    /// A half-open UTF-8 byte range in the exact string that was parsed.
    ///
    /// The range can include Markdown delimiters. It must not be applied to a
    /// different revision of the source.
    pub range: Range<usize>,
}

/// Block-level Markdown structure.
#[derive(Clone, Debug, PartialEq)]
pub enum BlockKind {
    /// A paragraph; soft and hard breaks are preserved in its inlines.
    Paragraph(Vec<Inline>),
    /// A heading, whose anchor is also in the document's heading index.
    Heading {
        /// CommonMark heading level in the inclusive range `1..=6`.
        level: u8,
        /// Unique document-local anchor ID generated from the plain label.
        id: String,
        /// Parsed heading label, without its block delimiter.
        content: Vec<Inline>,
    },
    /// A block quotation, potentially containing lists or other quotes.
    Quote(Vec<Block>),
    /// An ordered (`Some(start)`) or unordered (`None`) list.
    List {
        /// First ordinal for an ordered list, or `None` for an unordered list.
        start: Option<u64>,
        /// List entries in source order.
        items: Vec<ListItem>,
    },
    /// A fenced or indented code block. Language is the entire fence info string.
    Code {
        /// Entire fence info string, or an empty string for indented code.
        language: String,
        /// Literal code content without the surrounding fence or indentation.
        text: String,
    },
    /// A table; each row contains cells of inline content.
    Table {
        /// Declared alignment for each table column.
        alignments: Vec<Alignment>,
        /// Header cells in column order.
        header: Vec<Vec<Inline>>,
        /// Body rows, each containing cells in column order.
        rows: Vec<Vec<Vec<Inline>>>,
    },
    /// A thematic break.
    Rule,
    /// Raw HTML or an unsupported block, rendered literally rather than executed.
    Literal(String),
}

/// One list entry, including an optional task checkbox.
#[derive(Clone, Debug, PartialEq)]
pub struct ListItem {
    /// `Some(true)` is a checked task; `None` is an ordinary list entry.
    pub checked: Option<bool>,
    /// Nested blocks owned by this entry.
    pub blocks: Vec<Block>,
}

/// Column alignment declared by the table delimiter row.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Alignment {
    /// No explicit alignment (renderers normally use left alignment).
    #[default]
    None,
    /// Left aligned.
    Left,
    /// Center aligned.
    Center,
    /// Right aligned.
    Right,
}

/// A semantic inline and its range in the original source.
#[derive(Clone, Debug, PartialEq)]
pub struct Inline {
    /// Semantic inline content.
    pub kind: InlineKind,
    /// A half-open UTF-8 byte range in the exact string that was parsed.
    ///
    /// The range can include Markdown delimiters. It must not be applied to a
    /// different revision of the source.
    pub range: Range<usize>,
}

/// Inline Markdown structure. Raw HTML is represented as literal text.
#[derive(Clone, Debug, PartialEq)]
pub enum InlineKind {
    /// Ordinary text or escaped raw HTML.
    Text(String),
    /// Emphasized child inlines.
    Emphasis(Vec<Inline>),
    /// Strong child inlines.
    Strong(Vec<Inline>),
    /// Struck-through child inlines.
    Strikethrough(Vec<Inline>),
    /// Inline code, without source delimiters.
    Code(String),
    /// A navigable link; `id` indexes [`Document::links`].
    Link {
        /// Contiguous document-local index into [`Document::links`].
        id: usize,
        /// Parsed link label.
        content: Vec<Inline>,
    },
    /// An image destination and parsed alternative text; no resource is fetched.
    Image {
        /// Untrusted destination exactly as reported by the parser.
        destination: String,
        /// Optional Markdown title; an absent title is represented by an empty string.
        title: String,
        /// Parsed alternative text.
        alt: Vec<Inline>,
    },
    /// A source newline, normally rendered as a space.
    SoftBreak,
    /// An explicit line break.
    HardBreak,
}

/// Heading metadata suitable for a table of contents and anchor navigation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Heading {
    /// Unique Unicode anchor: lowercase alphanumerics, `_`, `-`, and hyphenated spaces.
    /// Empty slugs become `section`; collisions receive `-1`, `-2`, etc.
    pub id: String,
    /// Heading level, from 1 to 6.
    pub level: u8,
    /// Plain text label, without emphasis delimiters.
    pub text: String,
    /// Half-open UTF-8 byte range in the exact string that was parsed.
    pub range: Range<usize>,
}

/// Link metadata. Destinations are untrusted and must be validated before opening.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// Document-local index, also stored in the inline node.
    pub id: usize,
    /// Original destination, relative to no particular directory.
    pub destination: String,
    /// Optional Markdown title.
    pub title: String,
    /// Plain text label.
    pub text: String,
    /// Half-open UTF-8 byte range in the exact string that was parsed.
    pub range: Range<usize>,
}

/// Allocates readable text from inline content without resource access.
///
/// Styling containers and link destinations are omitted, image alternative
/// text is retained, and soft and hard breaks both become an ASCII space. The
/// result is not passed through [`crate::terminal_text`]; terminal consumers
/// should apply that helper separately when the text is untrusted.
pub fn plain_text(inlines: &[Inline]) -> String {
    let mut out = String::new();
    for inline in inlines {
        match &inline.kind {
            InlineKind::Text(s) | InlineKind::Code(s) => out.push_str(s),
            InlineKind::Emphasis(c)
            | InlineKind::Strong(c)
            | InlineKind::Strikethrough(c)
            | InlineKind::Link { content: c, .. }
            | InlineKind::Image { alt: c, .. } => out.push_str(&plain_text(c)),
            InlineKind::SoftBreak | InlineKind::HardBreak => out.push(' '),
        }
    }
    out
}
