import { isMapFolder } from './areas.js';

// Older clients stored freeform contours in the same records used by folder
// maps. Keep their IDs so links, notes, drawings and synced edits stay attached.
export function migrateContourFolders(space) {
  const targets=space.areas.filter(area=>!area.grid && (area.mapStyle!=='folder' || !hasPoint(area.anchor)));
  if(!targets.length)return [];
  const bounds=new Map(), byId=new Map(space.areas.map(area=>[area.id,area]));
  const include=(id,point)=>{
    if(!hasPoint(point))return;
    const seen=new Set();
    for(let area=byId.get(id);area && !seen.has(area.id);area=byId.get(area.parentId)){
      seen.add(area.id);
      const box=bounds.get(area.id);
      if(!box)bounds.set(area.id,{left:point.x,right:point.x,top:point.y,bottom:point.y});
      else {
        box.left=Math.min(box.left,point.x);box.right=Math.max(box.right,point.x);
        box.top=Math.min(box.top,point.y);box.bottom=Math.max(box.bottom,point.y);
      }
    }
  };
  for(const note of space.notes)include(note.areaId,note);
  for(const ink of space.mapInk ?? [])include(ink.areaId,ink);
  for(const area of space.areas)include(area.parentId,area.grid || area.anchor);
  const occupied=new Map(), cellSize=96;
  const key=(x,y)=>x+','+y;
  const cells=parentId=>{
    const id=parentId ?? null;
    if(!occupied.has(id))occupied.set(id,new Set());
    return occupied.get(id);
  };
  const reserve=(parent,point)=>{
    if(hasPoint(point))cells(parent).add(key(Math.round(point.x/cellSize),Math.round(point.y/cellSize)));
  };
  for(const area of space.areas)reserve(area.parentId,area.grid || area.anchor);
  for(const note of space.notes)reserve(note.areaId,note);
  const cursors=new Map();
  for(const area of targets){
    if(isMapFolder(area))area.mapFolder=true;
    if(!hasPoint(area.anchor)){
      const box=bounds.get(area.id), taken=cells(area.parentId);
      const x=box?(box.left+box.right)/2:0, y=box?(box.top+box.bottom)/2:0;
      const col=Math.round(x/cellSize), row=Math.round(y/cellSize);
      let offset=cursors.get(taken)?.get(key(col,row)) ?? 0, c, r;
      do {
        c=col+offset%5-2;r=row+Math.floor(offset/5);
        offset++;
      }while(taken.has(key(c,r)));
      const centered=box && !taken.has(key(col,row));
      area.anchor=centered?{x,y}:{x:c*cellSize,y:r*cellSize};
      taken.add(centered?key(col,row):key(c,r));
      if(!centered){
        if(!cursors.has(taken))cursors.set(taken,new Map());
        cursors.get(taken).set(key(col,row),offset);
      }
    }
    area.mapStyle='folder';
    delete area.wasOccupied;
  }
  return targets;
}

function hasPoint(point){
  return Number.isFinite(point?.x) && Number.isFinite(point?.y);
}
