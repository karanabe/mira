#![doc = include_str!("../README.md")]
#![deny(missing_docs)]

mod model;
mod parse;
mod safety;

pub use model::{
    Alignment, Block, BlockKind, Document, Heading, Inline, InlineKind, Link, ListItem, plain_text,
};
pub use parse::{Limits, ParseError};
pub use safety::{TargetKind, classify_target, terminal_text};
