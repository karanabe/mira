# Contributing to Mira

Thank you for improving Mira. Keep changes focused, explain behavior changes,
and add tests at the lowest layer that owns the behavior.

## Development setup

Mira requires Rust 1.98 or newer. Clone or check out the repository, then run:

```console
cargo build --workspace
cargo test --workspace --all-features
```

The workspace contains two reusable libraries and one application:

- `mira-markdown` owns the parsed, renderer-independent document model.
- `mira-ratatui` owns terminal-cell layout and rendering.
- `mira-viewer` owns filesystem access, watching, the TUI and the Web UI.

Read [Architecture](docs/architecture.md) before moving responsibilities across
those boundaries. Foundation choices and their tradeoffs are recorded in
[ADR 0001](docs/adr/0001-foundations.md).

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

For ordinary defects, open a focused issue with reproduction steps, the
platform, the Rust version and the relevant Mira command. Do not put
unpublished vulnerability details in a public issue; follow
[the security policy](SECURITY.md) instead.
