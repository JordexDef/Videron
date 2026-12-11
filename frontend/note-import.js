import { createArea, importAreaColor, isMapFolder } from './areas.js';
import { createNote } from './data.js';
import { appearanceOf, contentRadius } from './icons/node-art.js';
import { measureContour } from './map-contours.js';
import { slotGridBounds } from './map-slots.js';
import { sameWorkspaceValue } from './workspace-merge.js';

// Leave room under the bubbles and between typical one-line bookmark titles.
const placementGap = 44;

function areaName(text, limit = 80) {
  return Array.from(text.replace(/[\p{Cc}\u2028\u2029]/gu, ' ').trim()).slice(0, limit).join('').trimEnd();
}

function uniqueName(areas, base) {
  const names = new Set(areas.filter(area => area.parentId == null).map(area => area.name));
  let name = areaName(base);
  for (let n = 2; names.has(name); n++) {
    const suffix = ` · ${n}`;
    name = areaName(base, 80 - suffix.length) + suffix;
  }
  return name;
}

function radiusOf(note) {
  return appearanceOf(note).radius ?? contentRadius(note);
}

function packFolder(folder, containerOnly) {
  const parts = folder.children.map(child => child.layout).filter(Boolean);
  for (const note of folder.notes) {
    const radius = radiusOf(note);
    parts.push({note, radius, count:1});
  }
  if (!parts.length) return null;
  // Reserve a child's full contour instead of a rectangle around its notes.
  // Large parts go first so a small outlier does not widen an entire row.
  parts.sort((a, b) => b.radius - a.radius);
  const extent = Math.max(parts[0].radius * 2,
    Math.sqrt(parts.reduce((sum, part) => sum + (part.radius * 2 + placementGap) ** 2, 0)) * 1.1);
  let x = 0, y = 0, row = 0, width = 0;
  for (const part of parts) {
    const size = part.radius * 2;
    if (x && x + size > extent) { x = 0; y += row + placementGap; row = 0; }
    part.x = x + part.radius; part.y = y + part.radius;
    width = Math.max(width, x + size);
    row = Math.max(row, size);
    x += size + placementGap;
  }
  if (containerOnly) return {parts, width, height:y + row};
  const nodes = [], children = [];
  let count = 0;
  for (const part of parts) {
    count += part.count;
    const disc = {x:part.x, y:part.y, r:part.radius};
    if (part.note) nodes.push(disc);
    else children.push({hull:disc, count:part.count});
  }
  const hull = measureContour({nodes,children});
  for (const part of parts) { part.x -= hull.x; part.y -= hull.y; }
  return {parts, radius:hull.r, count};
}

function arrange(root) {
  const folders = [root];
  for (const folder of folders) for (const child of folder.children) folders.push(child);
  for (let i = folders.length - 1; i >= 0; i--) {
    const folder = folders[i];
    folder.layout = packFolder(folder, folder === root);
  }
  return root.layout;
}

function position(layout, x, y, write) {
  const pending = [{part:layout, x, y}];
  while (pending.length) {
    const {part, x, y} = pending.pop();
    if (part.note) write(part.note, x, y);
    else for (const child of part.parts) pending.push({part:child, x:x + child.x, y:y + child.y});
  }
}

// Plan the batch off the live map. Relative folders and references stay inside
// this copy even when a workspace already has notes with the same names.
export function planNoteImport(space, files, {name, bounds, center}) {
  if (!files.length) return null;
  const batch = {notes: [], areas: []};
  const root = createArea(batch, {name: uniqueName(space.areas, name), color: importAreaColor});
  root.mapFolder = true;
  const rootFolder = {area: root, notes: [], children: []};
  const folders = new Map([['', rootFolder]]), ids = new Map();
  const imported = [];
  for (const file of files) {
    const {path: sourcePath, links, omittedImages, ...content} = file;
    const parts = sourcePath.split('/');
    parts.pop();
    let folder = rootFolder, path = '';
    for (const part of parts) {
      path = path ? `${path}/${part}` : part;
      if (!folders.has(path)) {
        if (folders.size >= 6000) throw new Error('VD_IMPORT_LIMIT');
        const area = createArea(batch, {name: areaName(part) || part, color: importAreaColor, parentId: folder.area.id});
        const child = {area, notes: [], children: []};
        folders.set(path, child);
        folder.children.push(child);
      }
      folder = folders.get(path);
    }
    const note = Object.assign(createNote(0, 0, folder.area.id, content.type), content);
    ids.set(sourcePath, note.id);
    folder.notes.push(note);
    batch.notes.push(note);
    imported.push({note, links});
  }
  for (const {note, links} of imported) note.links = [...new Set(links.map(path => ids.get(path)))].filter(id => id && id !== note.id);
  const layout = arrange(rootFolder);
  const x = bounds ? bounds.right + layout.width / 2 + 180 : center.x;
  const y = bounds ? (bounds.top + bounds.bottom) / 2 : center.y;
  position(layout, x - layout.width / 2, y - layout.height / 2, (note, x, y) => Object.assign(note, {x, y}));
  return {...batch, root};
}

// For one axis find the nearest translation outside all forbidden open intervals.
// Touching the end of an interval already provides the space reserved for captions.
function clearOffset(intervals) {
  intervals.sort((a, b) => a[0] - b[0]);
  let left = 0, right = 0;
  for (const [lo, hi] of intervals) if (lo < right && right < hi) right = hi;
  for (let i = intervals.length - 1; i >= 0; i--) {
    const [lo, hi] = intervals[i];
    if (lo < left && left < hi) left = lo;
  }
  return -left < right ? left : right;
}

