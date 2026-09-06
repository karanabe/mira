#!/usr/bin/env python3
"""Optional real-browser acceptance suite. Requires Python Playwright + Chromium.
Run: python tests/browser.py [path/to/mira]. No Node is used by the product.
"""
import contextlib
import json
import pathlib
import signal
import struct
import subprocess
import sys
import tempfile
import urllib.error
import urllib.parse
import urllib.request
import zlib
from playwright.sync_api import sync_playwright, expect

BINARY = pathlib.Path(sys.argv[1] if len(sys.argv) > 1 else 'target/debug/mira').resolve()

def png(red):
    def chunk(kind, value):
        return struct.pack('!I', len(value)) + kind + value + struct.pack('!I', zlib.crc32(kind + value))
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('!2I5B', 1, 1, 8, 2, 0, 0, 0)) + chunk(b'IDAT', zlib.compress(bytes([0, red, 0, 0]))) + chunk(b'IEND', b'')

@contextlib.contextmanager
def server(root, mode='native', silent=False, include_ignored=False):
    args = [str(BINARY), '--ui', 'web', '--root', str(root), '--port', '0', '--watch', mode, '--poll-interval', '100']
    if silent:
        args.append('--no-notifications')
    if include_ignored:
        args.append('--include-ignored')
    process = subprocess.Popen(args, stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True)
    try:
        url = process.stdout.readline().strip().removeprefix('mira: ')
        assert url.startswith('http://'), (url, process.poll())
        yield url
    finally:
        process.send_signal(signal.SIGTERM)
        process.wait(timeout=8)
        assert process.returncode == 0, process.stderr.read()

def http_security(url, root):
    with urllib.request.urlopen(url) as response:
        assert response.headers['Cache-Control'] == 'no-store'
        assert "default-src 'none'" in response.headers['Content-Security-Policy']
        assert "style-src 'self' 'unsafe-inline'" in response.headers['Content-Security-Policy']
        assert response.headers['X-Content-Type-Options'] == 'nosniff'
        assert response.headers['Cross-Origin-Opener-Policy'] == 'same-origin'
        assert response.headers['Cross-Origin-Resource-Policy'] == 'same-origin'
        assert 'camera=()' in response.headers['Permissions-Policy']
        assert response.headers.get('Access-Control-Allow-Origin') is None
    with urllib.request.urlopen(url + '/vendor/mermaid.min.js') as response:
        assert response.headers['Content-Type'] == 'text/javascript; charset=utf-8'
        assert b'globalThis["mermaid"]' in response.read()
    for headers in [{'Host': 'evil.test'}, {'Origin': 'https://evil.test'}, {'Origin': 'null'}]:
        try:
            urllib.request.urlopen(urllib.request.Request(url + '/api/state', headers=headers))
            raise AssertionError('unexpected authorized request')
        except urllib.error.HTTPError as e:
            assert e.code == 403
    outside = root.parent / 'outside-secret.md'
    outside.write_text('DO NOT EXPOSE')
    if hasattr(pathlib.Path, 'symlink_to'):
        (root / 'linked.md').symlink_to(outside)
    for path in ['../outside-secret.md', '%2e%2e%2foutside-secret.md', '%252e%252e%252foutside-secret.md', '/etc/passwd', 'linked.md', 'settings.toml', 'evil.svg', 'docs/../../outside-secret.md']:
        try:
            response = urllib.request.urlopen(url + '/api/document?path=' + path)
            raise AssertionError((path, response.read()))
        except urllib.error.HTTPError as e:
            assert 400 <= e.code < 500, (path, e.code)

