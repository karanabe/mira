# mira-viewer

`mira-viewer` is the application package for the `mira` executable: a local,
read-only Markdown viewer with terminal and browser interfaces. The package has
this longer name because unrelated projects already use `mira` and `mira-cli`
on crates.io.

From a checkout of the Mira repository, install the executable with:

```console
cargo install --path crates/mira-viewer --locked
mira --ui tui
```

Use `mira --ui web` for the local browser interface and `mira --help` for all
options. Web mode uses a purple palette by default; `--color` also accepts
`yellow`, `red`, `blue`, `green`, and `gray`. Its top bar can toggle and retain
dark mode. The root defaults to the current directory, local content is watched
for changes, and ignored files remain hidden unless explicitly included.
Fenced `mermaid` code renders as a diagram in Web mode; invalid diagrams fall
back to their source, while TUI mode displays Mermaid source as a code block.

Markdown is treated as untrusted input. Raw HTML is escaped, filesystem reads
are confined to the chosen root, and Web mode serves only discovered Markdown
and signature-checked raster images. Web mode has no authentication or TLS, so
bind a non-loopback address only on a trusted network or behind an appropriate
authenticated reverse proxy.

The complete usage guide, limits, architecture and contribution instructions
are in the [Mira repository](https://github.com/karanabe/mira).

Web mode bundles Mermaid 11.17.2 under its included
[MIT license](assets/vendor/mermaid/LICENSE).
