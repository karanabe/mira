# mira-ratatui

`mira-ratatui` renders Markdown in any caller-owned ratatui area. It accepts an
in-memory string or a parsed `mira-markdown` document, performs Unicode display-
width-aware layout, exposes heading and link positions, and provides a
`StatefulWidget` with caller-owned scroll and selection state.

The crate is deliberately a widget library rather than a terminal application.
It does not initialize a terminal, enable raw mode, enter an alternate screen,
read input, choose keys, open links, access files or networks, change the current
directory, start Tokio, or terminate a process.

## Status and installation

The API is currently version 0.1 and follows Cargo SemVer conventions. Types
from `mira-markdown` and `ratatui-core` appear in the public API and are part of
the compatibility contract.

Within this repository, depend on the workspace package:

```toml
[dependencies]
mira-ratatui = { path = "crates/mira-ratatui" }
```

After a crates.io release, the equivalent version dependency is:

```toml
[dependencies]
mira-ratatui = "0.1"
```

No crates.io release is implied by this documentation. A Git consumer should
pin a commit or tag rather than tracking a moving branch.

The minimum supported Rust version is 1.98. The crate has no Cargo features.
Its normal dependency graph uses `ratatui-core`, not a terminal backend or the
full `ratatui` application crate. The repository's examples use full ratatui as
a development dependency so they can demonstrate a complete host application.

## Render Markdown from memory

[`Markdown`] combines one owned document with one bounded layout cache.
[`Markdown::new`] parses source text once; [`Markdown::prepare`] lays it out for
the requested width and reuses that layout until the document, width, or options
change.

```rust
use mira_ratatui::{Markdown, ViewState};
use ratatui_core::{
    buffer::Buffer,
    layout::Rect,
    widgets::StatefulWidget,
};

let mut markdown = Markdown::new("# Hello\n\n[Next](next.md)")?;
let area = Rect::new(2, 1, 30, 8);
let mut buffer = Buffer::empty(Rect::new(0, 0, 40, 10));
let mut state = ViewState::default();

let layout = markdown.prepare(area.width)?;
layout.widget().render(area, &mut buffer, &mut state);

assert_eq!(layout.width(), 30);
assert_eq!(layout.headings()[0].id, "hello");
# Ok::<(), mira_ratatui::LayoutError>(())
```

Preparation and rendering are synchronous and perform no I/O. `width == 0`
produces an empty layout. At extremely narrow widths, a grapheme that cannot fit
is represented by `�` rather than split across terminal cells.

## Reuse a parsed document

Use [`Markdown::from_document`] when another component owns parsing or when Web
and terminal renderers share the same document:

```rust
use std::sync::Arc;
use mira_markdown::Document;
use mira_ratatui::Markdown;

let document = Arc::new(Document::parse("# Shared\n\nA cached document.")?);
let mut first_view = Markdown::from_document(document.clone());
let mut second_view = Markdown::from_document(document);

assert_eq!(first_view.prepare(40)?.headings()[0].id, "shared");
assert_eq!(second_view.prepare(80)?.headings()[0].id, "shared");
# Ok::<(), mira_ratatui::LayoutError>(())
```

[`Markdown::document`] returns the exact `Arc<Document>` held by the renderer.
[`Markdown::set_document`] replaces it and invalidates the cached layout. This
crate does not retain the original Markdown source and never reparses a supplied
document.

## Own scrolling, selection, and keys

[`ViewState`] belongs to the host application. `scroll` is the zero-based
document row shown at the top of the widget. `selected_link` is an optional ID
from `Markdown::document().links()`; it controls styling only.

```rust
use mira_ratatui::{Markdown, ViewState};

let mut markdown = Markdown::new("[one](one.md) and [two](two.md)")?;
let mut state = ViewState::default();

// The host decides that Down means one row and Tab means the next link.
state.scroll = state.scroll.saturating_add(1);
state.selected_link = Some(0);

let layout = markdown.prepare(20)?;
if let Some(position) = layout.links().iter().find(|position| position.id == 0) {
    state.reveal(position.row, 8);
}
state.clamp(layout, 8);

// Following or opening the destination remains an explicit host action.
assert_eq!(markdown.document().links()[0].destination, "one.md");
# Ok::<(), mira_ratatui::LayoutError>(())
```

[`ViewState::reveal`] moves the viewport only when a row is outside it.
[`ViewState::clamp`] restricts a retained scroll position after a document or
height change. Both accept the content area's height; borders and surrounding
panels remain the host's responsibility.

The widget never emits OSC 8 links or opens a browser. Validate destinations
and require an explicit user action before following them. `mira-markdown`
provides a conservative `classify_target` helper, but filesystem containment
still belongs to the application that owns the files.

## Width, rendering areas, and positions

Call [`Markdown::prepare`] with the width of the exact area passed to
[`MarkdownWidget::render`]. Preparing with a different width is supported, but
the widget clips prepared rows to the render area and does not wrap them again.
On resize, prepare the new width before rendering.