def exercise(browser, mode):
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp) / 'docs'; root.mkdir(); (root / 'sub').mkdir()
        source = '# Welcome\n\n- [ ] Task text stays beside its checkbox\n\n[Guide](sub/guide.markdown#destination)\n\n![pixel](picture.png)\n\n```mermaid\nflowchart LR\n  Start --> Ready\n  click Start "https://example.com/leak"\n```\n\n```mermaid\nnot a valid diagram\n```\n\n' + '\n\n'.join('Paragraph ' + str(i) + ' — 日本語 é 👩‍💻' for i in range(80)) + '\n\n## Place\n\nKeep this position.\n\n' + 'Tail\n\n' * 40
        (root / 'README.md').write_text(source)
        (root / '.gitignore').write_text('ignored.md\n')
        (root / 'ignored.md').write_text('# Ignored document\n\n| Target | Role | Status | Current work | Next action | Checked at |\n|---|---|---|---|---|---|\n| [Workspace](README.md) | Coordinator / current-agent | Active | Current document | Continue the assigned work | 2026-09-06 09:00 JST |')
        (root / 'sub/guide.markdown').write_text('# Guide\n\n[Back](../README.md#place)\n\n## Destination\n\nReached destination.\n\n## 日本語\n\n## 日本語\n\n<script>window.__xss=1</script>\n\n[evil](javascript:alert(1)) ![remote](https://example.com/secret.png)')
        (root / 'picture.png').write_bytes(png(100))
        (root / 'settings.toml').write_text('secret=true')
        with server(root, mode) as url:
            with urllib.request.urlopen(url + '/api/state') as response:
                assert 'ignored.md' not in json.load(response)['files']
        with server(root, mode, include_ignored=True) as url:
            http_security(url, root)
            context = browser.new_context(viewport={'width': 1280, 'height': 900})
            page = context.new_page(); requests = []; errors = []
            page.on('request', lambda request: requests.append(request.url))
            page.on('pageerror', lambda error: errors.append(str(error)))
            page.goto(url)
            expect(page.locator('#document h1')).to_have_text('Welcome')
            expect(page.locator('#connection')).to_have_text('Live')
            expect(page.locator('#document .mermaid-diagram svg')).to_have_count(1)
            expect(page.locator('#document .mermaid-diagram svg')).to_have_attribute('aria-label', 'Mermaid diagram')
            expect(page.locator('#document .mermaid-diagram')).to_contain_text('Start')
            expect(page.locator('#document .mermaid-diagram')).to_contain_text('Ready')
            expect(page.locator('#document .mermaid-diagram a[href]')).to_have_count(0)
            expect(page.locator('#document .mermaid-error')).to_contain_text('could not be rendered')
            expect(page.locator('#document .mermaid-error code')).to_contain_text('not a valid diagram')
            expect(page.locator('body > div[id^="dmira-mermaid-"]')).to_have_count(0)
            width_at_1280 = page.locator('#document').evaluate('(element) => element.getBoundingClientRect().width')
            page.set_viewport_size({'width': 1600, 'height': 900})
            width_at_1600 = page.locator('#document').evaluate('(element) => element.getBoundingClientRect().width')
            assert width_at_1600 > width_at_1280 + 200, (width_at_1280, width_at_1600)
            page.set_viewport_size({'width': 1280, 'height': 900})
            expect(page.locator('#close-sidebar')).to_have_attribute('aria-label', 'Collapse file sidebar')
            expect(page.locator('#close-sidebar')).to_have_text('‹‹‹')
            page.locator('#close-sidebar').click()
            expect(page.locator('#sidebar')).to_be_hidden()
            expect(page.locator('#files-button')).to_have_attribute('aria-expanded', 'false')
            page.locator('#filter').fill('ignored')
            expect(page.locator('#sidebar')).to_be_visible()
            expect(page.locator('#files a')).to_have_count(1)
            page.locator('#files a', has_text='ignored.md').click()
            expect(page.locator('#document h1')).to_have_text('Ignored document')
            table_width = page.locator('#document table').evaluate('(element) => element.getBoundingClientRect().width')
            document_width = page.locator('#document').evaluate('(element) => element.getBoundingClientRect().width')
            assert abs(table_width - document_width) < 2, (table_width, document_width)
            page.go_back()
            expect(page.locator('#document h1')).to_have_text('Welcome')
            page.go_forward()
            expect(page.locator('#document h1')).to_have_text('Ignored document')
            page.locator('#back').click()
            expect(page.locator('#document h1')).to_have_text('Welcome')
            page.locator('#filter').fill('')
            task_checkbox = page.locator('#document li > input[type="checkbox"]')
            task_text = page.locator('#document li > input[type="checkbox"] + p')
            expect(task_text).to_have_text('Task text stays beside its checkbox')
            checkbox_box = task_checkbox.bounding_box()
            text_box = task_text.bounding_box()
            assert checkbox_box and text_box
            assert text_box['y'] < checkbox_box['y'] + checkbox_box['height'], (checkbox_box, text_box)
            assert checkbox_box['y'] < text_box['y'] + text_box['height'], (checkbox_box, text_box)
            page.locator('#text-search').fill('Paragraph')
            expect(page.locator('#document mark.search-hit')).to_have_count(80)
            expect(page.locator('#search-count')).to_have_text('1 / 80')
            page.locator('#text-search').press('Enter')
            expect(page.locator('#search-count')).to_have_text('2 / 80')
            page.locator('#text-search').press('Shift+Enter')
            expect(page.locator('#search-count')).to_have_text('1 / 80')
            page.locator('#text-search').fill('')
            expect(page.locator('#document mark.search-hit')).to_have_count(0)
            page.wait_for_function(
                "() => document.querySelector('#document img').naturalWidth === 1"
            )
            page.locator('#document a', has_text='Guide').click()
            expect(page.locator('#filename')).to_have_text('sub/guide.markdown')
            expect(page.locator('#document #destination')).to_have_text('Destination')
            assert page.locator('#document h2').evaluate_all('(hs) => hs.map(h=>h.id)') == ['destination', '日本語', '日本語-1']
            assert page.evaluate('window.__xss') is None
            assert page.locator('#document a[href^="javascript:"]').count() == 0
            page.locator('#document a', has_text='Back').click()
            expect(page.locator('#filename')).to_have_text('README.md')
            page.wait_for_function(
                "() => document.getElementById('reader').scrollTop > 1000"
            )
            scroll = page.locator('#reader').evaluate('(e)=>e.scrollTop')
            (root / 'save.tmp').write_text(source.replace('Keep this position.', 'Updated while reading.'))
            (root / 'save.tmp').replace(root / 'README.md')
            expect(page.locator('#document')).to_contain_text('Updated while reading.', timeout=10000)
            expect(page.locator('#notice')).to_contain_text('Updated')
            assert abs(page.locator('#reader').evaluate('(e)=>e.scrollTop') - scroll) < 120
            old_src = page.locator('#document img').get_attribute('src')
            (root / 'picture.png').write_bytes(png(200))
            page.wait_for_function(
                '(old) => document.querySelector("#document img").getAttribute("src") !== old',
                arg=old_src,
            )
            (root / 'new.markdown').write_text('# Added')
            expect(page.locator('#files a', has_text='new.markdown')).to_be_visible()
            page.locator('#filter').fill('new')
            expect(page.locator('#files a')).to_have_count(1)
            (root / 'new.markdown').rename(root / 'renamed.md')
            expect(page.locator('#files a')).to_have_count(0)
            page.locator('#filter').fill('')
            expect(page.locator('#files a', has_text='renamed.md')).to_be_visible()
            context.set_offline(True)
            (root / 'README.md').write_text(source.replace('Keep this position.', 'Latest after reconnect.'))
            context.set_offline(False)
            expect(page.locator('#document')).to_contain_text('Latest after reconnect.', timeout=15000)
            assert page.locator('#reader').evaluate('(e)=>e.scrollTop') > 1000
            expect(page.locator('#document .mermaid-diagram svg')).to_have_count(1)
            expect(page.locator('#document .mermaid-error')).to_have_count(1)
            expect(page.locator('body > div[id^="dmira-mermaid-"]')).to_have_count(0)
            page.screenshot(path='/tmp/mira-web-' + mode + '.png', full_page=True)
            (root / 'README.md').unlink()
            expect(page.locator('#document h1')).to_have_text('Document unavailable')
            expect(page.locator('#filename')).to_have_text('README.md')
            (root / 'README.md').write_text('# Returned')
            expect(page.locator('#document h1')).to_have_text('Returned')
            assert not errors, errors
            assert all(u.startswith(url) for u in requests), requests
            context.close()
        print(mode + ': browser reload, notices, image, list, navigation, scroll, reconnect, security, shutdown passed')
        with server(root, mode, silent=True) as url:
            page = browser.new_page(); page.goto(url)
            expect(page.locator('#document h1')).to_have_text('Returned')
            (root / 'README.md').write_text('# Silent reload')
            expect(page.locator('#document h1')).to_have_text('Silent reload')
            expect(page.locator('#notice')).to_be_hidden()
            page.close()
        print(mode + ': notifications disabled while reload continues passed')

if __name__ == '__main__':
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        for mode in ['native', 'poll']:
            exercise(browser, mode)
        browser.close()
