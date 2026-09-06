use crate::model::*;
use pulldown_cmark::{CodeBlockKind, Event, Options, Parser, Tag};
use std::{collections::HashSet, fmt, ops::Range};

/// Resource bounds checked while parsing a document.
///
/// All limits are inclusive: a source whose byte length equals `max_bytes` is
/// accepted, as is a parser stream with exactly `max_events` events. A zero
/// value rejects any input that consumes that resource. The effective depth is
/// always capped at 128, even when [`Limits::max_depth`] is larger.
#[derive(Clone, Copy, Debug)]
pub struct Limits {
    /// Maximum UTF-8 source bytes; defaults to 2 MiB.
    pub max_bytes: usize,
    /// Maximum container depth; defaults to 64, with a hard ceiling of 128.
    pub max_depth: usize,
    /// Maximum parser events; defaults to 200,000.
    pub max_events: usize,
}
impl Default for Limits {
    fn default() -> Self {
        Self {
            max_bytes: 2 * 1024 * 1024,
            max_depth: 64,
            max_events: 200_000,
        }
    }
}
/// Resource exhaustion, rather than incomplete Markdown syntax, makes parsing fail.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ParseError {
    /// Source exceeded the configured byte limit.
    TooLarge {
        /// Actual UTF-8 byte length of the source.
        bytes: usize,
        /// Configured byte limit.
        limit: usize,
    },
    /// Nested containers exceeded the effective depth limit.
    TooDeep {
        /// Effective nesting limit, including the hard cap of 128.
        limit: usize,
    },
    /// Too many parser events for the configured budget.
    TooComplex {
        /// Configured parser-event limit.
        limit: usize,
    },
}
impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge { bytes, limit } => {
                write!(f, "document is {bytes} bytes; limit is {limit}")
            }
            Self::TooDeep { limit } => write!(f, "document nesting exceeds {limit}"),
            Self::TooComplex { limit } => write!(f, "document exceeds {limit} parser events"),
        }
    }
}
impl std::error::Error for ParseError {}

struct Node<'a> {
    event: Event<'a>,
    range: Range<usize>,
    children: Vec<Node<'a>>,
}
struct Builder {
    document: Document,
    anchors: HashSet<String>,
}

impl Document {
    /// Parses CommonMark with tables, task lists, and strikethrough enabled.
    ///
    /// Parsing is synchronous, performs no I/O, and returns an owned document
    /// that does not borrow `source`. Incomplete syntax follows
    /// pulldown-cmark's literal fallback rules.
    ///
    /// # Errors
    /// Returns [`ParseError`] if the default resource limits are exceeded.
    pub fn parse(source: &str) -> Result<Self, ParseError> {
        Self::parse_with_limits(source, Limits::default())
    }
    /// Parses with caller-supplied resource bounds.
    ///
    /// The same Markdown extensions and ownership rules as [`Document::parse`]
    /// apply. Depth is always capped at 128. See [`Limits`] for boundary
    /// semantics.
    ///
    /// # Errors
    /// Returns [`ParseError`] when any bound is exceeded.
    pub fn parse_with_limits(source: &str, limits: Limits) -> Result<Self, ParseError> {
        if source.len() > limits.max_bytes {
            return Err(ParseError::TooLarge {
                bytes: source.len(),
                limit: limits.max_bytes,
            });
        }
        let options =
            Options::ENABLE_TABLES | Options::ENABLE_TASKLISTS | Options::ENABLE_STRIKETHROUGH;
        let mut stack: Vec<Node<'_>> = Vec::new();
        let mut nodes = Vec::new();
        for (count, (event, range)) in Parser::new_ext(source, options)
            .into_offset_iter()
            .enumerate()
        {
            if count >= limits.max_events {
                return Err(ParseError::TooComplex {
                    limit: limits.max_events,
                });
            }
            if matches!(event, Event::Start(_)) {
                if stack.len() >= limits.max_depth.min(128) {
                    return Err(ParseError::TooDeep {
                        limit: limits.max_depth.min(128),
                    });
                }
                stack.push(Node {
                    event,
                    range,
                    children: Vec::new(),
                });
                continue;
            }
            let node = if matches!(event, Event::End(_)) {
                let mut node = stack.pop().expect("parser start/end events are balanced");
                node.range.end = node.range.end.max(range.end);
                node
            } else {
                Node {
                    event,
                    range,
                    children: Vec::new(),
                }
            };
            if let Some(parent) = stack.last_mut() {
                parent.children.push(node);
            } else {
                nodes.push(node);
            }
        }
        let mut builder = Builder {
            document: Document {
                blocks: Vec::new(),
                headings: Vec::new(),
                links: Vec::new(),
            },
            anchors: HashSet::new(),
        };
        builder.document.blocks = builder.blocks(&nodes);
        Ok(builder.document)
    }
}

