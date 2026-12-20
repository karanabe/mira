import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { cpSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { delimiter, join } from 'node:path';
import test from 'node:test';
import config from '../astro.config.mjs';

const project = join(import.meta.dirname, '..');
const site = new URL(config.site).origin;

test('the sitemap tracks translations, drafts, and changes to updatedAt', (t) => {
	// Build a copy under .astro so it can use the installed dependencies without changing dist/.
	mkdirSync(join(project, '.astro'), { recursive: true });
	const root = mkdtempSync(join(project, '.astro/sitemap-'));
	t.after(() => rmSync(root, { recursive: true, force: true }));
	for (const path of ['src', 'public', 'astro.config.mjs', 'package.json', 'tsconfig.json']) {
		cpSync(join(project, path), join(root, path), { recursive: true });
	}

	const read = (file) => readFileSync(join(root, 'dist', file), 'utf8');
	for (const { dates, draft } of [
		{ dates: { '': '2026-09-23', 'ja/': '2026-09-24' }, draft: false },
		{ dates: { '': '', 'ja/': undefined }, draft: true },
	]) {
		for (const [prefix, date] of Object.entries(dates)) {
			const guides = join(root, 'src/content/docs', prefix, 'guides');
			writeFileSync(join(guides, 'fixture.md'), [
				'---',
				'title: Sitemap fixture',
				`slug: ${prefix}guides/custom-slug`,
				'publishedAt: 2026-09-22',
				...(date === undefined ? [] : [`updatedAt: ${date}`]),
				'---',
			].join('\n'));
			writeFileSync(join(guides, 'withdrawn.md'), `---\ntitle: Withdrawn\ndraft: ${draft}\n---\n`);
		}
		execFileSync(process.execPath, [join(project, 'node_modules/astro/bin/astro.mjs'), 'build'], {
			cwd: root,
			env: {
				...process.env,
				ASTRO_TELEMETRY_DISABLED: '1',
				NODE_PATH: [join(project, 'node_modules/.pnpm/node_modules'), process.env.NODE_PATH]
					.filter(Boolean).join(delimiter),
			},
			timeout: 120_000,
		});

		assert.ok(read('robots.txt').split('\n').includes(`Sitemap: ${site}/sitemap-index.xml`));
		const index = read('sitemap-index.xml');
		assert.ok(index.includes(`<loc>${site}/sitemap-0.xml</loc>`));
		if (Object.values(dates).some(Boolean)) {
			assert.match(index, /<lastmod>\d{4}-\d{2}-\d{2}<\/lastmod>/);
		}
		const xml = read('sitemap-0.xml');
		assert.doesNotMatch(xml, /\/404(?:\/|\.html)?</);

		const entries = new Map();
		for (const [, entry] of xml.matchAll(/<url>([\s\S]*?)<\/url>/g)) {
			const url = entry.match(/<loc>([^<]+)<\/loc>/)[1];
			assert.ok(!entries.has(url), `Duplicate sitemap URL: ${url}`);
			entries.set(url, entry);
		}
		for (const [prefix, date] of Object.entries(dates)) {
			assert.equal(entries.has(`${site}/${prefix}guides/withdrawn/`), !draft);
			const url = `${site}/${prefix}guides/custom-slug/`;
			const entry = entries.get(url);
			assert.ok(entry, url);
			assert.ok(entry.includes(`hreflang="en" href="${site}/guides/custom-slug/"`));
			assert.ok(entry.includes(`hreflang="ja" href="${site}/ja/guides/custom-slug/"`));
			assert.equal(entry.match(/<lastmod>([^<]+)<\/lastmod>/)?.[1], date || undefined, url);
		}
	}
});
