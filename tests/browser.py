#!/usr/bin/env python3
"""Optional real-browser acceptance suite. Requires Python Playwright + Chromium.
Run: python tests/browser.py [path/to/mira]. No Node is used by the product.
"""
import contextlib
import json
import pathlib
import re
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
def server(root, mode='native', silent=False, include_ignored=False, color=None):
    args = [str(BINARY), '--ui', 'web', '--root', str(root), '--port', '0', '--watch', mode, '--poll-interval', '100']
    if silent:
        args.append('--no-notifications')
    if include_ignored:
        args.append('--include-ignored')
    if color:
        args.extend(['--color', color])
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
            assert width_at_1280 <= 780 and width_at_1600 <= 780, (width_at_1280, width_at_1600)
            page.get_by_role('button', name='Wide view').click()
            expect(page.get_by_role('button', name='Wide view')).to_have_attribute('aria-pressed', 'true')
            width_at_1600 = page.locator('#document').evaluate('(element) => element.getBoundingClientRect().width')
            assert width_at_1600 > width_at_1280 + 200, (width_at_1280, width_at_1600)
            page.set_viewport_size({'width': 1280, 'height': 900})
            expect(page.locator('#close-sidebar')).to_have_attribute('aria-label', 'Collapse file sidebar')
            page.locator('#close-sidebar').click()
            expect(page.locator('#sidebar')).to_be_hidden()
            expect(page.locator('#files-button')).to_have_attribute('aria-expanded', 'false')
            page.keyboard.press('Control+k')
            expect(page.get_by_role('searchbox', name='Find a file', exact=True)).to_be_focused()
            page.locator('#filter').fill('ignored')
            expect(page.locator('#sidebar')).to_be_visible()
            expect(page.locator('#files a')).to_have_count(1)
            page.locator('#files a', has_text='ignored.md').click()
            expect(page.locator('#document h1')).to_have_text('Ignored document')
            table_width = page.locator('#document table').evaluate('(element) => element.getBoundingClientRect().width')
            document_width = page.locator('#document').evaluate('(element) => element.getBoundingClientRect().width')
            assert abs(table_width - document_width) <= 2, (table_width, document_width)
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
            page.get_by_role('button', name='Next match', exact=True).click()
            expect(page.locator('#search-count')).to_have_text('2 / 80')
            page.get_by_role('button', name='Previous match', exact=True).click()
            expect(page.locator('#search-count')).to_have_text('1 / 80')
            page.locator('#text-search').fill('no-such-phrase')
            expect(page.locator('#search-count')).to_have_text('No matches')
            expect(page.get_by_role('button', name='Next match', exact=True)).to_be_disabled()
            page.get_by_role('button', name='Clear text search').click()
            expect(page.locator('#document mark.search-hit')).to_have_count(0)
            expect(page.locator('#text-search')).to_be_focused()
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

def markdown_typography(browser):
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        (root / 'README.md').write_text(
            '# 手順\n\n- [x] ' + 'この項目には長い説明があります。' * 5
            + '\n- [ ] 次の項目\n\n'
            + '| プラン | 説明 | 料金 |\n| --- | --- | ---: |\n'
            + '| 標準 | ' + '設定をチームで共有できます。' * 5 + ' | 2,000 |\n\n'
            + '```rust title="example"\nlet n = 1;\n```\n'
        )
        with server(root) as url:
            page = browser.new_page(viewport={'width': 390, 'height': 844}, color_scheme='dark')
            page.goto(url)
            tasks = page.get_by_role('checkbox', name='Task')
            expect(tasks).to_have_count(2)
            expect(tasks.first).to_be_checked()
            expect(tasks.first).to_be_disabled()
            expect(tasks.last).not_to_be_checked()
            label = page.locator('#document li > p').first
            label_box = label.bounding_box()
            checkbox = tasks.first.bounding_box()
            assert label_box['height'] > 2 * checkbox['height']
            assert label_box['x'] > checkbox['x'] + checkbox['width']
            assert label_box['y'] <= checkbox['y'] < label_box['y'] + 2 * checkbox['height']
            # Prices stay together alongside a long wrapping description.
            price = page.get_by_role('cell', name='2,000')
            assert price.evaluate('''cell => {
                const range = document.createRange();
                range.selectNodeContents(cell);
                return range.getClientRects().length === 1;
            }''')
            code = page.locator('#document pre code')
            assert code.evaluate("e => getComputedStyle(e, '::before').content") == '"rust"'
            assert code.text_content() == 'let n = 1;\n'
            assert page.locator('#reader').evaluate('(e) => e.scrollWidth <= e.clientWidth')
            page.close()

