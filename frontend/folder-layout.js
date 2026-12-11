function* nearbyCells(){
  for(let r=1;;r++){
    for(let i=-r;i<r;i++)yield [r,i];
    for(let i=r;i>-r;i--)yield [i,r];
    for(let i=r;i>-r;i--)yield [-r,i];
    for(let i=-r;i<r;i++)yield [i,-r];
  }
}
const usableCoordinate=value=>Number.isFinite(value) && Math.abs(value)<Number.MAX_SAFE_INTEGER;

// The old list added notes at exactly the same point. Separate only those
// collisions on the first spatial open, keeping deliberate layouts and frames.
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
  const used=new Set(notes.filter(n=>n.pinned || n.mapGroupId).map(n=>key(n.x,n.y)));
  const cursors=new Map();
  for(const n of notes){
    if(n.pinned || n.mapGroupId)continue;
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
