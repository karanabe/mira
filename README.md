# mira

Mira is a local, read-only Markdown viewer for a terminal or browser. Run it in
a repository or any ordinary directory: Git is optional. Both interfaces watch
Markdown and local images, reload changed content without restarting, and tell
you when an update occurred.

The **project and executable are named `mira`**. The Cargo application package
is named `mira-viewer`, because `mira` and `mira-cli` are already taken on
crates.io. The reusable packages are `mira-markdown` and `mira-ratatui`. They
are workspace packages and have not been published or uploaded by this project.

## Start the viewer

Build or run it from this repository:

```console
cargo build --release
./target/release/mira --ui tui
./target/release/mira --ui web
./target/release/mira --ui web --root ./docs --host 127.0.0.1 --port 3000
```

`--root` defaults to the current directory. Mira never searches a parent
directory. `--ui` defaults to `tui`; a noninteractive terminal produces an
error that includes the `mira --ui web` alternative. Web mode binds to
`127.0.0.1` by default and prints the actual access URL. Use `--port 0` to let
the OS select an available port, and `--open` to explicitly open a browser.

Useful options:

```text
--include-ignored          include .gitignore/.ignore matches
--watch native|poll        choose native events or portable polling
--poll-interval <ms>       reconciliation interval, 100–60000
--no-notifications         hide update notices while reload stays active
```

Run `mira --help` for the complete CLI reference.

### Install from source

Rust 1.98 or newer is required. From a checked-out copy of this repository:

```console
cargo install --path crates/mira-viewer --locked
mira --help
```

The project does not currently claim crates.io packages or prebuilt release
artifacts. Automated validation currently runs on Linux; other platforms are
not yet part of the release test matrix.

## Navigation

Both interfaces list `.md` and `.markdown` files, prefer a root `README`, allow
filename filtering, and follow document anchors and relative Markdown links.
Relative paths are resolved from the current document. A link to another file's
anchor opens that document and its heading. External `http`, `https`, and
`mailto` links require an explicit click or Enter action.

Web mode has a closable Files panel, file and in-document text searches in the
top navigation bar, a document table of contents, and a Back button. Enter and
Shift-Enter move between text matches. Document and anchor navigation is
recorded in browser history, so the browser's Back and Forward controls work
too. The URL holds the current file and anchor. During reload it retains the
nearest heading and viewport offset when possible. The Markdown view uses the
available browser width and grows or shrinks with the window. Text search is
limited to the first 1,000 matches in the displayed document.

TUI keys:

| Key | Action |
| --- | --- |
| `j`/`k`, arrows | Scroll a document or select a file |
| `Space`, Page Down/Up | Scroll a page |
| `g`/`G`, Home/End | First/last row |
| `f` | Open Files |
| `/` | Filter filenames |
| Tab / Shift-Tab | Select next/previous link |
| Enter, `l`, Right | Open a file or selected link |
| `b`, `h`, Left, Backspace | Return to the previous document and position |
| `?` | Show help |
| Escape | Close a panel or return to Files; it never exits |
| `q`, `Q`, Ctrl-Q, Ctrl-C | Exit |

If a selected file is deleted, renamed, ignored, or temporarily unreadable,
Mira keeps its path and displays an unavailable state. Choose another document
from Files, or wait: the same path reopens automatically if it returns.

## Markdown support

Mira parses CommonMark with tables, task lists, and strikethrough enabled. The
shared document model retains headings, paragraphs, emphasis, strong text,
strikethrough, inline code, soft and hard breaks, rules, quotations, ordered,
unordered and nested lists, task state, fenced/indented code and fence info,
links, images and alternative text, tables and column alignment.

This is deliberately not advertised as complete GFM support. Raw HTML is shown
as literal text. Incomplete Markdown follows pulldown-cmark's readable literal
fallback. In Web mode, fenced code whose info string begins with `mermaid`
renders as a Mermaid diagram using the bundled Mermaid 11.17.2 renderer. Invalid
diagrams remain visible as source, and processing is limited to 100 diagrams per
document, 50,000 characters and 500 edges per diagram. Mermaid runs in strict
security mode; diagram links and external resources are disabled. TUI mode keeps
Mermaid fences as readable code because it has no browser graphics surface.
Advanced syntax highlighting, math layout, terminal images, mouse navigation
and full-text search are outside the initial release. TUI images appear as
alternative text; Web mode displays supported local raster images.

