# mira-core

Read local Markdown, follow links, search the original source and observe saves.
The default build runs synchronously. It needs Rust 1.98 and has no UI,
server or async runtime dependency.

## Use from another Rust application

For sibling checkouts, add this dependency to the application's Cargo.toml.
Adjust the path to point at the crate in your Mira checkout.

```toml
[dependencies]
mira-core = { path = "../mira/crates/mira-core" }
```

```rust
use mira_core::{Repository, resolve};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut repo = Repository::open(".", false)?;
    let index = repo.snapshot();
    println!("{} documents at revision {}", index.files.len(), index.revision);

    if let Some(path) = index.files.first() {
        let read = repo.document_snapshot(path)?;
        for heading in read.document().headings() {
            let original = heading.span().get(read.source());
            println!("{} {original:?}", heading.id());
        }
        for link in read.document().links() {
            let target = resolve(path, link.destination().as_str());
            println!("{target:?}");
        }
    }

    let results = repo.search("Markdown", 50, || false);
    for hit in &results.hits {
        let read = repo.document_snapshot(&hit.path)?;
        if let Some(text) = hit.get(&read) {
            println!("{} line {} matched {text:?}", hit.path, hit.line);
        }
    }
    Ok(())
}
```

Use `mira_core::model` for the original `markdown-model` types. A caller that
already has the text and only needs parsing can keep using `markdown-model`
directly. Both Mira interfaces use `mira-core`. The terminal retains its
separate search for matches in rendered rows.

## Source and change identity

Keep the `Arc<DocumentSnapshot>` for as long as the selection is in use.
Its UTF-8 source, parsed model and `ContentId` come from the same byte buffer.
The cache holds four snapshots and checks current bytes on every request.
A writer changing a file in place can still leave partial input during a read.
The snapshot describes exactly the bytes read.

A heading's `SourceSpan` uses half-open UTF-8 byte offsets. To extract a
section, find the heading by its generated ID and slice from its start to
the next heading of equal or shallower level, or to the end of that source.
The [section example](examples/section.rs) preserves CRLF, nested headings,
duplicate titles and fenced code. Run it from the Mira workspace root.

```console
cargo run -p mira-core --example section -- . README.md try-it
```

For previously saved offsets, compare the path and `content_id()` with the
new read. A range can remain in bounds after an edit. `SearchHit::get`
performs both checks. `Snapshot::revision` tracks the repository's last scan
and watch status. A document read can observe a save before that number changes.

## Navigation and search

- Pass a literal UTF-8 path with `/` separators to `RootRelativePath::new`.
  Pass the parser's destination directly to `resolve`. It decodes local
  targets once. A fragment alone keeps the current path. Compare its
  `Anchor::as_str()` with the target document's generated heading IDs.
- Resolution performs no I/O. Read local destinations with
  `repo.document_snapshot(&path)` or `repo.image(&path)`. The latter returns
  the bytes and signature-checked `ImageFormat`. External HTTP, HTTPS and
  mailto destinations are classified only.
- `search` matches non-overlapping, case-sensitive literals in raw Markdown,
  including markup and line endings. It returns the path, byte range,
  one-based source line, content ID and a preview of up to 240 bytes.
  Escape previews for the destination UI.
- An empty query returns no matches. The caller's limit is capped at 2,000.
  `truncated` means another match was found. The callback can cancel before
  each file and match, preserving partial results with `cancelled` set.
  Read, UTF-8 and parse failures add paths to `skipped` and scanning continues.
  Each file has its own snapshot. A search has no repository-wide read lock
  against external writers.

## Refresh and watch

Call `repo.refresh()?` to rescan and verify all contents synchronously.
If it returns true, `repo.update()` gives the latest changed paths, including
removals and images. A failed scan leaves the previous index in place.

For background updates, add `features = ["watch"]` to the dependency.
This enables `notify` and Tokio. Use a Tokio runtime with time enabled.
Open the repository on a worker, wrap it in `SharedRepository` and start one
`WatchTask`. Its `subscribe()` method returns a Tokio watch receiver.
Use `shared.access(...)` for reads while the task owns refresh scheduling.
Operations run serially on blocking workers. Keep long searches cancellable.

`WatchMode::Native` debounces native notifications and falls back to polling
on watcher errors. `WatchMode::Poll` checks the index and metadata on every
tick. Both verify content on the first tick after five seconds since the last
audit, catching missed replacements even with identical timestamps and sizes.
The interval must be positive. A scan can take longer than one tick.

Receivers retain the latest update. If revisions skip, resync the file list
and selected document. Inspect `issue` for reload failures or fallback.
Keep the task handle alive. Dropping it requests shutdown, while
`shutdown().await` also waits for the task to finish. The shared repository
remains usable.

## Limits and file scope

- Up to 10,000 supported files combined. Markdown (`.md`, `.markdown`) must
  be UTF-8 and at most 2 MiB. Default parsing limits are 64 levels of nesting
  and 200,000 parser events.
- Raster images up to 16 MiB may be PNG, JPEG, GIF, WebP or AVIF. Validation
  checks extension and signature. Callers control decoding and pixel limits.
- The root is canonicalized once. Discovery skips links and Windows reparse
  points. Reads require a discovered path, check its components and open it
  relative to the root directory handle. Non-UTF-8 names are skipped.
- `Repository::open(root, false)` respects local `.gitignore`, `.git/info/exclude`
  and `.ignore`. Passing `true` includes ignored files. Both modes skip
  `.git`, `target`, `node_modules`, `vendor`, `dist`, `build`, `.venv` and `venv`.
