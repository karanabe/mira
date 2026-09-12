#![doc = include_str!("../README.md")]
#![deny(missing_docs)]

mod model;
mod parse;

pub use model::{
    Alignment, Block, BlockKind, CodeBlockKind, Document, Heading, HeadingId, HeadingLevel, Inline,
    InlineKind, Link, LinkDestination, LinkId, ListItem, ListKind, SourceSpan, Table, TableCell,
    TableRow, TaskState, plain_text,
};
pub use parse::{ParseError, ParseLimits};
