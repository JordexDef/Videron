import { visibleWorkspaceAreas } from './area-visibility.js';
import { areaDisplayName } from './areas.js';
import { orderedFolderTiles } from './folder-preferences.js';
import { getLanguage } from './i18n.js';
import { appearanceOf, contentRadius } from './icons/node-art.js';

function* nearbyCells(){
  for(let r=1;;r++){
    for(let i=-r;i<r;i++)yield [r,i];
    for(let i=r;i>-r;i--)yield [i,r];
    for(let i=r;i>-r;i--)yield [-r,i];
    for(let i=-r;i<r;i++)yield [i,-r];
  }
}
const usableCoordinate=value=>Number.isFinite(value) && Math.abs(value)<Number.MAX_SAFE_INTEGER;
const fixed=n=>n.pinned || n.mapGroupId || Number.isInteger(n.slot);

// The old list added notes at exactly the same point. Repair just those
// collisions on a copy, keeping deliberate layouts and frames intact.
export function prepareFolderLayout(space,folder){
  if(folder.folderLayoutVersion===1)return [];
  folder.folderLayoutVersion=1;
  if(folder.grid)return [];
  const notes=space.notes.filter(n=>n.areaId===folder.id),changed=new Set();
  for(const n of notes){
    if(!usableCoordinate(n.x) || !usableCoordinate(n.y)){n.x=0;n.y=0;changed.add(n)}
  }
  const key=(x,y)=>x+','+y;
  const cell=(x,y)=>key(Math.round(x/110),Math.round(y/110));
  const occupied=new Set();
  for(const n of notes)occupied.add(cell(n.x,n.y));
  for(const a of space.areas)if(a.parentId===folder.id && a.anchor)occupied.add(cell(a.anchor.x,a.anchor.y));
  const used=new Set(notes.filter(fixed).map(n=>key(n.x,n.y)));
  const cursors=new Map();
  for(const n of notes){
    if(fixed(n))continue;
    const origin=key(n.x,n.y);
    if(!used.has(origin)){used.add(origin);continue}
    // Walk successive square rings. Keep the cursor for each old stack
    // so opening a folder of thousands of coincident notes stays linear.
    if(!cursors.has(origin))cursors.set(origin,nearbyCells());
    const positions=cursors.get(origin);
    let x,y;
    do {
      const [dx,dy]=positions.next().value;
      x=n.x+dx*110;y=n.y+dy*110;
    } while(occupied.has(cell(x,y)));
    occupied.add(cell(x,y));
    n.x=x;n.y=y;changed.add(n);
  }
  return [...changed];
}

