# Validation

This file records reproducible checks for the initial release. It describes the
current implementation rather than replacing executable tests.

## Final initial-release run

The following completed successfully on 2026-09-06 with Rust 1.98.1 on Linux:

```console
cargo fmt --all -- --check
cargo check --workspace --all-features
cargo test --workspace --all-features
cargo clippy --workspace --all-targets --all-features -- -D warnings
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --all-features --no-deps
cargo deny check
cargo audit --deny warnings
cargo check -p mira-markdown
cargo check -p mira-ratatui --lib
cargo run -p mira-ratatui --example embedded -- --buffer
cargo build -p mira-viewer
python tests/terminal.py
python tests/browser.py
```

The Python suites used pyte and Playwright/Chromium installed under `/tmp` for
this run. Chromium also needed Debian's `libasound2t64` unpacked under `/tmp`
because the host image did not provide it. Those are test-only dependencies;
the built viewer has no Python, Node or browser-runtime requirement. Portable
setup commands for these optional suites are in
[CONTRIBUTING.md](../CONTRIBUTING.md#optional-end-to-end-suites).

## Automated coverage

Workspace tests cover the shared model's major syntax, nested lists/tasks,
tables/alignment, relative links, duplicate and Japanese anchors, source ranges,
incomplete input, resource limits, raw HTML and dangerous URL fallbacks.

Buffer tests cover Japanese/full-width text, combining marks, emoji sequences,
long URLs and code, narrow/stacked tables, widths 0–80, wrapping, scrolling,
link cells, heading positions, updates, option/width invalidation, cache reuse
and terminal-control removal. The embedded example builds and renders entirely
from an in-memory string without the application crate.

Application tests use temporary directories for content deduplication, bounded
caching, ordered document reads, traversal/encoding/symlink rejection, default
ignore behavior and explicit ignored-file inclusion, image signatures, native
and polling create/change/delete/rename and atomic saves, root loss/recovery,
update display and position retention. SSE tests verify reconnect resync,
latest-only coalescing and clean shutdown. Header, Host and Origin policies
have focused tests.

The optional PTY suite starts the built `mira` binary in both native and polling
modes and observes real terminal output. It covers body reload, enabled/disabled
notices, scroll retention, link and cross-document anchor navigation, history,
help, filtering, rename, repeated Escape, SIGTERM/quit, and termios restoration.
The optional Chromium suite starts the built binary in both watcher modes and
checks HTML/image/list reload, bundled Mermaid rendering and invalid-source
fallback, explicit ignored-file inclusion, bounded reading width and a persisted
wide view, closable file navigation, nested directory groups and keyboard
disclosure, directory state retention across searches and live updates,
directory counts after additions/renames/deletions, active-file ancestor reveal,
file and text searches (including empty
results and match controls), responsive right-side Contents navigation with a
compact-screen popover and active-section highlighting, all supported Web color
arguments in light and dark mode, the persisted theme toggle and system-theme
fallback, keyboard shortcuts, mobile drawer focus and dismissal, narrow-screen
table/code overflow, dark colors, print layout, empty-root recovery, browser
Back/Forward navigation, enabled/disabled toast notices, navigation, heading IDs,
scroll retention, delete/recreate state, SSE offline reconnect, external-resource
suppression, raw HTML,
Host/Origin/traversal/symlink rejection, response security headers, and graceful
SIGTERM.

## Scroll workload

Run:

```console
cargo run -p mira-ratatui --example scroll_bench --release
```

The workload constructs 3,000 headings and paragraphs containing Japanese,
combining text, emoji, a link and strong text. It parses once, prepares width
100 once, then draws 2,000 frames into a 100×30 Buffer at changing scroll
offsets. Every frame asserts that the link-position allocation address remains
unchanged. Record the exact output from the release build below before tagging
a release; times are machine-dependent.

```text
bytes=262890 lines=12000 area=100x30 frames=2000 parse=8.228996ms layout=9.181892ms scroll_total=23.280517ms
```

This proves the normal scroll path reuses parsing and layout for this workload;
it is a regression check rather than a general performance guarantee.

## Dependency review

`cargo audit --deny warnings` scanned the lockfile against the RustSec advisory
database without finding vulnerability or warning-class advisories. The
checked-in `deny.toml` allows a conservative set of permissive licenses, denies
unknown registries, Git sources and wildcard dependencies, and reports
duplicate transitive versions. `cargo deny check` passed all policy checks;
duplicate transitive versions remain visible as warnings for maintainers to
review during dependency updates. A scheduled workflow reruns this policy even
when the lockfile is unchanged.

`cargo tree -p mira-ratatui --edges normal` contains no Web framework, watcher,
CLI, Tokio runtime or terminal backend. `ratatui-core` transitively uses
`thiserror`. Topcoat transitively uses `anyhow` and `thiserror`, and
ratatui-core/ratatui transitively use `thiserror`. These crates are neither
authored-code nor direct dependencies on those error packages, so they are
reported rather than forked or replaced.

## Registry naming

On 2026-09-06, `cargo info` against crates.io confirmed that `mira` 0.1.26 and
`mira-cli` 0.5.0 belong to unrelated projects. Registry lookups found no package
named `mira-viewer`, `mira-markdown`, or `mira-ratatui` at that time. Availability
can change and was not reserved: no `cargo publish` or external upload was run.

## Library documentation and packaging

The two library READMEs are their crate-level rustdoc, so examples shown on
GitHub, crates.io and docs.rs come from one source. The public API rejects
undocumented additions with `#![deny(missing_docs)]`. Validate the rendered
documentation and examples with:

```console
cargo test -p mira-markdown -p mira-ratatui --doc
RUSTDOCFLAGS="-D warnings" cargo doc -p mira-markdown -p mira-ratatui --no-deps
cargo package -p mira-markdown
cargo package -p mira-markdown --list
cargo package -p mira-ratatui --list
cargo package -p mira-viewer --list
```

Each package archive includes a copy of the root MIT `LICENSE`; CI checks that
the packaged copies remain byte-for-byte identical to the root notice.

The full `mira-ratatui` package verification resolves `mira-markdown` through
crates.io, as it will for a consumer. For the first release, publish and verify
`mira-markdown` before packaging `mira-ratatui`. No package was published while
performing these checks.