export function planImportedAreaLayout(space, areaId) {
  const root = space.areas.find(area => area.id === areaId);
  if (!root || !isMapFolder(root)) return null;
  const children = new Map(), grids = new Set(), obstacles = [];
  const occupiedAreas = new Set(space.notes.map(note => note.areaId));
  for (const area of space.areas) occupiedAreas.add(area.parentId);
  for (const area of space.areas) {
    if (!children.has(area.parentId)) children.set(area.parentId, []);
    children.get(area.parentId).push(area);
    if (area.grid) {
      grids.add(area.id);
      obstacles.push(slotGridBounds(area.grid));
    } else if (!occupiedAreas.has(area.id) && Number.isFinite(area.anchor?.x) && Number.isFinite(area.anchor?.y)) {
      const {x, y} = area.anchor;
      const {r} = measureContour({nodes:[], children:[], emptyAnchor:area.anchor});
      obstacles.push({left:x-r, right:x+r, top:y-r, bottom:y+r});
    }
  }
  const rootFolder = {children:[], notes:[]};
  const folders = new Map([[areaId, rootFolder]]), queue = [root];
  for (const area of queue) {
    const parent = folders.get(area.id);
    for (const child of children.get(area.id) ?? []) {
      if (folders.has(child.id)) continue;
      const folder = isMapFolder(child) || child.grid ? parent : {children:[], notes:[]};
      if (folder !== parent) parent.children.push(folder);
      folders.set(child.id, folder);
      queue.push(child);
    }
  }
  for (const note of space.notes) {
    if (!Number.isFinite(note.x) || !Number.isFinite(note.y)) continue;
    if (grids.has(note.areaId)) continue; // The complete grid already reserves its space.
    const folder = folders.get(note.areaId);
    if (folder && !note.pinned && !note.mapGroupId) {
      folder.notes.push(note);
    } else {
      const r = radiusOf(note);
      obstacles.push({left:note.x-r, right:note.x+r, top:note.y-r, bottom:note.y+r});
    }
  }
  const layout = arrange(rootFolder);
  if (!layout) return null;
  const positions = [];
  let offsetX = 0, offsetY = 0;
  position(layout, 0, 0, (note, x, y) => {
    positions.push({note, x, y});
    offsetX += note.x - x;
    offsetY += note.y - y;
  });
  // Keep the centre of the movable notes in place, unless that would cover an existing item.
  offsetX /= positions.length;
  offsetY /= positions.length;
  const horizontal = [], vertical = [];
  for (const {left, right, top, bottom} of obstacles) {
    if (offsetY < bottom + placementGap && offsetY + layout.height > top - placementGap)
      horizontal.push([left - layout.width - offsetX - placementGap, right - offsetX + placementGap]);
    if (offsetX < right + placementGap && offsetX + layout.width > left - placementGap)
      vertical.push([top - layout.height - offsetY - placementGap, bottom - offsetY + placementGap]);
  }
  const dx = clearOffset(horizontal), dy = clearOffset(vertical);
  if (Math.abs(dx) <= Math.abs(dy)) offsetX += dx;
  else offsetY += dy;
  const before = [], after = [];
  for (const {note, x, y} of positions) {
    const nextX = x + offsetX, nextY = y + offsetY;
    if (Math.abs(note.x - nextX) < 1e-6 && Math.abs(note.y - nextY) < 1e-6) continue;
    before.push({id:note.id, x:note.x, y:note.y});
    after.push({id:note.id, x:nextX, y:nextY});
  }
  return before.length ? {before, after} : null;
}

function withoutMapMotion(note) {
  const {x, y, opens, ...rest} = note;
  return rest;
}

export function noteImportAction(batch) {
  // Editors can change formatting and other nested values in place.
  return structuredClone({kind:'note-import', areas:batch.areas, notes:batch.notes.map(withoutMapMotion)});
}

// The import can be undone as a batch while its content and membership are
// still intact. Later edits or new references from another client take priority.
export function undoNoteImport(space, action) {
  const areas = new Map(action.areas.map(area => [area.id, area]));
  const notes = new Map(action.notes.map(note => [note.id, note]));
  if(space.mapInk?.some(item=>areas.has(item.areaId)))return false;
  if (Array.isArray(space.routes) && space.routes.some(route =>
    Array.isArray(route?.stops) && route.stops.some(stop => notes.has(stop?.noteId)))) return false;
  let foundNotes = 0, foundAreas = 0;
  for (const note of space.notes) {
    if (notes.has(note.id)) {
      if (!sameWorkspaceValue(notes.get(note.id), withoutMapMotion(note))) return false;
      foundNotes++;
    } else if (areas.has(note.areaId) || note.links.some(id => notes.has(id)) ||
        notes.has(note.mapMetric?.sourceId) || notes.has(note.agentTask?.rootId)) return false;
  }
  for (const area of space.areas) {
    if (areas.has(area.id)) {
      if (!sameWorkspaceValue(areas.get(area.id), area)) return false;
      foundAreas++;
    } else if (areas.has(area.parentId) || notes.has(area.mapMetric?.sourceId)) return false;
  }
  if (foundNotes !== notes.size || foundAreas !== areas.size) return false;
  space.notes = space.notes.filter(note => !notes.has(note.id));
  space.areas = space.areas.filter(area => !areas.has(area.id));
  return true;
}
