# mira-markdown

`mira-markdown` parses Markdown into an owned semantic document that is
independent of HTML, ratatui, files, and async runtimes. It is the shared model
used by the [mira](https://github.com/karanabe/mira) Web and terminal renderers,
and is also intended for other viewers, indexes, outline tools, and renderers.

The crate uses `pulldown-cmark` as its parsing engine. It adds a stable
application-facing model, owned strings, source ranges, a heading index with
shared anchor IDs, a link index, explicit resource limits, and small
side-effect-free helpers for untrusted destinations and terminal text.

## Status and installation

The API is currently version 0.1 and follows Cargo SemVer conventions. The
public model enums are exhaustive; adding a new variant before 1.0 may require
caller changes.

Within this repository, depend on the workspace package:

```toml
[dependencies]
mira-markdown = { path = "crates/mira-markdown" }
```

After a crates.io release, the equivalent version dependency is:

```toml
[dependencies]
mira-markdown = "0.1"
```

No crates.io release is implied by this documentation. A Git consumer should
pin a commit or tag rather than tracking a moving branch.

The minimum supported Rust version is 1.98. The crate has no Cargo features and
performs no I/O. Its normal dependencies do not include Tokio, a Web framework,
a filesystem watcher, ratatui, `anyhow`, or a direct `thiserror` dependency.

## Parse a document

[`Document::parse`] uses the default [`Limits`] and returns an immutable,
self-contained [`Document`]:

```rust
use mira_markdown::{BlockKind, Document, plain_text};

let source = "# Guide\n\nRead the [introduction](intro.md#start).";
let document = Document::parse(source)?;

assert_eq!(document.headings()[0].id, "guide");
assert_eq!(document.links()[0].destination, "intro.md#start");

let BlockKind::Paragraph(content) = &document.blocks()[1].kind else {
    unreachable!("the example contains a paragraph");
};
assert_eq!(plain_text(content), "Read the introduction.");
# Ok::<(), mira_markdown::ParseError>(())
```

All model strings are owned. The document does not borrow `source`, so it can
be moved into a cache or `Arc<Document>` and used after the source buffer is
dropped. The types contain no interior mutability; sharing and synchronization
policy belong to the caller.

Parsing is synchronous. For large inputs in an async application, call it from
that application's blocking-work boundary instead of on an executor worker.

## Model and indexes

The model preserves semantic structure instead of renderer output:

- [`Document`] owns top-level [`Block`] values plus heading and link indexes.
- [`BlockKind`] represents paragraphs, headings, quotations, lists, code,
  tables, thematic rules, and safe literal fallback content.
- [`InlineKind`] represents text, emphasis, strong and struck text, code, links,
  images, and soft or hard breaks.
- [`Heading`] and [`Link`] provide renderer-independent navigation metadata.
- [`Alignment`] records table delimiter-row alignment.

Every [`Block`], [`Inline`], [`Heading`], and [`Link`] has a half-open UTF-8 byte
range into the exact input passed to the parser. A range is valid only for that
input revision; do not apply it to a subsequently edited string. Ranges may
include Markdown delimiters. Use them for diagnostics or source navigation,
and use model fields for rendered content.

Link IDs are contiguous indexes into [`Document::links`]. An
[`InlineKind::Link`] stores the same ID. Heading IDs appear both in
[`Document::headings`] and the corresponding [`BlockKind::Heading`], allowing
independent renderers to agree on anchors without duplicating slug logic.

## Heading IDs

Heading IDs follow one deterministic Unicode-aware rule:

1. Convert the heading's plain text to lowercase.
2. Keep Unicode alphanumeric characters, `_`, and `-`.
3. Replace a run of whitespace with one `-`; discard other punctuation.
4. Trim surrounding `-`; use `section` if nothing remains.
5. Append `-1`, `-2`, and so on until the ID is unique in the document.

For example, two headings named `日本語` become `日本語` and `日本語-1`.
IDs are stable across renderers for one parsed document, but editing headings
or their order can change them.

## Supported Markdown

Parsing follows CommonMark with the pulldown-cmark table, task-list, and
strikethrough extensions enabled. The model covers:

- headings, paragraphs, emphasis, strong text, strikethrough, and inline code;
- soft and hard breaks, thematic rules, and block quotations;
- ordered, unordered, nested, and task lists;
- fenced and indented code blocks, including the fence info string;
- links, images, titles, and image alternative text; and
- tables and column alignment.

This crate does not claim complete GitHub Flavored Markdown compatibility.
Extensions not enabled above follow pulldown-cmark's literal interpretation.
Incomplete constructs, such as an unclosed emphasis marker, are normally
retained as readable text rather than treated as fatal errors.

Raw HTML is represented as text or [`BlockKind::Literal`]. The crate does not
execute or sanitize HTML into an allowlist: renderers must escape these strings
as ordinary text. Images are model data only; parsing never reads or fetches a
resource.

## Resource limits and errors

The default [`Limits`] accept at most 2 MiB of UTF-8 input, 64 nested parser
containers, and 200,000 parser events. [`Document::parse_with_limits`] lets an
embedding application choose lower bounds. The implementation always caps
nesting at 128 even if a larger value is requested.

```rust
use mira_markdown::{Document, Limits, ParseError};

let limits = Limits {
    max_bytes: 16,
    max_depth: 8,
    max_events: 32,
};
let error = Document::parse_with_limits("This input is longer than sixteen bytes", limits)
    .expect_err("the byte budget is intentionally small");
assert!(matches!(error, ParseError::TooLarge { .. }));
```

Ordinary Markdown syntax errors are not represented by [`ParseError`]. Its
variants report resource-budget exhaustion so callers can distinguish size,
nesting, and event-count failures. It implements `std::error::Error` without
erasing a source error.

## Untrusted links and terminal strings

Markdown destinations remain untrusted. [`classify_target`] provides a small
scheme policy:

```rust
use mira_markdown::{TargetKind, classify_target};

assert_eq!(classify_target("guide.md#start"), TargetKind::Local);
assert_eq!(classify_target("https://example.com"), TargetKind::External);
assert_eq!(classify_target("javascript:alert(1)"), TargetKind::Blocked);
```

`External` means an explicit `http`, `https`, or `mailto` scheme. It is not a
request to open or fetch the URL. `Local` means no prohibited scheme or absolute
prefix was found; it does not prove filesystem containment. The embedding
application must decode and normalize the path once, reject traversal and
symlinks as appropriate, and perform any external navigation only after an
explicit user action.

[`terminal_text`] removes control characters, preserves line feeds, and expands
tabs to four spaces. It is suitable before writing untrusted model strings into
a terminal renderer, but it does not perform line wrapping or shell escaping.

## License

Licensed under the [MIT license](https://github.com/karanabe/mira/blob/main/LICENSE).

[`Alignment`]: https://docs.rs/mira-markdown/latest/mira_markdown/enum.Alignment.html
[`Block`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Block.html
[`BlockKind`]: https://docs.rs/mira-markdown/latest/mira_markdown/enum.BlockKind.html
[`Document`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Document.html
[`Document::headings`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Document.html#method.headings
[`Document::links`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Document.html#method.links
[`Document::parse`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Document.html#method.parse
[`Document::parse_with_limits`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Document.html#method.parse_with_limits
[`Heading`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Heading.html
[`Inline`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Inline.html
[`InlineKind`]: https://docs.rs/mira-markdown/latest/mira_markdown/enum.InlineKind.html
[`InlineKind::Link`]: https://docs.rs/mira-markdown/latest/mira_markdown/enum.InlineKind.html#variant.Link
[`Limits`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Limits.html
[`Link`]: https://docs.rs/mira-markdown/latest/mira_markdown/struct.Link.html
[`ParseError`]: https://docs.rs/mira-markdown/latest/mira_markdown/enum.ParseError.html
[`TargetKind`]: https://docs.rs/mira-markdown/latest/mira_markdown/enum.TargetKind.html
[`classify_target`]: https://docs.rs/mira-markdown/latest/mira_markdown/fn.classify_target.html
[`plain_text`]: https://docs.rs/mira-markdown/latest/mira_markdown/fn.plain_text.html
[`terminal_text`]: https://docs.rs/mira-markdown/latest/mira_markdown/fn.terminal_text.html
