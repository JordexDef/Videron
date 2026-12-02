import { gridReservations, slotPoint, validSlot } from './area-grid.js';

// History belongs to this open workspace. Keep only removed notes and the
// incoming references taken out of surviving notes, which may be edited later.
const histories = new WeakMap();
const historyLimit = 20;

export function deleteNote(space, id) {
  return deleteNotes(space,[id])?.[0] ?? null;
}

export function deleteNotes(space, ids) {
  const targets = new Set(ids), entries = [], kept = [], incoming = new Map();
  const areas = new Map((space.areas || []).map(area => [area.id,area]));
  for (const [index,note] of space.notes.entries()) {
    if (!targets.has(note.id)) { kept.push(note); continue; }
    const grid = areas.get(note.areaId)?.grid;
    const cell = validSlot(grid,note.slot) ? {row:Math.floor(note.slot/grid.cols), col:note.slot%grid.cols} : null;
    entries.push({note,index,cell});
  }
  if (!entries.length || entries.length !== targets.size) return null;
  const parents = new Map(), referenced = new Set(), outgoing = new Set();
  for (const {note} of entries) {
    for (const id of note.links) referenced.add(id);
    for (let area=areas.get(note.areaId); area && !parents.has(area.id); area=areas.get(area.parentId)) {
      parents.set(area.id,area.parentId ?? null);
    }
  }
  for (const other of kept) {
    if (referenced.has(other.id)) outgoing.add(other.id);
    if (!other.links.some(id => targets.has(id))) continue;
    const removed = [];
    other.links = other.links.filter((id,index) => {
      if (!targets.has(id)) return true;
      removed.push({id,index});
      return false;
    });
    incoming.set(other.id,removed);
  }
  space.notes = kept;
  const history = histories.get(space) || [];
  history.push({entries,incoming,parents,outgoing});
  if (history.length > historyLimit) history.shift();
  histories.set(space, history);
  return entries.map(entry => entry.note);
}

export function lastDeletedNote(space) {
  return histories.get(space)?.at(-1)?.entries.at(-1)?.note;
}

export function reparentDeletedNoteAreas(space, parents) {
  const placements = [];
  for (const {entries} of histories.get(space) || []) for (const entry of entries) {
    const {note} = entry;
    if (!parents.has(note.areaId)) continue;
    const parentId = parents.get(note.areaId);
    placements.push({id:note.id,areaId:note.areaId,parentId,slot:note.slot,cell:entry.cell});
    note.areaId = parentId;
    if (note.slot != null) note.slot = null;
    entry.cell = null;
  }
  return placements;
}

export function restoreDeletedNoteAreas(space, placements) {
  const originals = new Map(placements.map(p => [p.id,p]));
  for (const {entries} of histories.get(space) || []) for (const entry of entries) {
    const original = originals.get(entry.note.id);
    if (!original || entry.note.areaId !== original.parentId || entry.cell !== null) continue;
    entry.note.areaId = original.areaId;
    if (original.slot !== undefined) entry.note.slot = original.slot;
    entry.cell = original.cell;
  }
}

export function undoNoteDeletion(space) {
  const note = lastDeletedNote(space);
  return note && undoNotesDeletion(space,[note.id]) ? note : null;
}

// Entries are in their original order. Expand the array once and move each
// survivor at most once, including when the user removed other items later.
export function restoreAtIndices(list,entries,valueOf) {
  if (!entries.length) return;
  const oldLength = list.length;
  let read = oldLength, write = oldLength + entries.length;
  list.length = write;
  for (let i = entries.length - 1; i >= 0; i--) {
    const entry = entries[i], position = Math.min(entry.index,oldLength + i);
    while (write > position + 1) list[--write] = list[--read];
    list[--write] = valueOf(entry);
  }
}

function latestBatch(space, ids) {
  const deletion = histories.get(space)?.at(-1);
  return deletion && deletion.entries.length === ids.length &&
    deletion.entries.every(({note},i) => note.id === ids[i]) ? deletion : null;
}

export function discardNotesDeletion(space, ids) {
  if (latestBatch(space,ids)) histories.get(space).pop();
}

export function canUndoNotesDeletion(space, ids, notesById) {
  return !!latestBatch(space,ids) && ids.every(id => !notesById.has(id));
}

export function undoNotesDeletion(space, ids, {discardConflict=false} = {}) {
  const history = histories.get(space), deletion = latestBatch(space,ids);
  if (!deletion) return false;
  const notesById = new Map(space.notes.map(other => [other.id, other]));
  if (deletion.entries.some(({note}) => notesById.has(note.id))) {
    // The map has consumed this undo step. Keep its two histories aligned
    // when a peer has already restored a member of the batch.
    if (discardConflict) history.pop();
    return false;
  }
  const areas = new Map((space.areas || []).map(area=>[area.id,area]));
  const missing = new Set([...deletion.outgoing].filter(id=>!notesById.has(id)));
  for (const entry of deletion.entries) {
    const {note} = entry;
    if (missing.size) note.links = note.links.filter(id=>!missing.has(id));
    if (deletion.parents.has(note.areaId) && !areas.has(note.areaId)) {
      let parent = deletion.parents.get(note.areaId);
      const seen = new Set();
      while (parent && !areas.has(parent) && !seen.has(parent)) {
        seen.add(parent);
        parent = deletion.parents.get(parent);
      }
      note.areaId = areas.has(parent) ? parent : null;
      entry.cell = null;
    }
    if (!areas.get(note.areaId)?.grid && note.slot != null) note.slot = null;
  }
  const gridEntries = deletion.entries.filter(({note})=>areas.get(note.areaId)?.grid);
  if (gridEntries.length) {
    const seats = gridReservations(areas), reseat = new Map();
    for (const note of space.notes) seats.reserve(areas.get(note.areaId),note.slot);
    // Give returning notes their original seats before any overflow from a
    // different grid can claim them. Existing occupants always keep theirs.
    for (const {note,cell} of gridEntries) {
      const area = areas.get(note.areaId), grid = area.grid;
      note.slot = cell && cell.row < grid.rows && cell.col < grid.cols ? cell.row * grid.cols + cell.col : null;
      if (seats.reserve(area,note.slot)) Object.assign(note,slotPoint(grid,note.slot));
      else {
        if (!reseat.has(area.id)) reseat.set(area.id,[]);
        reseat.get(area.id).push(note);
      }
    }
    for (const [areaId,notes] of reseat) seats.settle(notes,areaId);
  }
  restoreAtIndices(space.notes,deletion.entries,entry => entry.note);
  for (const [sourceId,removed] of deletion.incoming) {
    const source = notesById.get(sourceId);
    if (!source) continue;
    const existing = new Set(source.links);
    const missing = removed.filter(({id}) => {
      if (existing.has(id)) return false;
      existing.add(id);
      return true;
    });
    restoreAtIndices(source.links,missing,entry => entry.id);
  }
  history.pop();
  return true;
}