impl Builder {
    fn blocks(&mut self, nodes: &[Node<'_>]) -> Vec<Block> {
        let mut out = Vec::new();
        let mut pending = Vec::new();
        for node in nodes {
            let kind = match &node.event {
                Event::Start(Tag::Paragraph) => {
                    Some(BlockKind::Paragraph(self.inlines(&node.children)))
                }
                Event::Start(Tag::Heading { level, .. }) => {
                    let content = self.inlines(&node.children);
                    let text = plain_text(&content);
                    let slug = slug(&text);
                    let mut id = slug.clone();
                    let mut suffix = 0;
                    while !self.anchors.insert(id.clone()) {
                        suffix += 1;
                        id = format!("{slug}-{suffix}");
                    }
                    self.document.headings.push(Heading {
                        id: id.clone(),
                        level: *level as u8,
                        text,
                        range: node.range.clone(),
                    });
                    Some(BlockKind::Heading {
                        level: *level as u8,
                        id,
                        content,
                    })
                }
                Event::Start(Tag::BlockQuote(_)) => {
                    Some(BlockKind::Quote(self.blocks(&node.children)))
                }
                Event::Start(Tag::List(start)) => Some(BlockKind::List {
                    start: *start,
                    items: node
                        .children
                        .iter()
                        .map(|item| ListItem {
                            checked: task_marker(item),
                            blocks: self.blocks(&item.children),
                        })
                        .collect(),
                }),
                Event::Start(Tag::CodeBlock(kind)) => Some(BlockKind::Code {
                    language: match kind {
                        CodeBlockKind::Fenced(s) => s.to_string(),
                        CodeBlockKind::Indented => String::new(),
                    },
                    text: literal(node),
                }),
                Event::Start(Tag::HtmlBlock) => Some(BlockKind::Literal(literal(node))),
                Event::Start(Tag::Table(align)) => {
                    let mut header = Vec::new();
                    let mut rows = Vec::new();
                    for row in &node.children {
                        let cells = row
                            .children
                            .iter()
                            .map(|cell| self.inlines(&cell.children))
                            .collect();
                        if matches!(row.event, Event::Start(Tag::TableHead)) {
                            header = cells;
                        } else {
                            rows.push(cells);
                        }
                    }
                    Some(BlockKind::Table {
                        alignments: align
                            .iter()
                            .map(|a| match a {
                                pulldown_cmark::Alignment::None => Alignment::None,
                                pulldown_cmark::Alignment::Left => Alignment::Left,
                                pulldown_cmark::Alignment::Center => Alignment::Center,
                                pulldown_cmark::Alignment::Right => Alignment::Right,
                            })
                            .collect(),
                        header,
                        rows,
                    })
                }
                Event::Rule => Some(BlockKind::Rule),
                _ => None,
            };
            if let Some(kind) = kind {
                flush(&mut pending, &mut out);
                out.push(Block {
                    kind,
                    range: node.range.clone(),
                });
            } else {
                pending.extend(self.inlines(std::slice::from_ref(node)));
            }
        }
        flush(&mut pending, &mut out);
        out
    }
    fn inlines(&mut self, nodes: &[Node<'_>]) -> Vec<Inline> {
        nodes
            .iter()
            .filter_map(|node| {
                let kind = match &node.event {
                    Event::Text(s) | Event::Html(s) | Event::InlineHtml(s) => {
                        InlineKind::Text(s.to_string())
                    }
                    Event::Code(s) => InlineKind::Code(s.to_string()),
                    Event::SoftBreak => InlineKind::SoftBreak,
                    Event::HardBreak => InlineKind::HardBreak,
                    Event::Start(Tag::Emphasis) => {
                        InlineKind::Emphasis(self.inlines(&node.children))
                    }
                    Event::Start(Tag::Strong) => InlineKind::Strong(self.inlines(&node.children)),
                    Event::Start(Tag::Strikethrough) => {
                        InlineKind::Strikethrough(self.inlines(&node.children))
                    }
                    Event::Start(Tag::Link {
                        dest_url, title, ..
                    }) => {
                        let content = self.inlines(&node.children);
                        let id = self.document.links.len();
                        self.document.links.push(Link {
                            id,
                            destination: dest_url.to_string(),
                            title: title.to_string(),
                            text: plain_text(&content),
                            range: node.range.clone(),
                        });
                        InlineKind::Link { id, content }
                    }
                    Event::Start(Tag::Image {
                        dest_url, title, ..
                    }) => InlineKind::Image {
                        destination: dest_url.to_string(),
                        title: title.to_string(),
                        alt: self.inlines(&node.children),
                    },
                    Event::TaskListMarker(_) => return None,
                    // Extensions not enabled above stay literal in the parser. Retain
                    // content if a future parser introduces another event/container.
                    _ => InlineKind::Text(literal(node)),
                };
                Some(Inline {
                    kind,
                    range: node.range.clone(),
                })
            })
            .collect()
    }
}
fn flush(pending: &mut Vec<Inline>, blocks: &mut Vec<Block>) {
    if let (Some(first), Some(last)) = (pending.first(), pending.last()) {
        let range = first.range.start..last.range.end;
        blocks.push(Block {
            kind: BlockKind::Paragraph(std::mem::take(pending)),
            range,
        });
    }
}
fn literal(node: &Node<'_>) -> String {
    match &node.event {
        Event::Text(s)
        | Event::Code(s)
        | Event::Html(s)
        | Event::InlineHtml(s)
        | Event::InlineMath(s)
        | Event::DisplayMath(s)
        | Event::FootnoteReference(s) => s.to_string(),
        Event::SoftBreak | Event::HardBreak => "\n".to_owned(),
        _ => node.children.iter().map(literal).collect(),
    }
}
fn task_marker(node: &Node<'_>) -> Option<bool> {
    // A nested task belongs to its own item, never to its parent.
    for child in &node.children {
        match child.event {
            Event::TaskListMarker(checked) => return Some(checked),
            Event::Start(Tag::Paragraph) => {
                if let Some(checked) = task_marker(child) {
                    return Some(checked);
                }
            }
            _ => {}
        }
    }
    None
}
fn slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.to_lowercase().chars() {
        if c.is_alphanumeric() || c == '-' || c == '_' {
            out.push(c);
        } else if c.is_whitespace() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let out = out.trim_matches('-');
    if out.is_empty() {
        "section".to_owned()
    } else {
        out.to_owned()
    }
}
