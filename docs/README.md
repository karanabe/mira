# Mira documentation

Run `mira --root docs/example` from the repository root to open the
[sample hike plan](example/README.md). You can read the guides below
directly from the checkout or preview the searchable site.

| English | 日本語 |
| --- | --- |
| [Get started with Mira](src/content/docs/guides/getting-started.md) | [Mira の使い方](src/content/docs/ja/guides/getting-started.md) |
| [Read in the terminal](src/content/docs/guides/terminal.md) | [ターミナルでの操作](src/content/docs/ja/guides/terminal.md) |
| [Read in the browser](src/content/docs/guides/browser.md) | [ブラウザでの操作](src/content/docs/ja/guides/browser.md) |
| [Command-line options](src/content/docs/reference/cli.md) | [起動オプション](src/content/docs/ja/reference/cli.md) |
| [Markdown and diagrams](src/content/docs/reference/markdown.md) | [Markdown と図表](src/content/docs/ja/reference/markdown.md) |

## Preview the site

Use Node.js 22.12 or later and pnpm. From the repository root, run

```sh
cd docs
pnpm install --frozen-lockfile
pnpm dev
```

Open the printed URL for English or append `/ja/` for Japanese. Use
`pnpm dev:status` to find the URL and `pnpm dev:stop` to stop the server.

Run `pnpm test` to build the static site in `dist/` and check the translated
pages, links, search indexes, and sitemap. Run `pnpm preview` to try full-text
search on that build.

## Publish the site

Run `pnpm build` from `docs/` and deploy the contents of `dist/` to
`https://mira.foundation2.dev`. The `project.site` setting in `astro.config.mjs`
sets the public URL for canonical links, the sitemap, and `robots.txt`.
The sitemap links the English and Japanese versions of each page.

## Edit the guides

This Astro Starlight site uses the MIT-licensed
[Ridgeline theme](https://github.com/karanabe/astro-theme-ridgeline/tree/60324aa2c02b3af3678032de045c455f1ae221e3).
See [LICENSE](LICENSE) for the theme license.

Keep matching paths under `src/content/docs/` and `src/content/docs/ja/`.
Update the examples in both languages together. The screenshots in
`src/assets/` show the terminal and browser running Mira on `docs/example`.
Project links, locales, and sidebar groups live in `astro.config.mjs`.

Set `updatedAt` in each translation's frontmatter to the date of its last
significant change. The sitemap uses the UTC date (`YYYY-MM-DD`) for
`<lastmod>` and omits it when `updatedAt` is missing or empty.