Heading anchors are shared between HTML and ratatui. Lowercase Unicode letters,
numbers, `_` and `-` are retained, whitespace becomes `-`, and other punctuation
is removed. An empty anchor becomes `section`; duplicates receive `-1`, `-2`,
and so on. Editing a heading can therefore change its anchor.

## Discovery, updates and limits

Mira honors `.gitignore`, `.git/info/exclude` and `.ignore` by default. Pass
`--include-ignored` explicitly to display ignored Markdown. Mira always
excludes `.git`, `target`, `node_modules`, `vendor`, `dist`, `build`, `.venv`
and `venv`, even with `--include-ignored`. External symlinks and all symlinked
files or directories are excluded. Non-UTF-8 filenames are not listed.

Native watching debounces bursts, retries brief replacement-file gaps, hashes
content to suppress duplicate reloads, and periodically reconciles authoritative
filesystem state. If native watching cannot start or later fails, polling
reconciliation continues and the interface shows the problem. `--watch poll`
is available for network filesystems and containers where native notifications
are unreliable. One watcher feeds either UI; browser clients receive the latest
revision through bounded SSE state and resynchronize on every reconnect.
Polling compares metadata on each interval and content-hashes all supported
files every five seconds, so changes converge on coarse-timestamp filesystems.

Limits protect local resources: Markdown is at most 2 MiB, local images at most
16 MiB, a root can expose at most 10,000 supported files, Markdown nesting is at
most 64 containers, parser events at most 200,000, retained terminal rows at
most 100,000, and the parsed-document cache retains four entries.

## Local security boundary

Markdown is untrusted input. Mira escapes raw HTML and does not provide an
unsafe-HTML option. It blocks unsafe and encoded URL schemes, absolute paths,
path traversal and symlinks. Web routes expose only discovered Markdown and
signature-checked PNG, JPEG, GIF, WebP and AVIF files; SVG and arbitrary
repository files are never served. The server does not fetch external URLs.

The browser policy permits the inline styles generated inside Mermaid SVGs, but
blocks external scripts, styles, images and connections. It restricts powerful
browser features and cross-origin reuse, sets framing, MIME-sniffing and
referrer headers, emits no permissive CORS, and rejects unrecognized Host,
cross-site Origin, and non-read-only requests. If you
intentionally bind an explicit non-loopback address, anyone who can reach that
socket can read the allowed Markdown and raster images; Mira has no
authentication or TLS. Use a trusted network or a suitable authenticated
reverse proxy.

## Embed the libraries

| Crate | Public contract | Documentation |
| --- | --- | --- |
| `mira-markdown` | Parses an owned, renderer-independent `Document` synchronously. It performs no I/O and has no Tokio, Web, watcher, CLI, or ratatui dependency. | [Guide and API examples](crates/mira-markdown/README.md) |
| `mira-ratatui` | Accepts Markdown text or an `Arc<Document>`, prepares a display-width-aware layout, exposes heading and link cell positions, and returns a `StatefulWidget`. The caller owns `ViewState`, keys, terminal, event loop, and rendering area. | [Guide and API examples](crates/mira-ratatui/README.md) |

`mira-ratatui` performs no terminal setup, event handling, link opening, file
access, or runtime creation. Both library guides document ownership, resource
limits, coordinate systems, cache behavior, error handling, and embedding
boundaries. Their examples are also the crate-level rustdoc examples.

Run the independent example without a terminal backend:

```console
cargo run -p mira-ratatui --example embedded -- --buffer
```

Run its interactive form with `cargo run -p mira-ratatui --example embedded`.
See
[Architecture](docs/architecture.md) for crate responsibilities and data flow,
and [Foundation decisions](docs/adr/0001-foundations.md) for the Topcoat,
parser and crate-boundary evaluations.

## Development and validation

```console
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features
cargo doc --workspace --all-features --no-deps
cargo check -p mira-markdown
cargo check -p mira-ratatui --lib
cargo run -p mira-ratatui --example scroll_bench --release
```

`tests/terminal.py` is an optional Unix PTY acceptance suite using Python
`pyte`. `tests/browser.py` is an optional real-browser suite using Python
Playwright and Chromium. Neither Python dependency is needed to build, install,
or run Mira. Setup and contribution expectations are in
[CONTRIBUTING.md](CONTRIBUTING.md). Validation results and measured workload are
recorded in [Validation](docs/validation.md). Please report vulnerabilities
through the private process in [SECURITY.md](SECURITY.md).

Mira is licensed under the [MIT license](LICENSE). Web mode bundles Mermaid
11.17.2 under its [MIT license](crates/mira-viewer/assets/vendor/mermaid/LICENSE).
