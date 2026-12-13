import { getLanguage, tr } from './i18n.js';
import { orderedFolderTiles } from './folder-preferences.js';
import { mountNotePreview } from './note-preview.js';

// Each badge counts what opening that child will show. Build the counts
// in one pass so nested imports don't require one scan per folder.
function childStats(space, rows) {
  const children=new Map();
  for(const row of rows)if(row.kind==='child'){
    children.set(row.item.id,row);
    row.count=0;
  }
  if(!children.size)return;
  for(const a of space.areas){
    const child=children.get(a.parentId);
    if(child)child.count++;
  }
  for(const n of space.notes){
    const child=children.get(n.areaId);
    if(!child)continue;
    child.count++;
    child.modified=Math.max(child.modified || 0,n.modified || n.created || 0);
  }
}

export function renderTiles(container,space,rows,preferences){
  childStats(space,rows);
  const batch=document.createDocumentFragment();
  const sorted=orderedFolderTiles(rows,preferences.sort,getLanguage());
  const covers=preferences.size===2 && rows.some(row=>row.kind==='note');
  container.classList.toggle('has-covers',covers);
  for(const row of sorted){
    const cell=document.createElement('div');
    cell.className='folder-tile';
    const el=row.el;
    if(row.kind==='child'){
      const badge=document.createElement('small');
      badge.className='folder-badge';
      badge.textContent=row.count;
      badge.setAttribute('aria-hidden','true');
      el.append(badge);
      el.title=row.label+' · '+tr('Элементов: {count}','Items: {count}',{count:row.count});
      el.setAttribute('aria-description',tr('Элементов: {count}','Items: {count}',{count:row.count}));
    }else if(covers){
      const cover=document.createElement('div'), label=el.lastElementChild;
      cover.className='tile-preview';
      cover.setAttribute('aria-hidden','true');
      const name=document.createElement('b');
      name.textContent=row.label;
      label.replaceChildren(el.querySelector('i'),name);
      el.prepend(cover);
    }
    cell.append(el);
    batch.append(cell);
  }
  container.dataset.size=preferences.size;
  container.replaceChildren(batch);
  return sorted;
}

// Never prepare every drawing in an import on open. Only visible tiles hold
// a renderer, and dropping a tile or closing the folder releases its contents.
export function watchTilePreviews(container,rows){
  const notes=new Map(), rendered=new Map(), pending=new Set();
  let frame=0;
  function draw(){
    frame=0;
    const until=performance.now()+6;
    for(const host of pending){
      pending.delete(host);
      if(host.isConnected && !rendered.has(host)){
        rendered.set(host,mountNotePreview(host,notes.get(host)));
      }
      if(performance.now()>=until)break;
    }
    if(pending.size)frame=requestAnimationFrame(draw);
  }
  function release(host){
    pending.delete(host);
    rendered.get(host)?.();
    rendered.delete(host);
    host.replaceChildren();
  }
  const observer=new IntersectionObserver(entries=>{
    for(const {target,isIntersecting} of entries){
      if(!notes.has(target))continue;
      if(isIntersecting)pending.add(target);
      else if(rendered.has(target)||pending.has(target))release(target);
    }
    if(pending.size&&!frame)frame=requestAnimationFrame(draw);
  },{root:container,rootMargin:'64px 0px'});
  for(const row of rows)if(row.kind==='note'){
    const host=row.el.firstElementChild;
    notes.set(host,row.item);
    observer.observe(host);
  }
  return ()=>{
    observer.disconnect();
    cancelAnimationFrame(frame);
    for(const host of rendered.keys())release(host);
    notes.clear();
    pending.clear();
  };
}

const columns=container=>Math.max(1,getComputedStyle(container).gridTemplateColumns.split(' ').length);

// Changing icon size can also change the number of columns. Keep one
// visible row anchored instead of restoring the same pixel offset.
export function tileAnchor(container,rows){
  if(!container.scrollTop || !rows.length)return null;
  const first=container.firstElementChild;
  const stride=first.offsetHeight+parseFloat(getComputedStyle(container).rowGap);
  const index=Math.max(0,Math.ceil((container.scrollTop-first.offsetTop)/stride))*columns(container);
  const row=rows[index];
  return row && {key:row.key,top:Math.min(first.offsetTop,row.el.parentElement.offsetTop-container.scrollTop)};
}

// Keep arrow keys local to the tiled projection. Moving keyboard focus
// must never nudge a note on the underlying map.
export function stepTile(container,rows,row,key){
  const cols=columns(container);
  const index=rows.indexOf(row);
  const next=index<0?0:index+({ArrowRight:1,ArrowLeft:-1,ArrowDown:cols,ArrowUp:-cols})[key];
  rows[next]?.el.focus();
}