[`Layout::links`] contains one [`LinkPosition`] for each styled run belonging to
a link. Wrapping produces multiple entries, and an emphasis or other style
boundary can produce adjacent entries on the same row. `row` is zero-based in
the complete prepared document; `columns` is a half-open terminal-cell range
relative to the beginning of that row. Widget area offsets and `ViewState::scroll`
are deliberately not baked into positions.

[`Layout::headings`] contains each shared heading ID and its zero-based document
row. IDs come from `mira-markdown`, so HTML and terminal consumers can use one
navigation identity.

[`Layout::plain_lines`] allocates plain `String` values for export, diagnostics,
and tests. Normal rendering should use [`Layout::widget`] to preserve styles and
avoid that allocation.

## Styling and layout policy

[`Options`] contains:

- a [`Theme`] of ratatui-core styles for text, headings, links, code, structural
  prefixes, and selected links;
- [`CodePolicy::Wrap`] or [`CodePolicy::Clip`] for long code lines;
- [`TablePolicy::Auto`] or [`TablePolicy::Stacked`]; and
- a maximum prepared-line budget.

`TablePolicy::Auto` renders aligned columns when the measured table fits and
falls back to labeled stacked cells in narrow areas. Text wrapping measures
Unicode grapheme display width, covering full-width text, combining sequences,
and emoji without using UTF-8 byte length as a terminal width.

```rust
use mira_ratatui::{CodePolicy, Markdown, Options, TablePolicy, Theme};
use ratatui_core::style::{Color, Style};

let mut markdown = Markdown::new("```text\na very long line\n```")?;
markdown.set_options(Options {
    theme: Theme {
        heading: Style::default().fg(Color::Magenta),
        ..Theme::default()
    },
    code: CodePolicy::Clip,
    tables: TablePolicy::Stacked,
    max_lines: 10_000,
});
assert_eq!(markdown.prepare(20)?.width(), 20);
# Ok::<(), mira_ratatui::LayoutError>(())
```

Changing options through [`Markdown::set_options`] invalidates the cache only
when the new value differs. The cache retains exactly one width/options result;
scrolling and link selection do not trigger parsing or layout.

## Limits and errors

[`Markdown::new`] can return [`LayoutError::Parse`] when the source exceeds
`mira-markdown`'s parser limits. Layout can return
[`LayoutError::TooManyLines`] before retaining more than `Options::max_lines`
rows. That option is itself capped at 200,000 rows; its default is 100,000.
`LayoutError::source` preserves the underlying parse error.

No public operation panics for an empty document, zero width, zero height, an
extremely narrow table, a long URL, or a grapheme wider than the content area.
As with any public `Vec`-backed model, allocation failure remains process-level.

## Complete example

The repository includes
[`examples/embedded.rs`](https://github.com/karanabe/mira/blob/main/crates/mira-ratatui/examples/embedded.rs),
a small host that owns its terminal, panels, event loop, key bindings, layout,
and `ViewState`. It needs no file or repository and can render through a Buffer:

```console
cargo run -p mira-ratatui --example embedded -- --buffer
```

The interactive form is `cargo run -p mira-ratatui --example embedded`.

## License

Licensed under the [MIT license](https://github.com/karanabe/mira/blob/main/LICENSE).

[`CodePolicy`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.CodePolicy.html
[`CodePolicy::Clip`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.CodePolicy.html#variant.Clip
[`CodePolicy::Wrap`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.CodePolicy.html#variant.Wrap
[`HeadingPosition`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.HeadingPosition.html
[`Layout::headings`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Layout.html#method.headings
[`Layout::links`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Layout.html#method.links
[`Layout::plain_lines`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Layout.html#method.plain_lines
[`Layout::widget`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Layout.html#method.widget
[`LayoutError`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.LayoutError.html
[`LayoutError::Parse`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.LayoutError.html#variant.Parse
[`LayoutError::TooManyLines`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.LayoutError.html#variant.TooManyLines
[`LinkPosition`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.LinkPosition.html
[`Markdown`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Markdown.html
[`Markdown::document`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Markdown.html#method.document
[`Markdown::from_document`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Markdown.html#method.from_document
[`Markdown::new`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Markdown.html#method.new
[`Markdown::prepare`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Markdown.html#method.prepare
[`Markdown::set_document`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Markdown.html#method.set_document
[`Markdown::set_options`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Markdown.html#method.set_options
[`MarkdownWidget::render`]: https://docs.rs/ratatui-core/0.1.2/ratatui_core/widgets/trait.StatefulWidget.html#tymethod.render
[`Options`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Options.html
[`TablePolicy`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.TablePolicy.html
[`TablePolicy::Auto`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.TablePolicy.html#variant.Auto
[`TablePolicy::Stacked`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/enum.TablePolicy.html#variant.Stacked
[`Theme`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.Theme.html
[`ViewState`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.ViewState.html
[`ViewState::clamp`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.ViewState.html#method.clamp
[`ViewState::reveal`]: https://docs.rs/mira-ratatui/latest/mira_ratatui/struct.ViewState.html#method.reveal
