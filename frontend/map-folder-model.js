// The main map shows a folder tile in place of its own local map.
export function projectMapFolders(notes,areas) {
  const owners=new Map(), markers=[];
  if (!areas.some(a=>a.mapStyle==='folder')) return {notes,areas,markers,owners};
  const children=new Map();
  for (const area of areas) {
    const list=children.get(area.parentId);
    if (list) list.push(area); else children.set(area.parentId,[area]);
  }
  const byId=new Map(areas.map(a=>[a.id,a])), visited=new Set();
  const pending=areas.filter(a=>!byId.has(a.parentId)).map(area=>({area,owner:null}));
  while (pending.length) {
    const {area,owner}=pending.pop();
    if (visited.has(area.id)) continue;
    visited.add(area.id);
    const folder=owner || (area.mapStyle==='folder'?area:null);
    if (!owner && folder) markers.push(area);
    if (folder) owners.set(area.id,folder);
    for (const child of children.get(area.id) || []) pending.push({area:child,owner:folder});
  }
  return {notes:notes.filter(n=>!owners.has(n.areaId)),areas:areas.filter(a=>!owners.has(a.id)),markers,owners};
}

export function nearestMapFolder(byId,id) {
  const seen=new Set();
  for(let area=byId.get(id);area && !seen.has(area.id);area=byId.get(area.parentId)){
    if(area.mapStyle==='folder')return area.id;
    seen.add(area.id);
  }
  return null;
}
// A frame, its caption and notes share a group ID but live in two collections.
export function mapFolderSelection(space,noteIds=[],inkIds=[]) {
  const wantedNotes=new Set(noteIds), wantedInk=new Set(inkIds), strokes=space.mapInk ?? [];
  const notes=space.notes.filter(n=>wantedNotes.has(n.id)), ink=strokes.filter(i=>wantedInk.has(i.id));
  if(notes.length!==wantedNotes.size || ink.length!==wantedInk.size)return null;
  const groups=new Set();
  for(const item of [...notes,...ink])if(item.mapGroupId)groups.add(item.mapGroupId);
  if(!groups.size)return {notes,ink};
  return {notes:space.notes.filter(n=>wantedNotes.has(n.id) || groups.has(n.mapGroupId)),
    ink:strokes.filter(i=>wantedInk.has(i.id) || groups.has(i.mapGroupId))};
}

// Moving a whole branch is safe when all members that change maps travel in it.
export function areaMoveKeepsGroups(space,id,parentId) {
  const byId=new Map(space.areas.map(a=>[a.id,a])), area=byId.get(id);
  if(!area || area.mapStyle==='folder' || nearestMapFolder(byId,id)===nearestMapFolder(byId,parentId))return true;
  const movingAreas=new Set([id]), children=new Map();
  for(const a of space.areas){
    if(!children.has(a.parentId))children.set(a.parentId,[]);
    children.get(a.parentId).push(a);
  }
  for(const parent of movingAreas)for(const child of children.get(parent) ?? []){
    if(child.mapStyle!=='folder')movingAreas.add(child.id);
  }
  const moving=new Set(), staying=new Set();
  for(const records of [space.notes,space.mapInk ?? []])for(const item of records){
    if(item.mapGroupId)(movingAreas.has(item.areaId)?moving:staying).add(item.mapGroupId);
  }
  for(const group of moving)if(staying.has(group))return false;
  return true;
}
