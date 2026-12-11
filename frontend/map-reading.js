import { icon } from './art.js';
import { getLanguage, tr } from './i18n.js';
import { addressOf, formatValue } from './table-engine.js';
import { noteWorkbooks } from './board-tables.js';
import { paintMetricPreview } from './map-metrics.js';
import { taskMarker, taskStateOf } from './note-lists.js';
import { taskTextContainer } from './task-preview.js';
import { agentTaskInfo } from './agent-tasks.js';
import { agentTaskStatusLabel } from './agent-task-list.js';
import { containsPoint } from './icons/node-art.js';
import { attachmentName } from './note-attachment.js';

const textBlocks = new Set(['paragraph', 'heading', 'subheading', 'quote']);
const raster = /^data:image\/(?:png|jpe?g|gif|webp|bmp|avif);base64,/i;
const excerptLength = 960;
const clip = (value, limit) => value.length <= limit ? value : value.slice(0, limit - 1) + '…';
const labelFor = text => clip(text.trim().replace(/\s+/g, ' '), 46);
const isReadable = note => !!note && !Object.hasOwn(note, 'sealed');

// Text blocks do not have persistent IDs. A compact content fingerprint keeps
// a chosen passage attached to its text when another paragraph is inserted.
function fingerprint(value) {
  let hash = 2166136261;
  for (let i = 0; i < value.length; i++) hash = Math.imul(hash ^ value.charCodeAt(i), 16777619);
  return (hash >>> 0).toString(36);
}

export function readingFragments(note) {
  if (!isReadable(note)) return [];
  const fragments = [], counts = new Map(), tableGroups = new Map();
  let books;
  function add(base, path, content) {
    const count = counts.get(base) || 0;
    counts.set(base, count + 1);
    fragments.push({key:count ? base + '/' + count : base, path, ...content});
  }
  function addText(block, path, base, target) {
    const code = block.type === 'code';
    const full = code ? block.text : block.type === 'attachment' ? attachmentName(block) : block.runs?.map(run => run?.text || '').join('');
    if (typeof full !== 'string' || !full.trim()) return;
    const text = clip(full.trim(), excerptLength);
    const taskState = taskStateOf(block);
    add(base + '/' + fingerprint(text), path, {
      kind:code ? 'code' : 'text', text, taskState, label:labelFor(taskState ? taskMarker(taskState) + ' ' + text : text), target,
      heading:block.type === 'heading' || block.type === 'subheading'
    });
  }
  function addImage(block, path, base) {
    if (typeof block.src !== 'string' || !raster.test(block.src)) return;
    const alt = String(block.alt || '').trim();
    const key = base || 'image/' + block.src.length + '/' + fingerprint(block.src.slice(-96));
    add(key, path, {kind:'image', src:block.src, alt, label:labelFor(alt) || tr('Изображение','Image')});
  }
  function tableRows(group, item) {
    if (!books) {
      books = noteWorkbooks();
      for (const [owner, tables] of tableGroups) books.register(owner, tables);
    }
    const workbook = books.workbook(group, tableGroups.get(group));
    return Array.from({length:Math.min(4, item.rows || 5)}, (_, row) =>
      Array.from({length:Math.min(4, item.cols || 4)}, (_, col) =>
        clip(formatValue(workbook.value(item.id, addressOf(row, col)), getLanguage()), 100)));
  }
  function addBoard(board, path, isCanvas = false) {
    const elements = (board?.elements || []).filter(Boolean);
    const tables = elements.filter(el => el.type === 'table' && typeof el.name === 'string');
    if (tables.length) tableGroups.set(path, tables);
    if (elements.some(el => !['text','image','table'].includes(el.type)) || board?.strokes?.length) {
      // Drawings can contain overlapping labels, shapes and connectors. Show the composition as drawn.
      add('drawing/' + (elements[0]?.id || path), path, {kind:'drawing', board, label:tr('Рисунок','Drawing')});
    }
    for (const [index, el] of elements.entries()) {
      const base = 'object/' + (el.id || path + '/' + index);
      const at = path + '/' + index;
      if (el.type === 'table' && typeof el.name === 'string') {
        add(base, at, {kind:'table', label:labelFor(el.name), rows:() => tableRows(path, el),
          headerRows:el.headerRows || [], headerCols:el.headerCols || []});
      } else if (el.type === 'image') addImage(el, at, base);
      else if (el.type === 'text' && Array.isArray(el.body)) {
        el.body.forEach((b, i) => {
          if (!b) return;
          if (b.type === 'image') return addImage(b, at + '/' + i, base + '/image/' + i);
          if (!textBlocks.has(b.type) && b.type !== 'code') return;
          const match = {kind:'body', ranges:[{index:i, start:0, end:1}]};
          addText(b, at + '/' + i, base, isCanvas ? {kind:'canvasText', id:el.id, match} : null);
        });
      } else if (el.type === 'text' || el.label) {
        const text = el.text || el.label;
        if (typeof text !== 'string' || !text.trim()) continue;
        add(base, at, {kind:'text', text:clip(text.trim(), excerptLength), label:labelFor(text),
          target:isCanvas && !el.folderPath ? {kind:'canvasLabel', id:el.id, start:0, end:1} : null});
      }
    }
  }
  if (note.type === 'data') {
    addText({type:'code',text:note.dataText.slice(0,excerptLength+1)},'data','data',{kind:'data',start:0,end:0});
  } else if (note.type === 'canvas') addBoard(note.board, 'canvas', true);
  else {
    const body = note.body?.length ? note.body : String(note.plain || '').split('\n').map(text => ({type:'paragraph', runs:[{text}]}));
    body.forEach((block, i) => {
      if (!block) return;
      const path = 'body/' + i;
      if (textBlocks.has(block.type) || block.type === 'code' || block.type === 'attachment')
        addText(block, path, block.type, {kind:'body', ranges:[{index:i, start:0, end:1}]});
      else if (block.type === 'image') addImage(block, path);
      else if (block.type === 'drawing') addBoard(block.board || block, path);
    });
  }
  return fragments;
}

