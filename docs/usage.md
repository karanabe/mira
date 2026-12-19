# Using Mira

See the [quick start](../README.md#try-it) to install and run Mira.

## Files and options

Mira discovers `.md` and `.markdown` files, prefers a root `README`, and honors
`.gitignore` and `.ignore`. Both interfaces follow relative document links and
heading anchors while preserving the current reading position during reloads.

Useful options include:

- `--include-ignored` to show ignored Markdown files
- `--watch poll` when native filesystem notifications are unreliable
- `--no-notifications` to hide notices without disabling automatic reloads

Web mode listens on `127.0.0.1:3000` by default and prints its URL. Use
`--port 0` to select an available port.

Run `mira --help` for every option and accepted value.

## Terminal navigation and search

`h/j/k/l` and arrow keys move the cursor over rendered Markdown; `w/b/e` and
`W/B/E` move by words; `0`, `^`, and `$` move within a row. Use `gg` / `G` for
the first / last row, counts such as `12j` or `12G`, `Ctrl-D/U` for half pages,
and `Ctrl-F/B` or PageDown/PageUp for pages. `H/M/L` select the top, middle, or
bottom visible row; `zz/zt/zb` reposition the viewport around the cursor.

Space is the leader key in Normal mode. Press the following keys in sequence
(not simultaneously); a hint appears while a leader sequence is pending, and
Esc cancels it. Use PageDown or `Ctrl-F` to page down.

| Keys | Action |
| --- | --- |
| `Space f f` | Find a Markdown file by relative path |
| `Space f g` | Search text across all discovered Markdown documents |
| `Space n` or `Ctrl-N` | Toggle the directory list |
| `/` or `?` | Search the current document forward or backward |
| `n` / `N` | Next / previous match in the current document |

The filename picker uses case-insensitive substring matching. Both pickers
start in input mode: type a query, select with arrows or `Ctrl-j/k` (also
`Ctrl-n/p`), and press Enter to open the selection. Esc switches to Normal
mode, where `j/k`, `gg/G`, and counts move through results; `i` resumes typing
and another Esc closes the picker. Backspace deletes a character and `Ctrl-U`
clears the query. Space, `/`, `?`, `q`, and `j` are literal while typing.

Workspace text search covers **rendered Markdown text**, including diagram
labels, using the same literal smart-case matching as document search.
Lowercase queries ignore case; queries with uppercase letters match case
exactly. Results show a relative path, a rendered row number (not a source
line number), and surrounding text; wide terminals also show a preview pane.
Enter opens the selected occurrence, highlights the query, and enables `n/N`
within that document. Searches run in the background after a brief typing
pause; editing the query or closing the picker cancels the previous request.
Resize and repository updates refresh the results. At most 2,000 matches are
retained, with an explicit limit indicator; unreadable documents and documents
exceeding rendering limits are counted as skipped. Discovery, ignore settings,
symlink restrictions, and file-size limits apply to both pickers.

The directory list shows folders containing discovered Markdown files and
opens with the current file selected. Use `j/k` or counted motions to select,
`l` / Right to expand or open, `h` / Left to collapse or move to the parent,
and Enter to toggle a folder or open a file. `Space n` / `Ctrl-N` closes the
list when already open. Empty or ignored-only folders are not shown.

`/` and `?` remain local to the current document and never launch workspace
search. Press Enter to search, or Esc to cancel without changing the previous
query. Matches are highlighted, including across wrapped text rows; `n/N`
wrap at the ends and accept counts. Empty Enter repeats the previous query.
Tab / Shift-Tab select links, Enter opens the selected link, and Backspace /
`Ctrl-O` returns to the previous document and reading position.

`F1` opens help, Esc closes panels, and `q` quits outside input prompts.
`Ctrl-C` and `Ctrl-Q` always quit. With file commands behind the leader,
`f/F/t/T` perform Vim character find/till motions, `;/,` repeat/reverse
them, and `Ctrl-P` moves up in the document.

## Markdown support

Mira supports CommonMark plus tables, task lists, and strikethrough. Raw HTML
is displayed as text. Web mode displays supported local raster images and
renders fenced `mermaid` blocks; the TUI displays image alternative text and
ASCII Mermaid diagrams. The bundled Mermaid 11.17.2 distribution retains its
upstream [MIT license](../crates/mira-viewer/assets/vendor/mermaid/LICENSE).

The terminal centers the document in wide windows and reduces the margins in
narrow ones. The status line shows the current row and total rendered rows.
Headings use an underline or a level marker, and wrapped list items line up
under their first word. Long table cells wrap within columns. When there
is too little room, each row becomes a list of labeled values.

In the browser, code blocks show the language given in the opening fence.
Wide code blocks and tables scroll horizontally within the document. Use
Tab to focus a scrollable block and the arrow keys to move within it.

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
See the [renderer documentation](../crates/markdown-ratatui/README.md#mermaid-fences)
for layout limits and theme customization.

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
