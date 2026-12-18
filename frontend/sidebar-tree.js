import { areaDisplayName, areaTreeRows } from './areas.js';

// Folders precede the notes in their branch. Reuse the area's traversal so
// imported orphans and cycles get the same parentage as the rest of the UI.
export function sidebarRows(areas, notes, collapsed, describeNote) {
  const folders=areaTreeRows(areas), known=new Set(areas.map(area=>area.id));
  const members=new Map(), rows=[], ancestors=[];
  for(const note of notes){
    const id=known.has(note.areaId)?note.areaId:null;
    if(!members.has(id))members.set(id,[]);
    members.get(id).push(note);
  }
  function addNotes(parentId,depth){
    for(const note of members.get(parentId) || []){
      rows.push({kind:'note',id:note.id,depth,parentId,...describeNote(note)});
    }
  }
  function finishTo(depth){
    while(ancestors.length>depth){
      const parent=ancestors.pop();
      addNotes(parent.id,parent.depth+1);
    }
  }
  for(let i=0;i<folders.length;i++){
    const {area,depth,pathLabel}=folders[i];
    finishTo(depth);
    const branch=folders[i+1]?.depth>depth || members.has(area.id);
    const expanded=branch && !collapsed.has(area.id);
    rows.push({kind:'area',id:area.id,depth,parentId:ancestors.at(-1)?.id??null,title:areaDisplayName(area),
      path:pathLabel,color:area.color,icon:area.grid?.stages?'track':area.grid?'slots':'folder',
      gridSize:area.grid?area.grid.cols+' × '+area.grid.rows:'',branch,expanded});
    if(branch && !expanded){
      while(folders[i+1]?.depth>depth)i++;
    }else ancestors.push({id:area.id,depth});
  }
  finishTo(0);addNotes(null,0);
  return rows;
}

const rowHeight=32, overscan=7;
const treeKey=row=>row?.id==null?null:row.kind+':'+row.id;

