# Contributing to Mira

Thank you for improving Mira. Keep changes focused, explain behavior changes,
and add tests at the lowest layer that owns the behavior.

## Development setup

The complete Mira application requires Rust 1.98 or newer. The reusable
`markdown-model` and `markdown-ratatui` packages declare Rust 1.88 as their
MSRV; public library changes should also be checked with that toolchain. Clone
or check out the repository, then run:

```console
cargo build --workspace
cargo test --workspace --all-features
```

The workspace contains two reusable libraries and one application:

- `markdown-model` owns the parsed, renderer-independent document model.
- `markdown-ratatui` owns terminal-cell layout and rendering.
- `mira-viewer` owns filesystem access, watching, the TUI and the Web UI.
  Its `tui::directory` module derives the directory tree from discovered paths;
  `tui::workspace_search` owns debouncing, cancellation and bounded cross-file
  results. Each search reads through the repository and performs layout/search
  on blocking workers, using the same rendered-text matcher as document search.
  Panel/leader/input transitions remain owned by the TUI; the repository's
  discovery and containment policy is shared by both interfaces.

## Before submitting a change

Run the same required checks as CI:

```console
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo test --workspace --all-features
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
