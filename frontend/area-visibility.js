// An empty freeform contour is a view of a folder. Keep its record so an undo
// or an offline note arriving with that folder ID can reveal the original path.
function addBranch(ids, byId, id) {
  for (let area=byId.get(id); area && !ids.has(area.id); area=byId.get(area.parentId)) {
    ids.add(area.id);
  }
}

function occupiedBranches(space, byId) {
  const occupied=new Set();
  for (const note of space.notes) if (note.areaId!=null) addBranch(occupied,byId,note.areaId);
  for (const item of space.mapInk ?? []) if (item.areaId!=null) addBranch(occupied,byId,item.areaId);
  return occupied;
}

function waitingForNotes(area) {
  return !area.grid && area.mapStyle!=='folder' && area.wasOccupied!==true &&
    Number.isFinite(area.anchor?.x) && Number.isFinite(area.anchor?.y);
}

function projectAreas(space, recordUse) {
  const {areas}=space, changed=[];
  if (!areas.length) return {areas,changed};
  const byId=new Map(areas.map(area=>[area.id,area]));
  const occupied=occupiedBranches(space,byId), visible=new Set(occupied);
  for (const area of areas) {
    if (recordUse && occupied.has(area.id) && waitingForNotes(area)) {
      area.wasOccupied=true;
      changed.push(area);
    } else if (area.grid || area.mapStyle==='folder' || waitingForNotes(area)) {
      addBranch(visible,byId,area.id);
    }
  }
  return {areas:visible.size===areas.length ? areas : areas.filter(area=>visible.has(area.id)),changed};
}

// A manually created folder has an anchor that makes it a usable drop target
// until its first note, including a note in a subfolder. Persist the returned
// changed area records alongside the placement that first filled the branch.
export function workspaceAreaVisibility(space) { return projectAreas(space,true); }
export function visibleWorkspaceAreas(space) { return projectAreas(space,false).areas; }

export function pendingAreaTargets(space, destinations) {
  if (!destinations.length) return [];
  const byId=new Map(space.areas.map(area=>[area.id,area])), branch=new Set();
  for (const id of destinations) addBranch(branch,byId,id);
  const targets=[...branch].filter(id=>waitingForNotes(byId.get(id)));
  if (!targets.length) return targets;
  // Nesting an empty folder is a move, but doesn't consume its new parent's
  // target. Leave any later first use of that parent out of this undo step.
  const occupied=occupiedBranches(space,byId);
  return targets.filter(id=>occupied.has(id));
}

export function restorePendingAreaTargets(space, ids) {
  if (!ids?.length) return;
  const byId=new Map(space.areas.map(area=>[area.id,area])), occupied=occupiedBranches(space,byId);
  for (const id of ids) {
    const area=byId.get(id);
    if (area && !occupied.has(id)) delete area.wasOccupied;
  }
}