export function mountSidebarTree(host,createRow,onToggle) {
  const nav=host.closest('nav');
  let rows=[], first=-1,last=-1, tabIndex=0;
  const mounted=new Map(), siblingCounts=new Map();
  let selected=new Set(), anchor=null, rangeBase=null;
  let current=null,matches=null;
  host.style.setProperty('--tree-row-height',rowHeight+'px');
  host.setAttribute('role','tree');
  host.setAttribute('aria-multiselectable','true');

  function itemAt(i){return mounted.get(i)?.querySelector('[role=treeitem]')}
  function paintSelection(i,node){
    const key=treeKey(rows[i]);if(key===null)return;
    const active=selected.has(key);
    node.classList.toggle('tree-selected',active);
    node.querySelector('[role=treeitem]').setAttribute('aria-selected',String(active));
  }
  function paintCurrent(i,node){
    node.classList.toggle('is-search-match',rows[i].kind==='note' && !!matches?.has(rows[i].id));
    const active=current!==null && treeKey(rows[i])===current;
    node.classList.toggle('is-active',active);
    const item=node.querySelector('[role=treeitem]');
    if(active)item.setAttribute('aria-current','page');
    else item.removeAttribute('aria-current');
  }
  function refreshSelection(){for(const [i,node] of mounted)paintSelection(i,node)}
  function clearSelection(focused){selected.clear();anchor=treeKey(focused);rangeBase=null;refreshSelection()}
  function select(index,{extend=false,add=false,from=index}={}){
    const key=treeKey(rows[index]);if(key===null)return;
    if(extend){
      const found=anchor===null?-1:rows.findIndex(row=>treeKey(row)===anchor);
      const start=found<0?from:found;
      anchor=treeKey(rows[start]);
      if(!add)rangeBase=null;
      else rangeBase??=new Set(selected);
      selected=new Set(rangeBase);
      for(let i=Math.min(start,index);i<=Math.max(start,index);i++){
        const member=treeKey(rows[i]);if(member!==null)selected.add(member);
      }
    }else{
      anchor=key;rangeBase=null;
      if(!add)selected.clear();
      if(add && selected.has(key))selected.delete(key);else selected.add(key);
    }
    refreshSelection();
  }
  function selection(focused){
    if(!selected.size)return anchor===null && focused?[focused]:[];
    return rows.filter(row=>selected.has(treeKey(row)));
  }
  function contextSelection(row){
    if(!selected.has(treeKey(row)))select(rows.indexOf(row));
    return selection();
  }
  function updateTabStop(i){
    itemAt(tabIndex)?.setAttribute('tabindex','-1');
    tabIndex=i;
    itemAt(i)?.setAttribute('tabindex','0');
  }
  function paint(force=false){
    let start=0,end=rows.length;
    if(rows.length>64){
      const offset=nav.getBoundingClientRect().top-host.getBoundingClientRect().top;
      start=Math.min(rows.length,Math.max(0,Math.floor(offset/rowHeight)-overscan));
      end=Math.max(start,Math.min(rows.length,Math.ceil((offset+nav.clientHeight)/rowHeight)+overscan));
    }
    if(!force && start===first && end===last)return;
    first=start;last=end;
    const active=document.activeElement?.closest('.sidebar-tree-row');
    const focused=active && host.contains(active)?Number(active.dataset.index):-1;
    for(const [i,node] of mounted){
      if(i!==focused && (i<start || i>=end)){node.remove();mounted.delete(i)}
    }
    if(focused<0 && (tabIndex<start || tabIndex>=end))tabIndex=start;
    let before=focused>=end?mounted.get(focused):null;
    for(let i=end-1;i>=start;i--){
      let node=mounted.get(i);
      if(!node){
        node=createRow(rows[i]);node.classList.add('sidebar-tree-row');node.dataset.index=i;
        if(rows[i].parentId!=null)node.dataset.treeParent=rows[i].parentId;
        node.setAttribute('role','none');
        node.style.top=i*rowHeight+'px';node.style.setProperty('--depth',Math.min(rows[i].depth,7));
        const item=node.querySelector('[role=treeitem]');
        item.setAttribute('aria-level',String(rows[i].depth+1));
        item.setAttribute('aria-posinset',String(rows[i].position));
        item.setAttribute('aria-setsize',String(siblingCounts.get(rows[i].parentId)));
        item.tabIndex=i===tabIndex?0:-1;
        if(rows[i].depth>0){
          const guide=document.createElement('span');
          guide.className='tree-connector';
          guide.setAttribute('aria-hidden','true');
          guide.classList.toggle('tree-connector-last',rows[i].position===siblingCounts.get(rows[i].parentId));
          node.prepend(guide);
        }
        paintSelection(i,node);
        paintCurrent(i,node);
        host.insertBefore(node,before);mounted.set(i,node);
      }else itemAt(i).tabIndex=i===tabIndex?0:-1;
      before=node;
    }
  }
  function revealIndex(index){
    const y=host.getBoundingClientRect().top-nav.getBoundingClientRect().top+index*rowHeight;
    if(y<0)nav.scrollTop+=y;
    else if(y+rowHeight>nav.clientHeight)nav.scrollTop+=y+rowHeight-nav.clientHeight;
  }
  function focusIndex(index,scroll=true){
    if(!rows[index] || !host.getClientRects().length || getComputedStyle(nav).visibility==='hidden')return false;
    if(scroll)revealIndex(index);
    paint(true);updateTabStop(index);
    const item=itemAt(index);item?.focus({preventScroll:true});return !!item;
  }
  function resetRows(){
    rows=[];mounted.clear();siblingCounts.clear();host.replaceChildren();host.style.height='0px';first=last=-1;tabIndex=0;
  }
  function clear(){current=null;matches=null;resetRows();clearSelection()}
  nav.addEventListener('scroll',()=>paint(),{passive:true});
  let lastHeight=nav.clientHeight;
  new ResizeObserver(()=>{
    // Keep an already visible row in view as the window shrinks. Respect a
    // manual scroll away from that row, even if it is still mounted.
    const height=nav.clientHeight;
    if(height<lastHeight && height>=rowHeight){
      const active=host.querySelector('.sidebar-tree-row:focus-within') || host.querySelector('.sidebar-tree-row.is-active');
      if(active){
        const bottom=active.getBoundingClientRect().bottom-nav.getBoundingClientRect().top;
        if(bottom>height && bottom<=lastHeight+1)nav.scrollTop+=bottom-height;
      }
    }
    lastHeight=height;
    paint();
  }).observe(nav);
  host.addEventListener('focusin',event=>{
    const row=event.target.closest('.sidebar-tree-row');
    if(row)updateTabStop(Number(row.dataset.index));
  });
  // Capture before a note button opens its editor or a folder rebuilds the tree.
  host.addEventListener('click',event=>{
    const item=event.target.closest('[role=treeitem]');
    if(!item)return;
    const index=Number(item.closest('.sidebar-tree-row').dataset.index);
    if(treeKey(rows[index])===null)return;
    const add=event.ctrlKey || event.metaKey;
    select(index,{extend:event.shiftKey,add});
    if(add || event.shiftKey){
      event.preventDefault();event.stopPropagation();item.focus({preventScroll:true});
    }
  },true);
  host.addEventListener('keydown',event=>{
    if(!event.target.matches('[role=treeitem]') || event.altKey || event.defaultPrevented || event.isComposing)return;
    const index=Number(event.target.closest('.sidebar-tree-row').dataset.index),row=rows[index];
    if(!row)return;
    const add=event.ctrlKey || event.metaKey;
    function goTo(next){
      if(!add || event.shiftKey)select(next,{from:index,extend:event.shiftKey,add});
      focusIndex(next);
    }
    if(add && !event.shiftKey && event.code==='KeyA'){
      selected=new Set(rows.map(treeKey).filter(key=>key!==null));
      anchor=treeKey(row);rangeBase=null;refreshSelection();
      event.preventDefault();event.stopPropagation();return;
    }
    switch(event.key){
      case 'ArrowDown': goTo(Math.min(rows.length-1,index+1));break;
      case 'ArrowUp': goTo(Math.max(0,index-1));break;
      case 'Home': goTo(0);break;
      case 'End': goTo(rows.length-1);break;
      case ' ': if(treeKey(row)===null)return;select(index,{extend:event.shiftKey,add:!event.shiftKey||add});break;
      case 'Escape': if(!selected.size || add || event.shiftKey)return;clearSelection(row);break;
      case 'ArrowRight':
        if(add || event.shiftKey)return;
        if(row.branch && !row.expanded)onToggle(row);
        else if(row.expanded)goTo(index+1);
        break;
      case 'ArrowLeft':
        if(add || event.shiftKey)return;
        if(row.expanded)onToggle(row);
        else if(row.parentId!==null)goTo(rows.findIndex(x=>x.kind==='area' && x.id===row.parentId));
        break;
      default:return;
    }
    event.preventDefault();event.stopPropagation();
  });
  return {clear,clearSelection,selection,contextSelection,setMatches(found){
    matches=found;
    for(const [i,node] of mounted)paintCurrent(i,node);
  },setCurrent(kind,id){
    const key=treeKey({kind,id});
    if(key===current)return;
    current=key;
    // A folder opened from the map, a breadcrumb or a returning editor can
    // be off screen. Reveal it once without taking focus from the list.
    if(key && kind==='area' && !host.contains(document.activeElement) && nav.clientHeight && getComputedStyle(nav).visibility!=='hidden'){
      const index=rows.findIndex(row=>row.kind===kind && row.id===id);
      if(index>=0)revealIndex(index);
    }
    for(const [i,node] of mounted)paintCurrent(i,node);
  },update(next,label){
    const focus=host.contains(document.activeElement), previous=rows[tabIndex], previousIndex=tabIndex;
    resetRows();rows=next;host.setAttribute('aria-label',label);
    // Screen readers cannot infer sibling positions from the mounted window.
    const visibleKeys=selected.size || anchor!==null || rangeBase?.size?new Set():null;
    for(const row of rows){
      visibleKeys?.add(treeKey(row));
      row.position=(siblingCounts.get(row.parentId)||0)+1;
      siblingCounts.set(row.parentId,row.position);
    }
    for(const key of selected)if(!visibleKeys.has(key))selected.delete(key);
    if(rangeBase)for(const key of rangeBase)if(!visibleKeys.has(key))rangeBase.delete(key);
    if(anchor!==null && !visibleKeys.has(anchor))anchor=null;
    host.style.height=rows.length*rowHeight+'px';
    if(previous){
      const i=rows.findIndex(row=>row.kind===previous.kind && row.id===previous.id);
      tabIndex=i>=0?i:Math.max(0,Math.min(previousIndex,rows.length-1));
    }
    paint(true);
    if(focus)focusIndex(tabIndex);
  },focusNote(id){return focusIndex(rows.findIndex(row=>row.kind==='note' && row.id===id))}};
}
