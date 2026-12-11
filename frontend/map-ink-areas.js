// Ink is free-positioned. When deleting a folder, a drawing (and notes
// grouped with it) must pass through any parent grids without snapping.
export function freeParent(areas,id) {
  const seen=new Set();
  let area=areas.get(id);
  while(area?.grid && !seen.has(area.id)){
    seen.add(area.id);
    area=areas.get(area.parentId);
  }
  return area && !seen.has(area.id)?area.id:null;
}

export function promoteAreaInk(space,parents,areas) {
  const changes=[], records=space.mapInk;
  if(!records?.some(item=>parents.has(item.areaId)))return changes;
  space.mapInk=records.map(item=>{
    if(!parents.has(item.areaId))return item;
    const areaId=freeParent(areas,parents.get(item.areaId));
    changes.push({id:item.id,before:item.areaId,after:areaId});
    return {...item,areaId};
  });
  return changes;
}

export function canRestoreAreaInk(space,changes) {
  if(!changes?.length)return true;
  const byId=new Map((space.mapInk ?? []).map(item=>[item.id,item]));
  return changes.every(p=>byId.has(p.id) && (byId.get(p.id).areaId ?? null)===p.after);
}

export function restoreAreaInk(space,changes) {
  if(!changes?.length)return;
  const areas=new Map(changes.map(p=>[p.id,p.before]));
  space.mapInk=space.mapInk.map(item=>areas.has(item.id)?{...item,areaId:areas.get(item.id)}:item);
}
