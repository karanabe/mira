# Mira

Mira is a local, read-only Markdown viewer for your terminal or browser. Run it
in any repository or directory; Git is optional. Mira watches the selected root
and reloads changed documents automatically.

## Install and run

Mira requires Rust 1.98 or newer. Install the `mira` executable from this
checkout:

```console
cargo install --path crates/mira-viewer --locked
```

Start the TUI in the current directory:

```console
mira
```

Open another directory with `--root`:

```console
mira --root /path/to/notes
```

Press `f` to choose a file, `j` / `k` to move, `Enter` to open, `?` for help,
and `q` to quit.

Start the browser interface and open it automatically:

```console
mira --ui web --open
```

Web mode listens on `127.0.0.1:3000` by default and prints its URL. Use
`--port 0` to select an available port.

## Everyday use

Mira discovers `.md` and `.markdown` files, prefers a root `README`, and honors
`.gitignore` and `.ignore`. Both interfaces follow relative document links and
heading anchors while preserving the current reading position during reloads.

Useful options include:

- `--include-ignored` to show ignored Markdown files
- `--watch poll` when native filesystem notifications are unreliable
- `--no-notifications` to hide notices without disabling automatic reloads

Run `mira --help` for every option and accepted value.

## Markdown support

Mira supports CommonMark plus tables, task lists, and strikethrough. Raw HTML
is displayed as text. Web mode displays supported local raster images and
renders fenced `mermaid` blocks; the TUI displays image alternative text and
ASCII Mermaid diagrams. The bundled Mermaid 11.17.2 distribution retains its
upstream
<a href="crates/mira-viewer/assets/vendor/mermaid/LICENSE">MIT license</a>.

Terminal diagrams support `graph` / `flowchart`, `sequenceDiagram`, and flat
`stateDiagram` / `stateDiagram-v2` diagrams. Flowcharts and states show labeled
boxes connected by ASCII arrows, one connection per strip; repeated node IDs
identify branches and cycles. Direction, edge labels, chains, isolated nodes,
and Unicode labels are retained; node shapes normalize to boxes and color
styles are ignored. Sequence diagrams show participants and lifelines with
ordered messages, notes, and activation annotations; narrow terminals use
one message per strip. Wide labels wrap inside boxes without breaking arrows.
Sequence `alt` / multiple `else` / `end` branches, `opt`, and `loop` blocks
render as labeled ASCII frames, including nested blocks. Diagram text and
lines use magenta, distinct from ordinary code blocks' yellow.

Unsupported syntax (including other diagram types, subgraphs, nested states,
and other sequence control blocks), malformed diagrams, resource limits, or
insufficient width for the diagram and its frames show a reason and the
original Mermaid source.
Conversion is local to `markdown-ratatui`'s private `mermaid` module and runs
without JavaScript, subprocesses, or network access.

Web diagrams use a subtle celestial palette that follows light and dark mode,
preserving the source's node shapes and connections. Wide diagrams retain their
text size and scroll horizontally. Click a diagram or its **Expand** button to
open a larger viewer. Use **+** / **−** to zoom, **100%** (or `0`) for actual size,
and **Fit** to see the whole diagram. Scroll to explore, then press `Escape` or
**Close diagram** to return to the document. Reloading or changing documents
closes the viewer so the refreshed diagram is shown in the document.

## Local security boundary

Markdown and filenames are treated as untrusted input. Reads stay inside the
selected root, symlinks and unsafe link targets are rejected, raw HTML is not
executed, and Web mode serves only discovered Markdown and signature-checked
raster images.

Web mode has no authentication or TLS. Bind a non-loopback address only on a
trusted network or behind an authenticated TLS reverse proxy.

## Reusable libraries

- [`markdown-model`](crates/markdown-model/README.md) provides an owned,
  renderer-independent Markdown document model.
- [`markdown-ratatui`](crates/markdown-ratatui/README.md) provides
  display-width-aware terminal layout and a caller-owned stateful widget.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for development and test instructions.

### License

<sup>
Licensed under either of <a href="LICENSE-APACHE">Apache License, Version 2.0</a> or <a href="LICENSE-MIT">MIT license</a> at your option.
</sup>

<br>

<sub>
Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall
be dual licensed as above, without any additional terms or conditions.
</sub>
