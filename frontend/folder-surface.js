import { appearanceOf, contentRadius, shapeSvg } from './icons/node-art.js';
import { mapNoteColor } from './map-palette.js';
import { fontStack, lineHeightFor } from './board-fonts.js';
import { boardInk } from './board-theme.js';
import { tr } from './i18n.js';
import { gridRowSpacing, gridSpacing } from './area-grid.js';
import { seatedRadius, slotGridBounds } from './map-slots.js';
import { renderTiles, stepTile, tileAnchor, watchTilePreviews } from './folder-tiles.js';

const svgNS = 'http://www.w3.org/2000/svg';
function svg(tag, attributes = {}) {
  const element = document.createElementNS(svgNS, tag);
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, value);
  return element;
}
const safeNumber = (n) => Number.isFinite(n) && Math.abs(n) < Number.MAX_SAFE_INTEGER;
const finitePoint = (p) => safeNumber(p?.x) && safeNumber(p?.y);
const limit = (n, min, max) => Math.max(min, Math.min(max, n));

// A folder has its own camera. Its objects keep the same map coordinate
// system as the main graph, including a drawing's local paint paths.
export function mountFolderSurface(viewport, { button, onDrop, previewGrid, onSelectionAction, openNote, previewNote, openFolder, changePreferences, onNoteMenu }) {
  const world = document.createElement('div'),
    seats = document.createElement('div'),
    cards = document.createElement('div');
  world.className = 'folder-world';
  cards.className = 'folder-nodes';
  const lines = svg('svg', { class: 'folder-links', 'aria-hidden': 'true' }),
    drawings = svg('svg', { class: 'folder-ink' });
  seats.className = 'folder-seats';
  seats.hidden = true;
  seats.setAttribute('aria-hidden', 'true');
  world.append(seats, lines, drawings, cards);
  const empty = document.createElement('p');
  empty.className = 'map-folder-empty';
  const nav = document.createElement('div');
  nav.className = 'folder-camera';
  const tiles=document.createElement('div'), totals=document.createElement('span');
  tiles.className='folder-tiles';
  tiles.hidden=true;
  totals.className='folder-totals';
  totals.setAttribute('role','status');
  const ghost=document.createElement('div'), ghostLabel=document.createElement('span');
  ghost.className='area-drag-preview';ghost.setAttribute('aria-hidden','true');
  ghost.append(ghostLabel);
  let tiled=false, tileSize=1, tileSort, tileAnchorKey=null, tileSummary='';
  const marquee = document.createElement('div');
  marquee.className = 'folder-marquee';
  marquee.hidden = true;
  marquee.setAttribute('aria-hidden', 'true');
  const less = button('', 'minus', () => changeSize(-1)),
    more = button('', 'plus', () => changeSize(1)),
    fit = button('', 'fit', () => frame());
  const size=document.createElement('button');
  size.type='button';size.className='folder-size';size.onclick=()=>changeSize(0);
  const revealDrawings=button('','edit',()=>changePreferences({mode:'map'}),'folder-drawings');
  revealDrawings.append(document.createElement('span'));
  revealDrawings.hidden=true;
  const look=button('','preview',()=>{
    const row=scene.find(r=>r.kind==='note' && selected.has(r.key)) ??
      scene.find(r=>r.kind==='note' && r.el.parentElement.offsetTop>=tiles.scrollTop) ??
      scene.find(r=>r.kind==='note');
    if(row)previewNote?.(row.item.id);
  },'folder-look');
  look.append(document.createElement('span'),document.createElement('kbd'));
  look.hidden=true;
  let stopPreviews;
  function changeSize(direction){
    if(!tiled){zoomBy(direction===0 ? 1/camera.zoom : direction<0 ? 0.8 : 1.25);return}
    const value=direction===0 ? 1 : limit(tileSize+direction,0,2);
    if(value===tileSize)return;
    const anchor=tileAnchor(tiles,scene);
    changePreferences({size:value});
    const cell=anchor && byKey.get(anchor.key)?.el.parentElement;
    if(cell)tiles.scrollTop=cell.offsetTop-anchor.top;
  }
  const group = button('', 'layers', () => runSelection(group.dataset.action)),
    remove = button('', 'trash', () => runSelection('delete'));
  group.hidden = remove.hidden = true;
  nav.append(totals,revealDrawings,look,group,remove,less,size,more,fit);
  viewport.append(world,tiles,empty,marquee,nav);
  viewport.tabIndex = 0;
  const savedCameras = new WeakMap();
  let folder = null,
    scene = [],
    byKey = new Map(),
    edges = [],
    camera = null;
  let selected = new Set(),
    gesture = null,
    hover = null,
    skipClick = false,
    fitFirst = false;
  let engine = null,
    loading = null;
  const geometries = new WeakMap();
  function point(clientX, clientY) {
    const rect = viewport.getBoundingClientRect();
    return {
      x: camera.x + (clientX - rect.left - rect.width / 2) / camera.zoom,
      y: camera.y + (clientY - rect.top - rect.height / 2) / camera.zoom
    };
  }
  function pointAt(x, y, id = folder?.id) {
    if (tiled || !folder || folder.id !== id || !camera || viewport.closest('[hidden]')) return null;
    const rect = viewport.getBoundingClientRect();
    return x >= rect.left && x < rect.right && y >= rect.top && y < rect.bottom ? point(x, y) : null;
  }
  function paintCamera() {
    if (!camera || tiled) return;
    const { x, y, zoom } = camera,
      ox = viewport.clientWidth / 2 - x * zoom,
      oy = viewport.clientHeight / 2 - y * zoom;
    world.style.transform = 'translate(' + ox + 'px,' + oy + 'px) scale(' + zoom + ')';
    const spacing=22*zoom*(zoom<0.25?4:zoom<0.7?2:1);
    viewport.style.backgroundSize = spacing+'px '+spacing+'px';
    world.style.setProperty('--folder-label-size',limit(10/zoom,12,16)+'px');
    viewport.style.backgroundPosition = ox + 'px ' + oy + 'px';
    less.disabled = zoom <= 0.08;
    more.disabled = zoom >= 4;
    size.textContent=Math.round(zoom*100)+'%';
  }
  function zoomBy(factor, x, y) {
    if (!camera) return;
    const pivot = Number.isFinite(x) ? point(x, y) : camera;
    const z = limit(camera.zoom * factor, 0.08, 4),
      ratio = camera.zoom / z;
    camera.x = pivot.x + (camera.x - pivot.x) * ratio;
    camera.y = pivot.y + (camera.y - pivot.y) * ratio;
    camera.zoom = z;
    camera.autoFit = false;
    fitFirst = false;
    paintCamera();
  }
  function frame() {
    if (tiled || !camera || !viewport.clientWidth || !viewport.clientHeight) return;
    camera.autoFit = true;
    if (scene.length || folder?.grid) {
      let left = Infinity,
        top = Infinity,
        right = -Infinity,
        bottom = -Infinity;
      for (const row of scene) {
        const { x, y, w, h, kind } = row;
        if (kind === 'ink') {
          left = Math.min(left, x);
          top = Math.min(top, y);
          right = Math.max(right, x + w);
          bottom = Math.max(bottom, y + h);
        } else {
          left = Math.min(left, x - Math.max(w / 2, 36));
          top = Math.min(top, y - h / 2);
          right = Math.max(right, x + Math.max(w / 2, 36));
          bottom = Math.max(bottom, y + h / 2 + 20);
        }
      }
      if (folder.grid) {
        const grid=slotGridBounds(folder.grid);
        left=Math.min(left,grid.left);top=Math.min(top,grid.top);
        right=Math.max(right,grid.right);bottom=Math.max(bottom,grid.bottom);
      }
      camera.x = (left + right) / 2;
      camera.y = (top + bottom) / 2;
      camera.zoom = limit(
        Math.min(
          (viewport.clientWidth - 48) / Math.max(1, right - left),
          (viewport.clientHeight - 66) / Math.max(1, bottom - top)
        ),
        0.08,
        1.15
      );
    }
    fitFirst = !scene.length && !folder?.grid;
    paintCamera();
  }
  const resize = new ResizeObserver(() => {
    if (fitFirst || camera?.autoFit && !gesture) frame();
    else paintCamera();
  });
  resize.observe(viewport);
  function freePoint(id, space) {
    if (!id || !space) return null;
    const active = !tiled && folder?.id === id && camera;
    let occupied = scene,
      center;
    if (active) center = { x: camera.x, y: camera.y };
    else {
      const area = space.areas.find((a) => a.id === id);
      if (!area) return null;
      occupied = [];
      for (const n of space.notes)
        if (n.areaId === id && finitePoint(n)) {
          const d = 2 * (appearanceOf(n).radius ?? contentRadius(n));
          occupied.push({ x: n.x, y: n.y, w: d, h: d });
        }
      for (const a of space.areas)
        if (a.parentId === id && finitePoint(a.anchor)) occupied.push({ ...a.anchor, w: 52, h: 44 });
      for (const i of space.mapInk || [])
        if (i?.areaId === id && finitePoint(i)) occupied.push({ x: i.x, y: i.y, w: i.w, h: i.h, kind: 'ink' });
      const last = savedCameras.get(space)?.get(id);
      if (last) center = { x: last.x, y: last.y };
      else if (occupied.length) {
        const sum = occupied.reduce((p, r) => ({ x: p.x + r.x, y: p.y + r.y }), { x: 0, y: 0 });
        center = { x: sum.x / occupied.length, y: sum.y / occupied.length };
      } else center = finitePoint(area.anchor) ? area.anchor : { x: 0, y: 0 };
    }
    const step = 64,
      taken = new Set(),
      ink = [];
    for (const row of occupied) {
      if (row.kind === 'ink') {
        ink.push(row);
        continue;
      }
      const w = Math.max(64, row.w / 2 + 28),
        h = row.h / 2 + 38;
      for (let x = Math.floor((row.x - center.x - w) / step) + 1; x < (row.x - center.x + w) / step; x++)
        for (let y = Math.floor((row.y - center.y - h) / step) + 1; y < (row.y - center.y + h) / step; y++)
          taken.add(x + ',' + y);
    }
    function available(x, y) {
      if (taken.has(x + ',' + y)) return null;
      const p = { x: center.x + x * step, y: center.y + y * step };
      const nearInk = ink.some(
        (r) =>
          p.x >= r.x - 20 &&
          p.x <= r.x + r.w + 20 &&
          p.y >= r.y - 20 &&
          p.y <= r.y + r.h + 20 &&
          Math.min(Math.abs(p.x - r.x), Math.abs(p.y - r.y), Math.abs(p.x - r.x - r.w), Math.abs(p.y - r.y - r.h)) <
            20
      );
      return nearInk ? null : p;
    }
    if (available(0, 0)) return center;
    const maxRing = Math.ceil(Math.sqrt(taken.size + 1)) + 2;
    for (let r = 1; r <= maxRing; r++)
      for (let d = -r; d < r; d++) {
        const p = available(r, d) || available(-d, r) || available(-r, -d) || available(d, -r);
        if (p) return p;
      }
    return { x: center.x + maxRing * step, y: center.y };
  }
  function strokeElement(item) {
    const group = svg('g', {
      'data-ink-id': item.id,
      tabindex: '0',
      role: 'button',
      'aria-label': item.type === 'text' ? item.text : tr('Рисунок', 'Drawing')
    });
    group.classList.add('folder-stroke');
    group.style.color = boardInk(item).stroke || 'currentColor';
    if (item.glow) group.classList.add('has-glow');
    if (item.type === 'text') {
      const size = limit(Number(item.fontSize) || 22, 8, 180);
      const text = svg('text', {
        'font-family': fontStack(item.fontFamily),
        'font-size': size,
        fill: 'currentColor'
      });
      for (const [i, line] of item.text.split('\n').entries()) {
        const span = svg('tspan', { x: 0, y: size + i * lineHeightFor(item) * size });
        span.textContent = line;
        text.append(span);
      }
      group.append(
        text,
        svg('rect', {
          width: item.w,
          height: item.h,
          fill: 'transparent',
          'pointer-events': 'all',
          'data-ink-hit': ''
        })
      );
      return group;
    }
    if (!engine && !loading)
      loading = import('./board.js')
        .then((module) => {
          engine = module;
          for (const row of scene)
            if (row.kind === 'ink') {
              const next = strokeElement(row.item);
              row.el.replaceWith(next);
              row.el = next;
            }
          applyPreview();
        })
        .catch((error) => console.error('Could not load folder drawing geometry', error));
    let layers = geometries.get(item);
    if (engine && !layers) {
      const shape = engine.normalizeBoard({ elements: [item] }).elements[0];
      if (shape) {
        layers = engine.paintLayers(shape);
        geometries.set(item, layers);
      }
    }
    if (!layers) {
      const d =
        item.type === 'rect'
          ? 'M0 0 H' + item.w + ' V' + item.h + ' H0 Z'
          : item.type === 'ellipse'
            ? 'M0 ' +
              item.h / 2 +
              ' a' +
              item.w / 2 +
              ' ' +
              item.h / 2 +
              ' 0 1 0 ' +
              item.w +
              ' 0 a' +
              item.w / 2 +
              ' ' +
              item.h / 2 +
              ' 0 1 0 ' +
              -item.w +
              ' 0'
            : (item.points || []).map(([x, y], i) => (i ? 'L' : 'M') + x * item.w + ' ' + y * item.h).join(' ');
      layers = [{ d, fill: 'none', stroke: 'currentColor', strokeWidth: item.lineWidth || 2 }];
    }
    for (const layer of layers) {
      const filled = layer.fill && layer.fill !== 'none',
        stroked = layer.stroke && layer.stroke !== 'none';
      group.append(
        svg('path', {
          d: layer.d,
          fill: filled ? 'currentColor' : 'none',
          stroke: stroked ? 'currentColor' : 'none',
          'stroke-width': layer.strokeWidth || 0
        })
      );
      group.append(
        svg('path', {
          d: layer.d,
          fill: filled ? 'transparent' : 'none',
          stroke: 'transparent',
          'stroke-width': Math.max(10, layer.strokeWidth || 0),
          'vector-effect': 'non-scaling-stroke',
          'pointer-events': filled ? 'all' : 'stroke',
          'data-ink-hit': ''
        })
      );
    }
    return group;
  }
  function setSelected(keys) {
    for (const key of selected) if (!keys.has(key)) byKey.get(key)?.el.classList.remove('is-selected');
    for (const key of keys) if (!selected.has(key)) byKey.get(key)?.el.classList.add('is-selected');
    selected = keys;
    if(!keys.size)tileAnchorKey=null;
    if(tiled){
      const label=keys.size?tr('Выбрано: {count}','Selected: {count}',{count:keys.size}):tileSummary;
      if(totals.textContent!==label)totals.textContent=label;
    }
    const selection = selectionOf(keys);
    group.hidden = tiled || !!folder?.grid || !!selection.childIds.length || keys.size < 2;
    group.dataset.action = selection.groupId ? 'ungroup' : 'group';
    group.title = selection.groupId ? tr('Разгруппировать','Ungroup') : tr('Сгруппировать','Group');
    group.setAttribute('aria-label', group.title);
    remove.hidden = !keys.size || !!(selection.inkIds.length && (selection.noteIds.length || selection.childIds.length));
    remove.title = tr('Удалить','Delete');
    remove.setAttribute('aria-label', remove.title);
    return selection;
  }
  function selectionOf(keys) {
    const ids={note:[],ink:[],child:[]};
    let groupId;
    for (const key of keys) {
      const row = byKey.get(key);
      if (!row) continue;
      ids[row.kind].push(row.item.id);
      if (groupId === undefined) groupId = row.groupId ?? null;
      else if (groupId !== row.groupId) groupId = null;
    }
    return {noteIds:ids.note,inkIds:ids.ink,childIds:ids.child,groupId};
  }
  function runSelection(action) {
    if (!selected.size || gesture || !folder) return;
    if (action !== 'delete' && (group.hidden || group.dataset.action !== action)) return;
    viewport.focus({preventScroll:true});
    onSelectionAction?.({action,folderId:folder.id,...selectionOf(selected)});
  }
  function groupOf(row) {
    const id = row.groupId;
    return row.kind === 'child' || !id
      ? [row.key]
      : scene.filter((r) => r.kind !== 'child' && r.groupId === id).map((r) => r.key);
  }
  // Tile order is the visible, sorted order, independent of stored map positions.
  function selectTileRange(row,add,previous){
    const anchor=byKey.get(tileAnchorKey) ?? previous ?? row;
    tileAnchorKey=anchor.key;
    const a=scene.indexOf(anchor), b=scene.indexOf(row);
    const keys=add?new Set(selected):new Set();
    for(let i=Math.min(a,b);i<=Math.max(a,b);i++)keys.add(scene[i].key);
    setSelected(keys);
  }
  function previewMarquee(g, x, y) {
    const worldEnd = point(x, y);
    const left = Math.min(g.from.x, worldEnd.x), top = Math.min(g.from.y, worldEnd.y);
    const right = Math.max(g.from.x, worldEnd.x), bottom = Math.max(g.from.y, worldEnd.y);
    const keys = new Set(g.keys);
    const groups = new Set();
    for (const row of scene) {
      const rx = row.kind === 'ink' ? row.x + row.w / 2 : row.x;
      const ry = row.kind === 'ink' ? row.y + row.h / 2 : row.y;
      if (rx < left || rx > right || ry < top || ry > bottom) continue;
      keys.add(row.key);
      if (row.groupId) groups.add(row.groupId);
    }
    if (groups.size) for (const row of scene) if (groups.has(row.groupId)) keys.add(row.key);
    setSelected(keys);
    const bounds = viewport.getBoundingClientRect();
    marquee.style.left = Math.min(g.x, x) - bounds.left + 'px';
    marquee.style.top = Math.min(g.y, y) - bounds.top + 'px';
    marquee.style.width = Math.abs(x - g.x) + 'px';
    marquee.style.height = Math.abs(y - g.y) + 'px';
    marquee.hidden = false;
  }
  function rowOf(element) {
    const el = element?.closest('[data-ink-id],[data-note-id],[data-drag-area]');
    if (!el || !(tiled ? tiles : world).contains(el)) return null;
    const key = el.dataset.inkId
      ? 'ink:' + el.dataset.inkId
      : el.dataset.noteId
        ? 'note:' + el.dataset.noteId
        : 'child:' + el.dataset.dragArea;
    return byKey.get(key);
  }
  function setAt(row, dx, dy) {
    const x = row.x + dx,
      y = row.y + dy;
    if (row.kind === 'ink') row.el.setAttribute('transform', 'translate(' + x + ' ' + y + ')');
    else row.el.style.transform = 'translate(' + x + 'px,' + y + 'px) translate(-50%,-50%)';
  }
  function positionEdge(edge, g) {
    const { a, b, el } = edge;
    el.setAttribute('x1', a.x + (g?.keys.has(a.key) ? g.dx : 0));
    el.setAttribute('y1', a.y + (g?.keys.has(a.key) ? g.dy : 0));
    el.setAttribute('x2', b.x + (g?.keys.has(b.key) ? g.dx : 0));
    el.setAttribute('y2', b.y + (g?.keys.has(b.key) ? g.dy : 0));
  }
  function applyPreview() {
    const g = gesture?.active && gesture.kind === 'items' ? gesture : null;
    for (const row of scene) {
      const moving = g?.keys.has(row.key);
      row.el.classList.toggle('is-moving', !!moving);
      row.el.classList.toggle('is-selected', selected.has(row.key));
      if(!tiled)setAt(row, moving ? g.dx : 0, moving ? g.dy : 0);
    }
    for (const edge of edges) positionEdge(edge, g);
  }
  function previewDrag(g, moving = true) {
    if(tiled){
      for(const key of g.keys)byKey.get(key)?.el.classList.toggle('is-moving',moving);
      if(moving){
        if(!ghost.isConnected){
          ghostLabel.textContent=g.keys.size===1 ? g.row.label : tr('Выбрано: {count}','Selected: {count}',{count:g.keys.size});
          document.body.append(ghost);
        }
        ghost.style.transform='translate('+Math.max(4,Math.min(innerWidth-ghost.offsetWidth-8,g.x+g.dx+14))+'px,'+
          Math.max(4,Math.min(innerHeight-ghost.offsetHeight-8,g.y+g.dy+16))+'px)';
      }else{ghost.remove();ghostLabel.textContent=''}
      return;
    }
    const nearby = new Set();
    for (const key of g.keys) {
      const row = byKey.get(key);
      row.el.classList.toggle('is-moving', moving);
      setAt(row, g.dx, g.dy);
      for (const edge of row.edges || []) nearby.add(edge);
    }
    for (const edge of nearby) positionEdge(edge, g);
  }
  function clearHover() {
    hover?.classList.remove('group-over');
    hover = null;
  }
  function destination(x, y) {
    const hit = document.elementFromPoint(x, y);
    if (hit?.id === 'graph' && gesture.gridNotes) {
      const id = previewGrid?.({clientX:x,clientY:y},gesture.gridNotes);
      return {id:id ?? null,el:null,point:null};
    }
    previewGrid?.(null);
    if (!hit) return null;
    if (viewport.contains(hit)) {
      const child = hit.closest('[data-drag-area]')?.dataset.dragArea;
      if(tiled && !child)return null;
      return child && !gesture.withFolderSelection && !gesture.keys.has('child:' + child)
        ? { id: child, el: hit.closest('[data-drag-area]'), point: null }
        : tiled ? null : { id: folder.id, el: null, point: point(x, y) };
    }
    if (gesture.withFolderSelection) return null;
    const target = hit.closest('[data-folder-target],.area-tree-row[data-area-id],#sidebar .area-label');
    if (target) {
      const id = target.dataset.folderTarget ?? target.dataset.areaId ?? null;
      if (gesture.keys.has('child:' + id)) return null;
      return { id, el: target, point: null, sidebar: !!target.closest('#sidebar') };
    }
    return hit.id === 'graph' ? { id: null, el: null, point: null } : null;
  }
  function clearGesture(keepSelection = false) {
    const g = gesture;
    gesture = null;
    if (g && viewport.hasPointerCapture(g.id)) viewport.releasePointerCapture(g.id);
    clearHover();
    previewGrid?.(null);
    marquee.hidden = true;
    if (g?.kind === 'marquee' && !keepSelection) setSelected(g.keys);
    viewport.classList.remove('is-panning', 'is-dragging');
    if (g?.active && g.kind === 'items') {
      g.dx = g.dy = 0;
      previewDrag(g, false);
    }
  }
  function commit(keys, sourcePoint, targetId, targetPoint, clientX = null, clientY = null) {
    if (!keys.size) return;
    onDrop?.({
      fromId: folder.id,
      ...selectionOf(keys),
      sourcePoint,
      targetId,
      targetPoint,
      clientX,
      clientY
    });
  }
  viewport.addEventListener('pointerdown', (e) => {
    if (nav.contains(e.target) || !camera || !e.isPrimary || (e.button !== 0 && e.button !== 1)) return;
    e.stopPropagation();
    skipClick = false;
    const row = e.button === 1 ? null : rowOf(e.target);
    if(tiled && !row){
      if(e.button===0)setSelected(new Set());
      return;
    }
    const selecting = !row && e.button === 0 && e.shiftKey;
    const keys = row && !selected.has(row.key) ? new Set(groupOf(row)) : new Set(row || selecting ? selected : []);
    gesture = {
      id: e.pointerId,
      x: e.clientX,
      y: e.clientY,
      kind: row ? 'items' : selecting ? 'marquee' : 'pan',
      row,
      keys,
      withFolderSelection: keys.size > 1 && [...keys].some((key) => key.startsWith('child:')),
      from: tiled ? {x:row.x,y:row.y} : point(e.clientX, e.clientY),
      startX: camera.x,
      startY: camera.y,
      dx: 0,
      dy: 0,
      active: false
    };
    if (!row || row.kind === 'ink') {
      e.preventDefault();
      viewport.focus({ preventScroll: true });
    }
  });
  document.addEventListener('pointermove', (e) => {
    const g = gesture;
    if (!g || g.id !== e.pointerId) return;
    const dx = e.clientX - g.x,
      dy = e.clientY - g.y;
    if (!g.active) {
      if (Math.hypot(dx, dy) < (e.pointerType === 'touch' ? 8 : 4)) return;
      g.active = true;
      skipClick = true;
      viewport.setPointerCapture(e.pointerId);
      viewport.focus({ preventScroll: true });
      if (g.kind === 'items') {
        const {noteIds,inkIds,childIds}=setSelected(g.keys);
        if(!inkIds.length && !childIds.length)g.gridNotes=noteIds;
      }
      if (g.kind !== 'marquee') viewport.classList.add(g.kind === 'pan' ? 'is-panning' : 'is-dragging');
    }
    e.preventDefault();
    if (g.kind === 'pan') {
      fitFirst = false;
      camera.x = g.startX - dx / camera.zoom;
      camera.autoFit = false;
      camera.y = g.startY - dy / camera.zoom;
      paintCamera();
      return;
    }
    if (g.kind === 'marquee') {
      previewMarquee(g, e.clientX, e.clientY);
      return;
    }
    g.dx = tiled ? dx : dx / camera.zoom;
    g.dy = tiled ? dy : dy / camera.zoom;
    previewDrag(g);
    const target = destination(e.clientX, e.clientY)?.el;
    if (target !== hover) {
      clearHover();
      if (target) {
        hover = target;
        hover.classList.add('group-over');
      }
    }
  });
  document.addEventListener('pointerup', (e) => {
    const g = gesture;
    if (!g || g.id !== e.pointerId) return;
    const dest = g.active && g.kind === 'items' ? destination(e.clientX, e.clientY) : null;
    clearGesture(g.kind === 'marquee');
    if (dest) {
      commit(g.keys, g.from, dest.id, dest.point, dest.sidebar ? null : e.clientX, dest.sidebar ? null : e.clientY);
      return;
    }
    if (!g.active && !g.row && g.kind !== 'marquee') setSelected(new Set());
    if (!g.active && g.row?.kind === 'ink' && !(e.shiftKey || e.ctrlKey || e.metaKey)) setSelected(g.keys);
  });
  for (const event of ['pointercancel', 'lostpointercapture'])
    viewport.addEventListener(event, (e) => {
      if (gesture?.id === e.pointerId) clearGesture();
    });
  window.addEventListener('blur', () => {
    if (gesture) clearGesture();
  });
  viewport.addEventListener('contextmenu',e=>{
    const row=rowOf(e.target);
    if(!onNoteMenu || row?.kind!=='note' || gesture)return;
    e.preventDefault();e.stopPropagation();
    if(!selected.has(row.key)){
      tileAnchorKey=row.key;
      setSelected(new Set(groupOf(row)));
    }
    const {noteIds,inkIds,childIds}=selectionOf(selected);
    const box=row.el.getBoundingClientRect();
    onNoteMenu(row.item.id,e.clientX||box.left,e.clientY||box.bottom,
      inkIds.length||childIds.length?[row.item.id]:noteIds,folder.id);
  });
  viewport.addEventListener(
    'click',
    (e) => {
      if (nav.contains(e.target)) return;
      if (skipClick && e.detail) {
        skipClick = false;
        e.preventDefault();
        e.stopImmediatePropagation();
        return;
      }
      const row = rowOf(e.target);
      if (!row) return;
      if (e.ctrlKey || e.metaKey || e.shiftKey) {
        e.preventDefault();
        e.stopImmediatePropagation();
        if(tiled && e.shiftKey){
          selectTileRange(row,e.ctrlKey||e.metaKey);
          row.el.focus({preventScroll:true});
          return;
        }
        if(tiled)tileAnchorKey=row.key;
        const next = new Set(selected);
        const plus = !next.has(row.key);
        for (const key of groupOf(row))
          if (plus) next.add(key);
          else next.delete(key);
        setSelected(next);
        (tiled?row.el:viewport).focus({ preventScroll: true });
      }
    },
    true
  );
  viewport.addEventListener(
    'wheel',
    (e) => {
      if (!camera) return;
      if(tiled){
        e.stopPropagation();
        return;
      }
      e.preventDefault();
      e.stopPropagation();
      if (!gesture)
        zoomBy(Math.exp(-limit(e.deltaY * (e.deltaMode === 1 ? 16 : 1), -300, 300) * 0.002), e.clientX, e.clientY);
    },
    { passive: false }
  );
  // The panel receives focus on open, before a card has been selected.
  // Keep camera and selection commands here even when a toolbar button has focus.
  viewport.parentElement.addEventListener('keydown', (e) => {
    if (!folder || e.defaultPrevented || e.altKey || e.isComposing || e.keyCode===229 || e.target.closest('input,textarea,select,[contenteditable]')) return;
    const cmd = e.ctrlKey || e.metaKey;
    if (!cmd && ['+','=','-','0'].includes(e.key)) {
      if (!gesture) changeSize(e.key==='0'?0:e.key==='-'?-1:1);
    } else if (!cmd && !e.shiftKey && e.code === 'KeyF') {
      if (!gesture) frame();
    } else if (cmd && !e.shiftKey && e.code === 'KeyA') {
      if (!gesture) setSelected(new Set(scene.map((r) => r.key)));
    } else if (e.key === 'Escape' && gesture) {
      skipClick = true;
      clearGesture();
    } else if (e.key === 'Escape' && selected.size) setSelected(new Set());
    else if ((e.key === 'Enter' || e.key === ' ') && rowOf(e.target)?.kind === 'ink')
      setSelected(new Set(groupOf(rowOf(e.target))));
    else if (cmd && e.code === 'KeyG') {
      if (!e.repeat) runSelection(e.shiftKey ? 'ungroup' : 'group');
    } else if (!cmd && !e.shiftKey && (e.key === 'Delete' || e.key === 'Backspace')) {
      if (!e.repeat) runSelection('delete');
    } else if (!cmd && !gesture && ['ArrowLeft', 'ArrowRight', 'ArrowUp', 'ArrowDown'].includes(e.key)) {
      const row = rowOf(e.target),
        keys = selected.size ? selected : row ? new Set(groupOf(row)) : null;
      const d = e.shiftKey ? 30 : 8,
        dx = e.key === 'ArrowRight' ? d : e.key === 'ArrowLeft' ? -d : 0,
        dy = e.key === 'ArrowDown' ? d : e.key === 'ArrowUp' ? -d : 0;
      if(tiled){
        stepTile(tiles,scene,row,e.key);
        const next=rowOf(document.activeElement);
        if(e.shiftKey && next)selectTileRange(next,false,row);
      }
      else if (keys) {
        const origin = { x: camera.x, y: camera.y };
        commit(keys, origin, folder.id, { x: origin.x + dx, y: origin.y + dy });
      } else {
        camera.x += dx / camera.zoom;
        camera.autoFit = false;
        camera.y += dy / camera.zoom;
        fitFirst = false;
        paintCamera();
      }
    } else return;
    e.preventDefault();
    e.stopPropagation();
  });
  viewport.addEventListener('focusin', (e) => {
    if (tiled || !camera || !e.target.matches(':focus-visible')) return;
    const row = rowOf(e.target);
    if (!row) return;
    const target = row.el.getBoundingClientRect(),
      box = viewport.getBoundingClientRect();
    if (target.right < box.left || target.left > box.right || target.bottom < box.top || target.top > box.bottom) {
      camera.x = row.x + (row.kind === 'ink' ? row.w / 2 : 0);
      camera.autoFit = false;
      camera.y = row.y + (row.kind === 'ink' ? row.h / 2 : 0);
      fitFirst = false;
      paintCamera();
    }
  });
  window.addEventListener('videron:themechange', () => {
    for (const row of scene)
      if (row.kind === 'ink') row.el.style.color = boardInk(row.item).stroke || 'currentColor';
  });
  function close() {
    stopPreviews?.();
    stopPreviews=null;
    if (gesture) clearGesture();
    if(camera && tiled)camera.scroll=tiles.scrollTop;
    folder = null;
    camera = null;
    scene = [];
    edges = [];
    byKey.clear();
    selected.clear();
    tileAnchorKey=null;
    lines.replaceChildren();
    drawings.replaceChildren();
    cards.replaceChildren();
    tiles.replaceChildren();
    totals.textContent='';
    empty.hidden = true;
  }
  function show(next, area, children, noteLabel, noteIcon, preferences) {
    let cameras = savedCameras.get(next);
    if (!cameras) {
      cameras = new Map();
      savedCameras.set(next, cameras);
    }
    const changed = folder?.id !== area.id || cameras.get(area.id) !== camera;
    const nextTiles = !area.grid && preferences.mode==='tiles';
    const switching=nextTiles!==tiled;
    const focused = rowOf(document.activeElement)?.key;
    if(gesture && (switching || tiled && tileSort!==preferences.sort))clearGesture();
    if(tiled && camera && !viewport.closest('[hidden]'))camera.scroll=tiles.scrollTop;
    if (changed) {
      close();
      folder = area;
    } else folder = area;
    if (!camera) {
      camera = cameras.get(area.id);
      if (!camera) {
        const anchor = finitePoint(area.anchor) ? area.anchor : { x: 0, y: 0 };
        camera = { ...anchor, zoom: 1, autoFit:true };
        cameras.set(area.id, camera);
        fitFirst = true;
      } else fitFirst = !!camera.autoFit;
    }
    if(switching){
      if(!nextTiles)fitFirst=!!camera.autoFit;
      selected.clear();
      tileAnchorKey=null;
      skipClick=false;
    }
    if(!changed && tileSort!==preferences.sort)camera.scroll=0;
    tiled=nextTiles;
    tileSize=preferences.size;
    tileSort=preferences.sort;
    viewport.classList.toggle('is-tiles',tiled);
    tiles.hidden=!tiled;
    world.hidden=tiled;
    fit.hidden=tiled;
    totals.hidden=!tiled;
    seats.hidden = !area.grid;
    if (area.grid) {
      const {grid}=area,x=gridSpacing(grid),y=gridRowSpacing(grid);
      Object.assign(seats.style,{
        left:grid.x-x/2+'px',top:grid.y-y/2+'px',width:x*grid.cols+'px',
        height:y*grid.rows+'px',backgroundSize:x+'px '+y+'px'
      });
    }
    const rows = [];
    const cardBatch = document.createDocumentFragment(),
      inkBatch = document.createDocumentFragment(),
      linkBatch = document.createDocumentFragment();
    for (const child of children) {
      const el = button(child.label, child.icon, () => openFolder(child.item.id), 'map-folder-card folder-child');
      el.style.setProperty('--folder-tint',child.item.color);
      el.dataset.dragArea = child.item.id;
      el.dataset.folderTarget = child.item.id;
      el.append(Object.assign(document.createElement('span'), { textContent: child.label }));
      const location = child.item.grid ?? child.item.anchor;
      const p = finitePoint(location) ? location : { x: 0, y: 0 };
      rows.push({
        kind: 'child',
        label:child.label,
        key: 'child:' + child.item.id,
        item: child.item,
        x: p.x,
        y: p.y,
        w: 52,
        h: 44,
        el
      });
      if(!tiled)cardBatch.append(el);
    }
    const notes = next.notes.filter((n) => n.areaId === area.id);
    for (const [index, item] of notes.entries()) {
      const position = finitePoint(item) ? item : { x: (index % 8) * 90, y: Math.floor(index / 8) * 90 };
      const style = appearanceOf(item), radius = style.radius ?? contentRadius(item),
        diameter = 2 * (area.grid ? seatedRadius(radius,area.grid) : radius);
      const label=noteLabel(item);
      const el = button(label, noteIcon(item), () => openNote(item.id), 'map-folder-card folder-note');
      el.dataset.noteId = item.id;
      if(!tiled)el.style.width = el.style.height = diameter + 'px';
      el.style.setProperty('--folder-tint', mapNoteColor(style, area.color, item.color));
      el.prepend(shapeSvg(style.shape));
      el.append(Object.assign(document.createElement('span'), { textContent: label }));
      rows.push({
        kind: 'note',
        label,
        key: 'note:' + item.id,
        item,
        groupId: item.mapGroupId,
        x: position.x,
        y: position.y,
        w: diameter,
        h: diameter,
        el
      });
      if(!tiled)cardBatch.append(el);
    }
    if(!tiled)for (const item of next.mapInk || [])
      if (item?.areaId === area.id && finitePoint(item) && item.w > 0 && item.h > 0) {
        const el = strokeElement(item);
        rows.push({
          kind: 'ink',
          key: 'ink:' + item.id,
          item,
          groupId: item.mapGroupId,
          x: item.x,
          y: item.y,
          w: item.w,
          h: item.h,
          el
        });
        inkBatch.append(el);
      }
    const nextByKey = new Map(rows.map((r) => [r.key, r]));
    if (gesture?.kind === 'items') {
      const groups = new Set();
      const changed = [...gesture.keys].some((key) => {
        const a = byKey.get(key),
          b = nextByKey.get(key);
        if (a?.groupId) groups.add(a.groupId);
        return !a || !b || a.x !== b.x || a.y !== b.y || a.groupId !== b.groupId;
      });
      if (changed || rows.some((r) => groups.has(r.groupId) && !gesture.keys.has(r.key))) clearGesture();
    }
    byKey = nextByKey;
    revealDrawings.hidden=!tiled || !next.mapInk?.some(item=>item.areaId===area.id);
    if(!revealDrawings.hidden){
      const label=tr('Рисунки на карте','Drawings on map');
      revealDrawings.lastElementChild.textContent=label;
      revealDrawings.title=label;
      revealDrawings.setAttribute('aria-label',label);
    }
    stopPreviews?.();
    scene = tiled ? renderTiles(tiles,next,rows,preferences) : rows;
    stopPreviews = tiled && tileSize===2 ? watchTilePreviews(tiles,scene) : null;
    look.hidden=!tiled || !notes.length;
    if(tiled){
      const label=tr('Быстрый просмотр','Quick Look');
      look.querySelector('span').textContent=label;
      look.lastElementChild.textContent=tr('Пробел','Space');
      look.title=label+' · '+look.lastElementChild.textContent;
      look.setAttribute('aria-label',label);
      const counts=[];
      if(children.length)counts.push(tr('Папок: {count}','Folders: {count}',{count:children.length}));
      counts.push(tr('Заметок: {count}','Notes: {count}',{count:notes.length}));
      tileSummary=counts.join(' · ');
      tiles.scrollTop=camera.scroll || 0;
      less.disabled=tileSize===0;
      more.disabled=tileSize===2;
      size.textContent=[tr('Мелкие','Small'),tr('Средние','Medium'),tr('Крупные','Large')][tileSize];
    }else{
      tiles.replaceChildren();
      totals.textContent='';
    }
    edges = [];
    const seen = new Set();
    if(!tiled)for (const item of notes)
      for (const id of item.links || []) {
        const a = byKey.get('note:' + item.id),
          b = byKey.get('note:' + id);
        if (!b || a === b) continue;
        const key = JSON.stringify([item.id, id].sort());
        if (seen.has(key)) continue;
        seen.add(key);
        const el = svg('line'),
          edge = { a, b, el };
        edges.push(edge);
        (a.edges ??= []).push(edge);
        (b.edges ??= []).push(edge);
        linkBatch.append(el);
      }
    setSelected(new Set([...selected].filter((key) => byKey.has(key))));
    cards.replaceChildren(cardBatch);
    drawings.replaceChildren(inkBatch);
    lines.replaceChildren(linkBatch);
    empty.textContent = revealDrawings.hidden
      ? tr('Перетащите сюда заметки или файлы', 'Drop notes or files here')
      : tr('В этой папке только рисунки. Откройте «Карту», чтобы их увидеть.', 'This folder only contains drawings. Open Map to see them.');
    empty.hidden = !!scene.length || !!area.grid;
    viewport.setAttribute('aria-label', tiled ? tr('Плитки папки','Folder tiles') : tr('Карта папки', 'Folder map'));
    for (const [el, label] of [
      [less, tiled ? tr('Уменьшить значки','Decrease icon size') : tr('Отдалить', 'Zoom out')],
      [more, tiled ? tr('Увеличить значки','Increase icon size') : tr('Приблизить', 'Zoom in')],
      [size, tiled ? tr('Средний размер значков','Reset icon size') : tr('Масштаб 100%','Zoom to 100%')],
      [fit, tr('Показать содержимое целиком', 'Fit folder contents')]
    ]) {
      el.title = label;
      el.setAttribute('aria-label', label);
    }
    if(tiled && notes.length && tileSize===1)more.title=tr('Крупные плитки с миниатюрами','Large tiles with previews');
    applyPreview();
    if (fitFirst) frame();
    else paintCamera();
    if (focused) byKey.get(focused)?.el.focus({ preventScroll: true });
  }
  function highlight(found, areas) {
    for (const { item, kind, el } of scene)
      if (kind !== 'ink')
        el.classList.toggle('is-match', kind === 'child' ? areas.has(item.id) : !!found?.has(item.id));
  }
  function revealNote(id){
    const row=byKey.get('note:'+id);
    if(!row || !camera || viewport.closest('[hidden]'))return null;
    if(tiled){
      const cell=row.el.parentElement;
      if(cell.offsetTop<tiles.scrollTop || cell.offsetTop+cell.offsetHeight>tiles.scrollTop+tiles.clientHeight)
        tiles.scrollTop=cell.offsetTop-(tiles.clientHeight-cell.offsetHeight)/2;
    }else{
      camera.x=row.x;camera.y=row.y;camera.zoom=Math.max(.85,camera.zoom);
      camera.autoFit=false;fitFirst=false;paintCamera();
    }
    // Keep the search result recognizable until the user moves focus.
    row.el.classList.add('is-located');
    row.el.addEventListener('blur',()=>row.el.classList.remove('is-located'),{once:true});
    row.el.focus({preventScroll:true});
    return row.el;
  }
  return {
    show,
    close,
    revealNote,
    card:(kind,id)=>byKey.get((kind==='area'?'child':'note')+':'+id)?.el,
    get busy(){return !!gesture},
    pointAt,
    freePoint,
    highlight,
    fit: frame,
    cancelGesture: () => {
      if (gesture) clearGesture();
    },
    center: () => (camera ? { x: camera.x, y: camera.y } : null)
  };
}
