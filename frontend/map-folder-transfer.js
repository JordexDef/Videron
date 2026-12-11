import {placeAreaNotes,restoreAreaPlacement} from './areas.js';
import {mapFolderSelection} from './map-folder-model.js';

function inkPosition(item) {
  return {id:item.id,x:item.x,y:item.y,areaId:item.areaId};
}

// Keep points, style, text and group identity from the live revision. Only
// the placement fields belong to this action. Replacing strokes also keeps
// older drawing undo snapshots and render caches valid.
function placeInk(space,positions) {
  if(!positions.length)return;
  const changes=new Map(positions.map(p=>[p.id,p]));
  space.mapInk=space.mapInk.map(item=>{
    const p=changes.get(item.id);
    if(!p)return item;
    const next={...item,x:p.x,y:p.y};
    if(p.areaId===undefined)delete next.areaId;
    else next.areaId=p.areaId;
    return next;
  });
}

const failed=reason=>({ok:false,reason,before:[],after:[],inkBefore:[],inkAfter:[]});
function coordinate(stored,displayed) {
  if(Number.isFinite(stored))return stored;
  return Number.isFinite(displayed)?displayed:0;
}

export function moveFolderItems(space,{noteIds=[],inkIds=[],areaId=null,dx=0,dy=0,slot=null,positionForNote}) {
  const picked=mapFolderSelection(space,noteIds,inkIds);
  if(!picked || !Number.isFinite(dx) || !Number.isFinite(dy))return failed('selection');
  const dest=areaId===null ? null : space.areas.find(a=>a.id===areaId);
  if(areaId!==null && !dest)return failed('destination');
  if(dest?.grid && picked.ink.length)return failed('group-grid');

  const beforeInk=[], afterInk=[], points=[], recovered=new Map();
  const noteGroups=new Map(), inkGroups=new Map();
  for(const n of picked.notes){
    let start=n;
    if(!Number.isFinite(n.x) || !Number.isFinite(n.y)){
      const live=positionForNote?.(n);
      start={x:coordinate(n.x,live?.x),y:coordinate(n.y,live?.y)};
      recovered.set(n.id,start);
    }
    const x=start.x+dx,y=start.y+dy;
    if(!Number.isFinite(x) || !Number.isFinite(y))return failed('position');
    points.push({id:n.id,x,y});
    noteGroups.set(n.id,n.mapGroupId);
  }
  for(const item of picked.ink){
    const x=item.x+dx,y=item.y+dy;
    if(!Number.isFinite(x) || !Number.isFinite(y))return failed('position');
    inkGroups.set(item.id,item.mapGroupId);
    if((item.areaId ?? null)===areaId && !dx && !dy)continue;
    beforeInk.push(inkPosition(item));
    afterInk.push({id:item.id,x,y,areaId:areaId ?? undefined});
  }
  const placement=placeAreaNotes(space,noteGroups.keys(),areaId,slot,points);
  if(!placement.ok)return failed(placement.reason);
  const {before,after}=placement;
  // Early libraries may omit a coordinate. Undo restores the position the
  // reader actually saw, independent of the graph's changing record order.
  for(const p of before)if(recovered.has(p.id))Object.assign(p,recovered.get(p.id));
  placeInk(space,afterInk);
  const groups=new Set([...noteGroups.values(),...inkGroups.values()].filter(Boolean));
  // Grids may also move a previously occupied seat when two notes swap.
  if(dest?.grid)for(const p of after)if(!noteGroups.has(p.id)){
    noteGroups.set(p.id,space.notes.find(n=>n.id===p.id)?.mapGroupId);
  }
  const expected=new Map(after.map(p=>[p.id,{areaId:p.areaId,x:p.x,y:p.y}]));
  return {ok:true,kind:'map-transfer',before,after,inkBefore:beforeInk,inkAfter:afterInk,noteGroups,inkGroups,groups,expected};
}

function sameMembers(records,expected,groups) {
  let count=0;
  for(const item of records){
    if(expected.has(item.id)){
      if(expected.get(item.id)!==item.mapGroupId)return false;
      count++;
    }else if(groups.has(item.mapGroupId))return false;
  }
  return count===expected.size;
}

export function undoFolderTransfer(space,action) {
  const {before,after,inkBefore,inkAfter,noteGroups,inkGroups,groups,expected}=action;
  if(!sameMembers(space.notes,noteGroups,groups) || !sameMembers(space.mapInk ?? [],inkGroups,groups))return false;
  const notes=new Map(space.notes.map(n=>[n.id,n]));
  const ink=new Map((space.mapInk ?? []).map(item=>[item.id,item]));
  for(const p of after){
    const n=notes.get(p.id), target=expected.get(p.id);
    if(!Number.isInteger(p.slot) && (n.x!==target.x || n.y!==target.y))return false;
  }
  const areas=new Set(space.areas.map(a=>a.id));
  for(const [index,p] of inkAfter.entries()){
    const item=ink.get(p.id), from=inkBefore[index].areaId;
    if((from!=null && !areas.has(from)) || (item.areaId ?? null)!==(p.areaId ?? null) || item.x!==p.x || item.y!==p.y)return false;
  }
  // restoreAreaPlacement checks all memberships and potential seat collisions
  // first. No stroke moves if any part of the transfer can no longer be undone.
  if(before.length && !restoreAreaPlacement(space,before,after))return false;
  placeInk(space,inkBefore);
  return true;
}