def reading_interface(browser):
    """Exercise the reading layout and keyboard/touch navigation independently of watchers."""
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        (root / 'sub').mkdir()
        (root / 'README.md').write_text('# Reading space\n\nA calm place to read. 日本語の文章も読みやすく。\n\n'
                                       + 'A paragraph with [a link](sub/notes.md).\n\n' * 30
                                       + '## Further reading\n\n' + 'More content.\n\n' * 30)
        (root / 'sub/notes.md').write_text('# Notes\n\n```text\n' + 'long-code-' * 100
                                          + '\n```\n\n| ' + ' | '.join('Column ' + str(i) for i in range(12))
                                          + ' |\n|' + '---|' * 12 + '\n| ' + ' | '.join(['Value'] * 12) + ' |')
        (root / 'plain.md').write_text('A document without headings.')
        with server(root) as url:
            context = browser.new_context(viewport={'width': 1440, 'height': 900}, color_scheme='light')
            page = context.new_page()
            errors = []
            page.on('pageerror', lambda error: errors.append(str(error)))
            page.goto(url)
            expect(page.locator('#document')).to_have_attribute('aria-busy', 'false')
            expect(page.get_by_role('button', name='Back', exact=True)).to_be_disabled()
            expect(page).to_have_title('README.md · mira')
            expect(page.locator('html')).to_have_attribute('data-color', 'purple')
            theme_button = page.get_by_role('button', name='Dark mode')
            expect(theme_button).to_have_attribute('aria-pressed', 'false')
            theme_button.click()
            expect(page.locator('html')).to_have_attribute('data-theme', 'dark')
            expect(theme_button).to_have_attribute('aria-pressed', 'true')
            page.reload()
            expect(theme_button).to_have_attribute('aria-pressed', 'true')
            theme_button.click()
            expect(page.locator('html')).to_have_attribute('data-theme', 'light')
            page.evaluate("localStorage.removeItem('mira-theme')")
            page.reload()
            expect(theme_button).to_have_attribute('aria-pressed', 'false')
            page.keyboard.press('Tab')
            expect(page.get_by_role('link', name='Skip to document')).to_be_focused()
            before_skip = page.url
            page.keyboard.press('Enter')
            expect(page.get_by_role('main')).to_be_focused()
            assert page.url == before_skip
            # Contents stays beside the document on wide screens and scales down
            # before switching to a non-shifting popover on compact screens.
            contents = page.get_by_role('navigation', name='Document contents')
            expect(contents).to_be_visible()
            expect(page.get_by_role('button', name='Contents')).to_be_hidden()
            reading_link = contents.get_by_role('link', name='Reading space')
            further_link = contents.get_by_role('link', name='Further reading')
            expect(reading_link).to_have_attribute('aria-current', 'location')
            document_box = page.locator('#document').bounding_box()
            contents_box = page.locator('#contents').bounding_box()
            assert document_box and contents_box
            assert contents_box['x'] >= document_box['x'] + document_box['width'], (document_box, contents_box)
            page.locator('#reader').evaluate('(element) => { element.scrollTop = 600; }')
            sticky_contents_y = page.locator('#contents').bounding_box()['y']
            page.locator('#reader').evaluate('(element) => { element.scrollTop = 800; }')
            assert abs(page.locator('#contents').bounding_box()['y'] - sticky_contents_y) <= 1
            page.locator('#reader').evaluate('(element) => { element.scrollTop = element.scrollHeight; }')
            expect(further_link).to_have_attribute('aria-current', 'location')
            expect(reading_link).not_to_have_attribute('aria-current', 'location')
            page.locator('#reader').evaluate('(element) => { element.scrollTop = 0; }')
            expect(reading_link).to_have_attribute('aria-current', 'location')
            wide_contents_width = contents_box['width']
            page.set_viewport_size({'width': 1100, 'height': 900})
            compact_contents_width = page.locator('#contents').bounding_box()['width']
            assert compact_contents_width < wide_contents_width, (compact_contents_width, wide_contents_width)
            page.set_viewport_size({'width': 1000, 'height': 900})
            expect(contents).to_be_hidden()
            expect(page.get_by_role('button', name='Contents')).to_be_visible()
            before = page.locator('#document h1').bounding_box()
            page.get_by_role('button', name='Contents').click()
            expect(contents).to_be_visible()
            assert page.locator('#document h1').bounding_box() == before
            page.keyboard.press('Escape')
            expect(page.get_by_role('button', name='Contents')).to_be_focused()
            expect(contents).to_be_hidden()
            page.get_by_role('button', name='Contents').click()
            contents.get_by_role('link', name='Further reading').click()
            expect(contents).to_be_hidden()
            expect(page.locator('#headings a[data-anchor="further-reading"]')).to_have_attribute('aria-current', 'location')
            heading = page.locator('#document h2').bounding_box()
            toolbar = page.locator('.document-toolbar').bounding_box()
            assert heading['y'] >= toolbar['y'] + toolbar['height'], (heading, toolbar)
            expect(page.get_by_role('main')).to_be_focused()
            page.get_by_role('button', name='Wide view').click()
            page.reload()
            expect(page.get_by_role('button', name='Wide view')).to_have_attribute('aria-pressed', 'true')
            page.get_by_role('button', name='Wide view').click()
            page.get_by_role('searchbox', name='Find a file', exact=True).fill('does-not-exist')
            expect(page.get_by_text('No matching files', exact=True)).to_be_visible()
            page.get_by_role('button', name='Clear filter', exact=True).click()
            expect(page.locator('#files a')).to_have_count(3)
            page.get_by_role('searchbox', name='Find a file', exact=True).fill('plain')
            page.keyboard.press('Enter')
            expect(page.locator('#document')).to_have_text('A document without headings.')
            expect(page.locator('#contents')).to_be_hidden()
            page.locator('#filter').fill('')
            # The mobile drawer contains focus and returns it to its trigger.
            page.set_viewport_size({'width': 390, 'height': 844})
            expect(page.locator('#sidebar')).to_be_hidden()
            page.get_by_role('button', name='Toggle files').click()
            expect(page.get_by_role('dialog', name='File navigation')).to_be_visible()
            expect(page.locator('#filter')).to_be_focused()
            page.get_by_role('button', name='Collapse file sidebar').focus()
            page.keyboard.press('Shift+Tab')
            expect(page.locator('summary[aria-label="sub directory"]')).to_be_focused()
            page.keyboard.press('Tab')
            expect(page.get_by_role('button', name='Collapse file sidebar')).to_be_focused()
            page.keyboard.press('Escape')
            expect(page.get_by_role('button', name='Toggle files')).to_be_focused()
            expect(page.locator('#sidebar')).to_be_hidden()
            page.get_by_role('button', name='Toggle files').click()
            page.locator('#sidebar-backdrop').click(position={'x': 380, 'y': 300})
            expect(page.locator('#sidebar')).to_be_hidden()
            page.keyboard.press('Control+k')
            page.locator('summary[aria-label="sub directory"]').click()
            page.get_by_role('link', name='sub/notes.md', exact=True).click()
            expect(page.locator('#document h1')).to_have_text('Notes')
            expect(page.locator('#sidebar')).to_be_hidden()
            expect(page.get_by_role('main')).to_be_focused()
            # Wide content scrolls locally, leaving the document and tools within the viewport.
            for width in [320, 390, 768, 1024, 1600]:
                page.set_viewport_size({'width': width, 'height': 900})
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth'), width
                assert page.locator('#reader').evaluate('(e) => e.scrollWidth <= e.clientWidth'), width
            page.set_viewport_size({'width': 390, 'height': 844})
            assert page.locator('#document pre').evaluate('(e) => e.scrollWidth > e.clientWidth')
            assert page.locator('.table-scroll').evaluate('(e) => e.scrollWidth > e.clientWidth')
            page.get_by_role('group', name='Code block, scrollable').focus()
            page.keyboard.press('ArrowRight')
            page.wait_for_function("() => document.querySelector('#document pre').scrollLeft > 0")
            page.get_by_role('group', name='Table, scrollable').focus()
            page.keyboard.press('ArrowRight')
            page.wait_for_function("() => document.querySelector('.table-scroll').scrollLeft > 0")
            contents_button = page.get_by_role('button', name='Contents')
            expect(contents_button).to_be_visible()
            assert contents_button.bounding_box()['width'] <= 44
            contents_button.click()
            mobile_contents_box = page.locator('#contents').bounding_box()
            assert mobile_contents_box['x'] >= 0
            assert mobile_contents_box['x'] + mobile_contents_box['width'] <= 390
            page.keyboard.press('Escape')
            page.get_by_role('searchbox', name='Find text in document').fill('missing')
            expect(page.locator('#search-count')).to_have_text('No matches')
            assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
            page.keyboard.press('Escape')
            expect(page.locator('#text-search')).to_have_value('')
            # With no saved override, follow the OS palette and hide application chrome in print output.
            page.emulate_media(color_scheme='dark')
            expect(theme_button).to_have_attribute('aria-pressed', 'true')
            assert page.locator('#reader').evaluate('(e) => getComputedStyle(e).backgroundColor') == 'rgb(35, 31, 44)'
            page.emulate_media(media='print', color_scheme='light')
            expect(page.locator('.app-header')).to_be_hidden()
            expect(page.locator('.document-toolbar')).to_be_hidden()
            expect(page.locator('#document h1')).to_be_visible()
            assert not errors, errors
            context.close()
        # An empty root recovers automatically when the first document arrives.
        with tempfile.TemporaryDirectory() as empty:
            with server(pathlib.Path(empty)) as url:
                page = browser.new_page(color_scheme='light')
                page.goto(url)
                expect(page.locator('#document h1')).to_have_text('No Markdown files')
                expect(page.locator('#document')).to_have_attribute('aria-busy', 'false')
                expect(page.locator('#contents')).to_be_hidden()
                (pathlib.Path(empty) / 'first.md').write_text('# First document')
                expect(page.locator('#document h1')).to_have_text('First document')
                page.close()
        palettes = {
            'purple': ('rgb(109, 75, 176)', 'rgb(197, 165, 243)'),
            'yellow': ('rgb(137, 100, 0)', 'rgb(231, 197, 87)'),
            'red': ('rgb(164, 66, 75)', 'rgb(239, 155, 163)'),
            'blue': ('rgb(52, 109, 165)', 'rgb(136, 188, 237)'),
            'green': ('rgb(53, 118, 80)', 'rgb(130, 201, 156)'),
            'gray': ('rgb(89, 99, 111)', 'rgb(190, 196, 202)'),
        }
        for color, (light_accent, dark_accent) in palettes.items():
            with server(root, color=color) as url:
                page = browser.new_page(color_scheme='light')
                page.goto(url)
                expect(page.locator('html')).to_have_attribute('data-color', color)
                current_file = page.locator('#files a[aria-current="page"]')
                assert current_file.evaluate('(element) => getComputedStyle(element).color') == light_accent
                page.get_by_role('button', name='Dark mode').click()
                assert current_file.evaluate('(element) => getComputedStyle(element).color') == dark_accent
                page.close()
        print('reading interface: layout, active contents, color palettes, theme toggle, keyboard, mobile, overflow, print and empty state passed')