// Older clients could add stacks even after a folder's first spatial open.
// Build a small, reversible layout plan without touching the live records.
export function planFolderStackLayout(space,folder){
  if(folder.grid)return null;
  const notes=[],originals=new Map();
  for(const n of space.notes){
    if(n.areaId!==folder.id || !usableCoordinate(n.x) || !usableCoordinate(n.y))continue;
    const {id,x,y,pinned,mapGroupId,slot,areaId}=n;
    originals.set(id,{id,x,y});
    notes.push({id,x,y,pinned,mapGroupId,slot,areaId});
  }
  const changed=prepareFolderLayout({notes,areas:space.areas},{id:folder.id});
  return changed.length?{before:changed.map(n=>originals.get(n.id)),after:changed.map(({id,x,y})=>({id,x,y}))}:null;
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

export function clearLayoutPosition({width,height}, x, y, obstacles, gap) {
  const horizontal = [], vertical = [];
  for (const {left, right, top, bottom} of obstacles) {
    if (y < bottom + gap && y + height > top - gap)
      horizontal.push([left - width - x - gap, right - x + gap]);
    if (x < right + gap && x + width > left - gap)
      vertical.push([top - height - y - gap, bottom - y + gap]);
  }
  const dx = clearOffset(horizontal), dy = clearOffset(vertical);
  return Math.abs(dx) <= Math.abs(dy) ? {x:x+dx,y} : {x,y:y+dy};
}

// Each folder owns a separate map. On this map a child is just its icon:
// changing its anchor never changes the positions inside it.
export function planFolderContentsLayout(space,folder){
  const rows=[],obstacles=[];
  let maxWidth=132,maxHeight=44;
  const caption=26, gap=16;
  const placed=point=>usableCoordinate(point?.x) && usableCoordinate(point?.y);
  function add(item,kind,label,point,w,h,immovable){
    const {x,y}=point;
    const width=Math.max(132,w);
    if(immovable){
      obstacles.push({left:x-width/2,right:x+width/2,top:y-h/2,bottom:y+h/2+caption});
      return;
    }
    maxWidth=Math.max(maxWidth,Math.ceil(width));
    maxHeight=Math.max(maxHeight,Math.ceil(h));
    rows.push({kind,item,label,x,y});
  }
  for(const area of visibleWorkspaceAreas(space)){
    if(area.parentId!==folder.id || area===folder)continue;
    const point=area.grid ?? area.anchor;
    add(area,'child',areaDisplayName(area),placed(point)?point:{x:0,y:0},52,44,area.grid || area.pinned);
  }
  // Match the positions shown by the folder map for legacy records without
  // coordinates. Undo should restore the location the user saw.
  let index=0;
  for(const note of space.notes){
    if(note.areaId!==folder.id)continue;
    const d=2*(appearanceOf(note).radius ?? contentRadius(note));
    const point=placed(note)?note:{x:(index%8)*90,y:Math.floor(index/8)*90};
    add(note,'note',Object.hasOwn(note,'sealed')?'':note.title ?? '',point,d,d,fixed(note));
    index++;
  }
  if(!rows.length)return null;
  for(const {areaId,x,y,w,h} of space.mapInk ?? []){
    if(areaId===folder.id && w>0 && h>0 && [x,y,x+w,y+h].every(usableCoordinate))
      obstacles.push({left:x,right:x+w,top:y,bottom:y+h});
  }
  const stepX=maxWidth+gap, stepY=maxHeight+caption+gap;
  const cols=Math.min(rows.length,Math.ceil(Math.sqrt(rows.length*1.5*stepY/stepX)));
  const width=cols*stepX-gap, height=Math.ceil(rows.length/cols)*stepY-gap;
  // Keep the new rows close to any fixed artwork. Otherwise preserve the
  // midpoint of the old map, even if an import scattered its items widely.
  let left=Infinity,top=Infinity,right=-Infinity,bottom=-Infinity;
  for(const p of obstacles.length?obstacles:rows){
    left=Math.min(left,p.left ?? p.x);right=Math.max(right,p.right ?? p.x);
    top=Math.min(top,p.top ?? p.y);bottom=Math.max(bottom,p.bottom ?? p.y);
  }
  const origin=clearLayoutPosition({width,height},(left+right-width)/2,
    (top+bottom-height+(obstacles.length?0:caption))/2,obstacles,gap);
  const entries=[],before=[],after=[];
  for(const [i,row] of orderedFolderTiles(rows,'name',getLanguage()).entries()){
    const x=origin.x+maxWidth/2+i%cols*stepX, y=origin.y+maxHeight/2+Math.floor(i/cols)*stepY;
    if(Math.abs(x-row.x)<1e-6 && Math.abs(y-row.y)<1e-6)continue;
    const {item}=row;
    if(row.kind==='child'){
      const anchor={...item.anchor,x:row.x,y:row.y};
      entries.push({id:item.id,key:'anchor',parentId:folder.id,before:anchor,after:{...anchor,x,y}});
    }else{
      before.push({id:item.id,x:row.x,y:row.y});
      after.push({id:item.id,x,y});
    }
  }
  return entries.length || after.length?{entries,before,after}:null;
}
