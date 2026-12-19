---
title: Read in the browser
description: Find files, jump to headings, and inspect wide tables and Mermaid diagrams.
sidebar:
  order: 3
tags: [browser, search, Mermaid]
---

Run this command from the Mira repository to open the [sample hike plan](/guides/getting-started/) in your default browser.

```sh
mira --root docs/example --ui web --open
```

![Mira in a browser with the Files sidebar, the Night hike route diagram, and the On this page outline.](../../../assets/browser-view.png)

The terminal prints the server URL. By default it is `http://127.0.0.1:3000`. If the port is in use, add `--port 0` to pick an available port. Leave the terminal running while you read.

## Find a file or heading

- Press `Ctrl+K` or `Cmd+K` to focus **Find a file**. Type part of the path, such as `gear`, and press `Enter` to open the first visible file.
- Select a heading under **On this page**. On smaller screens, open **Contents** to see the outline.
- Follow a relative link, then use **Back** or your browser’s back button to return to your reading position.

## Search the open document

In `gear.md`, enter `lantern` in **Find in document**. Mira highlights two matches. Press `Enter` for the next match, `Shift+Enter` for the previous one, and `Esc` in the field to clear the search.

The browser ignores case and skips rendered Mermaid diagrams. It highlights up to 1,000 matches. To search across files or find a diagram label, use [terminal search](/guides/terminal/).

## Inspect a table or diagram

Use **Wide view** to give tables and code more space. If a block still overflows, focus it with `Tab` and scroll with the arrow keys.

Return to `README.md` and click the route diagram or **Expand**.

| Control | Action |
| --- | --- |
| `+` / `−` | Zoom in or out |
| **100%** or `0` | Show the diagram at actual size |
| **Fit** | Show the whole diagram |
| **Close diagram** or `Esc` | Return to the document |

Scroll to explore a zoomed diagram. Changing files or reloading the document closes the expanded view.

## Stop the server

Closing the tab leaves the server running. Press `Ctrl+C` in the terminal where you started Mira.

:::caution[Keep local documents private]
Web mode has no authentication or TLS. Keep the default loopback address when reading on your own computer. See [network options](/reference/cli/) before changing the bind address.
:::