def diagram_viewer(browser):
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        source = (pathlib.Path(__file__).parent / 'fixtures/diagrams.md').read_text()
        (root / 'README.md').write_text(source)
        with server(root) as url:
            page = browser.new_page(viewport={'width': 1280, 'height': 900}, color_scheme='light')
            errors = []
            page.on('pageerror', lambda error: errors.append(str(error)))
            page.goto(url)
            expect(page.locator('#document')).to_have_attribute('aria-busy', 'false')
            diagrams = page.locator('.mermaid-diagram')
            expect(diagrams).to_have_count(4)
            expect(page.locator('.mermaid-error')).to_have_count(0)
            preview = diagrams.first.locator('.diagram-preview')
            svg = preview.locator('svg')
            width = svg.evaluate('(e) => e.viewBox.baseVal.width')
            assert abs(svg.bounding_box()['width'] - width) < 1
            assert preview.evaluate('(e) => e.scrollWidth > e.clientWidth')
            # Source accessibility metadata, colors and meaningful shapes survive theming.
            expect(svg).to_have_attribute('aria-labelledby', re.compile('.+'))
            assert diagrams.last.locator('.custom > rect').evaluate('(e) => getComputedStyle(e).fill') == 'rgb(18, 52, 86)'
            expect(diagrams.last.locator('.node polygon')).to_have_count(1)
            expect(diagrams.last.locator('.node circle')).to_have_count(1)
            preview.scroll_into_view_if_needed()
            page.screenshot(path='/tmp/mira-diagram-light.png')
            trigger = diagrams.first.get_by_role('button', name='Expand diagram')
            dialog = page.get_by_role('dialog', name='Diagram', exact=True)
            # A click on the picture opens actual size, without duplicate SVG IDs.
            preview.click(position={'x': 40, 'y': 40})
            expect(dialog).to_be_visible()
            expect(page.get_by_role('button', name='Close diagram')).to_be_focused()
            expanded = page.locator('#diagram-canvas > svg')
            expect(preview.locator('svg')).to_have_count(0)
            assert abs(expanded.bounding_box()['width'] - width) < 1
            assert page.evaluate('''() => {
                const ids = [...document.querySelectorAll('[id]')].map(e => e.id);
                return ids.length === new Set(ids).size;
            }''')
            page.get_by_role('button', name='Zoom in', exact=True).click()
            expect(page.locator('#diagram-zoom')).to_have_text('125%')
            assert abs(expanded.bounding_box()['width'] - width * 1.25) < 1
            page.keyboard.press('-')
            expect(page.locator('#diagram-zoom')).to_have_text('100%')
            page.get_by_role('button', name='Fit', exact=True).click()
            viewport = page.locator('#diagram-viewport')
            assert viewport.evaluate('(e) => e.scrollWidth <= e.clientWidth && e.scrollHeight <= e.clientHeight')
            page.screenshot(path='/tmp/mira-diagram-expanded.png')
            # Fit follows viewport resizing, including phones; 0 restores readable text.
            for viewport_width in [320, 390, 768, 1600]:
                page.set_viewport_size({'width': viewport_width, 'height': 844})
                page.wait_for_function('''() => {
                    const e = document.getElementById('diagram-viewport');
                    return e.scrollWidth <= e.clientWidth && e.scrollHeight <= e.clientHeight;
                }''')
                assert page.evaluate('document.documentElement.scrollWidth <= innerWidth')
            page.set_viewport_size({'width': 390, 'height': 844})
            page.keyboard.press('0')
            expect(page.locator('#diagram-zoom')).to_have_text('100%')
            viewport.focus()
            page.keyboard.press('ArrowRight')
            page.wait_for_function("() => document.getElementById('diagram-viewport').scrollLeft > 0")
            page.screenshot(path='/tmp/mira-diagram-mobile.png')
            for _ in range(9):
                page.keyboard.press('Tab')
                assert dialog.evaluate('(e) => e.contains(document.activeElement)')
            page.keyboard.press('Escape')
            expect(dialog).to_be_hidden()
            expect(trigger).to_be_focused()
            assert abs(svg.bounding_box()['width'] - width) < 1
            # Inline overflow remains local on small screens and supports keyboard scrolling.
            assert page.locator('#reader').evaluate('(e) => e.scrollWidth <= e.clientWidth')
            preview.focus()
            page.keyboard.press('ArrowRight')
            page.wait_for_function("() => document.querySelector('.diagram-preview').scrollLeft > 0")
            # Each diagram can open independently using native button keyboard activation.
            second_trigger = diagrams.nth(1).get_by_role('button', name='Expand diagram')
            second_trigger.focus()
            page.keyboard.press('Enter')
            expect(dialog).to_be_visible()
            expect(expanded).to_contain_text('地球 / Earth')
            page.get_by_role('button', name='Close diagram').click()
            expect(second_trigger).to_be_focused()
            page.set_viewport_size({'width': 1280, 'height': 900})
            page.get_by_role('button', name='Dark mode').click()
            expect(page.locator('#document')).to_have_attribute('aria-busy', 'false')
            expect(diagrams).to_have_count(4)
            assert diagrams.last.locator('.custom > rect').evaluate('(e) => getComputedStyle(e).fill') == 'rgb(18, 52, 86)'
            preview.scroll_into_view_if_needed()
            page.screenshot(path='/tmp/mira-diagram-dark.png')
            # Refresh closes the stale expanded view and renders the new source.
            trigger.click()
            (root / 'README.md').write_text(source.replace('Observe))', 'Observe again))'))
            expect(dialog).to_be_hidden(timeout=10000)
            expect(diagrams.first).to_contain_text('Observe again')
            expect(page.locator('#diagram-canvas svg')).to_have_count(0)
            expect(page.locator('#document')).to_have_attribute('aria-busy', 'false')
            # Printing restores an expanded SVG to the document and fits it to paper.
            trigger.click()
            page.evaluate("window.dispatchEvent(new Event('beforeprint'))")
            page.emulate_media(media='print')
            expect(dialog).to_be_hidden()
            expect(svg).to_be_visible()
            expect(trigger).to_be_hidden()
            assert svg.bounding_box()['width'] <= diagrams.first.bounding_box()['width']
            assert not errors, errors
            page.close()
        print('diagrams: celestial themes, source styles, natural size, zoom, fit, keyboard, mobile, refresh and print passed')

