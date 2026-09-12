# Mira

A local, read-only Markdown viewer for your terminal or browser. Mira watches
the selected directory and reloads Markdown when files change.

## Quick start

### Requirements

- Rust 1.98 or newer
- An interactive terminal for TUI mode, or a browser for Web mode

Install Mira from this checkout:

```bash
cargo install --path crates/mira-viewer --locked
```

Open Markdown files in the current directory:

```bash
mira --ui tui
```

Or start the browser interface:

```bash
mira --ui web --open
```

Pass another directory with `--root`:

```bash
mira --ui tui --root /path/to/notes
```

In the TUI, press `f` to choose a file, `j` / `k` to move, `Enter` to open,
`?` for help, and `q` to quit. Run `mira --help` for all options.

Reusable library documentation is available for
[`markdown-model`](crates/mira-markdown/README.md) and
[`markdown-ratatui`](crates/mira-ratatui/README.md). See
[CONTRIBUTING.md](CONTRIBUTING.md) for development instructions.

## License

<sup>
Licensed under the <a href="LICENSE">MIT license</a>.
</sup>
