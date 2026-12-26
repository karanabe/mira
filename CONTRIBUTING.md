# Contributing to Mira

Thank you for improving Mira. Keep changes focused, explain behavior changes,
and add tests at the lowest layer that owns the behavior.

## Development setup

The Mira application and `mira-core` require Rust 1.98 or newer. The reusable
`markdown-model` and `markdown-ratatui` packages declare Rust 1.88 as their
MSRV; public library changes should also be checked with that toolchain. Clone
or check out the repository, then run:

```console
cargo build --workspace
cargo test --workspace --all-features
```

The workspace contains three reusable libraries and one application.

- `markdown-model` owns the parsed, renderer-independent document model.
- [`mira-core`](crates/mira-core/README.md) owns discovery, containment,
  snapshots, link resolution, image validation and source search. Its optional
  `watch` feature handles native notifications, polling and shared access.
- `markdown-ratatui` owns terminal-cell layout and rendering.
- `mira-viewer` owns the CLI, TUI and Web UI. Both interfaces use the same
  core repository. The TUI builds the directory tree from discovered paths
  and searches rendered lines for navigation at the current terminal width.

For code previously using the viewer's private modules, open a repository with
`Repository::open(root, include_ignored)`, call `snapshot()` for the file list
and use `document_snapshot()` wherever source offsets matter. Keep display
preferences and serialization in the consumer. Use `refresh()` for manual
updates or start a `WatchTask` on a `SharedRepository`.

## Before submitting a change

Run the same required checks as CI:

```console
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo test --workspace --all-features
cargo test -p mira-core --no-default-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps
```

Public library changes must include rustdoc and examples where useful.
User-visible behavior changes must update the README or relevant guide in the
same contribution. Do not weaken path containment, output escaping, resource
limits, Host/Origin checks or read-only HTTP semantics without documenting the
new threat boundary and adding focused tests.

To run the dependency policy locally, install current `cargo-deny` and
`cargo-audit` releases, then run:

```console
cargo deny check
cargo audit --deny warnings
```

## Optional end-to-end suites

The Rust tests are self-contained. The PTY and real-browser suites use optional
Python dependencies:

```console
python -m venv .venv
.venv/bin/python -m pip install pyte playwright
.venv/bin/python -m playwright install chromium
cargo build -p mira-viewer
.venv/bin/python tests/terminal.py
.venv/bin/python tests/browser.py
```

`tests/terminal.py` requires a Unix PTY. Playwright may ask for additional host
libraries; follow its platform-specific Chromium setup instructions. These
dependencies are test-only and are not used by the Mira binary.

## Reporting problems

Open a focused issue with reproduction steps, the platform, the Rust version,
and the relevant Mira command.

## License

Mira is licensed under [Apache-2.0](LICENSE-APACHE) or [MIT](LICENSE-MIT).

Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall
be dual licensed as above, without any additional terms or conditions.