def directory_navigation(browser):
    with tempfile.TemporaryDirectory() as temp:
        root = pathlib.Path(temp)
        (root / 'docs/api').mkdir(parents=True)
        (root / 'examples').mkdir()
        (root / 'specs & notes').mkdir()
        (root / 'README.md').write_text('# Home\n\n[API guide](docs/api/guide.md)')
        (root / 'docs/guide.md').write_text('# Documentation')
        (root / 'docs/api/guide.md').write_text('# API guide')
        (root / 'examples/guide.md').write_text('# Example guide')
        (root / 'specs & notes/手順.md').write_text('# 日本語の手順')
        with server(root) as url:
            page = browser.new_page(viewport={'width': 1280, 'height': 900})
            page.goto(url)
            expect(page.locator('#document h1')).to_have_text('Home')
            docs = page.locator('details[data-directory="docs"]')
            api = page.locator('details[data-directory="docs/api"]')
            examples = page.locator('details[data-directory="examples"]')
            docs_toggle = docs.locator(':scope > summary')
            api_toggle = api.locator(':scope > summary')
            example_toggle = examples.locator(':scope > summary')
            nested_link = page.get_by_role('link', name='docs/api/guide.md', exact=True)
            search = page.get_by_role('searchbox', name='Find a file', exact=True)
            # Initial navigation shows the root files and closed directory groups.
            expect(docs_toggle).to_be_visible()
            expect(docs_toggle.locator('.directory-count')).to_have_text('2')
            expect(page.get_by_role('link', name='docs/guide.md', exact=True)).to_be_hidden()
            expect(api_toggle).to_be_hidden()
            docs_toggle.focus()
            page.keyboard.press('Enter')
            expect(api_toggle).to_be_visible()
            expect(nested_link).to_be_hidden()
            api_toggle.focus()
            page.keyboard.press('Space')
            expect(nested_link).to_be_visible()
            # Search reveals matching ancestors without replacing the normal open state.
            search.fill('GUIDE')
            expect(page.locator('#files a:visible')).to_have_count(3)
            expect(page.get_by_role('link', name='examples/guide.md', exact=True)).to_be_visible()
            search.fill('')
            expect(nested_link).to_be_visible()
            expect(page.get_by_role('link', name='examples/guide.md', exact=True)).to_be_hidden()
            docs_toggle.click()
            search.fill('docs/api')
            expect(nested_link).to_be_visible()
            expect(page.locator('#files a:visible')).to_have_count(1)
            search.fill('')
            expect(api_toggle).to_be_hidden()
            # Live file changes keep directory state and keyboard focus intact.
            example_toggle.focus()
            (root / 'examples/new.md').write_text('# New example')
            expect(example_toggle.locator('.directory-count')).to_have_text('2')
            expect(example_toggle).to_be_focused()
            expect(page.get_by_role('link', name='examples/new.md', exact=True)).to_be_hidden()
            # Document links reveal the selected file's ancestors, including closed groups.
            page.locator('#document').get_by_role('link', name='API guide').click()
            expect(page.locator('#document h1')).to_have_text('API guide')
            expect(nested_link).to_be_visible()
            expect(nested_link).to_have_attribute('aria-current', 'page')
            docs_toggle.click()
            (root / 'docs/api/guide.md').write_text('# API guide updated')
            expect(page.locator('#document h1')).to_have_text('API guide updated')
            expect(api_toggle).to_be_hidden()
            search.fill('docs/api')
            page.keyboard.press('Enter')
            expect(page.locator('#document')).to_have_attribute('aria-busy', 'false')
            search.fill('')
            expect(nested_link).to_be_visible()
            # Filtering keeps full paths unambiguous, including Unicode and punctuation.
            search.fill('手順')
            expect(page.locator('summary[aria-label="specs & notes directory"]')).to_be_visible()
            page.keyboard.press('Enter')
            expect(page.locator('#document h1')).to_have_text('日本語の手順')
            search.fill('')
            (root / 'examples/new.md').rename(root / 'docs/moved.md')
            expect(example_toggle.locator('.directory-count')).to_have_text('1')
            expect(docs_toggle.locator('.directory-count')).to_have_text('3')
            (root / 'examples/guide.md').unlink()
            expect(example_toggle).to_have_count(0)
            # A direct URL opens every ancestor on first load as well.
            page.goto(url + '/?file=docs%2Fapi%2Fguide.md')
            expect(page.locator('#document h1')).to_have_text('API guide updated')
            expect(nested_link).to_be_visible()
            page.close()
        print('directory navigation: hierarchy, keyboard disclosure, filtering, state retention, live counts, rename and active-file reveal passed')

if __name__ == '__main__':
    with sync_playwright() as playwright:
        browser = playwright.chromium.launch(headless=True)
        markdown_typography(browser)
        reading_interface(browser)
        diagram_viewer(browser)
        directory_navigation(browser)
        for mode in ['native', 'poll']:
            exercise(browser, mode)
        browser.close()
