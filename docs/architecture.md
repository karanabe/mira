# Architecture

Mira separates the reusable semantic and terminal-rendering contracts from the
application's asynchronous I/O. Cargo and Rust privacy enforce the direction.

```mermaid
flowchart LR
    Source[Markdown string] --> MD[mira-markdown]
    MD --> Document[Owned Document]
    Document --> MR[mira-ratatui]
    Document --> HTML[Framework-independent HTML module]
    MR --> TUI[TUI adapter]
    HTML --> Web[Topcoat Web adapter]
    FS[Capability-scoped root] --> Repository[Repository owner]
    Watch[One watcher] --> Repository
    Repository --> Document
    Repository --> TUI
    Repository --> SSE[Bounded revision channel]
    SSE --> Web
```

## Crate responsibilities

[`mira-markdown`](../crates/mira-markdown/README.md) owns the meaning of parsed
content: `Document`, blocks, inlines, heading IDs, links, original source ranges,
parse budgets, URL classification and terminal-control filtering. It adapts
pulldown-cmark but does not expose the parser's event or tag types. The model
owns all strings so callers can cache and share it independently of an input
buffer, path or current directory.

[`mira-ratatui`](../crates/mira-ratatui/README.md) owns terminal cell layout. It
measures grapheme display width, wraps once, falls back to stacked tables when
needed, clips or wraps code by policy, records heading rows and half-open link
cell ranges, and renders those prepared rows directly to `Buffer`. A `Markdown`
value holds one layout, so a document, width or options change invalidates it
while ordinary scroll and link selection reuse it. The public `ViewState`
remains caller-owned. Its normal dependency graph contains `mira-markdown`,
`ratatui-core` and Unicode utilities; the complete `ratatui` backend is only a
dev dependency for examples/tests.

`mira-viewer` is the application package and builds the `mira` executable. Its
filesystem, repository, watcher, TUI, Web and HTML modules share one lifecycle,
configuration and release boundary, so splitting each into another crate would
add no independent public contract. The private HTML renderer accepts only a
`Document`, path and revision and has no Topcoat types.

## Filesystem and navigation

`Root` discovers files with ignore rules. Ignored files have no filename-based
exceptions and are discovered only when the caller explicitly enables
`--include-ignored`. Reads are enforced separately using a capability-scoped
directory handle. Each path component must be normal and not a symlink. Only
Markdown and supported image extensions pass; image signatures must match
their content type. Limits are checked before allocating the full resource.
Relative Markdown destinations are decoded once and normalized from the
current document; escaping the root is rejected before access.

`Repository` exclusively owns discovered metadata, content digests and the
four-entry parsed-document cache. All access passes through one mutex and
`spawn_blocking`, so filesystem and parse work never blocks the Tokio executor
and older async operations cannot commit after a newer version. A selected path
is a UI concern: deletion retains the path as unavailable instead of silently
selecting an unrelated document.

The Web client replaces the initial browser-history entry, pushes user-driven
document and anchor navigation, and does not add entries for automatic reloads.
`popstate` restores the selected path and remembered scroll position. File
search filters the current repository snapshot locally. Text search marks at
most 1,000 matches in the rendered, escaped HTML fragment and is reapplied after
a document reload without changing the parsed document or repository cache.
The HTML adapter marks `mermaid` code fences without interpreting their source;
the Web client renders at most 100 of them through the bundled Mermaid 11.17.2
library after each load. Mermaid's strict mode, per-diagram text/edge limits and
the response CSP preserve the untrusted-input and no-external-egress boundary.
Rendering failures retain the escaped source. The TUI intentionally keeps the
same fence as a code block.

## Update sequence

```mermaid
sequenceDiagram
    participant OS as Native watcher / poll tick
    participant W as WatchTask
    participant R as Repository
    participant C as watch::channel (latest only)
    participant UI as TUI or Web client
    OS->>W: paths changed / reconciliation due
    W->>W: debounce and bound path set
    W->>R: scan authoritative root
    R->>R: read-retry and digest changed candidates
    R-->>W: semantic revision + changed paths
    W->>C: replace latest update
    C-->>UI: internal event or SSE resync
    UI->>R: load only selected document/image
    UI->>UI: retain heading + viewport and show notice
```

Native callback pressure is bounded by a 32-event channel and 512 retained
paths. Overflow discards path detail and triggers a full metadata rescan. Poll
ticks and five-second audits also compare authoritative metadata; files whose
metadata changed are content-hashed before a revision is emitted. Polling
additionally hashes all supported content every five seconds, and overflow does
the same immediately, so same-size writes converge despite coarse timestamps.
The revision
channel keeps only the latest `Update`; it cannot grow with a slow TUI or SSE
client. Every SSE connection begins with `resync`, so reconnect and lost events
converge through `/api/state`. A five-second audit catches events missed by the
native backend. Watcher startup/runtime failures switch permanently to polling
for that process and remain visible so the degraded mode is not mistaken for a
native recovery. Transient root and reconciliation errors clear after a
successful scan.

## Error and shutdown boundaries

Reusable crates return concrete `ParseError` and `LayoutError`, with sources
preserved manually. The app's `FileError` distinguishes containment, limit,
encoding, parse, walk and I/O failures. `AppError` adds task, terminal and shared
state failures. Framework conversion occurs only in route functions. Authored
code and direct dependencies do not use anyhow or thiserror; Topcoat and
ratatui-core include them transitively.

The TUI owns raw mode and alternate-screen setup through ratatui and installs a
drop guard plus ratatui's panic restoration hook. Ctrl-C, SIGTERM and ordinary
exit restore the terminal. Topcoat serves an application-owned listener and
uses a custom shutdown future; before accepting new work stops, it signals SSE
streams and allows two seconds for active HTTP work.
