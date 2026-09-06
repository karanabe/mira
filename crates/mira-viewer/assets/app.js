'use strict';
const $ = id => document.getElementById(id);
const reader = $('reader');
let files = [], current = '', revision = -1, notifications = true, requestId = 0;
let noticeTimer, syncing = false, syncAgain = false;
let pending = { initial: true, changed: new Set(), reconnect: false };
let activeHistoryIndex = history.state?.mira === true && Number.isInteger(history.state.index) ? history.state.index : 0;
const historyPositions = new Map();
const MAX_SEARCH_HITS = 1000;
const MAX_MERMAID_DIAGRAMS = 100;
const narrowScreen = matchMedia('(max-width:760px)');
const mermaidRenderer = globalThis.mermaid;
let mermaidSequence = 0;
let textHits = [], textHitIndex = -1, textSearchQuery = null, textSearchTimer, textSearchTruncated = false;
if (mermaidRenderer) {
  mermaidRenderer.initialize({
    startOnLoad: false,
    securityLevel: 'strict',
    suppressErrorRendering: true,
    secure: ['securityLevel', 'startOnLoad', 'suppressErrorRendering', 'maxTextSize', 'maxEdges', 'theme', 'themeVariables', 'themeCSS', 'fontFamily', 'htmlLabels'],
    maxTextSize: 50000,
    maxEdges: 500,
    htmlLabels: false,
    theme: matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'default',
    fontFamily: 'system-ui, -apple-system, BlinkMacSystemFont, "Segoe UI", sans-serif'
  });
}
if ('scrollRestoration' in history) history.scrollRestoration = 'manual';
function notice(message, force = false) {
  if (!notifications && !force) return;
  $('notice').textContent = message; $('notice').hidden = false;
  clearTimeout(noticeTimer); noticeTimer = setTimeout(() => $('notice').hidden = true, 4500);
}
function setSidebar(open, focusSearch = false) {
  $('sidebar').hidden = !open;
  $('files-button').setAttribute('aria-expanded', String(open));
  if (open && focusSearch) $('filter').focus();
}
setSidebar(!narrowScreen.matches);
narrowScreen.addEventListener('change', event => { if (event.matches) setSidebar(false); });
async function json(url) {
  const response = await fetch(url, { cache: 'no-store' });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}