export function preferredFragment(fragments, preference, routeKey) {
  return fragments.find(f => f.key === routeKey) || fragments.find(f => f.key === preference?.key) ||
    fragments.find(f => f.path === preference?.path && f.kind === preference?.kind) ||
    fragments.find(f => !f.heading && (f.kind !== 'text' || !/^#[^\s]+(?:\s+#[^\s]+)*$/u.test(f.text))) ||
    fragments[0];
}

function screenNode(graph, n) {
  return {id:n.id, x:(n.x - graph.camera.x) * graph.zoom + graph.width / 2,
    y:(n.y - graph.camera.y) * graph.zoom + graph.height / 2, r:n.r * graph.zoom};
}

export function readingCandidate(graph, pointer, previous, hold, forced) {
  if (graph.drag?.moved || graph.pinch || graph.linking || !graph.width || !graph.height) return null;
  if (!forced && (graph.view?.reading === false || graph.zoom < (previous ? 1.62 : 1.75))) return null;
  const visible = n => n.x >= -n.r && n.x <= graph.width + n.r && n.y >= -n.r && n.y <= graph.height + n.r;
  function byId(id) {
    const node = graph.nodes.get(id) || (forced && id===forced && graph.callbacks?.foldedNoteAnchor?.(id));
    if (!node) return null;
    const point = screenNode(graph, node);
    return visible(point) ? point : null;
  }
  if (forced) return byId(forced);
  if (hold && previous) return byId(previous);
  const hovered = byId(graph.hover);
  if (hovered) {
    const node = graph.nodes.get(hovered.id);
    if (node.quickEntry) {
      if (pointer && containsPoint(node, (pointer.x - hovered.x) / graph.zoom, (pointer.y - hovered.y) / graph.zoom, 0)) return hovered;
    } else if (!pointer || Math.hypot(hovered.x - pointer.x, hovered.y - pointer.y) <= hovered.r + 8) return hovered;
  }
  const center = {x:graph.width / 2, y:graph.height / 2};
  const score = (node, focus) => Math.max(0, Math.hypot(node.x - focus.x, node.y - focus.y) - node.r);
  const current = !graph.nodes.get(previous)?.quickEntry && byId(previous);
  if (current && Math.min(score(current, center), pointer ? score(current, pointer) : Infinity) < 34) return current;
  let best = null, nearest = 40;
  for (const n of graph.nodes.values()) {
    if (n.quickEntry) continue;
    const point = screenNode(graph, n);
    if (!visible(point)) continue;
    const distance = Math.min(score(point, center), pointer ? score(point, pointer) : Infinity);
    if (distance < nearest) { best = point; nearest = distance; }
  }
  return best;
}

function el(tag, cls) {
  const element = document.createElement(tag);
  if (cls) element.className = cls;
  return element;
}
function button(name, handler) {
  const b = el('button');
  b.type = 'button';
  b.innerHTML = icon(name);
  b.onclick = handler;
  return b;
}
function describe(node, label) {
  node.title = label;
  node.setAttribute('aria-label', label);
}

function showFragment(container, fragment) {
  container.replaceChildren();
  if (!fragment) {
    container.textContent = tr('Пока пусто', 'Empty note');
  } else if (fragment.kind === 'image') {
    const img = el('img'); img.alt = fragment.alt; img.src = fragment.src;
    container.append(img);
  } else if (fragment.kind === 'drawing') {
    const canvas = el('canvas');
    canvas.width = 528; canvas.height = 230;
    canvas.setAttribute('aria-label', fragment.label);
    container.append(canvas);
    import('./board.js').then(({renderBoardPreview}) => {
      if (canvas.isConnected) return renderBoardPreview(canvas, fragment.board);
    }).catch(() => { canvas.replaceWith(document.createTextNode(fragment.label)); });
  } else if (fragment.kind === 'table') {
    const table = el('table');
    table.setAttribute('aria-label', fragment.label);
    fragment.rows().forEach((values, r) => {
      const row = table.insertRow();
      values.forEach((v, c) => {
        const cell = el(fragment.headerRows.includes(r) || fragment.headerCols.includes(c) ? 'th' : 'td');
        cell.textContent = v; row.append(cell);
      });
    });
    container.append(table);
  } else {
    const text = el(fragment.kind === 'code' ? 'pre' : 'p');
    taskTextContainer(text, fragment.taskState).textContent = fragment.text;
    container.append(text);
  }
}

export function mountMapReading({stage, getNote, getMetric, isActive = () => true, onOpen, onChange}) {
  const card = el('section', 'map-reading'), head = el('header'), body = el('div','map-reading-body');
  const title = el('button', 'map-reading-title'), foot = el('footer'), count = el('span');
  const taskStatus = el('div','map-reading-task'), statusLabel = el('span'), statusValue = el('strong');
  taskStatus.hidden = true;
  taskStatus.append(statusLabel, statusValue);
  const series = el('figure','map-reading-series'), plot = el('div'), chart = el('canvas'), latest = el('figcaption');
  plot.append(chart); series.append(plot, latest); series.hidden = true;
  let graph, pointer, pointerEvent, id, note, fragments, fragment, route, lastPosition, needsContent = true;
  // Restoring a saved camera has no user gesture, even if it centers a zoomed-in note.
  let paused = {id:null, left:false};
  let overCard = false, hoverExit, hoverExpired = false, lastClientX, lastClientY;
  let metric = null, plotWidth = 0;
  let panelWidth = 290, panelHeight = 150;
  title.type = 'button';
  title.onclick = () => {
    if (isActive() && isReadable(getNote(id))) onOpen?.(id, fragment?.target || null);
  };
  const close = button('x', dismiss), prev = button('chevron', () => browse(-1)), next = button('chevron', () => browse(1));
  prev.className = 'map-reading-prev';
  const pin = button('pin', () => {
    if (!fragment || !isActive() || !isReadable(getNote(id))) return;
    if (isPinned()) delete note.mapExcerpt;
    else note.mapExcerpt = {key:fragment.key, path:fragment.path, kind:fragment.kind};
    paintControls();
    onChange?.(note);
  });
  head.append(title, close);
  foot.append(prev, count, next, pin);
  card.append(head, taskStatus, body, series, foot);
  card.hidden = true;
  stage.append(card);
  function isPinned() {
    return !!note?.mapExcerpt && preferredFragment(fragments, note.mapExcerpt)?.key === fragment?.key &&
      (note.mapExcerpt.key === fragment?.key || note.mapExcerpt.path === fragment?.path);
  }
  function paintControls() {
    const i = fragments.indexOf(fragment);
    count.textContent = (i + 1) + ' / ' + fragments.length;
    prev.disabled = i <= 0; next.disabled = i >= fragments.length - 1;
    foot.hidden = fragments.length < 2;
    pin.setAttribute('aria-pressed', String(isPinned()));
    describe(pin, isPinned() ? tr('Открепить фрагмент','Unpin excerpt') :
      tr('Показывать этот фрагмент при приближении','Show this excerpt when zooming in'));
  }
  function browse(delta) {
    if (!isActive() || !isReadable(getNote(id))) return hide();
    const choice = fragments[fragments.indexOf(fragment) + delta];
    if (!choice) return;
    fragment = choice;
    showFragment(body, fragment); paintControls(); graph?.repaint();
  }
  function dismiss() {
    suspend();
    graph?.canvas.focus({preventScroll:true});
  }
  function paintSeries() {
    if (!metric || card.hidden) return;
    const width = plot.clientWidth;
    if (width > 0 && width !== plotWidth) {
      plotWidth = width;
      paintMetricPreview(chart, metric, {width, height:32});
    }
  }
  function refreshSeries(value) {
    metric = value ?? null;
    plotWidth = 0;
    const end = value?.values?.findLast(Number.isFinite);
    series.hidden = end === undefined;
    if (series.hidden) {
      metric = null; chart.width = 1; chart.removeAttribute('aria-label'); latest.replaceChildren();
      return;
    }
    latest.textContent = formatValue(end, getLanguage());
    chart.setAttribute('role','img');
    chart.setAttribute('aria-label', tr('Динамика, последнее значение ', 'Trend, latest value ') + latest.textContent);
    paintSeries();
  }
  function hide() {
    resetHoverExit();
    overCard = false;
    card.hidden = true;
    title.replaceChildren(); body.replaceChildren(); count.replaceChildren();
    taskStatus.hidden = true; statusValue.textContent = '';
    title.removeAttribute('title'); title.removeAttribute('aria-label');
    refreshSeries(null);
    id = note = fragments = fragment = lastPosition = null;
    needsContent = true;
  }
  function suspend(noteId = id) {
    paused = {id:noteId ?? paused?.id, left:false};
    pointerEvent = pointer = route = null;
    hide();
  }
  function resetHoverExit() {
    clearTimeout(hoverExit);
    hoverExit = undefined;
    hoverExpired = false;
  }
  function sync(current) {
    graph = current;
    if (!isActive()) { if (note || !card.hidden) hide(); pointerEvent = pointer = route = null; return; }
    if (pointerEvent && !graph.drag?.moved && !graph.pinch && graph.view.reading && graph.zoom >= 1.62) {
      pointer = graph.local(pointerEvent);
      // A stationary pointer and camera restoration can pick the same note
      // again. Require a fresh hover or a wheel gesture after closing it.
      if (paused && pointerEvent.moved) {
        const hovered = graph.hover;
        if (hovered && (paused.left || hovered !== paused.id)) paused = null;
        else if (hovered !== paused.id) paused.left = true;
      }
      pointerEvent = null;
    }
    if (paused && !route) return;
    const quick = !route && graph.nodes.get(id)?.quickEntry;
    const hold = !card.hidden && (overCard || (!quick && card.contains(document.activeElement)));
    const point = readingCandidate(graph, pointer, id, hold, route?.id);
    // Allow crossing the small gap to the interactive card. Focus from a click
    // on one of its buttons does not keep a quick-note preview open.
    if (quick && !card.hidden && point?.id !== id && !hoverExpired && pointer &&
        (!graph.nodes.has(graph.hover) || graph.hover === id) && !graph.drag?.moved && !graph.pinch && !graph.linking &&
        graph.view.reading !== false && graph.zoom >= 1.62) {
      hoverExit ??= setTimeout(() => { hoverExpired = true; graph?.repaint(); }, 150);
      return;
    }
    resetHoverExit();
    const record = point && getNote(point.id);
    if (!isReadable(record)) { if (note || !card.hidden) hide(); return; }
    if (record !== note || needsContent) {
      const oldKey = record === note ? fragment?.key : null;
      id = point.id; note = record; needsContent = false;
      fragments = readingFragments(note);
      fragment = preferredFragment(fragments, note.mapExcerpt, route?.key || oldKey);
      const linkedMetric = getMetric?.(id);
      const task = agentTaskInfo(note);
      const status = task && isReadable(getNote(task.rootId)) ? task.status : null;
      if (!fragment && !route && !status && !linkedMetric?.values?.some(Number.isFinite)) {
        hide(); id = point.id; note = record; needsContent = false; return;
      }
      describe(card, tr('Чтение на карте','Map reading'));
      describe(close, tr('Скрыть фрагмент','Hide excerpt'));
      describe(prev, tr('Предыдущий фрагмент','Previous excerpt'));
      describe(next, tr('Следующий фрагмент','Next excerpt'));
      title.textContent = note.title || tr('Без названия','Untitled');
      describe(title, tr('Открыть заметку','Open note') + ' · ' + title.textContent);
      taskStatus.hidden = !status;
      statusLabel.textContent = status ? tr('Статус задачи','Task status') : '';
      statusValue.textContent = status ? agentTaskStatusLabel(status) : '';
      paintControls(); card.hidden = false;
      refreshSeries(linkedMetric);
      body.hidden = !fragment && (!!status || !series.hidden);
      if (body.hidden) body.replaceChildren();
      else showFragment(body, fragment);
      panelWidth = card.offsetWidth; panelHeight = card.offsetHeight;
    }
    if (card.hidden) return;
    const quickPreview = !route && note.type === 'quick';
    const margin = 12, gap = quickPreview ? point.r + 8 : Math.min(point.r, 100) + 8;
    const right = point.x + gap, left = point.x - gap - panelWidth;
    const fitsRight = right + panelWidth + margin <= graph.width;
    let panelX = fitsRight || left < margin ? right : left;
    let panelY = point.y - panelHeight / 2;
    if (quickPreview) {
      const top = point.y - point.r, bottom = point.y + point.r;
      if (!fitsRight && left < margin) {
        // A side card clamped to a narrow viewport would cover the bubble and its capture buttons.
        panelX = point.x - panelWidth / 2;
        const below = bottom + (top >= 30 ? 8 : 36);
        const above = top - panelHeight - (top >= 30 ? 36 : 8);
        panelY = below + panelHeight <= graph.height - 54 || above < 8 ? below : above;
      } else {
        // The capture toolbar touches the top edge of the note (the bottom near the very top of the map).
        panelY = top >= 30 ? Math.max(panelY, top + 4) : Math.min(panelY, bottom - panelHeight - 4);
      }
    }
    const x = Math.max(margin, Math.min(graph.width - panelWidth - margin, panelX));
    const y = Math.max(8, Math.min(graph.height - panelHeight - 54, panelY));
    const position = 'translate3d(' + Math.round(x) + 'px,' + Math.round(y) + 'px,0)';
    if (lastPosition !== position) { card.style.transform = position; lastPosition = position; }
    const opacity = route ? 1 : Math.max(0, Math.min(1, (graph.zoom - 1.62) / .35));
    if (card.style.opacity !== opacity.toFixed(2)) card.style.opacity = opacity.toFixed(2);
  }
  const observer = new ResizeObserver(() => {
    if (card.hidden) return;
    paintSeries();
    panelWidth = card.offsetWidth; panelHeight = card.offsetHeight; graph?.repaint();
  });
  observer.observe(card);
  observer.observe(plot);
  const abort = new AbortController();
  const events = {signal:abort.signal};
  function remember(event) {
    if (event.target !== graph?.canvas || !isActive()) return;
    // Keep just the latest position until the reading card can use it. In
    // particular, dragging a note should never force a canvas layout read here.
    if (event.type === 'wheel') paused = null;
    const changed = lastClientX !== undefined && (event.clientX !== lastClientX || event.clientY !== lastClientY);
    pointerEvent = event.pointerType === 'touch' ? null : {clientX:event.clientX, clientY:event.clientY,
      moved:!!(changed || event.movementX || event.movementY || pointerEvent?.moved)};
    lastClientX = event.clientX; lastClientY = event.clientY;
    if (!pointerEvent) pointer = null;
    if (graph.zoom >= 1.62 && (graph.nodes.get(id)?.quickEntry || graph.nodes.get(graph.hover)?.quickEntry)) graph.repaint();
  }
  stage.addEventListener('pointermove', remember, events);
  stage.addEventListener('wheel', remember, {...events, capture:true, passive:true});
  card.addEventListener('pointerenter', () => { overCard = true; graph?.repaint(); }, events);
  card.addEventListener('pointerleave', () => { overCard = false; pointer = pointerEvent = null; graph?.repaint(); }, events);
  card.addEventListener('wheel', event => {
    if (!graph || !isActive()) return;
    // Keep zoom anchored under the cursor even after the excerpt opens beneath it.
    event.preventDefault();
    graph.canvas.dispatchEvent(new WheelEvent('wheel', {bubbles:true, cancelable:true,
      clientX:event.clientX, clientY:event.clientY, deltaX:event.deltaX, deltaY:event.deltaY,
      deltaMode:event.deltaMode, shiftKey:event.shiftKey, ctrlKey:event.ctrlKey}));
  }, {...events, passive:false});
  stage.addEventListener('pointerleave', () => {
    if (paused) paused.left = true;
    overCard = false; pointerEvent = pointer = null; graph?.repaint();
  }, events);
  stage.addEventListener('keydown', event => {
    if (event.key === 'Escape' && !card.hidden && !event.defaultPrevented && stage.dataset.routeMode !== 'play') {
      dismiss(); event.stopPropagation(); event.preventDefault();
    }
  }, events);
  return {
    sync, suspend, resume() { paused = null; },
    hide() { hide(); pointerEvent = pointer = route = null; paused = {id:null, left:false}; },
    invalidate() { needsContent = true; if (graph) { if (!isActive()) hide(); graph.repaint(); } },
    present(current, noteId, key = null) {
      route = {id:noteId,key}; paused = null; needsContent = true; sync(current); current.repaint();
    },
    release() { suspend(); graph?.repaint(); },
    destroy() { abort.abort(); observer.disconnect(); hide(); card.remove(); }
  };
}
