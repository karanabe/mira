---
title: Markdown and diagrams
description: Compare how Mira displays Markdown, tables, images, and Mermaid in each interface.
sidebar:
  order: 2
tags: [Markdown, Mermaid]
---

Both views support CommonMark, tables, task lists, and strikethrough. Task lists are read-only. Change the checkbox in your editor and save the file to see it update. Mira displays raw HTML as text.

## Link to a heading

The [hike plan](/guides/getting-started/) links to the **Before you leave** heading in a neighboring file.

```md
[packing list](gear.md#before-you-leave)
```

Paths are relative to the file containing the link. Use `[Route](#route)` for a heading in the same file. If a link fails, check that its target is a discovered Markdown file inside the [selected folder](/reference/cli/).

## Tables and images

| Content | Terminal | Browser |
| --- | --- | --- |
| Wide table | Wraps cells, then switches to labeled values when space runs out | Scrolls horizontally within the page |
| Local image | Displays the alternative text | Displays supported images under the root |
| Mermaid diagram | Draws supported diagrams with text characters | Renders a diagram you can enlarge |

Use a relative path and meaningful alternative text, such as `![Lake at sunset](photos/lake.jpg)`. The browser checks the file’s contents and supports PNG, JPEG, GIF, WebP, and AVIF. Remote images and SVG files are excluded.

## Try a Mermaid flowchart

Copy the whole block, including the backticks, into a Markdown file.

````md
```mermaid
flowchart LR
    A[Trailhead] --> B[Lake] --> C[Lookout]
```
````

The [terminal view](/guides/terminal/) draws one arrow per connection. The label **B: Lake** appears twice because it joins the two legs of the route.

The [browser view](/guides/browser/) displays the complete route in one diagram. It preserves node shapes and adapts the palette to light and dark modes. Mira bundles [Mermaid 11.17.2 under the MIT license](https://github.com/karanabe/mira/blob/master/crates/mira-viewer/assets/vendor/mermaid/LICENSE).

### When the terminal shows the source

The terminal displays a reason and the original source if the diagram is too wide, exceeds a rendering limit, or uses unsupported syntax. Try widening the terminal or opening the file in the browser.

The terminal supports these diagram types.

- `graph` and `flowchart` use boxes for nodes and ignore color styles. Subgraphs are unsupported.
- `sequenceDiagram` supports messages, notes, activations, and nested `alt`, `else`, `opt`, and `loop` blocks.
- `stateDiagram` and `stateDiagram-v2` support flat states. Nested states trigger the source view.

See the [terminal renderer guide](https://github.com/karanabe/mira/blob/master/crates/markdown-ratatui/README.md#mermaid-fences) for diagram size limits, layout, and colors.