function fileList() {
  const filter = $('filter').value.toLocaleLowerCase();
  const visible = files.filter(path => path.toLocaleLowerCase().includes(filter));
  $('files').replaceChildren(...visible.map(path => {
    const a = document.createElement('a'); a.textContent = path; a.href = '/?file=' + encodeURIComponent(path); a.dataset.path = path;
    if (path === current) a.setAttribute('aria-current', 'page');
    return a;
  }));
  $('file-count').textContent = visible.length + ' / ' + files.length + ' documents';
}
function clearTextHighlights() {
  for (const mark of $('document').querySelectorAll('mark.search-hit')) mark.replaceWith(mark.textContent);
  $('document').normalize();
  textHits = []; textHitIndex = -1; textSearchTruncated = false;
}
function showTextHit(index, reveal = true) {
  for (const hit of textHits) hit.classList.remove('search-hit-current');
  if (!textHits.length) { textHitIndex = -1; $('search-count').textContent = textSearchQuery ? '0' : ''; return; }
  textHitIndex = (index + textHits.length) % textHits.length;
  textHits[textHitIndex].classList.add('search-hit-current');
  $('search-count').textContent = (textHitIndex + 1) + ' / ' + textHits.length + (textSearchTruncated ? '+' : '');
  if (reveal) textHits[textHitIndex].scrollIntoView({ block: 'center' });
}
function highlightText(query, reveal = true) {
  clearTextHighlights();
  textSearchQuery = query;
  if (!query) { $('search-count').textContent = ''; return; }
  const pattern = new RegExp(query.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'giu');
  const walker = document.createTreeWalker($('document'), NodeFilter.SHOW_TEXT);
  const nodes = [];
  while (walker.nextNode()) {
    if (!walker.currentNode.parentElement?.closest('.mermaid-diagram')) nodes.push(walker.currentNode);
  }
  for (const node of nodes) {
    const text = node.nodeValue;
    if (textHits.length >= MAX_SEARCH_HITS) {
      pattern.lastIndex = 0;
      if (pattern.test(text)) { textSearchTruncated = true; break; }
      continue;
    }
    const fragment = document.createDocumentFragment();
    let cursor = 0, matched = false;
    for (const match of text.matchAll(pattern)) {
      if (textHits.length >= MAX_SEARCH_HITS) { textSearchTruncated = true; break; }
      matched = true;
      fragment.append(text.slice(cursor, match.index));
      const mark = document.createElement('mark');
      mark.className = 'search-hit'; mark.textContent = match[0];
      fragment.append(mark); textHits.push(mark);
      cursor = match.index + match[0].length;
    }
    if (matched) {
      fragment.append(text.slice(cursor));
      node.replaceWith(fragment);
    }
    if (textSearchTruncated) break;
  }
  showTextHit(0, reveal);
}
function runTextSearch(direction = 0, reveal = true) {
  const query = $('text-search').value.trim();
  if (query !== textSearchQuery) {
    highlightText(query, reveal);
    if (direction < 0 && textHits.length) showTextHit(-1, reveal);
  } else if (direction && textHits.length) {
    showTextHit(textHitIndex + direction, reveal);
  }
}
function locationFor(path, anchor = '') {
  return '/?file=' + encodeURIComponent(path) + (anchor ? '#' + encodeURIComponent(anchor) : '');
}
function saveHistoryPosition() {
  if (!current) return;
  const saved = { path: current, scroll: reader.scrollTop };
  historyPositions.set(activeHistoryIndex, saved);
  if (history.state?.mira === true && history.state.index === activeHistoryIndex) {
    history.replaceState({ ...history.state, ...saved }, '', location.href);
  }
}
function recordHistory(path, anchor, mode) {
  if (mode === 'push') {
    saveHistoryPosition();
    for (const index of historyPositions.keys()) if (index > activeHistoryIndex) historyPositions.delete(index);
    activeHistoryIndex += 1;
    history.pushState({ mira: true, index: activeHistoryIndex, path, scroll: 0 }, '', locationFor(path, anchor));
  } else if (mode === 'replace') {
    const index = history.state?.mira === true && Number.isInteger(history.state.index) ? history.state.index : activeHistoryIndex;
    activeHistoryIndex = index;
    history.replaceState({ mira: true, index, path, scroll: 0 }, '', locationFor(path, anchor));
  }
}
function preferredFile() {
  return files.find(p => /^readme\.(md|markdown)$/i.test(p)) || files.find(p => /(^|\/)readme\.(md|markdown)$/i.test(p)) || files[0] || '';
}
function locationAnchor() {
  try { return decodeURIComponent(location.hash.slice(1)); } catch { return ''; }
}
function findHeading(id) { return [...$('document').querySelectorAll('h1,h2,h3,h4,h5,h6')].find(h => h.id === id); }
function anchorScroll(anchor) {
  if (!anchor) return;
  const heading = findHeading(anchor);
  if (heading && $('document').contains(heading)) heading.scrollIntoView({ block: 'start' });
  else notice('Anchor not found: ' + anchor, true);
}
function position() {
  const headings = [...$('document').querySelectorAll('h1,h2,h3,h4,h5,h6')];
  const top = reader.getBoundingClientRect().top;
  const heading = headings.filter(h => h.getBoundingClientRect().top <= top + 32).at(-1);
  return { scroll: reader.scrollTop, id: heading?.id, offset: heading ? heading.getBoundingClientRect().top - top : 0 };
}
function restore(saved) {
  const heading = saved.id && findHeading(saved.id);
  if (heading && $('document').contains(heading)) reader.scrollTop += heading.getBoundingClientRect().top - reader.getBoundingClientRect().top - saved.offset;
  else reader.scrollTop = saved.scroll;
}
function showMermaidError(sourceNode, message) {
  sourceNode.removeAttribute('data-mermaid-diagram');
  const failure = document.createElement('div');
  failure.className = 'mermaid-error';
  const label = document.createElement('p');
  label.textContent = message;
  sourceNode.replaceWith(failure);
  failure.append(label, sourceNode);
}
async function renderMermaidDiagrams(root, ownerRequestId) {
  const diagrams = [...root.querySelectorAll('pre[data-mermaid-diagram]')];
  if (!diagrams.length) return;
  if (!mermaidRenderer) {
    for (const diagram of diagrams) showMermaidError(diagram, 'Mermaid renderer is unavailable.');
    return;
  }
  for (const [index, sourceNode] of diagrams.entries()) {
    if (ownerRequestId !== requestId || !sourceNode.isConnected) return;
    if (index >= MAX_MERMAID_DIAGRAMS) {
      showMermaidError(sourceNode, 'Mermaid diagram limit reached; source is shown instead.');
      continue;
    }
    const renderHost = document.createElement('div');
    renderHost.className = 'mermaid-render-host';
    document.body.append(renderHost);
    try {
      const renderId = 'mira-mermaid-' + ownerRequestId + '-' + (++mermaidSequence);
      const { svg } = await mermaidRenderer.render(renderId, sourceNode.textContent, renderHost);
      if (ownerRequestId !== requestId || !sourceNode.isConnected) return;
      const diagram = document.createElement('div');
      diagram.className = 'mermaid-diagram';
      // Mermaid's strict mode sanitizes this generated SVG. CSP still blocks
      // scripts, external images, connections, frames and objects.
      diagram.innerHTML = svg;
      const svgNode = diagram.querySelector('svg');
      if (svgNode && !svgNode.hasAttribute('aria-label') && !svgNode.hasAttribute('aria-labelledby')) {
        svgNode.setAttribute('aria-label', 'Mermaid diagram');
      }
      sourceNode.replaceWith(diagram);
    } catch {
      if (ownerRequestId !== requestId || !sourceNode.isConnected) return;
      showMermaidError(sourceNode, 'Mermaid diagram could not be rendered; source is shown instead.');
    } finally {
      renderHost.remove();
    }
  }
}
async function show(path, { anchor = '', preserve = false, historyMode = 'push', scroll = null } = {}) {
  const id = ++requestId;
  const saved = preserve ? position() : null;
  if (path) recordHistory(path, anchor, historyMode);
  current = path;
  $('filename').textContent = path || 'Your documents'; fileList();
  if (!path) {
    const h = document.createElement('h1'); h.textContent = 'No Markdown files';
    const p = document.createElement('p'); p.textContent = 'Add a .md or .markdown file under this root. It will appear automatically.';
    $('document').replaceChildren(h, p); $('headings').replaceChildren(); textSearchQuery = null; runTextSearch(0, false); return;
  }
  try {
    const doc = await json('/api/document?path=' + encodeURIComponent(path));
    if (id !== requestId) return;
    // Only the application's escaped HTML renderer supplies this fragment.
    $('document').innerHTML = doc.html;
    $('headings').replaceChildren(...doc.headings.map(h => {
      const a = document.createElement('a'); a.textContent = h.text; a.href = locationFor(path, h.id); a.dataset.path = path; a.dataset.anchor = h.id; return a;
    }));
    await renderMermaidDiagrams($('document'), id);
    if (id !== requestId) return;
    textSearchQuery = null; runTextSearch(0, false);
    if (saved) restore(saved); else if (scroll !== null) reader.scrollTop = scroll; else reader.scrollTop = 0;
    if (anchor && scroll === null) anchorScroll(anchor);
    saveHistoryPosition();
  } catch (error) {
    if (id !== requestId) return;
    const h = document.createElement('h1'); h.textContent = 'Document unavailable';
    const p = document.createElement('p'); p.textContent = files.includes(path) ? error.message : 'This file was deleted, renamed or excluded. Choose a document from Files; this path will reopen if it returns.';
    $('document').replaceChildren(h, p); $('headings').replaceChildren();
    textSearchQuery = null; runTextSearch(0, false);
    notice(error.message, true);
  }
}
async function sync() {
  if (syncing) { syncAgain = true; return; }
  syncing = true;
  do {
    syncAgain = false;
    const update = pending; pending = { initial: false, changed: new Set(), reconnect: false };
    try {
      const state = await json('/api/state');
      const previous = revision; revision = state.revision; files = state.files; notifications = state.notifications;
      fileList();
      $('connection').textContent = state.issue || 'Live';
      if (state.issue) notice(state.issue, true);
      if (update.initial) {
        const query = new URLSearchParams(location.search);
        await show(query.get('file') || preferredFile(), { anchor: locationAnchor(), historyMode: 'replace' });
      } else if (!current && files.length) {
        await show(preferredFile(), { historyMode: 'replace' });
      } else if (current && (revision !== previous || update.reconnect)) {
        await show(current, { preserve: true, historyMode: 'none' });
      }
      if (previous >= 0 && revision !== previous) notice('Updated · ' + (update.changed.size ? [...update.changed].slice(0, 3).join(', ') : 'Documents synchronized'));
    } catch (error) { $('connection').textContent = 'Reconnect pending'; notice(error.message, true); }
  } while (syncAgain);
  syncing = false;
}
$('filter').addEventListener('input', () => { fileList(); setSidebar(true); });
$('filter').addEventListener('focus', () => setSidebar(true));
$('text-search').addEventListener('input', () => { clearTimeout(textSearchTimer); textSearchTimer = setTimeout(runTextSearch, 100); });
$('text-search').addEventListener('keydown', event => { if (event.key === 'Enter') { event.preventDefault(); clearTimeout(textSearchTimer); runTextSearch(event.shiftKey ? -1 : 1); } });
$('files-button').addEventListener('click', () => setSidebar($('sidebar').hidden, true));
$('close-sidebar').addEventListener('click', () => { setSidebar(false); $('files-button').focus(); });
$('back').addEventListener('click', () => { if (activeHistoryIndex > 0) history.back(); else setSidebar(true, true); });
document.addEventListener('click', event => {
  const a = event.target.closest('a[data-path]');
  if (!a || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || event.button !== 0) return;
  event.preventDefault(); const path = a.dataset.path, anchor = a.dataset.anchor || '';
  if (path === current && anchor) { recordHistory(path, anchor, 'push'); anchorScroll(anchor); saveHistoryPosition(); }
  else show(path, { anchor, historyMode: path === current ? 'replace' : 'push' });
  if (narrowScreen.matches) setSidebar(false);
});
window.addEventListener('popstate', event => {
  historyPositions.set(activeHistoryIndex, { path: current, scroll: reader.scrollTop });
  if (event.state?.mira !== true || !Number.isInteger(event.state.index)) return;
  activeHistoryIndex = event.state.index;
  const path = new URLSearchParams(location.search).get('file') || preferredFile();
  const saved = historyPositions.get(activeHistoryIndex);
  const scroll = saved?.path === path && Number.isFinite(saved.scroll)
    ? saved.scroll
    : event.state.path === path && Number.isFinite(event.state.scroll) ? event.state.scroll : null;
  show(path, { anchor: locationAnchor(), historyMode: 'none', scroll });
});
document.addEventListener('keydown', event => {
  if (event.key !== 'Escape') return;
  if (event.target === $('text-search') && $('text-search').value) {
    event.preventDefault(); clearTimeout(textSearchTimer); $('text-search').value = ''; runTextSearch();
  } else {
    setSidebar(false); reader.focus();
  }
});
const events = new EventSource('/events');
for (const kind of ['resync', 'update']) events.addEventListener(kind, event => {
  try { const update = JSON.parse(event.data); for (const path of update.changed || []) pending.changed.add(path); } catch { /* A resync still fetches the authoritative state. */ }
  if (kind === 'resync') pending.reconnect = true;
  sync();
});
events.addEventListener('watch-error', event => { $('connection').textContent = event.data; notice(event.data, true); events.close(); });
events.onerror = () => { $('connection').textContent = 'Reconnecting…'; };
