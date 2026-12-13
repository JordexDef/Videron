import { validSlot, slotPoint } from './area-grid.js';
import { sameWorkspaceValue } from './workspace-merge.js';

// Each folder stores its contents in its own coordinate system. Moving a
// folder tile changes its position on the parent map only.
export function moveMapSelection(space,{areaIds,noteIds,inkIds,dx,dy}) {
  if(!(dx || dy) || !Number.isFinite(dx) || !Number.isFinite(dy))return null;
  const areas=space.areas.filter(area=>areaIds.has(area.id));
  if(areas.length!==areaIds.size)return null;
  const grids=new Map(areas.filter(area=>area.grid).map(area=>[area.id,area.grid]));
  const entries=[];
  function add(record,key,after){
    entries.push({id:record.id,key,before:record[key],after,parentId:record.parentId ?? null});
  }
  for(const area of areas){
    const key=area.grid?'grid':'anchor', point=area[key];
    if(!point || !Number.isFinite(point.x+dx) || !Number.isFinite(point.y+dy))return null;
    add(area,key,{...point,x:point.x+dx,y:point.y+dy});
  }
  function changes(items,selected,gridMembers=false){
    return items.flatMap(item=>{
      const seat=gridMembers && grids.get(item.areaId);
      if(!seat && (!selected.has(item.id) || gridMembers && Number.isInteger(item.slot)))return [];
      const {x,y}=seat && validSlot(seat,item.slot)?slotPoint(seat,item.slot):item;
      return [{id:item.id,areaId:item.areaId,slot:item.slot,before:{x:item.x,y:item.y},after:{x:x+dx,y:y+dy}}];
    });
  }
  const notes=changes(space.notes,noteIds,true), ink=changes(space.mapInk ?? [],inkIds);
  return applyPositions(space,entries,notes,ink);
}

export function moveFolderContents(space,folderId,{entries=[],before,after}){
  const positions=new Map(after.map(({id},i)=>[id,i]));
  const notes=[];
  for(const {id,areaId,slot} of space.notes){
    const index=positions.get(id);
    if(index===undefined)continue;
    const from=before[index],to=after[index];
    if(from?.id!==id)return null;
    notes.push({id,areaId,slot,before:{x:from.x,y:from.y},after:{x:to.x,y:to.y}});
  }
  if(notes.length!==positions.size || !entries.length && !notes.length)return null;
  const action=applyPositions(space,entries,notes,[]);
  return action && {...action,layout:true,folderId};
}

function applyPositions(space,entries,notes,ink){
  if([...notes,...ink].some(({after})=>!Number.isFinite(after.x) || !Number.isFinite(after.y)))return null;
  const expected=new Map(notes.map(({id,areaId,after})=>[id,{areaId,...after}]));
  const action={kind:'map-selection-move',entries,notes,ink,expected};
  apply(space,action,'after');
  return action;
}

function apply(space,action,version) {
  const areas=new Map(action.entries.map(e=>[e.id,e]));
  for(const area of space.areas){
    const entry=areas.get(area.id);
    if(entry)area[entry.key]={...entry[version]};
  }
  const notes=new Map(action.notes.map(e=>[e.id,e[version]]));
  for(const note of space.notes)if(notes.has(note.id))Object.assign(note,notes.get(note.id));
  if(action.ink.length){
    const ink=new Map(action.ink.map(e=>[e.id,e[version]]));
    space.mapInk=space.mapInk.map(item=>ink.has(item.id)?{...item,...ink.get(item.id)}:item);
  }
}

export function undoMapSelectionMove(space,action) {
  const areas=new Map(space.areas.map(area=>[area.id,area]));
  if(action.layout && (!areas.has(action.folderId) || areas.get(action.folderId).grid))return false;
  if(action.entries.some(({id,key,parentId,after})=>{
    const area=areas.get(id);
    return !area || (action.layout && (area.grid || area.pinned)) ||
      (area.parentId ?? null)!==parentId || !sameWorkspaceValue(area[key],after);
  }))return false;
  function matches(records,changes,expected){
    const byId=new Map(records.map(item=>[item.id,item]));
    return changes.every(({id,areaId,slot,after})=>{
      const item=byId.get(id);
      const position=expected?.get(id) ?? after;
      if(action.layout && (item?.pinned || item?.mapGroupId))return false;
      return item && item.areaId===areaId && item.slot===slot && item.x===position.x && item.y===position.y;
    });
  }
  if(!matches(space.notes,action.notes,action.expected) || !matches(space.mapInk ?? [],action.ink))return false;
  apply(space,action,'before');
  return true;
}
