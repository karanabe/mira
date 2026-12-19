import assert from 'node:assert/strict';
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { sep } from 'node:path';
import test from 'node:test';

const output = new URL('../dist/', import.meta.url);
const content = new URL('../src/content/docs/', import.meta.url);
const read = (path) => readFileSync(new URL(path, output), 'utf8');
const sources = readdirSync(content, { recursive: true })
	.filter((name) => /\.mdx?$/.test(name))
	.map((name) => name.split(sep).join('/'));
const english = sources.filter((name) => !name.startsWith('ja/'));

test('each guide has a translation and builds in both languages', () => {
	const japanese = sources.filter((name) => name.startsWith('ja/'));
	assert.deepEqual(japanese.sort(), english.map((name) => 'ja/' + name).sort());
	for (const name of sources) {
		const route = name.replace(/\.mdx?$/, '');
		const html = read(route.endsWith('index') ? route + '.html' : route + '/index.html');
		const lang = name.startsWith('ja/') ? 'ja' : 'en';
		assert.ok(html.includes(`<html lang="${lang}"`), name);
	}
});

test('local links, fragments, and images resolve in the static site', () => {
	const pages = readdirSync(output, { recursive: true }).filter((file) => file.endsWith('.html'));
	for (const page of pages) {
		const path = page.split(sep).join('/').replace(/index\.html$/, '');
		const url = new URL(path, 'http://localhost/');
		for (const [, href] of read(page).matchAll(/<(?:a|img)\b[^>]*?\s(?:href|src)="([^"]+)"/g)) {
			const target = new URL(href, url);
			if (target.origin !== url.origin) continue;
			const file = decodeURIComponent(target.pathname).slice(1)
				+ (target.pathname.endsWith('/') ? 'index.html' : '');
			const message = `${page} → ${href}`;
			assert.ok(existsSync(new URL(file, output)), message);
			if (target.hash) {
				const id = decodeURIComponent(target.hash.slice(1));
				assert.ok(read(file).includes(`id="${id}"`), message);
			}
		}
	}
});

test('Pagefind indexes the landing page and articles in each language', () => {
	const { languages } = JSON.parse(read('pagefind/pagefind-entry.json'));
	for (const lang of ['en', 'ja']) {
		assert.equal(languages[lang].page_count, english.filter((name) => name !== 'tags.mdx').length);
	}
});
