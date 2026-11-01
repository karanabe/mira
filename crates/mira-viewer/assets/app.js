'use strict';
const $ = id => document.getElementById(id);
const reader = $('reader');
let files = [], current = '', revision = -1, notifications = true, requestId = 0;
let noticeTimer, syncing = false, syncAgain = false;
let pending = { initial: true, changed: new Set(), reconnect: false };
let activeHistoryIndex = history.state?.mira === true && Number.isInteger(history.state.index) ? history.state.index : 0;
const historyPositions = new Map();
const directoryOpen = new Map();
const MAX_SEARCH_HITS = 1000;
const MAX_MERMAID_DIAGRAMS = 100;
const narrowScreen = matchMedia('(max-width:760px)');
const persistentContents = matchMedia('(min-width:1001px)');
const systemDark = matchMedia('(prefers-color-scheme: dark)');
const mermaidRenderer = globalThis.mermaid;
let mermaidSequence = 0;
let textHits = [], textHitIndex = -1, textSearchQuery = null, textSearchTimer, textSearchTruncated = false;
let themePreference = null;
try {
  const savedTheme = localStorage.getItem('mira-theme');
  if (savedTheme === 'light' || savedTheme === 'dark') themePreference = savedTheme;
} catch { /* Storage is optional. */ }
function applyTheme(dark) {
  document.documentElement.dataset.theme = dark ? 'dark' : 'light';
  $('theme-button').setAttribute('aria-pressed', String(dark));
  $('theme-button').title = dark ? 'Use light mode' : 'Use dark mode';
}
function configureMermaid() {
  if (!mermaidRenderer) return;
  const dark = document.documentElement.dataset.theme === 'dark';
  const styles = getComputedStyle(document.documentElement);
  const color = name => styles.getPropertyValue(name).trim();
  const text = color('--text'), paper = color('--paper'), accent = color('--accent');
  mermaidRenderer.initialize({
    startOnLoad: false,
    securityLevel: 'strict',
    suppressErrorRendering: true,
    secure: ['securityLevel', 'startOnLoad', 'suppressErrorRendering', 'maxTextSize', 'maxEdges', 'theme', 'themeVariables', 'themeCSS', 'fontFamily', 'htmlLabels'],
    maxTextSize: 50000,
    maxEdges: 500,
    htmlLabels: false,
    theme: 'base',
    fontFamily: styles.fontFamily,
    themeVariables: {
      darkMode: dark,
      fontSize: '16px',
      background: paper,
      primaryColor: color('--accent-soft'),
      primaryTextColor: text,
      primaryBorderColor: accent,
      secondaryColor: dark ? '#253d50' : '#e7f1fa',
      secondaryTextColor: text,
      secondaryBorderColor: dark ? '#8ebcda' : '#537d9c',
      tertiaryColor: dark ? '#413821' : '#fbf2d9',
      tertiaryTextColor: text,
      tertiaryBorderColor: dark ? '#d7bc7e' : '#92763e',
      lineColor: color('--muted'),
      textColor: text,
      mainBkg: color('--accent-soft'),
      nodeBorder: accent,
      clusterBkg: color('--bg'),
      clusterBorder: color('--line'),
      edgeLabelBackground: paper,
      actorBkg: color('--accent-soft'),
      actorBorder: accent,
      actorTextColor: text,
      actorLineColor: color('--muted'),
      signalColor: color('--muted'),
      signalTextColor: text,
      labelBoxBkgColor: paper,
      labelBoxBorderColor: color('--line'),
      labelTextColor: text,
      loopTextColor: text,
      noteBkgColor: dark ? '#413821' : '#fbf2d9',
      noteTextColor: text,
      noteBorderColor: dark ? '#d7bc7e' : '#92763e'
    }
  });
}
applyTheme(themePreference ? themePreference === 'dark' : systemDark.matches);
configureMermaid();
systemDark.addEventListener('change', event => {
  if (themePreference !== null) return;
  applyTheme(event.matches);
  configureMermaid();
  if (current) show(current, { preserve: true, historyMode: 'none' });
});
if ('scrollRestoration' in history) history.scrollRestoration = 'manual';
function notice(message, force = false) {
  if (!notifications && !force) return;
  $('notice').textContent = message; $('notice').hidden = false;
  clearTimeout(noticeTimer); noticeTimer = setTimeout(() => $('notice').hidden = true, 4500);
}
function setSidebar(open, focusSearch = false) {
  const modal = open && narrowScreen.matches;
  $('sidebar').hidden = !open;
  $('files-button').setAttribute('aria-expanded', String(open));
  $('sidebar-backdrop').hidden = !modal;
  reader.inert = modal;
  document.querySelector('.app-header').inert = modal;
  document.querySelector('.skip-link').inert = modal;
  if (modal) {
    $('sidebar').setAttribute('role', 'dialog');
    $('sidebar').setAttribute('aria-modal', 'true');
  } else {
    $('sidebar').setAttribute('role', 'complementary');
    $('sidebar').removeAttribute('aria-modal');
  }
  if (open && focusSearch) $('filter').focus();
}
function closeSidebar() {
  setSidebar(false);
  $('files-button').focus();
}
let contentsPopoverOpen = false;
function updateContentsLayout() {
  const available = $('headings').childElementCount > 0;
  if (!available) contentsPopoverOpen = false;
  const popover = available && !persistentContents.matches;
  reader.dataset.contents = String(available);
  $('contents-button').hidden = !popover;
  $('contents-button').setAttribute('aria-expanded', String(popover && contentsPopoverOpen));
  $('contents').hidden = !available || (popover && !contentsPopoverOpen);
}
function setContents(open, focusTrigger = false) {
  contentsPopoverOpen = Boolean(open);
  updateContentsLayout();
  if (focusTrigger && !$('contents-button').hidden) $('contents-button').focus();
}
setSidebar(!narrowScreen.matches);
narrowScreen.addEventListener('change', event => {
  const focusInSidebar = $('sidebar').contains(document.activeElement);
  setSidebar(!event.matches);
  if (event.matches && focusInSidebar) $('files-button').focus();
});
persistentContents.addEventListener('change', () => setContents(false));
updateContentsLayout();
$('file-shortcut').textContent = /Mac|iPhone|iPad/.test(navigator.platform) ? '⌘ K' : 'Ctrl K';
try { reader.dataset.wide = String(localStorage.getItem('mira-wide') === 'true'); } catch { /* Storage is optional. */ }
$('width-button').setAttribute('aria-pressed', String(reader.dataset.wide === 'true'));
function connection(message, state) {
  $('connection').textContent = message;
  $('connection').dataset.state = state;
  $('connection').title = state === 'live' ? 'File changes appear automatically' : message;
}
async function json(url) {
  const response = await fetch(url, { cache: 'no-store' });
  if (!response.ok) throw new Error(await response.text());
  return response.json();
}
function fileControlVisible(element) {
  // A closed directory's own summary is visible; its descendants are not.
  const container = element.matches('summary') ? element.parentElement.parentElement : element;
  return element.getClientRects().length > 0 && !container.closest('details:not([open])');
}
function fileLink(path) {
  const a = document.createElement('a'); a.href = locationFor(path); a.dataset.path = path; a.title = path;
  a.setAttribute('aria-label', path);
  const label = document.createElement('span'); label.className = 'file-label'; label.textContent = path.split('/').at(-1);
  a.append(label);
  if (path === current) a.setAttribute('aria-current', 'page');
  return a;
}
function directoryList(node, filtering) {
  const fragment = document.createDocumentFragment();
  for (const path of node.files) fragment.append(fileLink(path));
  for (const [name, child] of node.directories) {
    const details = document.createElement('details');
    details.className = 'file-directory'; details.dataset.directory = child.path;
    details.open = filtering || (directoryOpen.get(child.path) ?? false);
    details.dataset.current = String(current.startsWith(child.path + '/'));
    const summary = document.createElement('summary');
    summary.title = child.path;
    summary.setAttribute('aria-label', child.path + ' directory');
    const icon = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
    icon.classList.add('icon'); icon.setAttribute('aria-hidden', 'true');
    const use = document.createElementNS('http://www.w3.org/2000/svg', 'use');
    use.setAttribute('href', '#icon-folder'); icon.append(use);
    const label = document.createElement('span'); label.className = 'directory-name'; label.textContent = name;
    const count = document.createElement('span'); count.className = 'directory-count'; count.textContent = child.count;
    count.setAttribute('aria-hidden', 'true');
    summary.append(icon, label, count);
    const children = document.createElement('div'); children.className = 'directory-children';
    children.append(directoryList(child, filtering));
    details.append(summary, children);
    summary.addEventListener('click', () => {
      // Native Enter/Space activation also clicks the summary. Save the next
      // state synchronously: a search can replace this node before toggle fires.
      if (!filtering) directoryOpen.set(child.path, !details.open);
    });
    fragment.append(details);
  }
  return fragment;
}
function fileList() {
  const filter = $('filter').value.toLocaleLowerCase();
  const visible = files.filter(path => path.toLocaleLowerCase().includes(filter));
  const focused = $('files').contains(document.activeElement) ? document.activeElement : null;
  const focusedPath = focused?.dataset.path;
  const focusedDirectory = focused?.matches('summary') ? focused.parentElement.dataset.directory : null;
  const scroll = $('files').scrollTop;
  const root = { directories: new Map(), files: [] };
  for (const path of visible) {
    const parts = path.split('/'); parts.pop();
    let node = root, directory = '';
    for (const name of parts) {
      directory = directory ? directory + '/' + name : name;
      if (!node.directories.has(name)) node.directories.set(name, { path: directory, directories: new Map(), files: [], count: 0 });
      node = node.directories.get(name); node.count += 1;
    }
    node.files.push(path);
  }
  $('files').replaceChildren(directoryList(root, Boolean(filter)));
  if (focused) {
    const target = focusedPath
      ? [...$('files').querySelectorAll('a')].find(a => a.dataset.path === focusedPath)
      : [...$('files').querySelectorAll('summary')].find(summary => summary.parentElement.dataset.directory === focusedDirectory);
    (target && fileControlVisible(target) ? target : $('filter')).focus({ preventScroll: true });
  }
  $('files').scrollTop = scroll;
  $('files-empty').hidden = visible.length > 0;
  $('files-empty').querySelector('p').textContent = filter ? 'No matching files' : 'No documents yet';
  $('files-empty').querySelector('span').textContent = filter ? 'Try another name or clear the filter.' : 'Add a Markdown file to get started.';
  $('clear-filter').hidden = !filter;
  $('file-count').textContent = (filter ? visible.length + ' of ' : '') + files.length + (files.length === 1 ? ' document' : ' documents');
}
function updateSearchControls() {
  $('search-actions').hidden = !$('text-search').value;
  $('search-previous').disabled = $('search-next').disabled = !textHits.length;
}
function clearTextHighlights() {
  for (const mark of $('document').querySelectorAll('mark.search-hit')) mark.replaceWith(mark.textContent);
  $('document').normalize();
  textHits = []; textHitIndex = -1; textSearchTruncated = false;
}
function showTextHit(index, reveal = true) {
  updateSearchControls();
  for (const hit of textHits) hit.classList.remove('search-hit-current');
  if (!textHits.length) { textHitIndex = -1; $('search-count').textContent = textSearchQuery ? 'No matches' : ''; return; }
  textHitIndex = (index + textHits.length) % textHits.length;
  textHits[textHitIndex].classList.add('search-hit-current');
  $('search-count').textContent = (textHitIndex + 1) + ' / ' + textHits.length + (textSearchTruncated ? '+' : '');
  if (reveal) textHits[textHitIndex].scrollIntoView({ block: 'center' });
}
function highlightText(query, reveal = true) {
  clearTextHighlights();
  textSearchQuery = query;
  if (!query) { $('search-count').textContent = ''; updateSearchControls(); return; }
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
function clearTextSearch() {
  clearTimeout(textSearchTimer);
  $('text-search').value = '';
  runTextSearch();
  updateSearchControls();
  $('text-search').focus();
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
  $('back').disabled = activeHistoryIndex === 0;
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
  const heading = headings.filter(h => h.getBoundingClientRect().top <= top + document.querySelector('.document-toolbar').offsetHeight + 24).at(-1);
  return { scroll: reader.scrollTop, id: heading?.id, offset: heading ? heading.getBoundingClientRect().top - top : 0 };
}
function restore(saved) {
  const heading = saved.id && findHeading(saved.id);
  if (heading && $('document').contains(heading)) reader.scrollTop += heading.getBoundingClientRect().top - reader.getBoundingClientRect().top - saved.offset;
  else reader.scrollTop = saved.scroll;
}
let activeHeadingFrame = 0;
function updateActiveHeading() {
  activeHeadingFrame = 0;
  const headings = [...$('document').querySelectorAll('h1,h2,h3,h4,h5,h6')];
  const links = [...$('headings').querySelectorAll('a')];
  for (const link of links) link.removeAttribute('aria-current');
  if (!headings.length || !links.length) return;
  // Match the headings' scroll margin so an anchor becomes current as soon as
  // it settles below the sticky toolbar.
  const boundary = reader.getBoundingClientRect().top + document.querySelector('.document-toolbar').offsetHeight + 48;
  let active = headings[0];
  for (const heading of headings) {
    if (heading.getBoundingClientRect().top > boundary) break;
    active = heading;
  }
  links.find(link => link.dataset.anchor === active.id)?.setAttribute('aria-current', 'location');
}
function scheduleActiveHeading() {
  if (!activeHeadingFrame) activeHeadingFrame = requestAnimationFrame(updateActiveHeading);
}
function updateScrollRegions() {
  for (const region of $('document').querySelectorAll('pre, .table-scroll, .diagram-preview')) {
    if (region.scrollWidth > region.clientWidth || region.scrollHeight > region.clientHeight) {
      region.tabIndex = 0;
      region.setAttribute('role', 'group');
      const label = region.matches('pre') ? 'Code block' : region.matches('.table-scroll') ? 'Table' : 'Diagram';
      region.setAttribute('aria-label', label + ', scrollable');
    } else {
      region.removeAttribute('tabindex');
      region.removeAttribute('role');
      region.removeAttribute('aria-label');
    }
  }
}
new ResizeObserver(() => { updateScrollRegions(); scheduleActiveHeading(); }).observe($('document'));
reader.addEventListener('scroll', scheduleActiveHeading, { passive: true });
window.addEventListener('resize', scheduleActiveHeading);
const diagramDialog = $('diagram-dialog');
let expandedDiagram = null;
function sizeDiagram(svg, width, height) {
  svg.style.width = width + 'px';
  svg.style.height = height + 'px';
  svg.style.maxWidth = 'none';
}
function zoomDiagram(scale, fit = false) {
  if (!expandedDiagram) return;
  const state = expandedDiagram, viewport = $('diagram-viewport');
  const bounds = viewport.getBoundingClientRect(), before = state.svg.getBoundingClientRect();
  const centerX = bounds.left + viewport.clientWidth / 2, centerY = bounds.top + viewport.clientHeight / 2;
  const x = (centerX - before.left) / before.width, y = (centerY - before.top) / before.height;
  state.scale = Math.max(fit ? Number.EPSILON : .01, Math.min(4, scale));
  state.fit = fit;
  sizeDiagram(state.svg, state.width * state.scale, state.height * state.scale);
  const after = state.svg.getBoundingClientRect();
  viewport.scrollLeft += after.left + x * after.width - centerX;
  viewport.scrollTop += after.top + y * after.height - centerY;
  $('diagram-zoom').textContent = Math.round(state.scale * 100) + '%';
  $('diagram-zoom-out').disabled = state.scale <= .01;
  $('diagram-zoom-in').disabled = state.scale >= 4;
  $('diagram-fit').setAttribute('aria-pressed', String(fit));
}
function fitDiagram() {
  if (!expandedDiagram) return;
  const viewport = $('diagram-viewport');
  zoomDiagram(Math.min(1, (viewport.clientWidth - 48) / expandedDiagram.width, (viewport.clientHeight - 48) / expandedDiagram.height), true);
  viewport.scrollTo(0, 0);
}
function closeDiagram() {
  if (!expandedDiagram) return;
  const { svg, width, height, placeholder, trigger } = expandedDiagram;
  expandedDiagram = null;
  sizeDiagram(svg, width, height);
  placeholder.replaceWith(svg);
  diagramDialog.close();
  if (trigger.isConnected) trigger.focus({ preventScroll: true });
}
function openDiagram(svg, trigger, width, height) {
  if (expandedDiagram) return;
  // Move the SVG so its IDs, labels and marker references remain unique.
  const placeholder = document.createElement('div');
  placeholder.className = 'diagram-placeholder';
  placeholder.style.width = width + 'px';
  placeholder.style.height = height + 'px';
  svg.replaceWith(placeholder);
  $('diagram-canvas').append(svg);
  expandedDiagram = { svg, trigger, placeholder, width, height, scale: 1, fit: false };
  trigger.focus({ preventScroll: true });
  diagramDialog.showModal();
  zoomDiagram(1);
  $('diagram-viewport').scrollTo(0, 0);
}
$('diagram-close').addEventListener('click', closeDiagram);
diagramDialog.addEventListener('cancel', event => { event.preventDefault(); closeDiagram(); });
diagramDialog.addEventListener('keydown', event => {
  if (event.key === 'Tab') {
    const controls = [...diagramDialog.querySelectorAll('button:not(:disabled), [tabindex="0"]')];
    if (event.shiftKey && document.activeElement === controls[0]) { event.preventDefault(); controls.at(-1).focus(); }
    else if (!event.shiftKey && document.activeElement === controls.at(-1)) { event.preventDefault(); controls[0].focus(); }
    return;
  }
  if (event.ctrlKey || event.metaKey || event.altKey || event.isComposing) return;
  if (event.key === '+' || event.key === '=') { event.preventDefault(); zoomDiagram(expandedDiagram.scale * 1.25); }
  if (event.key === '-') { event.preventDefault(); zoomDiagram(expandedDiagram.scale / 1.25); }
  if (event.key === '0') { event.preventDefault(); zoomDiagram(1); }
});
diagramDialog.addEventListener('click', event => {
  const rect = diagramDialog.getBoundingClientRect();
  if (event.target === diagramDialog && (event.clientX < rect.left || event.clientX > rect.right || event.clientY < rect.top || event.clientY > rect.bottom)) closeDiagram();
});
$('diagram-zoom-in').addEventListener('click', () => zoomDiagram(expandedDiagram.scale * 1.25));
$('diagram-zoom-out').addEventListener('click', () => zoomDiagram(expandedDiagram.scale / 1.25));
$('diagram-reset').addEventListener('click', () => zoomDiagram(1));
$('diagram-fit').addEventListener('click', fitDiagram);
new ResizeObserver(() => { if (expandedDiagram?.fit) fitDiagram(); }).observe($('diagram-viewport'));
window.addEventListener('beforeprint', closeDiagram);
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
      const preview = document.createElement('div');
      preview.className = 'diagram-preview';
      preview.innerHTML = svg;
      const svgNode = preview.querySelector('svg');
      if (svgNode && !svgNode.hasAttribute('aria-label') && !svgNode.hasAttribute('aria-labelledby')) {
        svgNode.setAttribute('aria-label', 'Mermaid diagram');
      }
      const viewBox = svgNode.viewBox.baseVal;
      const width = viewBox.width || svgNode.width.baseVal.value || 640;
      const height = viewBox.height || svgNode.height.baseVal.value || 360;
      sizeDiagram(svgNode, width, height);
      const toolbar = document.createElement('div');
      toolbar.className = 'diagram-toolbar';
      const label = document.createElement('span');
      label.className = 'diagram-label';
      label.textContent = 'Diagram';
      const expand = document.createElement('button');
      expand.type = 'button';
      expand.className = 'diagram-expand';
      expand.textContent = 'Expand';
      expand.setAttribute('aria-label', 'Expand diagram');
      expand.setAttribute('aria-haspopup', 'dialog');
      expand.setAttribute('aria-controls', 'diagram-dialog');
      expand.addEventListener('click', () => openDiagram(svgNode, expand, width, height));
      preview.addEventListener('click', event => {
        if (!event.target.closest('a') && !getSelection()?.toString()) openDiagram(svgNode, expand, width, height);
      });
      toolbar.append(label, expand);
      diagram.append(toolbar, preview);
      sourceNode.replaceWith(diagram);
    } catch {
      if (ownerRequestId !== requestId || !sourceNode.isConnected) return;
      showMermaidError(sourceNode, 'Mermaid diagram could not be rendered; source is shown instead.');
    } finally {
      renderHost.remove();
    }
  }
}
function documentState(title, message) {
  const state = document.createElement('div'); state.className = 'document-state';
  const label = document.createElement('span'); label.className = 'state-label'; label.textContent = 'Your reading space';
  const h = document.createElement('h1'); h.textContent = title;
  const p = document.createElement('p'); p.textContent = message;
  state.append(label, h, p);
  $('document').replaceChildren(state);
  $('headings').replaceChildren();
  setContents(false);
  $('document').setAttribute('aria-busy', 'false');
  textSearchQuery = null; runTextSearch(0, false);
}
async function show(path, { anchor = '', preserve = false, historyMode = 'push', scroll = null, focus = false } = {}) {
  if (expandedDiagram) { closeDiagram(); reader.focus({ preventScroll: true }); }
  const id = ++requestId;
  const saved = preserve ? position() : null;
  if (path) recordHistory(path, anchor, historyMode);
  if (path !== current || focus) {
    const parts = path.split('/'); parts.pop();
    for (let depth = 1; depth <= parts.length; depth += 1) directoryOpen.set(parts.slice(0, depth).join('/'), true);
  }
  current = path;
  $('filename').textContent = path || 'Your documents';
  $('filename').title = path;
  document.title = path ? path.split('/').at(-1) + ' · mira' : 'mira · Markdown viewer';
  fileList();
  if (!preserve) setContents(false);
  if (!path) {
    documentState('No Markdown files', 'Add a .md or .markdown file under this root. It will appear automatically.');
    return;
  }
  $('document').setAttribute('aria-busy', 'true');
  try {
    const doc = await json('/api/document?path=' + encodeURIComponent(path));
    if (id !== requestId) return;
    // Only the application's escaped HTML renderer supplies this fragment.
    $('document').innerHTML = doc.html;
    $('headings').replaceChildren(...doc.headings.map(h => {
      const a = document.createElement('a'); a.textContent = h.text; a.href = locationFor(path, h.id); a.dataset.path = path; a.dataset.anchor = h.id; a.dataset.level = h.level; return a;
    }));
    updateContentsLayout();
    await renderMermaidDiagrams($('document'), id);
    if (id !== requestId) return;
    updateScrollRegions();
    textSearchQuery = null; runTextSearch(0, false);
    if (saved) restore(saved); else if (scroll !== null) reader.scrollTop = scroll; else reader.scrollTop = 0;
    if (anchor && scroll === null) anchorScroll(anchor);
    updateActiveHeading();
    saveHistoryPosition();
  } catch (error) {
    if (id !== requestId) return;
    documentState('Document unavailable', files.includes(path) ? error.message : 'This file was deleted, renamed or excluded. Choose a document from Files; this path will reopen if it returns.');
    notice(error.message, true);
  } finally {
    if (id === requestId) {
      $('document').setAttribute('aria-busy', 'false');
      if (focus) reader.focus({ preventScroll: true });
    }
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
      connection(state.issue || 'Live', state.issue ? 'error' : 'live');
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
    } catch (error) { connection('Reconnect pending', 'error'); notice(error.message, true); }
  } while (syncAgain);
  syncing = false;
}
$('filter').addEventListener('input', () => { fileList(); setSidebar(true); });
$('filter').addEventListener('focus', () => setSidebar(true));
$('clear-filter').addEventListener('click', () => { $('filter').value = ''; fileList(); $('filter').focus(); });
$('filter').addEventListener('keydown', event => {
  if (event.isComposing) return;
  if (event.key === 'ArrowDown') { event.preventDefault(); [...$('files').querySelectorAll('a, summary')].find(fileControlVisible)?.focus(); }
  if (event.key === 'Enter') { event.preventDefault(); [...$('files').querySelectorAll('a')].find(fileControlVisible)?.click(); }
});
$('text-search').addEventListener('input', () => { updateSearchControls(); clearTimeout(textSearchTimer); textSearchTimer = setTimeout(runTextSearch, 100); });
$('text-search').addEventListener('keydown', event => { if (event.key === 'Enter') { event.preventDefault(); clearTimeout(textSearchTimer); runTextSearch(event.shiftKey ? -1 : 1); } });
$('search-previous').addEventListener('click', () => { clearTimeout(textSearchTimer); runTextSearch(-1); });
$('search-next').addEventListener('click', () => { clearTimeout(textSearchTimer); runTextSearch(1); });
$('search-clear').addEventListener('click', clearTextSearch);
$('files-button').addEventListener('click', () => setSidebar($('sidebar').hidden, true));
$('close-sidebar').addEventListener('click', closeSidebar);
$('sidebar-backdrop').addEventListener('click', closeSidebar);
$('back').disabled = activeHistoryIndex === 0;
$('back').addEventListener('click', () => { if (activeHistoryIndex > 0) history.back(); });
$('contents-button').addEventListener('click', () => setContents(!contentsPopoverOpen));
$('theme-button').addEventListener('click', () => {
  const dark = document.documentElement.dataset.theme !== 'dark';
  themePreference = dark ? 'dark' : 'light';
  try { localStorage.setItem('mira-theme', themePreference); } catch { /* Storage is optional. */ }
  applyTheme(dark);
  configureMermaid();
  if (current) show(current, { preserve: true, historyMode: 'none' });
});
$('width-button').addEventListener('click', () => {
  const saved = position();
  const wide = reader.dataset.wide !== 'true';
  reader.dataset.wide = String(wide);
  $('width-button').setAttribute('aria-pressed', String(wide));
  try { localStorage.setItem('mira-wide', String(wide)); } catch { /* Storage is optional. */ }
  restore(saved);
  saveHistoryPosition();
});
document.querySelector('.skip-link').addEventListener('click', event => {
  event.preventDefault(); reader.focus({ preventScroll: true });
});
document.addEventListener('click', event => {
  if (contentsPopoverOpen && !$('contents').contains(event.target) && !$('contents-button').contains(event.target)) setContents(false);
  const a = event.target.closest('a[data-path]');
  if (!a || event.ctrlKey || event.metaKey || event.shiftKey || event.altKey || event.button !== 0) return;
  event.preventDefault(); const path = a.dataset.path, anchor = a.dataset.anchor || '';
  setContents(false);
  if (narrowScreen.matches) setSidebar(false);
  if (path === current && anchor) { recordHistory(path, anchor, 'push'); anchorScroll(anchor); saveHistoryPosition(); reader.focus({ preventScroll: true }); }
  else show(path, { anchor, historyMode: path === current ? 'replace' : 'push', focus: true });
});
document.addEventListener('focusin', event => {
  if (contentsPopoverOpen && !$('contents').contains(event.target) && !$('contents-button').contains(event.target)) setContents(false);
});
window.addEventListener('popstate', event => {
  historyPositions.set(activeHistoryIndex, { path: current, scroll: reader.scrollTop });
  if (event.state?.mira !== true || !Number.isInteger(event.state.index)) return;
  activeHistoryIndex = event.state.index;
  $('back').disabled = activeHistoryIndex === 0;
  const path = new URLSearchParams(location.search).get('file') || preferredFile();
  const saved = historyPositions.get(activeHistoryIndex);
  const scroll = saved?.path === path && Number.isFinite(saved.scroll)
    ? saved.scroll
    : event.state.path === path && Number.isFinite(event.state.scroll) ? event.state.scroll : null;
  show(path, { anchor: locationAnchor(), historyMode: 'none', scroll });
});
document.addEventListener('keydown', event => {
  if (diagramDialog.open) return;
  if ((event.ctrlKey || event.metaKey) && !event.altKey && event.key.toLowerCase() === 'k') {
    event.preventDefault(); setSidebar(true, true); $('filter').select(); return;
  }
  if (event.key === 'Tab' && narrowScreen.matches && !$('sidebar').hidden) {
    const controls = [...$('sidebar').querySelectorAll('button, input, a[href], summary')].filter(element => !element.disabled && fileControlVisible(element));
    const first = controls[0], last = controls.at(-1);
    if (event.shiftKey && document.activeElement === first) { event.preventDefault(); last.focus(); }
    else if (!event.shiftKey && document.activeElement === last) { event.preventDefault(); first.focus(); }
    return;
  }
  if (event.key !== 'Escape') return;
  if (contentsPopoverOpen) {
    event.preventDefault(); setContents(false, true);
  } else if (event.target.closest('.document-search') && $('text-search').value) {
    event.preventDefault(); clearTextSearch();
  } else if (!$('sidebar').hidden) {
    event.preventDefault(); closeSidebar();
  } else {
    reader.focus({ preventScroll: true });
  }
});
const events = new EventSource('/events');
for (const kind of ['resync', 'update']) events.addEventListener(kind, event => {
  try { const update = JSON.parse(event.data); for (const path of update.changed || []) pending.changed.add(path); } catch { /* A resync still fetches the authoritative state. */ }
  if (kind === 'resync') pending.reconnect = true;
  sync();
});
events.addEventListener('watch-error', event => { connection(event.data, 'error'); notice(event.data, true); events.close(); });
events.onerror = () => { connection('Reconnecting…', 'connecting'); };
