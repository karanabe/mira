---
title: Read in the terminal
description: Find a file, search a whole folder, and return to where you were reading.
sidebar:
  order: 2
tags: [terminal, search, shortcuts]
---

Run `mira` in an interactive terminal. To follow along with the [sample files](/guides/getting-started/), run this from the Mira repository.

```sh
mira --root docs/example
```

![The Night hike plan in Mira’s terminal view, with a packing list link, an ASCII route diagram, and a schedule.](../../../assets/terminal-view.png)

## Find a file or a phrase

Press the keys in order. For example, press `Space`, then `f`, then `f`. The status line shows the next choices. Press `Esc` to cancel a sequence.

| Keys | What to try |
| --- | --- |
| `Space f f` | Type `gear` to find `gear.md` by relative path. |
| `Space f g` | Type `lantern` to find three matches across the two files. |
| `Space n` or `Ctrl+N` | Open or close the directory tree. |
| `/` or `?` | Search forward or backward in the current file. |

**Choose a result.** Both pickers start in input mode. Type to filter, then press `Enter` to open the selection.

- While typing, use ↑ and ↓, `Ctrl+K` and `Ctrl+J`, or `Ctrl+P` and `Ctrl+N` to move. `Backspace` deletes a character and `Ctrl+U` clears the query.
- Press `Esc` once to navigate with `j`, `k`, `gg`, `G`, or a count such as `5j`. Press `i` to resume typing or `Esc` again to close.

**Browse folders.** The tree selects the current file and shows only folders containing discovered documents. Use `j` and `k` to move. Press `l` or → to expand a folder or open a file, and `h` or ← to collapse or move to the parent. `Enter` toggles a folder or opens a file.

## Understand search results

File paths match regardless of case. Text search looks for a literal phrase in the rendered document, including diagram labels. A lowercase query like `lake` also finds `Lake`. Include an uppercase letter to match case exactly.

Folder search starts after a brief pause in typing. Editing the query or closing the picker cancels the current search. Resizing the terminal or changing files refreshes the results.

Results show paths, **rendered row numbers**, and nearby text. A wide terminal also shows a preview. The picker flags the 2,000-match limit and counts files it cannot read or render. Open a match to continue searching inside that document.

Use `n` to continue in the search direction and `N` to reverse it. Both wrap around and accept counts such as `3n`. Matches can span wrapped rows. Press `/` then `Enter` to repeat the previous query, or `Esc` to cancel a new one.

## Move around a document

The status line shows the current row and the total number of rendered rows. These numbers can change as the terminal width changes.

| Keys | Action |
| --- | --- |
| `h` `j` `k` `l` or arrows | Move left, down, up, right |
| `w` / `b` / `e` | Next word, previous word, end of word |
| `W` / `B` / `E` | Same motions with whitespace as the word boundary |
| `0` / `^` / `$` | Start of row, first nonblank character, end of row |
| `gg` / `G` | First or last row |
| `12j` / `12G` | Move down 12 rows or jump to row 12 |
| `Ctrl+D` / `Ctrl+U` | Half a page down or up |
| `Ctrl+F` / `Ctrl+B` or `PageDown` / `PageUp` | Full page down or up |
| `Ctrl+P` | Move up one row |
| `H` / `M` / `L` | Move to the top, middle, or bottom visible row |
| `zt` / `zz` / `zb` | Scroll to place the cursor at the top, middle, or bottom |
| `f` / `F` then a character | Find that character forward or backward on the row |
| `t` / `T` then a character | Stop one character short of the target |
| `;` / `,` | Repeat or reverse the last character search |
| `Tab` / `Shift+Tab` | Select the next or previous link |
| `Enter` | Follow the selected link |
| `Backspace` or `Ctrl+O` | Return to the previous document and reading position |
| `F1` / `Esc` | Show help or close the panel |

Press `q` to quit while reading. In a search field, `q` is part of the query. `Ctrl+C` and `Ctrl+Q` quit from any mode.
