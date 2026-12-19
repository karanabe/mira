---
title: Get started with Mira
description: Install Mira and follow a link between two Markdown files in the terminal or browser.
sidebar:
  order: 1
tags: [setup, terminal, browser]
---

Mira is a read-only viewer. Keep writing in your editor and open the same folder in Mira to see the result. The example below uses a hike plan and a packing list from the Mira repository.

## Install from source

Use Git and Rust 1.98 or later with Cargo. Run these commands in a terminal.

```sh
git clone https://github.com/karanabe/mira.git
cd mira
cargo install --path crates/mira-viewer --locked
mira --version
```

If your shell cannot find `mira`, add Cargo’s binary directory to your `PATH`. Stay in the cloned `mira` directory for the examples.

## Open the hike plan

```sh
mira --root docs/example
```

Mira opens `README.md` first. Look for **Night hike**, a route diagram, and a schedule.

1. Press `Tab` to select **packing list**, then `Enter`. Mira opens `gear.md` at **Before you leave**.
2. Press `/`, type `lantern`, and press `Enter`. Use `n` to jump between the two matches.
3. Press `Backspace` to return to the hike plan. Press `q` to quit.

Use `F1` for help. The [terminal guide](/guides/terminal/) shows how to search both files at once.

## Try the same files in a browser

```sh
mira --root docs/example --ui web --open
```

Follow **packing list** and click **Back** to return. Click the route diagram to enlarge it. Press `Esc` to close the diagram, then `Ctrl+C` in the terminal to stop the server.

If you prefer to open the URL yourself, omit `--open`. See the [browser guide](/guides/browser/) for search and display controls.

## Read your own notes

Run `mira` in a folder containing `.md` or `.markdown` files. Git is optional. To choose a folder from elsewhere, replace `./notes` with its path.

```sh
mira --root ./notes
```

Edit a paragraph in your editor and save it. Mira reloads the file and tries to keep your reading position. If a file is missing or changes do not appear, check the [file discovery and watch options](/reference/cli/).
