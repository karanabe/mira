# Foundations: Topcoat, Markdown and crate boundaries

Status: accepted, 2026-09-05.

## Web framework

Use **Topcoat 0.7.0**, pinned exactly because its public API is evolving. The
published crate's bundled `docs/router.md`, `docs/content/sse.md`, `docs/app_context.md`
and `src/serve.rs` were inspected, together with the
[official repository](https://github.com/tokio-rs/topcoat).

A separate disposable Cargo probe was compiled and launched as a standalone binary
with a directory argument. HTTP checks verified a Markdown file rendered as HTML,
a CSS route, an open SSE stream receiving a second event after a file write,
updated HTML on the subsequent request, and SIGTERM shutdown with exit code 0.
The browser-side EventSource/fetch integration is exercised by the application's
end-to-end checks. Framework development hot reload was not used.

The required APIs work without a fork or compatibility layer: explicit router
registration, typed app context, `Sse`, `serve_until`, and an application-owned TCP
listener. Only `serve` and `sse` facade features are enabled. App CSS/JS/HTML are
embedded with `include_str!` and served by fixed routes, avoiding asset bundling,
Node, a development server, runtime downloads or distribution sidecar files.
Topcoat's optional reactive runtime, fonts, icons and Tailwind are unnecessary.
There is no demonstrated obstacle justifying an axum implementation.

## Parsing and terminal rendering

Use [pulldown-cmark 0.13.4](https://docs.rs/pulldown-cmark/0.13.4/pulldown_cmark/)
with its default features disabled. Its offset iterator supplies source ranges;
CommonMark plus tables, tasks and strikethrough are enabled explicitly. Incomplete
syntax falls back according to the parser. This is not full GFM compatibility.

[tui-markdown 0.3.9](https://docs.rs/tui-markdown/0.3.9/tui_markdown/) already supports
styles, image text fallback, Unicode-aware tables and optional syntax highlighting.
It returns ratatui Text directly. Mira needs an output-independent owned document,
shared heading/link identities and cell positions after width-dependent wrapping.
Those are the responsibilities of our two libraries; we reuse the parser rather
than creating a Markdown syntax engine or re-exporting an existing renderer.

## Boundaries and errors

- `mira-markdown`: synchronous, owned semantic model, parse limits, shared anchors,
  links, source ranges and side-effect-free destination/control-character policy.
- `mira-ratatui`: synchronous layout, navigation positions, styles, widget and one
  bounded layout cache; depends on `ratatui-core`, with no required backend.
- `mira-viewer`: package for the **mira** project, producing the **mira** binary.
  Owns CLI, filesystem, updates, navigation and both UI adapters. The HTML renderer
  is an internal module accepting Document, independent of framework types.

The existing crates.io names `mira` and `mira-cli` are not used as package names.
Registry checks on 2026-09-06 found no `mira-viewer`, `mira-markdown`, or
`mira-ratatui` package, but no package has been published or name reserved.
Workspace path dependencies permit immediate embedding; publication requires
separately verifying registry ownership again.

Merging the Markdown and terminal libraries would either pull terminal types into
Web parsing or require features to recover the same separation. Three crates keep
that contract explicit without splitting watcher/config/event modules into crates.
A separate HTML crate is unnecessary for this release's public embedding contract.

Errors are responsibility-specific enums with manual Display/Error/From, preserving
sources. Framework error conversion is confined to HTTP adapters. No authored code
or direct dependency uses anyhow/thiserror; transitive occurrences are documented
in the validation report. Libraries never construct a Tokio runtime or do I/O.
