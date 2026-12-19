---
title: Command-line options
description: Choose a folder, adjust file watching, or change the browser address and color.
sidebar:
  order: 1
tags: [setup, terminal, browser]
---

Run `mira --help` for the options in your installed version. Use `mira --version` to check the version.

## Choose what to open

| Option | Effect |
| --- | --- |
| `--ui` | Choose `tui` for an interactive terminal or `web` for a browser. Defaults to `tui`. |
| `--root` | Read the specified directory and its descendants. Defaults to `.`. |
| `--include-ignored` | Include files excluded by ignore rules. |

If a file is missing, check its extension and location. Mira finds `.md` and `.markdown` files, including in folders without Git. It prefers a root-level `README.md` or `README.markdown`.

By default, Mira respects `.gitignore` and `.ignore`. To include ignored notes in the current directory, run the following command.

```sh
mira --include-ignored
```

Mira still skips `.git`, `target`, `node_modules`, `vendor`, `dist`, `build`, `.venv`, and `venv`. It skips symlinks and rejects paths outside the selected root.

A root can contain up to 10,000 discovered Markdown files and supported images combined. Choose a smaller `--root` if you exceed that limit. Each Markdown file must be UTF-8 and at most 2 MiB. Each image can be up to 16 MiB.

## Watch for changes

| Option | Effect |
| --- | --- |
| `--watch` | Use filesystem events or select `poll` for periodic checks. Defaults to `native`. |
| `--poll-interval` | Set the check interval in milliseconds, from 100 to 60,000. Defaults to 250 ms. |
| `--no-notifications` | Hide change notices while keeping automatic reloads. |

If saves on a shared drive take too long to appear, try polling every half second.

```sh
mira --watch poll --poll-interval 500
```

## Configure the browser

```sh
mira --ui web --port 0 --color blue --open
```

| Option | Effect |
| --- | --- |
| `--host` | Listen on an IP address. Hostnames are unsupported. Defaults to `127.0.0.1`. |
| `--port` | Choose the TCP port. Use `0` for an available port. Defaults to `3000`. |
| `--open` | Open the printed URL in your default browser. |
| `--color` | Choose `purple`, `yellow`, `red`, `blue`, `green`, or `gray` (also `grey`). Defaults to `purple`. |

Web mode serves local documents without authentication or TLS. Anyone who can reach the server may read the files it serves. Keep the loopback default for personal use. If you need remote access, restrict it to a trusted network or use an authenticated TLS reverse proxy.
