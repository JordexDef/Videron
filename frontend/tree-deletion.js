import { gridReservations } from './area-grid.js';
import { notePlacement, placementSlot } from './areas.js';
import { freeParent, promoteAreaInk, canRestoreAreaInk, restoreAreaInk } from './map-ink-areas.js';
import { canUndoNotesDeletion, deleteNotes, discardNotesDeletion, reparentDeletedNoteAreas,
  restoreAtIndices, restoreDeletedNoteAreas, undoNotesDeletion } from './note-deletion.js';

// Resolve the nearest surviving parent once, including when both a folder
// and several of its ancestors were explicitly selected.
function survivingParents(areas, selected) {
  const parents = new Map();
  for (const id of selected) {
    if (parents.has(id)) continue;
    const path = new Set();
    let next = id;
    while (selected.has(next) && !parents.has(next) && !path.has(next)) {
      path.add(next);
      next = areas.get(next).parentId ?? null;
    }
    const parent = parents.has(next) ? parents.get(next) : path.has(next) ? null : next;
    for (const child of path) parents.set(child,parent);
  }
  return parents;
}

export function deleteTreeSelection(space, {noteIds=[],areaIds=[]}) {
  const folders = new Set(areaIds), notes = new Set(noteIds);
  if (!folders.size && !notes.size) return null;
  const byArea = new Map(space.areas.map(area => [area.id,area]));
  if ([...folders].some(id => !byArea.has(id))) return null;
  // deleteNotes validates every selected note before changing links or history.
  const deleted = notes.size ? deleteNotes(space,notes) : [];
  if (!deleted) return null;
  const action = {kind:'tree-delete',ids:deleted.map(note => note.id),areaIds:[...folders],
    areas:[], children:[], moves:[], deletedPlacements:[]};
  if (!folders.size) return action;
  const parents = survivingParents(byArea,folders);
  space.areas = space.areas.filter((area,index) => {
    if (folders.has(area.id)) {
      action.areas.push({area,index});
      byArea.delete(area.id);
      return false;
    }
    if (parents.has(area.parentId)) {
      const promoted = parents.get(area.parentId);
      action.children.push({id:area.id,parent:area.parentId,promoted});
      area.parentId = promoted;
    }
    return true;
  });
  const seats = gridReservations(byArea), moves = new Map();
  for (const note of space.notes) {
    if (!parents.has(note.areaId)) {
      seats.reserve(byArea.get(note.areaId),note.slot);
      continue;
    }
    const destination=parents.get(note.areaId);
    const parent=note.mapGroupId && byArea.get(destination)?.grid?freeParent(byArea,destination):destination;
    if (!moves.has(parent)) moves.set(parent,[]);
    moves.get(parent).push(note);
    const {id,areaId,slot,x,y} = note;
    action.moves.push({before:{id,areaId,slot,x,y}});
  }
  for (const [parent,members] of moves) seats.settle(members,parent);
  action.inkMoves=promoteAreaInk(space,parents,byArea);
  const byNote = new Map(space.notes.map(note => [note.id,note]));
  for (const move of action.moves) {
    const note = byNote.get(move.before.id);
    move.after = notePlacement(note,byArea.get(note.areaId)?.grid);
    if (Number.isInteger(move.before.slot) && move.after.slot===null) {
      // A formerly seated note may drift after becoming free. Follow its
      // passive movement locally while guarding a newer move from a peer.
      action.expected ??= new Map();
      action.expected.set(note.id,move.after);
    }
  }
  action.deletedPlacements = reparentDeletedNoteAreas(space,parents);
  return action;
}

export function undoTreeDeletion(space, action) {
  const notes = new Map(space.notes.map(note => [note.id,note]));
  const areas = new Map(space.areas.map(area => [area.id,area]));
  const removed = new Set(action.areaIds);
  // Check all affected memberships before restoring even the first folder.
  // Current text, links, coordinates of freeform notes, and unrelated rows
  // may legitimately differ following local edits or a sync.
  const conflict = action.ids.length && !canUndoNotesDeletion(space,action.ids,notes) ||
    !canRestoreAreaInk(space,action.inkMoves) ||
    action.areas.some(({area}) => areas.has(area.id) ||
      area.parentId != null && !removed.has(area.parentId) && !areas.has(area.parentId)) ||
    action.children.some(({id,promoted}) => !areas.has(id) || (areas.get(id).parentId ?? null)!==promoted) ||
    action.moves.some(({before,after}) => {
      const note = notes.get(before.id);
      return !note || (note.areaId ?? null)!==after.areaId ||
        (note.slot ?? null)!==placementSlot(after,areas.get(note.areaId)?.grid) ||
        (Number.isInteger(before.slot) && after.slot===null && (note.x!==after.x || note.y!==after.y));
    });
  if (conflict) {
    if (action.ids.length) discardNotesDeletion(space,action.ids);
    return false;
  }
  restoreAtIndices(space.areas,action.areas,entry => entry.area);
  for (const {id,parent} of action.children) areas.get(id).parentId = parent;
  for (const {before,after} of action.moves) {
    const note = notes.get(before.id);
    note.areaId = before.areaId;
    if (before.slot===undefined) delete note.slot;
    else note.slot = before.slot;
    if (Number.isInteger(before.slot) || Number.isInteger(after.slot)) {
      note.x = before.x;
      note.y = before.y;
    }
  }
  restoreDeletedNoteAreas(space,action.deletedPlacements);
  restoreAreaInk(space,action.inkMoves);
  return !action.ids.length || undoNotesDeletion(space,action.ids);
}
