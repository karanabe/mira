# Mira

A local, read-only Markdown viewer for your terminal or browser. Open a
directory, follow links, and see changes as you save. Git is optional.

Supports tables, task lists, and Mermaid diagrams. Respects `.gitignore`
and `.ignore`.

## Try it

Requires Rust 1.98 or newer.

```console
git clone https://github.com/karanabe/mira.git
cd mira
cargo install --path crates/mira-viewer --locked
mira
```

Press `Space f f` to find a file, then `Enter` to open it. Use `j` / `k` to
move, `/` to search, `F1` for help, and `q` to quit.

Open another directory:

```console
mira --root /path/to/notes
```

Or open the browser interface:

```console
mira --ui web --open
```

## Learn more

- [Usage guides](https://mira.foundation2.dev/) in English and
  [Japanese](https://mira.foundation2.dev/ja/), with a hands-on example
- [Contributing](CONTRIBUTING.md): development and tests
- [mira-core](crates/mira-core/README.md) for document discovery, source
  snapshots, search and change detection in Rust applications
- [markdown-model](crates/markdown-model/README.md) for parsing and
  [markdown-ratatui](crates/markdown-ratatui/README.md) for terminal rendering

### License

<sup>
Licensed under either of <a href="LICENSE-APACHE">Apache License, Version 2.0</a> or <a href="LICENSE-MIT">MIT license</a> at your option.
</sup>

<br>

<sub>
Unless you explicitly state otherwise, any contribution intentionally submitted
for inclusion in the work by you, as defined in the Apache-2.0 license, shall
be dual licensed as above, without any additional terms or conditions.
</sub>
